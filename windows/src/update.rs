//! Scheduling and tray state live on the UI thread. Network, hash, ZIP,
//! and staging work run only in a short-lived background thread.
mod feed;
mod install;
mod package;

pub(crate) use install::Handoff;
use install::Prepared;
use std::{
    fs::File,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU8, Ordering},
        mpsc::{self, Receiver, TryRecvError},
        Arc,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

pub const LOCAL: &str = env!("CARGO_PKG_VERSION");
const DAY: u64 = 24 * 3600;
const QUIET: Duration = Duration::from_secs(5);

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Settings {
    enabled: bool,
    last: u64,
}
impl Settings {
    fn load(path: &Path) -> io::Result<Self> {
        let mut text = String::new();
        match File::open(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Ok(Self {
                    enabled: true,
                    last: 0,
                })
            }
            file => {
                file?.take(80).read_to_string(&mut text)?;
            }
        }
        let invalid = || io::Error::other("更新设置无法读取");
        let (flag, last) = text.trim_end().split_once(' ').ok_or_else(invalid)?;
        Ok(Self {
            enabled: flag.parse().map_err(|_| invalid())?,
            last: last.parse().map_err(|_| invalid())?,
        })
    }
    fn save(&self, path: &Path) -> io::Result<()> {
        let mut file = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
        writeln!(file, "{} {}", self.enabled, self.last)?;
        file.as_file().sync_all()?;
        file.persist(path)?;
        Ok(())
    }
    fn due(&self, time: u64) -> bool {
        self.enabled && (self.last > time || time.saturating_sub(self.last) >= DAY)
    }
}

enum ResultState {
    Current,
    Available(String),
    Ready(Prepared),
}

const FETCHING: u8 = 0;
const STAGING: u8 = 1;
const CANCELLED: u8 = 2;

struct Job {
    rx: Receiver<Result<ResultState, String>>,
    phase: Arc<AtomicU8>,
    worker: Option<std::thread::JoinHandle<()>>,
    manual: bool,
}
impl Drop for Job {
    fn drop(&mut self) {
        // Do not wait on the network at shutdown. Either prevent staging, or
        // let the writer hand its TempDir to this still-live receiver before
        // we drop it. Exiting while a background file is open leaks the stage.
        if self.phase.swap(CANCELLED, Ordering::AcqRel) == STAGING {
            if let Some(worker) = self.worker.take() {
                let _ = worker.join();
            }
        }
    }
}

pub struct Updates {
    path: Option<PathBuf>,
    image: Option<File>,
    settings: Settings,
    start: Instant,
    job: Option<Job>,
    ready: Option<Prepared>,
    idle: Option<Instant>,
    pub status: String,
    feedback: bool,
}
impl Updates {
    pub fn new() -> Self {
        let path = std::env::current_exe()
            .ok()
            .map(|p| p.with_file_name("Tapian.update"));
        let settings = path.as_ref().and_then(|p| Settings::load(p).ok());
        let delay = 60 + (now() ^ u64::from(std::process::id())) % 181;
        Self {
            path,
            image: install::running_image(),
            settings: settings.unwrap_or(Settings {
                enabled: false,
                last: 0,
            }),
            start: Instant::now() + Duration::from_secs(delay),
            job: None,
            ready: None,
            idle: None,
            feedback: false,
            status: if settings.is_none() {
                "无法读取更新设置，已暂停自动更新。".into()
            } else {
                String::new()
            },
        }
    }
    pub fn enabled(&self) -> bool {
        self.settings.enabled
    }
    pub fn active(&self) -> bool {
        self.job.is_some() || self.ready.is_some()
    }
    pub fn toggle(&mut self) -> Result<(), String> {
        let next = Settings {
            enabled: !self.enabled(),
            ..self.settings
        };
        next.save(self.path.as_deref().ok_or("无法定位程序目录。")?)
            .map_err(|_| "无法保存更新设置，请将拓片解压到可写目录。")?;
        self.settings = next;
        self.job = None;
        self.ready = None;
        self.feedback = false;
        self.status.clear();
        Ok(())
    }
    pub fn check(&mut self, manual: bool) -> Result<(), String> {
        if self.active() {
            return Ok(());
        }
        self.settings.last = now();
        let persisted = self
            .path
            .as_deref()
            .is_some_and(|path| self.settings.save(path).is_ok());
        if !persisted && !manual {
            return Err("目录不可写，已跳过自动更新。".into());
        }
        let install = self.enabled() && persisted;
        let (tx, rx) = mpsc::channel();
        let phase = Arc::new(AtomicU8::new(FETCHING));
        let state = phase.clone();
        let worker = std::thread::Builder::new()
            .spawn(move || {
                let result = feed::lookup().and_then(|candidate| {
                    let Some(asset) = candidate else {
                        return Ok(ResultState::Current);
                    };
                    if !install || state.load(Ordering::Acquire) == CANCELLED {
                        return Ok(ResultState::Available(asset.version));
                    }
                    let package = feed::download(&asset)?;
                    if state
                        .compare_exchange(FETCHING, STAGING, Ordering::AcqRel, Ordering::Acquire)
                        .is_err()
                    {
                        return Err("已取消。".into());
                    }
                    Prepared::new(package).map(ResultState::Ready)
                });
                let _ = tx.send(result);
            })
            .map_err(|e| e.to_string())?;
        self.job = Some(Job {
            rx,
            phase,
            worker: Some(worker),
            manual,
        });
        self.status = "正在检查并验证更新…".into();
        Ok(())
    }

