//! Nested shell parsing and sentinel prompt builder matching nestedShell.ts.

use crate::protocol::SshTarget;
use crate::ssh::parse_ssh_target;
use regex::Regex;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NestedShellInfo {
    pub r#type: String, // "ssh" | "mosh" | "sudo" | "su" | "docker" | "kubectl" | "generic"
    pub target_name: String,
    pub raw_command: String,
    pub ssh_target: Option<SshTarget>,
}

pub fn parse_nested_shell_command(cmdline: &str) -> Option<NestedShellInfo> {
    let trimmed = cmdline.trim();
    if trimmed.is_empty() {
        return None;
    }

    // 1. SSH detection
    if let Some(ssh_target) = parse_ssh_target(trimmed) {
        let target_name = if !ssh_target.user.is_empty() {
            format!("{}@{}", ssh_target.user, ssh_target.host)
        } else {
            ssh_target.host.clone()
        };
        return Some(NestedShellInfo {
            r#type: "ssh".into(),
            target_name,
            raw_command: trimmed.into(),
            ssh_target: Some(ssh_target),
        });
    }

    let tokens: Vec<&str> = trimmed.split_whitespace().collect();
    let prog = tokens[0].to_lowercase();

    // 2. Mosh
    if prog == "mosh" {
        let target = tokens
            .iter()
            .skip(1)
            .find(|t| !t.starts_with('-'))
            .copied()
            .unwrap_or("mosh-host");
        return Some(NestedShellInfo {
            r#type: "mosh".into(),
            target_name: format!("mosh:{}", target),
            raw_command: trimmed.into(),
            ssh_target: None,
        });
    }

    // 3. Sudo / Su
    if prog == "sudo" {
        let has_interactive = tokens.iter().any(|t| {
            matches!(
                *t,
                "-i" | "-s" | "su" | "bash" | "zsh" | "sh"
            )
        });
        if has_interactive {
            let user_idx = tokens.iter().position(|t| *t == "-u");
            let target_user = user_idx
                .and_then(|idx| tokens.get(idx + 1))
                .copied()
                .unwrap_or("root");
            return Some(NestedShellInfo {
                r#type: "sudo".into(),
                target_name: format!("sudo({})", target_user),
                raw_command: trimmed.into(),
                ssh_target: None,
            });
        }
    }

    if prog == "su" {
        let target_user = tokens
            .iter()
            .find(|t| **t != "su" && !t.starts_with('-'))
            .copied()
            .unwrap_or("root");
        return Some(NestedShellInfo {
            r#type: "su".into(),
            target_name: format!("su({})", target_user),
            raw_command: trimmed.into(),
            ssh_target: None,
        });
    }

    // 4. Docker / Podman / Kubectl
    if prog == "docker" || prog == "podman" {
        if let Some(exec_idx) = tokens.iter().position(|t| *t == "exec") {
            let has_it = tokens.iter().any(|t| t.contains("-i") || t.contains("-it") || t.contains("-ti"));
            if has_it {
                let container = tokens
                    .iter()
                    .skip(exec_idx + 1)
                    .find(|t| !t.starts_with('-'))
                    .copied()
                    .unwrap_or("container");
                return Some(NestedShellInfo {
                    r#type: "docker".into(),
                    target_name: format!("docker:{}", container),
                    raw_command: trimmed.into(),
                    ssh_target: None,
                });
            }
        }
    }

    if prog == "kubectl" {
        if let Some(exec_idx) = tokens.iter().position(|t| *t == "exec") {
            let has_it = tokens.iter().any(|t| t.contains("-i") || t.contains("-it") || t.contains("-ti"));
            if has_it {
                let pod = tokens
                    .iter()
                    .skip(exec_idx + 1)
                    .find(|t| !t.starts_with('-') && **t != "--")
                    .copied()
                    .unwrap_or("pod");
                return Some(NestedShellInfo {
                    r#type: "kubectl".into(),
                    target_name: format!("k8s:{}", pod),
                    raw_command: trimmed.into(),
                    ssh_target: None,
                });
            }
        }
    }

    None
}

pub fn generate_sentinel_token() -> String {
    let n: u32 = rand::random::<u32>() & 0x00ff_ffff;
    format!("{:06x}", n)
}

pub fn build_sentinel_injection(token: &str) -> String {
    let marker = format!("@@CTI_{}_$?@@", token);
    let color_setup = "export CLICOLOR=1 COLORTERM=truecolor TERM=xterm-256color 2>/dev/null; if [ -x /usr/bin/dircolors ]; then eval \"$(dircolors -b 2>/dev/null)\" 2>/dev/null; fi; alias ls='ls --color=auto' 2>/dev/null; alias grep='grep --color=auto' 2>/dev/null; alias diff='diff --color=auto' 2>/dev/null";
    format!(
        "if [ -n \"$ZSH_VERSION\" ]; then {}; setopt PROMPT_SUBST 2>/dev/null; PROMPT=$'\\n{}\\n'; else {}; export PS1='\\n{}\\n'; fi",
        color_setup, marker, color_setup, marker
    )
}

pub fn create_sentinel_matcher(token: &str) -> Regex {
    Regex::new(&format!(r"(?:\r|\n|^)@@CTI_{}_(-?\d+)@@(?:\r|\n|$)", token)).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_nested_commands() {
        let ssh = parse_nested_shell_command("ssh -p 2222 user@remote-host").unwrap();
        assert_eq!(ssh.r#type, "ssh");
        assert_eq!(ssh.target_name, "user@remote-host");

        let sudo = parse_nested_shell_command("sudo -i").unwrap();
        assert_eq!(sudo.r#type, "sudo");

        let docker = parse_nested_shell_command("docker exec -it my-container bash").unwrap();
        assert_eq!(docker.r#type, "docker");
        assert_eq!(docker.target_name, "docker:my-container");

        let normal = parse_nested_shell_command("ls -la /tmp");
        assert!(normal.is_none());
    }
}
