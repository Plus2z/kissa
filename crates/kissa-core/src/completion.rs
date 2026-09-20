//! Tab completion engine using an auxiliary Bash process matching completion.ts.

use std::collections::HashSet;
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

pub async fn compute_completions(text: &str, cursor: usize, cwd: &str) -> CompletionResponse {
    let ctx = word_context_at(text, cursor);

    let valid_cwd = if std::path::Path::new(cwd).is_dir() {
        cwd
    } else {
        "/tmp"
    };

    let cursor_byte = utf16_to_byte_offset(text, cursor);
    let char_cursor = text[..cursor_byte].chars().count();
    let cursor_str = char_cursor.to_string();
    let child = Command::new("bash")
        .args(["-c", BASH_COMPLETION_ENGINE, "--", text, &cursor_str])
        .current_dir(valid_cwd)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn();

    let Ok(child) = child else {
        return CompletionResponse {
            items: Vec::new(),
            dirs: Vec::new(),
            start: ctx.start,
            end: ctx.end,
            mode: ctx.mode,
        };
    };

    let timeout_fut = tokio::time::timeout(Duration::from_millis(TIMEOUT_MS), child.wait_with_output());
    let Ok(Ok(output)) = timeout_fut.await else {
        return CompletionResponse {
            items: Vec::new(),
            dirs: Vec::new(),
            start: ctx.start,
            end: ctx.end,
            mode: ctx.mode,
        };
    };

    let stdout = String::from_utf8_lossy(&output.stdout);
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

    CompletionResponse {
        items,
        dirs,
        start: ctx.start,
        end: ctx.end,
        mode: ctx.mode,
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
}