    fn poll(&mut self) {
        let Some(job) = &self.job else {
            return;
        };
        let result = match job.rx.try_recv() {
            Ok(value) => value,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("检查中断，请稍后再试。".into()),
        };
        self.feedback = job.manual;
        self.job = None;
        self.status = match result {
            Ok(ResultState::Current) => "暂无适用的 Windows x64 新版。".into(),
            Ok(ResultState::Available(version)) => {
                format!("发现 {version}。请确认目录可写，开启自动更新后再检查即可安装。")
            }
            Ok(ResultState::Ready(plan)) => {
                let message = format!(
                    "{} 已验证，关闭选区、贴图和工具窗口后将自动重启。",
                    plan.version()
                );
                self.ready = Some(plan);
                self.idle = None;
                message
            }
            Err(reason) => reason,
        };
    }
    pub fn feedback(&mut self) -> Option<String> {
        std::mem::take(&mut self.feedback).then(|| format!("当前版本 {LOCAL}\n{}", self.status))
    }
    pub fn failed(&mut self, reason: String) {
        self.image = install::running_image();
        self.status = reason;
    }
    pub fn tick(&mut self, busy: bool, parent: usize) -> Option<Handoff> {
        if !self.active() && Instant::now() >= self.start && self.settings.due(now()) {
            if let Err(reason) = self.check(false) {
                self.status = reason;
            }
        }
        self.poll();
        if busy || self.feedback || self.ready.is_none() {
            self.idle = None;
            return None;
        }
        if self.idle.get_or_insert_with(Instant::now).elapsed() < QUIET {
            return None;
        }
        let plan = self.ready.take()?;
        if self.path.as_ref().and_then(|p| Settings::load(p).ok()) != Some(self.settings) {
            self.status = "设置已变化，已取消安装。".into();
            return None;
        }
        if self.image.take().is_none() {
            self.status = "无法锁定当前程序，已保留原版。".into();
            return None;
        }
        match plan.launch(parent) {
            Ok(handoff) => Some(handoff),
            Err(reason) => {
                self.failed(reason);
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn persisted_daily_gate_and_opt_out() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("Tapian.update");
        let initial = Settings::load(&path).unwrap();
        assert!(initial.enabled && initial.due(DAY));
        let mut value = Settings {
            enabled: true,
            last: 1_800_000_000,
        };
        value.save(&path).unwrap();
        let loaded = Settings::load(&path).unwrap();
        assert!(!loaded.due(value.last + DAY - 1));
        assert!(loaded.due(value.last + DAY));
        value.enabled = false;
        value.save(&path).unwrap();
        assert!(!Settings::load(&path).unwrap().due(value.last + 2 * DAY));
        std::fs::write(&path, b"invalid").unwrap();
        assert!(Settings::load(&path).is_err());
    }
    #[test]
    fn automatic_errors_are_silent_and_manual_errors_are_reported_once() {
        let folder = tempfile::tempdir().unwrap();
        let mut updates = Updates::new();
        updates.path = Some(folder.path().join("Tapian.update"));
        updates.settings.enabled = true;
        for manual in [false, true] {
            let (tx, rx) = mpsc::channel();
            updates.job = Some(Job {
                rx,
                manual,
                phase: Arc::default(),
                worker: None,
            });
            tx.send(Err("HTTP 429".into())).unwrap();
            assert!(updates.tick(false, 0).is_none());
            assert_eq!(updates.feedback().is_some(), manual);
            assert!(updates.feedback().is_none());
            assert!(updates.status.contains("429"));
        }
    }
}
