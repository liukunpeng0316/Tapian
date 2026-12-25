//! The running image stays alive while its directory entry is renamed.
//! All moves are local, no-clobber renames. No installer, shell or elevation.
use super::{
    package::{Package, FILES},
    LOCAL,
};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Path, PathBuf},
    process::{Child, Command},
    time::{Duration, Instant},
};
use windows_sys::Win32::Storage::FileSystem::*;

fn ordinary(path: &Path) -> io::Result<()> {
    if fs::symlink_metadata(path)?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(io::Error::other("不支持链接或重定向目录"));
    }
    Ok(())
}

fn pin(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let mut info = unsafe { std::mem::zeroed::<BY_HANDLE_FILE_INFORMATION>() };
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0
        || info.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT) != 0
        || info.nNumberOfLinks != 1
    {
        return Err(io::Error::other("不支持链接或特殊文件"));
    }
    Ok(file)
}

// A second desktop session can own a different "Local" mutex. Hold a
// non-inheritable deny-rename handle until this instance is safe to swap.
pub(super) fn running_image() -> Option<File> {
    pin(&std::env::current_exe().ok()?).ok()
}

fn rename(src: &Path, dst: &Path) -> io::Result<()> {
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    if unsafe {
        MoveFileExW(
            wide(src).as_ptr(),
            wide(dst).as_ptr(),
            MOVEFILE_WRITE_THROUGH,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub(super) struct Prepared {
    root: PathBuf,
    stage: tempfile::TempDir,
    package: Package,
}

impl Prepared {
    pub fn new(package: Package) -> Result<Self, String> {
        Self::stage(package).map_err(|e| format!("请解压到本机可写的独立文件夹。{e}"))
    }
    fn stage(package: Package) -> io::Result<Self> {
        let exe = std::env::current_exe()?;
        if exe.file_name().is_none_or(|n| n != FILES[2])
            || !matches!(exe.components().next(),Some(std::path::Component::Prefix(p))
                if matches!(p.kind(),std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)))
        {
            return Err(io::Error::other("请保留原程序名 Tapian.exe"));
        }
        let root = exe.parent().unwrap().to_owned();
        for path in root.ancestors() {
            ordinary(path)?;
        }
        let stage = tempfile::Builder::new()
            .prefix(".Tapian-stage-")
            .tempdir_in(&root)?;
        for (name, bytes) in FILES.iter().zip(&package.files) {
            let mut file = File::create_new(stage.path().join(name))?;
            file.write_all(bytes)?;
            file.sync_all()?;
        }
        Ok(Self {
            root,
            stage,
            package,
        })
    }
    pub fn version(&self) -> &str {
        &self.package.version
    }

    pub fn launch(self, parent: usize) -> Result<Handoff, String> {
        let mut swap =
            Swap::new(&self.root).map_err(|e| format!("目录不可用，保留当前版本。{e}"))?;
        match swap.replace(&self).and_then(|()| {
            let mut cmd = Command::new(self.root.join(FILES[2]));
            cmd.current_dir(&self.root)
                .env("TAPIAN_HANDOFF", parent.to_string());
            if let Some(pattern) = crate::fixture() {
                cmd.arg("--test-image").arg(pattern);
            }
            cmd.spawn()
        }) {
            Ok(child) => Ok(Handoff {
                child,
                swap,
                started: Instant::now(),
                accepted: false,
            }),
            Err(e) => Err(swap.restore(format!("无法换版，文件可能被占用。{e}"))),
        }
    }
}

struct Swap {
    root: PathBuf,
    backup: PathBuf,
    moved: usize,
    placed: usize,
    guards: Vec<File>,
    _lock: File,
}
impl Swap {
    fn new(root: &Path) -> io::Result<Self> {
        // Also serialize updates across desktop sessions. A stale/user-owned
        // file cannot be opened, overwritten, or marked for deletion.
        let lock = OpenOptions::new()
            .create_new(true)
            .write(true)
            .share_mode(0)
            .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
            .open(root.join(".Tapian-update.lock"))?;
        for path in root.ancestors() {
            ordinary(path)?;
        }
        for name in FILES {
            pin(&root.join(name))?;
        }
        let backup = tempfile::Builder::new()
            .prefix(&format!("Tapian-backup-{LOCAL}-"))
            .tempdir_in(root)?
            .keep();
        Ok(Self {
            root: root.to_owned(),
            backup,
            moved: 0,
            placed: 0,
            guards: Vec::new(),
            _lock: lock,
        })
    }

    fn replace(&mut self, plan: &Prepared) -> io::Result<()> {
        ordinary(plan.stage.path())?;
        for (name, original) in FILES.iter().zip(&plan.package.files) {
            let target = self.root.join(name);
            rename(&target, &self.backup.join(name))?;
            self.moved += 1;
            rename(&plan.stage.path().join(name), &target)?;
            self.placed += 1;
            // Recheck the actual installed bytes and deny writes and renames
            // through process creation. A substituted staging file never runs.
            let file = pin(&target)?;
            let mut bytes = Vec::new();
            (&file)
                .take(original.len() as u64 + 1)
                .read_to_end(&mut bytes)?;
            if bytes != *original {
                return Err(io::Error::other("安装文件已改变"));
            }
            self.guards.push(file);
        }
        Ok(())
    }

    fn restore(mut self, reason: String) -> String {
        self.guards.clear();
        // Keep the original backup intact on an incomplete rollback. Never
        // force replacement of an unknown file occupying its old path.
        let mut complete = true;
        for i in (0..self.moved).rev() {
            let name = FILES[i];
            let target = self.root.join(name);
            if i < self.placed
                && rename(&target, &self.backup.join(format!("{name}.rejected"))).is_err()
            {
                complete = false;
                continue;
            }
            if rename(&self.backup.join(name), &target).is_err() {
                complete = false;
            }
        }
        if complete {
            format!("已保留原版。{reason}")
        } else {
            format!("自动恢复未完成，请从 {} 恢复原件。", self.backup.display())
        }
    }
}

pub(crate) struct Handoff {
    child: Child,
    swap: Swap,
    started: Instant,
    pub accepted: bool,
}
impl Handoff {
    pub fn pid(&self) -> u32 {
        self.child.id()
    }
    pub fn failed(&mut self) -> bool {
        self.started.elapsed() >= Duration::from_secs(15)
            || !matches!(self.child.try_wait(), Ok(None))
    }
    pub fn rollback(mut self) -> String {
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            // Only our own, still unacknowledged child can be cancelled.
            if self.child.kill().is_ok() {
                let _ = self.child.wait();
            }
        }
        self.swap.restore("新版启动未完成。".into())
    }
}
