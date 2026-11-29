//! Shell detection, resolution, and startup integration for Bash, Zsh, and Fish.

use crate::assets::{INTEGRATION_FISH, INTEGRATION_ZSH, RCFILE_BASH};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShellKind {
    Bash,
    Zsh,
    Fish,
}

impl ShellKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            ShellKind::Bash => "bash",
            ShellKind::Zsh => "zsh",
            ShellKind::Fish => "fish",
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            ShellKind::Bash => "Bash",
            ShellKind::Zsh => "Zsh",
            ShellKind::Fish => "Fish",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "bash" => Some(ShellKind::Bash),
            "zsh" => Some(ShellKind::Zsh),
            "fish" => Some(ShellKind::Fish),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ShellInfo {
    pub kind: ShellKind,
    pub path: String,
    pub name: String,
}

pub struct ShellLaunchPlan {
    pub kind: ShellKind,
    pub shell_path: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

/// Detects the supported shell kind from a binary name or path.
pub fn detect_shell_kind(path: &str) -> Option<ShellKind> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return None;
    }
    let name = Path::new(trimmed)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(trimmed);
    ShellKind::from_name(name)
}

fn is_executable_binary(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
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

/// Lists available supported shells (`bash`, `zsh`, `fish`) on the current machine,
/// returning at most one preferred entry per `ShellKind` with `$SHELL` prioritized first.
pub fn list_available_shells() -> Vec<ShellInfo> {
    let mut candidates: Vec<PathBuf> = Vec::new();

    if let Ok(env_shell) = std::env::var("SHELL") {
        let trimmed = env_shell.trim();
        if !trimmed.is_empty() {
            candidates.push(PathBuf::from(trimmed));
        }
    }

    let standard_paths = [
        "/bin/bash",
        "/usr/bin/bash",
        "/usr/local/bin/bash",
        "/opt/homebrew/bin/bash",
        "/bin/zsh",
        "/usr/bin/zsh",
        "/usr/local/bin/zsh",
        "/opt/homebrew/bin/zsh",
        "/usr/bin/fish",
        "/usr/local/bin/fish",
        "/opt/homebrew/bin/fish",
    ];
    for p in standard_paths {
        candidates.push(PathBuf::from(p));
    }

    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            for name in ["bash", "zsh", "fish"] {
                candidates.push(dir.join(name));
            }
        }
    }

    let mut seen_paths: HashSet<PathBuf> = HashSet::new();
    let mut seen_kinds: HashSet<ShellKind> = HashSet::new();
    let mut result = Vec::new();

    for cand in candidates {
        let Some(kind) = cand.to_str().and_then(detect_shell_kind) else {
            continue;
        };
        if seen_kinds.contains(&kind) {
            continue;
        }
        if !is_executable_binary(&cand) {
            continue;
        }
        let canonical = fs::canonicalize(&cand).unwrap_or_else(|_| cand.clone());
        if !seen_paths.insert(canonical) {
            continue;
        }
        seen_kinds.insert(kind);
        result.push(ShellInfo {
            kind,
            path: cand.to_string_lossy().to_string(),
            name: kind.display_name().to_string(),
        });
    }

    result
}

fn resolve_spec(spec: &str, available: &[ShellInfo]) -> Option<(ShellKind, String)> {
    let trimmed = spec.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("auto") {
        return None;
    }

    if let Some(kind) = ShellKind::from_name(trimmed) {
        if let Some(found) = available.iter().find(|s| s.kind == kind) {
            return Some((kind, found.path.clone()));
        }
        return None;
    }

    if let Some(kind) = detect_shell_kind(trimmed) {
        let p = Path::new(trimmed);
        if is_executable_binary(p) {
            return Some((kind, trimmed.to_string()));
        }
        if let Some(found) = available.iter().find(|s| s.kind == kind) {
            return Some((kind, found.path.clone()));
        }
    }

    None
}

/// Resolves the target shell kind and binary path using priority:
/// requested -> configured_default -> KISSA_SHELL -> SHELL -> bash fallback.
pub fn resolve_shell(
    requested: Option<&str>,
    configured_default: Option<&str>,
) -> (ShellKind, String) {
    let available = list_available_shells();
    let kissa_env = std::env::var("KISSA_SHELL").ok();
    let sys_env = std::env::var("SHELL").ok();

    resolve_shell_with(
        requested,
        configured_default,
        kissa_env.as_deref(),
        sys_env.as_deref(),
        &available,
    )
}

