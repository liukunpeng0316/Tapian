//! Identifiers stay local. A damaged, reordered or dropped numbered marker
//! rejects the result instead of handing the user a modified command.
pub(super) struct Text {
    pub text: String,
    slots: Vec<String>,
}
const PREFIX: &str = "[[TP";
const BAD: &str = "服务未完整保留代码标记，已停止复制。请缩小选区后再试。";
fn command(s: &str) -> bool {
    let mut words = s.split_whitespace();
    let cmd = words.next().unwrap_or_default();
    let Some(arg) = words.next() else {
        return false;
    };
    matches!(
        cmd,
        "$" | ">"
            | "PS"
            | "git"
            | "npm"
            | "pnpm"
            | "pip"
            | "python"
            | "python3"
            | "cargo"
            | "docker"
            | "kubectl"
            | "curl"
            | "winget"
            | "dotnet"
            | "powershell"
            | "cmd"
            | "sudo"
    ) || (cmd
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        && arg.starts_with("--"))
}
fn literal(s: &str) -> bool {
    let bytes = s.as_bytes();
    let path = bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/');
    path || ["\\\\", "/", "./", "../", "~/", "https://", "http://", "--"]
        .iter()
        .any(|p| s.starts_with(p))
        || s.starts_with("0x")
        || s.starts_with("0X")
        || s.contains('@')
        || s.starts_with("ERR_")
        || s.starts_with("E_")
        || s.len() >= 3
            && s.bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b"-_".contains(&b))
            && s.bytes().any(|b| b.is_ascii_digit() || b == b'_')
        || s.rsplit_once('.').is_some_and(|(_, ext)| {
            matches!(
                ext,
                "exe"
                    | "dll"
                    | "txt"
                    | "log"
                    | "sh"
                    | "py"
                    | "json"
                    | "cmd"
                    | "bat"
                    | "ini"
                    | "xml"
                    | "zip"
            )
        })
}
impl Text {
    fn hide(&mut self, s: &str) {
        self.text
            .push_str(&format!("{PREFIX}{}]]", self.slots.len()));
        self.slots.push(s.to_owned());
    }
    fn line(&mut self, mut line: &str) {
        while !line.is_empty() {
            let trimmed = line.trim_start();
            self.text.push_str(&line[..line.len() - trimmed.len()]);
            line = trimmed;
            if line.is_empty() {
                break;
            }
            if command(line) {
                self.hide(line);
                break;
            }
            if let Some(q @ ('"' | '‘' | '“' | '\'' | '`')) = line.chars().next() {
                let end = match q {
                    '‘' => '’',
                    '“' => '”',
                    _ => q,
                };
                let rest = &line[q.len_utf8()..];
                if let Some((inside, after)) = rest.split_once(end) {
                    if q == '`' || literal(inside) || command(inside) {
                        self.hide(&line[..line.len() - after.len()]);
                        line = after;
                        continue;
                    }
                }
            }
            let size = line.find(char::is_whitespace).unwrap_or(line.len());
            let word = &line[..size];
            let core = word
                .trim_matches([
                    '(', ')', '[', ']', '"', '\'', '。', '，', '：', ',', ':', '!', '?', ';',
                ])
                .trim_end_matches('.');
            if !core.is_empty() && literal(core) {
                let at = word.find(core).unwrap();
                self.text.push_str(&word[..at]);
                self.hide(core);
                self.text.push_str(&word[at + core.len()..]);
            } else {
                self.text.push_str(word);
            }
            line = &line[size..];
        }
    }
    pub fn prepare(source: &str) -> Result<Self, String> {
        if source.len() > 8192 {
            return Err("选区文字太长，请分段框选。".into());
        }
        if source.contains(PREFIX) {
            return Err("原文含保留编号，请重新框选。".into());
        }
        let mut out = Self {
            text: String::new(),
            slots: Vec::new(),
        };
        for line in source.lines().map(str::trim).filter(|s| !s.is_empty()) {
            if !out.text.is_empty() {
                let hard = out
                    .text
                    .ends_with(['.', ':', '!', '?', '。', '！', '？', ']'])
                    || command(line)
                    || literal(line);
                out.text.push_str(if hard { "\r\n" } else { " " });
            }
            out.line(line);
        }
        if out.text.len() > 16384 || out.slots.len() > 256 {
            return Err("选区过大，请分段框选。".into());
        }
        let visible = out.text.replace(PREFIX, "");
        if !visible.chars().any(|c| c.is_ascii_alphabetic()) {
            return Err(super::EMPTY.into());
        }
        Ok(out)
    }
    pub fn restore(self, mut value: &str) -> Result<String, String> {
        let mut restored = String::new();
        for (i, s) in self.slots.iter().enumerate() {
            let (before, after) = value.split_once(&format!("{PREFIX}{i}]]")).ok_or(BAD)?;
            if before.contains(PREFIX) {
                return Err(BAD.into());
            }
            restored.push_str(before);
            restored.push_str(s);
            value = after;
        }
        if value.contains(PREFIX) {
            return Err(BAD.into());
        }
        restored.push_str(value);
        Ok(restored)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keep_paths_and_commands_local() {
        let text="Error 0x80070005: Access denied.\nC:\\Data\\config.json\nRun the following command:\ngit status --short";
        let p = Text::prepare(text).unwrap();
        assert_eq!(
            p.text,
            "Error [[TP0]]: Access denied.\r\n[[TP1]]\r\nRun the following command:\r\n[[TP2]]"
        );
        assert_eq!(
            p.restore("错误 [[TP0]]\r\n[[TP1]]\r\n请运行 [[TP2]]")
                .unwrap(),
            "错误 0x80070005\r\nC:\\Data\\config.json\r\n请运行 git status --short"
        );
        for bad in [
            "[[TP0]]",
            "[[TP1]][[TP0]][[TP2]]",
            "[[TP0]][[TP1]][[TP2]][[TP2]]",
        ] {
            assert!(Text::prepare(text).unwrap().restore(bad).is_err());
        }
        assert!(Text::prepare("git status --short").is_err());
        let p = Text::prepare("Check \"C:\\Program Files\\two.exe\" and `git status`.").unwrap();
        assert_eq!(p.text, "Check [[TP0]] and [[TP1]].");
    }
}
