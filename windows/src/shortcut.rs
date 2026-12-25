use std::{
    io::Write,
    path::{Path, PathBuf},
};
use windows_sys::Win32::{Foundation::HWND, UI::Input::KeyboardAndMouse::*};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Key {
    pub modifiers: u32,
    pub vk: u16,
}
pub const DEFAULT: Key = Key {
    modifiers: MOD_CONTROL | MOD_ALT,
    vk: 0x53,
};

fn path() -> Result<PathBuf, String> {
    std::env::current_exe()
        .map(|p| p.with_file_name("Tapian.hotkey"))
        .map_err(|e| e.to_string())
}

impl Key {
    fn valid(self) -> bool {
        let plain = matches!(self.vk,0x30..=0x39|0x41..=0x5a|VK_BACK|VK_SPACE|VK_RETURN|VK_TAB|VK_LEFT|VK_UP|VK_DOWN|VK_RIGHT|
            VK_INSERT|VK_DELETE|VK_HOME|VK_END|VK_PRIOR|VK_NEXT|0x60..=0x6f|0xba..=0xc0|0xdb..=0xde|VK_SNAPSHOT);
        self.modifiers & !(MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_WIN) == 0
            && (matches!(self.vk, VK_F1..=VK_F24)
                || plain && self.modifiers & (MOD_CONTROL | MOD_ALT | MOD_WIN) != 0)
    }
    pub unsafe fn capture(vk: u16) -> Option<Self> {
        let mut modifiers = 0;
        for (key, flag) in [
            (VK_CONTROL, MOD_CONTROL),
            (VK_MENU, MOD_ALT),
            (VK_SHIFT, MOD_SHIFT),
            (VK_LWIN, MOD_WIN),
            (VK_RWIN, MOD_WIN),
        ] {
            if GetKeyState(key.into()) < 0 {
                modifiers |= flag;
            }
        }
        let value = Self { modifiers, vk };
        value.valid().then_some(value)
    }
    pub fn label(self) -> String {
        let mut label = String::new();
        for (flag, s) in [
            (MOD_CONTROL, "Ctrl+"),
            (MOD_ALT, "Alt+"),
            (MOD_SHIFT, "Shift+"),
            (MOD_WIN, "Win+"),
        ] {
            if self.modifiers & flag != 0 {
                label.push_str(s);
            }
        }
        let name = match self.vk {
            VK_F1..=VK_F24 => format!("F{}", self.vk - VK_F1 + 1),
            VK_LEFT => "←".into(),
            VK_UP => "↑".into(),
            VK_RIGHT => "→".into(),
            VK_DOWN => "↓".into(),
            VK_BACK => "退格".into(),
            VK_RETURN => "回车".into(),
            VK_SPACE => "空格".into(),
            VK_TAB => "Tab".into(),
            VK_INSERT => "Insert".into(),
            VK_DELETE => "Delete".into(),
            VK_HOME => "Home".into(),
            VK_END => "End".into(),
            VK_PRIOR => "Page Up".into(),
            VK_NEXT => "Page Down".into(),
            VK_SNAPSHOT => "Print Screen".into(),
            0x30..=0x39 | 0x41..=0x5a => (self.vk as u8 as char).to_string(),
            _ => unsafe {
                let mut buf = [0u16; 64];
                let code = MapVirtualKeyW(self.vk.into(), MAPVK_VK_TO_VSC);
                let n = GetKeyNameTextW((code << 16) as i32, buf.as_mut_ptr(), 64);
                if n > 0 {
                    String::from_utf16_lossy(&buf[..n as usize])
                } else {
                    format!("键 {}", self.vk)
                }
            },
        };
        label.push_str(&name);
        label
    }
    fn parse(data: &str) -> Option<Key> {
        let (mods, key) = data.trim().split_once(' ')?;
        let result = Key {
            modifiers: mods.parse().ok()?,
            vk: key.parse().ok()?,
        };
        result.valid().then_some(result)
    }
    pub fn load() -> Key {
        path()
            .ok()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .and_then(|s| Self::parse(&s))
            .unwrap_or(DEFAULT)
    }
    fn save(self, path: &Path) -> std::io::Result<()> {
        let mut f = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
        writeln!(f, "{} {}", self.modifiers, self.vk)?;
        f.as_file().sync_all()?;
        f.persist(path)?;
        Ok(())
    }
    pub unsafe fn register(self, hwnd: HWND, id: i32) -> bool {
        RegisterHotKey(hwnd, id, self.modifiers | MOD_NOREPEAT, self.vk as u32) != 0
    }
}

pub struct Binding {
    pub key: Key,
    pub id: i32,
}
impl Binding {
    pub unsafe fn change(&mut self, hwnd: HWND, next: Key) -> Result<(), String> {
        let path = path()?;
        if self.id != 0 && next == self.key {
            return Ok(());
        }
        let new_id = if self.id == 1 { 2 } else { 1 };
        if !next.register(hwnd, new_id) {
            return Err("组合键已被占用或系统保留。原快捷键不变，请换一个。".into());
        }
        if next.save(&path).is_err() {
            UnregisterHotKey(hwnd, new_id);
            return Err("无法保存到程序目录，请解压到可写文件夹。原快捷键不变。".into());
        }
        if self.id != 0 {
            UnregisterHotKey(hwnd, self.id);
        }
        self.id = new_id;
        self.key = next;
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validation_and_roundtrip() {
        assert_eq!(DEFAULT.label(), "Ctrl+Alt+S");
        assert!(Key::parse("0 65").is_none());
        assert!(Key::parse("4 65").is_none());
        assert!(Key::parse("8 65").is_some());
        assert!(Key::parse("16 115").is_none());
        assert!(Key::parse("3 27").is_none());
        let f = Key::parse("0 120").unwrap();
        assert_eq!(f.label(), "F9");
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Tapian.hotkey");
        DEFAULT.save(&path).unwrap();
        f.save(&path).unwrap();
        assert_eq!(
            Key::parse(&std::fs::read_to_string(&path).unwrap()),
            Some(f)
        );
    }
}