pub(crate) fn resolve_shell_with(
    requested: Option<&str>,
    configured_default: Option<&str>,
    kissa_shell_env: Option<&str>,
    sys_shell_env: Option<&str>,
    available: &[ShellInfo],
) -> (ShellKind, String) {
    if let Some(spec) = requested {
        if let Some(resolved) = resolve_spec(spec, available) {
            return resolved;
        }
    }

    if let Some(spec) = configured_default {
        if let Some(resolved) = resolve_spec(spec, available) {
            return resolved;
        }
    }

    if let Some(spec) = kissa_shell_env {
        if let Some(resolved) = resolve_spec(spec, available) {
            return resolved;
        }
    }

    if let Some(spec) = sys_shell_env {
        if let Some(resolved) = resolve_spec(spec, available) {
            return resolved;
        }
    }

    if let Some(bash) = available.iter().find(|s| s.kind == ShellKind::Bash) {
        return (ShellKind::Bash, bash.path.clone());
    }

    if Path::new("/bin/bash").exists() {
        (ShellKind::Bash, "/bin/bash".to_string())
    } else if Path::new("/usr/bin/bash").exists() {
        (ShellKind::Bash, "/usr/bin/bash".to_string())
    } else {
        (ShellKind::Bash, "bash".to_string())
    }
}

