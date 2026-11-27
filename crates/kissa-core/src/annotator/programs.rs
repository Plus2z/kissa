//! TUI and Pager program recognition matching osc133.ts.

use regex::Regex;
use std::collections::HashSet;
use std::path::Path;
use std::sync::LazyLock;

pub static TUI_PROGRAMS: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    [
        "vim", "nvim", "vi", "nano", "emacs",
        "top", "htop", "btop", "glances", "k9s", "lazygit", "lazydocker",
        "tmux", "screen",
        "claude", "claude-code", "codex", "gemini", "aider", "chatgpt", "qwen", "iflow",
        "agy", "antigravity",
        "opencode", "goose", "amp", "q", "kiro",
        "cursor-agent", "copilot", "kimi", "openclaw", "crush", "openhands", "droid",
    ]
    .into_iter()
    .collect()
});

pub static PAGER_PROGRAMS: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    [
        "man", "less", "more", "most", "pg",
        "info", "pydoc", "perldoc", "ri", "tldr", "cheat",
        "bat", "batcat",
    ]
    .into_iter()
    .collect()
});

static PREFIX_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:(?:sudo|env|nohup|command|exec|time|nice)\s+(?:-[^\s]+\s+)*(?:\w+=\S+\s+)*)+").unwrap()
});
static GIT_PAGER_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^git\s+(log|diff|show|blame)\b").unwrap());
static JOURNALCTL_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^journalctl\b").unwrap());
static SYSTEMCTL_PAGER_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^systemctl\s+(status|cat|list-unit-files)\b").unwrap());

static COMMAND_PREFIXES: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    [
        "sudo", "env", "nohup", "command", "exec", "time", "nice", "builtin",
    ]
    .into_iter()
    .collect()
});

pub fn parse_invoked_program(cmdline: &str) -> (String, Vec<&str>) {
    let tokens: Vec<&str> = cmdline.split_whitespace().collect();
    let mut i = 0;
    while i < tokens.len() {
        let t = tokens[i];
        if t.is_empty() {
            i += 1;
            continue;
        }
        if t.contains('=') && !t.starts_with('-') {
            i += 1;
            continue;
        }
        if COMMAND_PREFIXES.contains(t) {
            i += 1;
            while i < tokens.len() {
                let opt = tokens[i];
                if opt == "-u" || opt == "--user" || opt == "-g" || opt == "--group" || opt == "-C" {
                    i += 2;
                } else if opt.starts_with('-') || (opt.contains('=') && !opt.starts_with('-')) || COMMAND_PREFIXES.contains(opt) {
                    i += 1;
                } else {
                    break;
                }
            }
            continue;
        }

        if t.starts_with('-') {
            i += 1;
            continue;
        }

        let file_name = Path::new(t)
            .file_name()
            .and_then(|f| f.to_str())
            .unwrap_or(t);
        let prog = file_name.to_lowercase();
        let remaining_args = if i + 1 < tokens.len() {
            tokens[i + 1..].to_vec()
        } else {
            Vec::new()
        };
        return (prog, remaining_args);
    }
    (String::new(), Vec::new())
}

pub fn invoked_program(cmdline: &str) -> String {
    let (prog, _) = parse_invoked_program(cmdline);
    prog
}

pub fn is_pager_command(cmdline: &str) -> bool {
    let (prog, args) = parse_invoked_program(cmdline);
    if PAGER_PROGRAMS.contains(prog.as_str()) {
        return true;
    }
    if prog == "journalctl" {
        return true;
    }
    if prog == "git" {
        for arg in &args {
            if !arg.starts_with('-') {
                if matches!(*arg, "log" | "diff" | "show" | "blame") {
                    return true;
                }
                break;
            }
        }
    }
    if prog == "systemctl" {
        for arg in &args {
            if !arg.starts_with('-') {
                if matches!(*arg, "status" | "cat" | "list-unit-files") {
                    return true;
                }
                break;
            }
        }
    }

    let trimmed = PREFIX_RE.replace(cmdline.trim(), "");
    if GIT_PAGER_RE.is_match(&trimmed) {
        return true;
    }
    if JOURNALCTL_RE.is_match(&trimmed) {
        return true;
    }
    if SYSTEMCTL_PAGER_RE.is_match(&trimmed) {
        return true;
    }

    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pager_classification() {
        assert!(is_pager_command("man ls"));
        assert!(is_pager_command("less /var/log/syslog"));
        assert!(is_pager_command("git log -n 20"));
        assert!(is_pager_command("git diff HEAD~1"));
        assert!(is_pager_command("journalctl -u nginx"));
        assert!(!is_pager_command("vim app.js"));
        assert!(!is_pager_command("htop"));
    }

    #[test]
    fn test_invoked_program_penetration() {
        assert_eq!(invoked_program("sudo -n top -bn1"), "top");
        assert_eq!(invoked_program("sudo -u root top"), "top");
        assert_eq!(invoked_program("env -i FOO=bar htop"), "htop");
        assert_eq!(invoked_program("less /var/log/syslog"), "less");
        assert_eq!(invoked_program("/usr/bin/vim test.txt"), "vim");
        assert_eq!(invoked_program("FOO=1 sudo -E btop"), "btop");
        assert!(is_pager_command("sudo -n git log"));
        assert!(is_pager_command("sudo -u root less /etc/hosts"));
        assert!(is_pager_command("sudo -u root git log"));
        assert!(is_pager_command("sudo -u root -g staff git diff HEAD"));
        assert!(is_pager_command("sudo -u root systemctl status nginx"));
        assert!(is_pager_command("sudo -u root journalctl -u nginx"));
        assert!(!is_pager_command("sudo -u root vim app.js"));
        assert!(!is_pager_command("git commit -m msg"));
    }
}
