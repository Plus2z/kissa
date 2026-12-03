//! Structured output parsing (git diff and JSON) matching structured.ts.

use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DiffLine {
    pub r#type: String, // "add" | "del" | "ctx" | "meta"
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DiffHunk {
    pub header: String,
    pub lines: Vec<DiffLine>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DiffFile {
    pub path: String,
    pub additions: usize,
    pub deletions: usize,
    #[serde(rename = "isBinary")]
    pub is_binary: bool,
    pub hunks: Vec<DiffHunk>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DiffData {
    pub files: Vec<DiffFile>,
}

const MAX_DIFF_LINES: usize = 8000;

static DIFF_HEADER_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^diff --git [a-z]/(.+) [a-z]/(.+)$").unwrap());

pub fn parse_diff(text: &str) -> Option<DiffData> {
    let lines: Vec<&str> = text.split('\n').collect();
    if lines.len() < 3 || lines.len() > MAX_DIFF_LINES {
        return None;
    }

    let mut files: Vec<DiffFile> = Vec::new();
    let mut cur_file: Option<usize> = None;
    let mut saw_diff_header = false;

    for line in lines {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            saw_diff_header = true;
            let path = if let Some(caps) = DIFF_HEADER_RE.captures(line) {
                caps.get(2).map_or_else(|| rest.to_string(), |m| m.as_str().to_string())
            } else {
                rest.to_string()
            };

            files.push(DiffFile {
                path,
                additions: 0,
                deletions: 0,
                is_binary: false,
                hunks: Vec::new(),
            });
            cur_file = Some(files.len() - 1);
            continue;
        }

        let Some(file_idx) = cur_file else {
            continue;
        };

        if line.starts_with("Binary files ") || line.starts_with("GIT binary patch") {
            files[file_idx].is_binary = true;
            continue;
        }

        if line.starts_with("@@ ") {
            files[file_idx].hunks.push(DiffHunk {
                header: line.to_string(),
                lines: Vec::new(),
            });
            continue;
        }

        let Some(hunk_idx) = files[file_idx].hunks.len().checked_sub(1) else {
            continue;
        };

        if let Some(rest) = line.strip_prefix('+') {
            files[file_idx].additions += 1;
            files[file_idx].hunks[hunk_idx].lines.push(DiffLine {
                r#type: "add".into(),
                text: rest.to_string(),
            });
        } else if let Some(rest) = line.strip_prefix('-') {
            files[file_idx].deletions += 1;
            files[file_idx].hunks[hunk_idx].lines.push(DiffLine {
                r#type: "del".into(),
                text: rest.to_string(),
            });
        } else if let Some(rest) = line.strip_prefix(' ') {
            files[file_idx].hunks[hunk_idx].lines.push(DiffLine {
                r#type: "ctx".into(),
                text: rest.to_string(),
            });
        } else if line.starts_with('\\') {
            files[file_idx].hunks[hunk_idx].lines.push(DiffLine {
                r#type: "meta".into(),
                text: line.to_string(),
            });
        }
    }

    if !saw_diff_header || files.is_empty() {
        None
    } else {
        Some(DiffData { files })
    }
}

pub fn parse_json(text: &str, max_chars: usize) -> Option<serde_json::Value> {
    let t = text.trim();
    if t.len() < 2 || t.len() > max_chars {
        return None;
    }
    if !t.starts_with('{') && !t.starts_with('[') {
        return None;
    }
    serde_json::from_str(t).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_diff() {
        let diff = r#"diff --git a/f.txt b/f.txt
index e69de29..4b825dc 100644
--- a/f.txt
+++ b/f.txt
@@ -1 +1,2 @@
 hello
+world
"#;
        let res = parse_diff(diff).expect("Should parse diff");
        assert_eq!(res.files.len(), 1);
        assert_eq!(res.files[0].path, "f.txt");
        assert_eq!(res.files[0].additions, 1);
        assert_eq!(res.files[0].deletions, 0);
    }

    #[test]
    fn test_parse_diff_mnemonic_prefix() {
        let diff = r#"diff --git i/f.txt w/f.txt
index e69de29..4b825dc 100644
--- i/f.txt
+++ w/f.txt
@@ -1 +1,2 @@
 hello
+world
"#;
        let res = parse_diff(diff).expect("Should parse mnemonic diff");
        assert_eq!(res.files.len(), 1);
        assert_eq!(res.files[0].path, "f.txt");
        assert_eq!(res.files[0].additions, 1);
        assert_eq!(res.files[0].deletions, 0);
    }

    #[test]
    fn test_parse_json() {
        let json_str = r#"{"name":"liminal","n":42}"#;
        let v = parse_json(json_str, 200_000).expect("Should parse JSON");
        assert_eq!(v["name"], "liminal");
        assert_eq!(v["n"], 42);

        assert!(parse_json("not json", 200_000).is_none());
        assert!(parse_json("123", 200_000).is_none());
    }
}