/// Prepares shell integration files and launch arguments/env inside `temp_dir`.
pub fn prepare_shell_launch(
    kind: ShellKind,
    shell_path: &str,
    temp_dir: &Path,
) -> Result<ShellLaunchPlan, anyhow::Error> {
    match kind {
        ShellKind::Bash => {
            let rc_path = temp_dir.join("rcfile.bash");
            fs::write(&rc_path, RCFILE_BASH)?;
            Ok(ShellLaunchPlan {
                kind,
                shell_path: shell_path.to_string(),
                args: vec![
                    "--rcfile".to_string(),
                    rc_path.to_string_lossy().to_string(),
                    "-i".to_string(),
                ],
                env: Vec::new(),
            })
        }
        ShellKind::Zsh => {
            let zdotdir = temp_dir.join("zdotdir");
            fs::create_dir_all(&zdotdir)?;

            let integration_path = temp_dir.join("integration.zsh");
            fs::write(&integration_path, INTEGRATION_ZSH)?;

            let zshenv_proxy = r#"# Kissa ZDOTDIR proxy .zshenv
if [[ -n "$KISSA_ORIG_ZDOTDIR" && -f "$KISSA_ORIG_ZDOTDIR/.zshenv" ]]; then
  if [[ -n "$KISSA_HAD_ZDOTDIR" ]]; then
    export ZDOTDIR="$KISSA_ORIG_ZDOTDIR"
  else
    unset ZDOTDIR
  fi
  source "$KISSA_ORIG_ZDOTDIR/.zshenv"
fi
export ZDOTDIR="$KISSA_ZDOTDIR"
"#;
            let zprofile_proxy = r#"# Kissa ZDOTDIR proxy .zprofile
if [[ -n "$KISSA_ORIG_ZDOTDIR" && -f "$KISSA_ORIG_ZDOTDIR/.zprofile" ]]; then
  source "$KISSA_ORIG_ZDOTDIR/.zprofile"
fi
"#;
            let zlogin_proxy = r#"# Kissa ZDOTDIR proxy .zlogin
if [[ -n "$KISSA_ORIG_ZDOTDIR" && -f "$KISSA_ORIG_ZDOTDIR/.zlogin" ]]; then
  source "$KISSA_ORIG_ZDOTDIR/.zlogin"
fi
"#;
            let zshrc_proxy = r#"# Kissa ZDOTDIR proxy .zshrc
if [[ -n "$KISSA_HAD_ZDOTDIR" ]]; then
  export ZDOTDIR="$KISSA_ORIG_ZDOTDIR"
else
  unset ZDOTDIR
fi
if [[ -n "$KISSA_ORIG_ZDOTDIR" && -f "$KISSA_ORIG_ZDOTDIR/.zshrc" ]]; then
  source "$KISSA_ORIG_ZDOTDIR/.zshrc"
fi
if [[ -n "$KISSA_ZSH_INTEGRATION" && -f "$KISSA_ZSH_INTEGRATION" ]]; then
  source "$KISSA_ZSH_INTEGRATION"
fi
"#;

            fs::write(zdotdir.join(".zshenv"), zshenv_proxy)?;
            fs::write(zdotdir.join(".zprofile"), zprofile_proxy)?;
            fs::write(zdotdir.join(".zlogin"), zlogin_proxy)?;
            fs::write(zdotdir.join(".zshrc"), zshrc_proxy)?;

            let orig_zdotdir_env = std::env::var("ZDOTDIR").ok().filter(|v| !v.is_empty());
            let had_zdotdir = orig_zdotdir_env.is_some();
            let orig_zdotdir = orig_zdotdir_env.unwrap_or_else(|| {
                dirs::home_dir()
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_default()
            });

            let mut env = vec![
                ("ZDOTDIR".to_string(), zdotdir.to_string_lossy().to_string()),
                (
                    "KISSA_ZDOTDIR".to_string(),
                    zdotdir.to_string_lossy().to_string(),
                ),
                (
                    "KISSA_ZSH_INTEGRATION".to_string(),
                    integration_path.to_string_lossy().to_string(),
                ),
                ("KISSA_ORIG_ZDOTDIR".to_string(), orig_zdotdir),
            ];
            if had_zdotdir {
                env.push(("KISSA_HAD_ZDOTDIR".to_string(), "1".to_string()));
            }

            Ok(ShellLaunchPlan {
                kind,
                shell_path: shell_path.to_string(),
                args: vec!["-i".to_string()],
                env,
            })
        }
        ShellKind::Fish => {
            let integration_path = temp_dir.join("integration.fish");
            fs::write(&integration_path, INTEGRATION_FISH)?;
            Ok(ShellLaunchPlan {
                kind,
                shell_path: shell_path.to_string(),
                args: vec![
                    "-i".to_string(),
                    "-C".to_string(),
                    r#"source "$KISSA_FISH_INTEGRATION""#.to_string(),
                ],
                env: vec![(
                    "KISSA_FISH_INTEGRATION".to_string(),
                    integration_path.to_string_lossy().to_string(),
                )],
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_detect_shell_kind() {
        assert_eq!(detect_shell_kind("/bin/bash"), Some(ShellKind::Bash));
        assert_eq!(detect_shell_kind("/usr/bin/zsh"), Some(ShellKind::Zsh));
        assert_eq!(detect_shell_kind("/usr/local/bin/FISH"), Some(ShellKind::Fish));
        assert_eq!(detect_shell_kind("zsh"), Some(ShellKind::Zsh));
        assert_eq!(detect_shell_kind("/bin/sh"), None);
        assert_eq!(detect_shell_kind(""), None);
    }

    #[test]
    fn test_resolve_shell_priority() {
        let available = vec![
            ShellInfo {
                kind: ShellKind::Bash,
                path: "/bin/bash".into(),
                name: "Bash".into(),
            },
            ShellInfo {
                kind: ShellKind::Zsh,
                path: "/usr/bin/zsh".into(),
                name: "Zsh".into(),
            },
            ShellInfo {
                kind: ShellKind::Fish,
                path: "/usr/bin/fish".into(),
                name: "Fish".into(),
            },
        ];

        assert_eq!(
            resolve_shell_with(Some("fish"), Some("zsh"), Some("bash"), Some("/bin/bash"), &available),
            (ShellKind::Fish, "/usr/bin/fish".to_string())
        );

        assert_eq!(
            resolve_shell_with(Some("auto"), Some("zsh"), Some("bash"), Some("/bin/bash"), &available),
            (ShellKind::Zsh, "/usr/bin/zsh".to_string())
        );

        assert_eq!(
            resolve_shell_with(None, None, Some("fish"), Some("/bin/bash"), &available),
            (ShellKind::Fish, "/usr/bin/fish".to_string())
        );

        assert_eq!(
            resolve_shell_with(None, Some("auto"), None, Some("/usr/bin/zsh"), &available),
            (ShellKind::Zsh, "/usr/bin/zsh".to_string())
        );
    }

    #[test]
    fn test_prepare_shell_launch_plans() {
        let tmp = tempfile::tempdir().expect("tempdir");

        let bash_plan = prepare_shell_launch(ShellKind::Bash, "/bin/bash", tmp.path()).unwrap();
        assert_eq!(bash_plan.kind, ShellKind::Bash);
        assert_eq!(bash_plan.args[0], "--rcfile");
        assert!(Path::new(&bash_plan.args[1]).exists());
        assert_eq!(bash_plan.args[2], "-i");

        let zsh_plan = prepare_shell_launch(ShellKind::Zsh, "/usr/bin/zsh", tmp.path()).unwrap();
        assert_eq!(zsh_plan.kind, ShellKind::Zsh);
        assert_eq!(zsh_plan.args, vec!["-i"]);
        assert!(tmp.path().join("integration.zsh").exists());
        assert!(tmp.path().join("zdotdir/.zshenv").exists());
        assert!(tmp.path().join("zdotdir/.zprofile").exists());
        assert!(tmp.path().join("zdotdir/.zlogin").exists());
        assert!(tmp.path().join("zdotdir/.zshrc").exists());
        assert!(zsh_plan.env.iter().any(|(k, _)| k == "ZDOTDIR"));
        assert!(zsh_plan.env.iter().any(|(k, _)| k == "KISSA_ZSH_INTEGRATION"));

        let fish_plan = prepare_shell_launch(ShellKind::Fish, "/usr/bin/fish", tmp.path()).unwrap();
        assert_eq!(fish_plan.kind, ShellKind::Fish);
        assert_eq!(fish_plan.args[0], "-i");
        assert_eq!(fish_plan.args[1], "-C");
        assert!(fish_plan.args[2].contains("KISSA_FISH_INTEGRATION"));
        assert!(tmp.path().join("integration.fish").exists());
        assert!(fish_plan.env.iter().any(|(k, _)| k == "KISSA_FISH_INTEGRATION"));
    }
}
