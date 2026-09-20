//! String parsing, ANSI stripping, and prompt classification matching osc133.ts.

use regex::Regex;
use std::sync::LazyLock;

static STRIP_OSC: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)?").unwrap());
static STRIP_DCS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)\x1b[PX^_].*?\x1b\\").unwrap());
static STRIP_CHARSET: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\x1b[()][AB012]").unwrap());
static STRIP_CSI_ALL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\x1b\[[\x30-\x3f]*[\x20-\x2f]*[\x40-\x7e]").unwrap());
static STRIP_CTRL_ALL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[\x00-\x08\x0b\x0c\x0e-\x1f\x7f]").unwrap());

pub fn strip_ansi(s: &str) -> String {
    let s = STRIP_OSC.replace_all(s, "");
    let s = STRIP_DCS.replace_all(&s, "");
    let s = STRIP_CHARSET.replace_all(&s, "");
    let s = STRIP_CSI_ALL.replace_all(&s, "");
    STRIP_CTRL_ALL.replace_all(&s, "").to_string()
}

static CLEAN_CSI_NON_SGR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\x1b\[[0-9;?]*[a-ln-zA-Z~]").unwrap());
static CLEAN_CTRL_SAFE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[\x00-\x08\x0b\x0c\x0e-\x1a\x1c-\x1f\x7f]").unwrap());

pub fn clean_ansi_for_output(s: &str) -> String {
    let s = STRIP_OSC.replace_all(s, "");
    let s = STRIP_DCS.replace_all(&s, "");
    let s = STRIP_CHARSET.replace_all(&s, "");
    let s = CLEAN_CSI_NON_SGR.replace_all(&s, "");
    CLEAN_CTRL_SAFE.replace_all(&s, "").to_string()
}

pub fn collapse_cr(s: &str) -> String {
    let mut out_lines = Vec::new();
    for line in s.split('\n') {
        let parts: Vec<&str> = line.split('\r').collect();
        let mut chosen = "";
        for part in parts.into_iter().rev() {
            if !part.is_empty() {
                chosen = part;
                break;
            }
        }
        out_lines.push(chosen);
    }
    out_lines.join("\n")
}

pub fn render_for_annotation(raw: &str) -> String {
    clean_ansi_for_output(&collapse_cr(raw))
}

static REMOTE_PROMPT_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:\[?[\w.\-()]+@[\w.\-]+[^\n]*?\]?[#$%>❯]|\(?[a-zA-Z0-9_.\-()]+\)?[#$%>❯]|bash[-0-9.]*[#$%>❯])(?:\s*)$").unwrap()
});
static INTERACTIVE_EXCLUDE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)password|passphrase|密码|\(y/n\)|\[y/n\]").unwrap());

pub fn is_remote_prompt(text: &str) -> bool {
    let clean = strip_ansi(text);
    let trimmed = clean.trim_end();
    if trimmed.is_empty() {
        return false;
    }
    let last_line = trimmed.lines().last().unwrap_or("").trim();
    if INTERACTIVE_EXCLUDE_RE.is_match(last_line) {
        return false;
    }
    REMOTE_PROMPT_RE.is_match(last_line)
}

static PASSWORD_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)password|passphrase|密码").unwrap());
static CONFIRM_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\(y/n\)|\[y/n\]|\[Y/N\]|\(yes/no\)|\[yes/no\]|\(Y/N\)").unwrap()
});

pub fn classify_prompt(line: &str) -> Option<&'static str> {
    let l = line.trim_end();
    if l.is_empty() {
        return None;
    }
    if PASSWORD_RE.is_match(l) {
        return Some("password");
    }
    if CONFIRM_RE.is_match(l) {
        return Some("confirm");
    }
    if l.ends_with(':') || l.ends_with('?') || l.ends_with('：') || l.ends_with('？') {
        return Some("text");
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_strip_ansi() {
        let raw = "\x1b(B\x1b[0m\x1b[32mhello world\x1b(B";
        assert_eq!(strip_ansi(raw), "hello world");
    }

    #[test]
    fn test_collapse_cr() {
        let text = "1%\r2%\r3%";
        assert_eq!(collapse_cr(text), "3%");

        let multiline = "line1\r\n10%\r20%\r30%\nline3";
        assert_eq!(collapse_cr(multiline), "line1\n30%\nline3");
    }

    #[test]
    fn test_is_remote_prompt() {
        assert!(is_remote_prompt("user@server:~$ "));
        assert!(is_remote_prompt("root@Melange:~# "));
        assert!(!is_remote_prompt("root@server's password: "));
    }

    #[test]
    fn test_classify_prompt() {
        assert_eq!(classify_prompt("Password: "), Some("password"));
        assert_eq!(classify_prompt("continue (y/n)? "), Some("confirm"));
        assert_eq!(classify_prompt("请输入目标端口："), Some("text"));
        assert_eq!(classify_prompt("ls -la"), None);
    }
}
