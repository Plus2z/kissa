//! Tab completion engine with Rust native fast-paths and auxiliary Bash completion fallback.

use crate::shell::{detect_shell_kind, ShellKind};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::LazyLock;
use std::time::Duration;
use tokio::process::Command;

const TIMEOUT_MS: u64 = 1200;
const MAX_ITEMS: usize = 500;

static CMD_PREFIXES: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    [
        "sudo", "env", "nohup", "time", "command", "exec", "nice", "builtin",
    ]
    .into_iter()
    .collect()
});

static SIMPLE_FS_COMMANDS: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    [
        "cd", "ls", "cat", "rm", "cp", "mv", "head", "tail", "less", "vim", "nvim", "nano",
    ]
    .into_iter()
    .collect()
});

const SHELL_BUILTINS: &[&str] = &[
    "alias", "bg", "builtin", "cd", "command", "declare", "dirs", "echo", "eval", "exec",
    "exit", "export", "false", "fg", "hash", "help", "history", "jobs", "kill", "local",
    "logout", "popd", "printf", "pushd", "pwd", "read", "return", "set", "shift", "shopt",
    "source", "test", "times", "trap", "true", "type", "typeset", "ulimit", "umask",
    "unalias", "unset", "wait",
];

fn is_boundary(c: char) -> bool {
    c.is_whitespace() || matches!(c, ';' | '|' | '&' | '<' | '>' | '(' | ')' | '{' | '}' | '$' | '`' | '\'' | '"' | '=')
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WordContext {
    pub word: String,
    pub start: usize,
    pub end: usize,
    pub mode: String, // "command" | "file"
}

fn utf16_to_byte_offset(text: &str, cursor_utf16: usize) -> usize {
    let mut current_utf16 = 0;
    for (byte_offset, c) in text.char_indices() {
        if current_utf16 >= cursor_utf16 {
            return byte_offset;
        }
        current_utf16 += c.len_utf16();
    }
    text.len()
}

fn byte_to_utf16_offset(text: &str, byte_offset: usize) -> usize {
    let byte_offset = byte_offset.min(text.len());
    let mut utf16_offset = 0;
    for (b_offset, c) in text.char_indices() {
        if b_offset >= byte_offset {
            return utf16_offset;
        }
        utf16_offset += c.len_utf16();
    }
    utf16_offset
}

pub fn word_context_at(text: &str, cursor: usize) -> WordContext {
    let cursor_byte = utf16_to_byte_offset(text, cursor);

    let mut start_byte = cursor_byte;
    while start_byte > 0 {
        let prev_char = text[..start_byte].chars().next_back().unwrap();
        if is_boundary(prev_char) {
            break;
        }
        start_byte -= prev_char.len_utf8();
    }

    let mut end_byte = cursor_byte;
    while end_byte < text.len() {
        let next_char = text[end_byte..].chars().next().unwrap();
        if is_boundary(next_char) {
            break;
        }
        end_byte += next_char.len_utf8();
    }

    let word = text[start_byte..end_byte].to_string();
    let mode = if command_position(text, start_byte) {
        "command".to_string()
    } else {
        "file".to_string()
    };

    let start = byte_to_utf16_offset(text, start_byte);
    let end = byte_to_utf16_offset(text, end_byte);

    WordContext {
        word,
        start,
        end,
        mode,
    }
}

fn command_position(text: &str, start: usize) -> bool {
    let mut seg_start = 0;
    for (i, c) in text[..start].char_indices() {
        if matches!(c, ';' | '|' | '&' | '(' | '{') {
            seg_start = i + c.len_utf8();
        }
    }

    let prefix = text[seg_start..start].trim();
    let tokens: Vec<&str> = if !prefix.is_empty() {
        prefix.split_whitespace().collect()
    } else {
        Vec::new()
    };

    if tokens.is_empty() {
        return true;
    }

    CMD_PREFIXES.contains(tokens[0]) && is_command_after_prefix(&tokens)
}

fn is_var_assign(t: &str) -> bool {
    if let Some((name, _)) = t.split_once('=') {
        !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_')
            && !name.chars().next().unwrap().is_ascii_digit()
    } else {
        false
    }
}

fn is_command_after_prefix(tokens: &[&str]) -> bool {
    let mut i = 1;
    while i < tokens.len() {
        let t = tokens[i];
        if t == "-u" || t == "--user" {
            i += 2;
            if i > tokens.len() {
                return false;
            }
            continue;
        }
        if t.starts_with('-') || is_var_assign(t) {
            i += 1;
            continue;
        }
        return false;
    }
    true
}

const BASH_COMPLETION_ENGINE: &str = r#"
if [ -f /usr/share/bash-completion/bash_completion ]; then
  . /usr/share/bash-completion/bash_completion 2>/dev/null || true
elif [ -f /etc/bash_completion ]; then
  . /etc/bash_completion 2>/dev/null || true
fi

line="$1"
cursor="${2:-${#line}}"

export COMP_LINE="$line"
export COMP_POINT="$cursor"
export COMP_KEY=9
export COMP_TYPE=9

prefix="${line:0:cursor}"

COMP_WORDS=()
temp="$prefix"
while [[ "$temp" =~ ^([[:space:]]*)([^[:space:]]+)(.*)$ ]]; do
  COMP_WORDS+=("${BASH_REMATCH[2]}")
  temp="${BASH_REMATCH[3]}"
done
if [[ "$prefix" =~ [[:space:]]$ ]] || [[ ${#COMP_WORDS[@]} -eq 0 ]]; then
  COMP_WORDS+=("")
fi

COMP_CWORD=$((${#COMP_WORDS[@]} - 1))
cur="${COMP_WORDS[COMP_CWORD]}"
if [[ $COMP_CWORD -gt 0 ]]; then
  prev="${COMP_WORDS[COMP_CWORD-1]}"
else
  prev=""
fi

COMPREPLY=()
cmd="${COMP_WORDS[0]}"

if [[ -z "$cmd" || $COMP_CWORD -eq 0 ]]; then
  if [[ -n "$cur" ]]; then
    COMPREPLY=( $(compgen -c -- "$cur" 2>/dev/null | sort -u | head -n 500) )
  fi
else
  _completion_loader "$cmd" 2>/dev/null || true
  spec=$(complete -p "$cmd" 2>/dev/null || true)
  
  if [[ -n "$spec" ]]; then
    if [[ "$spec" =~ -F[[:space:]]+([^ ]+) ]]; then
      func="${BASH_REMATCH[1]}"
      if declare -F "$func" >/dev/null 2>&1; then
        "$func" "$cmd" "$cur" "$prev" 2>/dev/null || true
      fi
    elif [[ "$spec" =~ -W[[:space:]]+\x27([^\x27]+)\x27 || "$spec" =~ -W[[:space:]]+([^ ]+) ]]; then
      wordlist="${BASH_REMATCH[1]}"
      COMPREPLY=( $(compgen -W "$wordlist" -- "$cur" 2>/dev/null) )
    fi
  fi
  
  if [[ ${#COMPREPLY[@]} -eq 0 && "$cmd" =~ ^(sudo|env|nohup|time|exec)$ && $COMP_CWORD -ge 2 ]]; then
    real_cmd="${COMP_WORDS[1]}"
    _completion_loader "$real_cmd" 2>/dev/null || true
    spec=$(complete -p "$real_cmd" 2>/dev/null || true)
    if [[ -n "$spec" && "$spec" =~ -F[[:space:]]+([^ ]+) ]]; then
      func="${BASH_REMATCH[1]}"
      if declare -F "$func" >/dev/null 2>&1; then
        "$func" "$real_cmd" "$cur" "$prev" 2>/dev/null || true
      fi
    fi
  fi
  
  if [[ ${#COMPREPLY[@]} -eq 0 ]]; then
    if [[ "$cmd" =~ ^(cd|pushd|rmdir)$ ]]; then
      COMPREPLY=( $(compgen -d -- "$cur" 2>/dev/null) )
    else
      COMPREPLY=( $(compgen -f -- "$cur" 2>/dev/null) )
    fi
  fi
fi

for item in "${COMPREPLY[@]}"; do
  [[ -z "$item" ]] && continue
  printf "%s\n" "$item"
done

printf "\x1e\n"

for item in "${COMPREPLY[@]}"; do
  [[ -z "$item" ]] && continue
  if [[ -d "$item" ]]; then
    printf "%s\n" "$item"
  fi
done
"#;

pub struct CompletionResponse {
    pub items: Vec<String>,
    pub dirs: Vec<String>,
    pub start: usize,
    pub end: usize,
    pub mode: String,
}

fn extract_active_command(text: &str, cursor_byte: usize) -> Option<String> {
    let cursor_byte = cursor_byte.min(text.len());
    let mut seg_start = 0;
    for (i, c) in text[..cursor_byte].char_indices() {
        if matches!(c, ';' | '|' | '&' | '(' | '{') {
            seg_start = i + c.len_utf8();
        }
    }

    let segment = text[seg_start..cursor_byte].trim_start();
    let tokens: Vec<&str> = segment.split_whitespace().collect();
    let mut i = 0;
    while i < tokens.len() {
        let t = tokens[i];
        if is_var_assign(t) {
            i += 1;
            continue;
        }
        if CMD_PREFIXES.contains(t) {
            i += 1;
            while i < tokens.len() {
                let opt = tokens[i];
                if opt == "-u" || opt == "--user" || opt == "-g" || opt == "--group" || opt == "-C" {
                    i += 2;
                } else if opt.starts_with('-') || is_var_assign(opt) || CMD_PREFIXES.contains(opt) {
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
        let base = Path::new(t)
            .file_name()
            .and_then(|f| f.to_str())
            .unwrap_or(t);
        return Some(base.to_string());
    }
    None
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn complete_commands_native(prefix: &str) -> Vec<String> {
    if prefix.is_empty() {
        return Vec::new();
    }
    let mut matches = BTreeSet::new();

    for &builtin in SHELL_BUILTINS {
        if builtin.starts_with(prefix) {
            matches.insert(builtin.to_string());
        }
    }

    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let Ok(entries) = std::fs::read_dir(dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let Ok(name) = entry.file_name().into_string() else {
                    continue;
                };
                if !name.starts_with(prefix) || matches.contains(&name) {
                    continue;
                }
                if is_executable_file(&entry.path()) {
                    matches.insert(name);
                }
            }
        }
    }

    matches.into_iter().take(MAX_ITEMS).collect()
}

fn complete_filesystem_path(word: &str, cwd: &str, dirs_only: bool) -> (Vec<String>, Vec<String>) {
    if word == "~" {
        if dirs::home_dir().is_some() {
            return (vec!["~".to_string()], vec!["~".to_string()]);
        }
        return (Vec::new(), Vec::new());
    }

    let (search_dir, display_prefix, file_prefix): (PathBuf, String, &str) =
        if let Some(rest) = word.strip_prefix("~/") {
            let Some(home) = dirs::home_dir() else {
                return (Vec::new(), Vec::new());
            };
            if let Some(slash_idx) = rest.rfind('/') {
                let sub = &rest[..=slash_idx];
                (home.join(sub), format!("~/{}", sub), &rest[slash_idx + 1..])
            } else {
                (home, "~/".to_string(), rest)
            }
        } else if let Some(slash_idx) = word.rfind('/') {
            let dir_part = &word[..=slash_idx];
            let file_part = &word[slash_idx + 1..];
            let search = if dir_part.starts_with('/') {
                PathBuf::from(dir_part)
            } else {
                Path::new(cwd).join(dir_part)
            };
            (search, dir_part.to_string(), file_part)
        } else {
            (PathBuf::from(cwd), String::new(), word)
        };

    let Ok(entries) = std::fs::read_dir(search_dir) else {
        return (Vec::new(), Vec::new());
    };

    let show_hidden = file_prefix.starts_with('.');
    let mut matched: BTreeMap<String, bool> = BTreeMap::new();

    for entry in entries.flatten() {
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if !show_hidden && name.starts_with('.') {
            continue;
        }
        if !name.starts_with(file_prefix) {
            continue;
        }
        let is_dir = std::fs::metadata(entry.path())
            .map(|m| m.is_dir())
            .unwrap_or(false);
        if dirs_only && !is_dir {
            continue;
        }
        let display = format!("{}{}", display_prefix, name);
        matched.insert(display, is_dir);
    }

    let mut items = Vec::with_capacity(matched.len().min(MAX_ITEMS));
    let mut dirs = Vec::new();
    for (path, is_dir) in matched.into_iter().take(MAX_ITEMS) {
        if is_dir {
            dirs.push(path.clone());
        }
        items.push(path);
    }

    (items, dirs)
}

const ZSH_COMPLETION_ENGINE: &str = r#"
zmodload zsh/parameter 2>/dev/null || true
word="$1"
mode="$2"

typeset -a matches
if [[ "$mode" == "command" ]]; then
  for k in ${(k)aliases} ${(k)functions} ${(k)builtins} ${(k)commands}; do
    [[ "$k" == ${word}* ]] && matches+=("$k")
  done
else
  matches=(${~word}*(N))
fi

typeset -A seen
for item in "${matches[@]}"; do
  [[ -z "$item" ]] && continue
  if [[ -z "${seen[$item]}" ]]; then
    seen[$item]=1
    printf "%s\n" "$item"
  fi
done | head -n 500

printf "\x1e\n"
for item in "${matches[@]}"; do
  [[ -d "$item" ]] && printf "%s\n" "$item"
done
"#;

pub fn parse_fish_completions(stdout: &str, cwd: &str) -> (Vec<String>, Vec<String>) {
    let mut items = Vec::new();
    let mut dirs = Vec::new();
    let mut item_set = HashSet::new();
    let mut dir_set = HashSet::new();

    for line in stdout.lines() {
        let candidate = line.split('\t').next().unwrap_or("").trim();
        if candidate.is_empty() {
            continue;
        }
        let clean = candidate.trim_end_matches('/');
        if clean.is_empty() {
            continue;
        }
        let is_dir = candidate.ends_with('/') || Path::new(cwd).join(clean).is_dir();
        if item_set.insert(clean.to_string()) {
            items.push(clean.to_string());
        }
        if is_dir && dir_set.insert(clean.to_string()) {
            dirs.push(clean.to_string());
        }
        if items.len() >= MAX_ITEMS {
            break;
        }
    }

    (items, dirs)
}

fn parse_delimited_completions(stdout: &str) -> (Vec<String>, Vec<String>) {
    let mut items = Vec::new();
    let mut dirs = Vec::new();
    let mut item_set = HashSet::new();

    let parts: Vec<&str> = stdout.split("\x1e\n").collect();
    if let Some(p0) = parts.first() {
        for line in p0.lines() {
            let trimmed = line.trim();
            if !trimmed.is_empty() && item_set.insert(trimmed.to_string()) {
                items.push(trimmed.to_string());
            }
        }
    }
    if parts.len() > 1 {
        for line in parts[1].lines() {
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                dirs.push(trimmed.to_string());
                if item_set.insert(trimmed.to_string()) {
                    items.push(trimmed.to_string());
                }
            }
        }
    }

    if items.len() > MAX_ITEMS {
        items.truncate(MAX_ITEMS);
    }

    (items, dirs)
}

async fn run_bash_completion(text: &str, cursor_byte: usize, valid_cwd: &str) -> (Vec<String>, Vec<String>) {
    let char_cursor = text[..cursor_byte].chars().count();
    let cursor_str = char_cursor.to_string();
    let Ok(child) = Command::new("bash")
        .args(["-c", BASH_COMPLETION_ENGINE, "--", text, &cursor_str])
        .current_dir(valid_cwd)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
    else {
        return (Vec::new(), Vec::new());
    };

    let Ok(Ok(output)) = tokio::time::timeout(Duration::from_millis(TIMEOUT_MS), child.wait_with_output()).await else {
        return (Vec::new(), Vec::new());
    };

    let stdout = String::from_utf8_lossy(&output.stdout);
    parse_delimited_completions(&stdout)
}

pub async fn compute_completions(text: &str, cursor: usize, cwd: &str) -> CompletionResponse {
    compute_completions_for_shell(text, cursor, cwd, "bash").await
}

pub async fn compute_completions_for_shell(
    text: &str,
    cursor: usize,
    cwd: &str,
    shell_path: &str,
) -> CompletionResponse {
    let ctx = word_context_at(text, cursor);

    let valid_cwd = if Path::new(cwd).is_dir() {
        cwd
    } else {
        "/tmp"
    };

    let cursor_byte = utf16_to_byte_offset(text, cursor);

    // Native Rust fast-path for command completion
    if ctx.mode == "command" {
        let word = ctx.word.clone();
        let cwd_owned = valid_cwd.to_string();
        let is_path_like = word.contains('/') || word.starts_with('.') || word.starts_with('~');
        let (items, dirs) = tokio::task::spawn_blocking(move || {
            if is_path_like {
                complete_filesystem_path(&word, &cwd_owned, false)
            } else {
                (complete_commands_native(&word), Vec::new())
            }
        })
        .await
        .unwrap_or_default();

        return CompletionResponse {
            items,
            dirs,
            start: ctx.start,
            end: ctx.end,
            mode: ctx.mode,
        };
    }

    // Native Rust fast-path for simple filesystem path completion
    if !ctx.word.starts_with('-') {
        let is_path_like =
            ctx.word.contains('/') || ctx.word.starts_with('.') || ctx.word.starts_with('~');
        let active_cmd = extract_active_command(text, cursor_byte);
        let is_simple_fs_cmd = active_cmd
            .as_deref()
            .is_some_and(|c| SIMPLE_FS_COMMANDS.contains(c));

        if is_path_like || is_simple_fs_cmd {
            let dirs_only = matches!(active_cmd.as_deref(), Some("cd" | "pushd" | "rmdir"));
            let word = ctx.word.clone();
            let cwd_owned = valid_cwd.to_string();
            let (items, dirs) = tokio::task::spawn_blocking(move || {
                complete_filesystem_path(&word, &cwd_owned, dirs_only)
            })
            .await
            .unwrap_or_default();

            return CompletionResponse {
                items,
                dirs,
                start: ctx.start,
                end: ctx.end,
                mode: ctx.mode,
            };
        }
    }

    match detect_shell_kind(shell_path) {
        Some(ShellKind::Fish) => {
            let prefix = &text[..cursor_byte];
            if let Ok(child) = Command::new(shell_path)
                .args(["-c", "complete -C -- $argv[1]", "--", prefix])
                .current_dir(valid_cwd)
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .kill_on_drop(true)
                .spawn()
            {
                if let Ok(Ok(output)) =
                    tokio::time::timeout(Duration::from_millis(TIMEOUT_MS), child.wait_with_output())
                        .await
                {
                    let stdout = String::from_utf8_lossy(&output.stdout);
                    let (items, dirs) = parse_fish_completions(&stdout, valid_cwd);
                    if !items.is_empty() {
                        return CompletionResponse {
                            items,
                            dirs,
                            start: ctx.start,
                            end: ctx.end,
                            mode: ctx.mode,
                        };
                    }
                }
            }
            let (items, dirs) = run_bash_completion(text, cursor_byte, valid_cwd).await;
            CompletionResponse {
                items,
                dirs,
                start: ctx.start,
                end: ctx.end,
                mode: ctx.mode,
            }
        }
        Some(ShellKind::Zsh) => {
            let mut items = Vec::new();
            let mut dirs = Vec::new();
            let (bash_items, bash_dirs) = run_bash_completion(text, cursor_byte, valid_cwd).await;
            if !bash_items.is_empty() {
                items = bash_items;
                dirs = bash_dirs;
            } else if let Ok(child) = Command::new(shell_path)
                .args(["-c", ZSH_COMPLETION_ENGINE, "--", &ctx.word, &ctx.mode])
                .current_dir(valid_cwd)
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .kill_on_drop(true)
                .spawn()
            {
                if let Ok(Ok(output)) =
                    tokio::time::timeout(Duration::from_millis(TIMEOUT_MS), child.wait_with_output())
                        .await
                {
                    let stdout = String::from_utf8_lossy(&output.stdout);
                    (items, dirs) = parse_delimited_completions(&stdout);
                }
            }
            CompletionResponse {
                items,
                dirs,
                start: ctx.start,
                end: ctx.end,
                mode: ctx.mode,
            }
        }
        _ => {
            let (items, dirs) = run_bash_completion(text, cursor_byte, valid_cwd).await;
            CompletionResponse {
                items,
                dirs,
                start: ctx.start,
                end: ctx.end,
                mode: ctx.mode,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_word_context_at() {
        let ctx = word_context_at("git sta", 7);
        assert_eq!(ctx.word, "sta");
        assert_eq!(ctx.start, 4);
        assert_eq!(ctx.end, 7);
        assert_eq!(ctx.mode, "file");

        let ctx_cmd = word_context_at("ech", 3);
        assert_eq!(ctx_cmd.word, "ech");
        assert_eq!(ctx_cmd.start, 0);
        assert_eq!(ctx_cmd.end, 3);
        assert_eq!(ctx_cmd.mode, "command");

        let ctx_sudo = word_context_at("sudo ec", 7);
        assert_eq!(ctx_sudo.word, "ec");
        assert_eq!(ctx_sudo.mode, "command");

        let ctx_sudo_u = word_context_at("sudo -u root ec", 15);
        assert_eq!(ctx_sudo_u.word, "ec");
        assert_eq!(ctx_sudo_u.mode, "command");

        // Multi-byte UTF-16 cursor and offset alignment:
        let ctx_utf8 = word_context_at("echo 你好", 7);
        assert_eq!(ctx_utf8.word, "你好");
        assert_eq!(ctx_utf8.start, 5);
        assert_eq!(ctx_utf8.end, 7);
        assert_eq!(ctx_utf8.mode, "file");

        // Chinese in prefix before the word:
        // "echo 用户 /home/foo" has 17 UTF-16 code units, but 21 UTF-8 bytes
        // The word is "/home/foo", which starts at char index 8 (byte index 12)
        let ctx_chinese = word_context_at("echo 用户 /home/foo", 17);
        assert_eq!(ctx_chinese.word, "/home/foo");
        assert_eq!(ctx_chinese.start, 8);
        assert_eq!(ctx_chinese.end, 17);
        assert_eq!(ctx_chinese.mode, "file");

        // Emoji (astral planes, surrogate pairs with 2 UTF-16 code units):
        // "echo 🚀 /home" -> 'echo ' (5), '🚀' (2 UTF-16 units), ' ' (1), '/home' (5) -> total 13 UTF-16 units
        let ctx_emoji = word_context_at("echo 🚀 /home", 13);
        assert_eq!(ctx_emoji.word, "/home");
        assert_eq!(ctx_emoji.start, 8);
        assert_eq!(ctx_emoji.end, 13);
        assert_eq!(ctx_emoji.mode, "file");
    }

    #[tokio::test]
    async fn test_compute_completions() {
        let res = compute_completions("ech", 3, "/tmp").await;
        assert_eq!(res.mode, "command");
        assert!(res.items.contains(&"echo".to_string()));
    }

    #[test]
    fn test_native_command_completion_fast_path() {
        assert!(complete_commands_native("").is_empty());
        let cmds = complete_commands_native("ech");
        assert!(cmds.contains(&"echo".to_string()));
    }

    #[tokio::test]
    async fn test_native_filesystem_completion_fast_path() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("alpha.txt"), b"a").unwrap();
        std::fs::write(dir.path().join("beta.log"), b"b").unwrap();
        std::fs::write(dir.path().join(".hidden"), b"h").unwrap();
        std::fs::create_dir(dir.path().join("subdir")).unwrap();
        std::fs::write(dir.path().join("subdir/nested.txt"), b"n").unwrap();

        let cwd = dir.path().to_str().unwrap();

        // Simple fs command (`ls `) returns non-hidden files and dirs
        let ls_res = compute_completions("ls ", 3, cwd).await;
        assert_eq!(ls_res.mode, "file");
        assert_eq!(ls_res.start, 3);
        assert_eq!(ls_res.end, 3);
        assert!(ls_res.items.contains(&"alpha.txt".to_string()));
        assert!(ls_res.items.contains(&"beta.log".to_string()));
        assert!(ls_res.items.contains(&"subdir".to_string()));
        assert!(!ls_res.items.contains(&".hidden".to_string()));
        assert_eq!(ls_res.dirs, vec!["subdir".to_string()]);

        // `cd ` returns directories only
        let cd_res = compute_completions("cd ", 3, cwd).await;
        assert_eq!(cd_res.items, vec!["subdir".to_string()]);
        assert_eq!(cd_res.dirs, vec!["subdir".to_string()]);

        // Relative path `./a`
        let rel_res = compute_completions("cat ./a", 7, cwd).await;
        assert_eq!(rel_res.items, vec!["./alpha.txt".to_string()]);
        assert_eq!(rel_res.start, 4);
        assert_eq!(rel_res.end, 7);

        // Nested subdir path `subdir/n`
        let sub_res = compute_completions("cat subdir/n", 12, cwd).await;
        assert_eq!(sub_res.items, vec!["subdir/nested.txt".to_string()]);

        // Dotfile prefix `.` includes hidden files
        let hidden_res = compute_completions("ls .", 4, cwd).await;
        assert!(hidden_res.items.contains(&".hidden".to_string()));

        // Multi-byte UTF-16 alignment preserved with path fast-path
        // "echo 你好 ./a" -> 11 UTF-16 code units, "./a" starts at UTF-16 index 8
        let utf16_res = compute_completions("echo 你好 ./a", 11, cwd).await;
        assert_eq!(utf16_res.start, 8);
        assert_eq!(utf16_res.end, 11);
        assert_eq!(utf16_res.items, vec!["./alpha.txt".to_string()]);
    }

    #[test]
    fn test_parse_fish_completions() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir(dir.path().join("src")).unwrap();
        let cwd = dir.path().to_str().unwrap();

        let sample = "status\tShow status\nsrc/\tDirectory\nsrc\tDuplicate\n--short\tShort format\n";
        let (items, dirs) = parse_fish_completions(sample, cwd);
        assert_eq!(items, vec!["status", "src", "--short"]);
        assert_eq!(dirs, vec!["src"]);
    }
}
