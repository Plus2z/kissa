//! SSH target parsing, formatting, command generation, and host history matching ssh.ts & sshHosts.ts.

use crate::protocol::SshTarget;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::sync::LazyLock;

static SSH_VALUE_OPTS: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    let opts = [
        "-J", "-i", "-o", "-F", "-D", "-L", "-R", "-W", "-b", "-c", "-E", "-e", "-I", "-m", "-O",
        "-Q", "-S", "-w", "-l", "-p",
    ];
    opts.into_iter().collect()
});

pub fn validate_ssh_target(t: &SshTarget) -> Result<(), String> {
    if t.port == 0 {
        return Err("SSH 端口必须在 1-65535 之间".to_string());
    }
    if t.host.is_empty()
        || t.host.len() > 255
        || t.host.starts_with('-')
        || !t
            .host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':'))
    {
        return Err("非法 SSH 主机名".to_string());
    }
    if !t.user.is_empty()
        && (t.user.len() > 128
            || t.user.starts_with('-')
            || !t
                .user
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')))
    {
        return Err("非法 SSH 用户名".to_string());
    }
    Ok(())
}

pub fn parse_ssh_target(cmdline: &str) -> Option<SshTarget> {
    let tokens: Vec<&str> = cmdline.split_whitespace().collect();
    if tokens.is_empty() || tokens[0] != "ssh" {
        return None;
    }

    let mut user = String::new();
    let mut port: u16 = 22;
    let mut target: Option<&str> = None;

    let mut i = 1;
    while i < tokens.len() {
        let t = tokens[i];
        if t == "--" {
            target = tokens.get(i + 1).copied();
            break;
        }
        if SSH_VALUE_OPTS.contains(t) {
            if t == "-p" {
                let next = tokens.get(i + 1)?;
                port = next.parse::<u16>().ok()?;
            } else if t == "-l" {
                let next = tokens.get(i + 1)?;
                user = (*next).to_string();
            }
            i += 2;
            continue;
        }

        if t.starts_with("-p") && t.len() > 2 && t[2..].chars().all(|c| c.is_ascii_digit()) {
            port = t[2..].parse::<u16>().ok()?;
            i += 1;
            continue;
        }

        if t.starts_with("-l") && t.len() > 2 {
            user = t[2..].to_string();
            i += 1;
            continue;
        }

        if t.starts_with('-') {
            i += 1;
            continue;
        }

        target = Some(t);
        break;
    }

    let raw_target = target?;
    let (u, h) = if let Some(at) = raw_target.rfind('@') {
        let parsed_user = &raw_target[..at];
        let final_user = if !parsed_user.is_empty() {
            parsed_user.to_string()
        } else {
            user
        };
        (final_user, &raw_target[at + 1..])
    } else {
        (user, raw_target)
    };

    if h.is_empty() {
        return None;
    }

    let parsed = SshTarget {
        user: u,
        host: h.to_string(),
        port,
    };
    validate_ssh_target(&parsed).ok()?;
    Some(parsed)
}

pub fn format_ssh_target(t: &SshTarget) -> String {
    let base = if !t.user.is_empty() {
        format!("{}@{}", t.user, t.host)
    } else {
        t.host.clone()
    };
    if t.port != 22 {
        format!("{} -p {}", base, t.port)
    } else {
        base
    }
}

pub fn build_ssh_command(t: &SshTarget) -> Result<String, String> {
    validate_ssh_target(t)?;
    let base = if !t.user.is_empty() {
        format!("{}@{}", t.user, t.host)
    } else {
        t.host.clone()
    };
    if t.port != 22 {
        Ok(format!("ssh -p {} -- {}", t.port, base))
    } else {
        Ok(format!("ssh -- {}", base))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SshHost {
    #[serde(default)]
    pub user: String,
    pub host: String,
    #[serde(default = "default_ssh_port")]
    pub port: u16,
    #[serde(rename = "lastUsedAt", default)]
    pub last_used_at: i64,
    #[serde(default = "default_times")]
    pub times: u32,
}

fn default_ssh_port() -> u16 {
    22
}

fn default_times() -> u32 {
    1
}

const MAX_HOSTS: usize = 50;

fn key_of(user: &str, host: &str, port: u16) -> String {
    format!("{}@{}:{}", user, host, port)
}

fn get_config_files() -> (PathBuf, PathBuf) {
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/tmp"));
    let new_file = home.join(".config/kissa/ssh-hosts.json");
    let old_file = home.join(".config/liminal/ssh-hosts.json");
    (new_file, old_file)
}

pub fn list_ssh_hosts() -> Vec<SshHost> {
    read_ssh_hosts()
}

pub fn record_ssh_host(t: &SshTarget) -> Vec<SshHost> {
    let mut list = read_ssh_hosts();
    let key = key_of(&t.user, &t.host, t.port);
    let now = chrono::Utc::now().timestamp_millis();

    if let Some(h) = list.iter_mut().find(|h| key_of(&h.user, &h.host, h.port) == key) {
        h.last_used_at = now;
        h.times += 1;
    } else {
        list.push(SshHost {
            user: t.user.clone(),
            host: t.host.clone(),
            port: t.port,
            last_used_at: now,
            times: 1,
        });
    }

    list.sort_by_key(|b| std::cmp::Reverse(b.last_used_at));
    list.truncate(MAX_HOSTS);
    write_ssh_hosts(&list);
    list
}

pub fn remove_ssh_host(t: &SshTarget) -> Vec<SshHost> {
    let list = read_ssh_hosts();
    let key = key_of(&t.user, &t.host, t.port);
    let mut filtered: Vec<SshHost> = list
        .into_iter()
        .filter(|h| key_of(&h.user, &h.host, h.port) != key)
        .collect();
    filtered.sort_by_key(|b| std::cmp::Reverse(b.last_used_at));
    write_ssh_hosts(&filtered);
    filtered
}

fn read_ssh_hosts() -> Vec<SshHost> {
    let (new_file, old_file) = get_config_files();
    let target_file = if new_file.exists() {
        new_file
    } else if old_file.exists() {
        old_file
    } else {
        new_file
    };

    if let Ok(content) = fs::read_to_string(&target_file) {
        if let Ok(mut hosts) = serde_json::from_str::<Vec<SshHost>>(&content) {
            hosts.sort_by_key(|b| std::cmp::Reverse(b.last_used_at));
            return hosts;
        }
    }
    Vec::new()
}

fn write_ssh_hosts(hosts: &[SshHost]) {
    let (new_file, _) = get_config_files();
    if let Some(parent) = new_file.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let tmp_file = new_file.with_extension("tmp");
    if let Ok(json) = serde_json::to_string_pretty(hosts) {
        if fs::write(&tmp_file, json).is_ok() {
            let _ = fs::rename(&tmp_file, &new_file);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_ssh_target() {
        let t1 = parse_ssh_target("ssh howard@myserver").unwrap();
        assert_eq!(t1.user, "howard");
        assert_eq!(t1.host, "myserver");
        assert_eq!(t1.port, 22);

        let t2 = parse_ssh_target("ssh -p 2222 -i key.pem root@host").unwrap();
        assert_eq!(t2.user, "root");
        assert_eq!(t2.host, "host");
        assert_eq!(t2.port, 2222);

        assert!(parse_ssh_target("ls -la").is_none());

        let t3 = parse_ssh_target("ssh user@host ls -la").unwrap();
        assert_eq!(t3.user, "user");
        assert_eq!(t3.host, "host");
        assert_eq!(t3.port, 22);

        let t4 = parse_ssh_target("ssh -p2200 host").unwrap();
        assert_eq!(t4.user, "");
        assert_eq!(t4.host, "host");
        assert_eq!(t4.port, 2200);

        let t5 = parse_ssh_target("ssh -l admin host").unwrap();
        assert_eq!(t5.user, "admin");
        assert_eq!(t5.host, "host");
        assert_eq!(t5.port, 22);

        let t6 = parse_ssh_target("ssh -p 2222 -- howard@::1").unwrap();
        assert_eq!(t6.user, "howard");
        assert_eq!(t6.host, "::1");
        assert_eq!(t6.port, 2222);

        // Injection payloads must be rejected
        assert!(parse_ssh_target("ssh host;id").is_none());
        assert!(parse_ssh_target("ssh $(id)").is_none());
        assert!(parse_ssh_target("ssh `id`").is_none());
        assert!(parse_ssh_target("ssh -- -oProxyCommand=id").is_none());
        assert!(parse_ssh_target("ssh -p 0 host").is_none());
    }

    #[test]
    fn test_format_and_build() {
        let t = SshTarget {
            user: "howard".into(),
            host: "server".into(),
            port: 2222,
        };
        assert_eq!(format_ssh_target(&t), "howard@server -p 2222");
        assert_eq!(build_ssh_command(&t).unwrap(), "ssh -p 2222 -- howard@server");

        let t_std = SshTarget {
            user: "howard".into(),
            host: "server".into(),
            port: 22,
        };
        assert_eq!(format_ssh_target(&t_std), "howard@server");
        assert_eq!(build_ssh_command(&t_std).unwrap(), "ssh -- howard@server");
    }

    #[test]
    fn test_validate_and_build_rejects_injection() {
        let bad_cases = [
            SshTarget { user: "".into(), host: "host;id".into(), port: 22 },
            SshTarget { user: "".into(), host: "$(id)".into(), port: 22 },
            SshTarget { user: "".into(), host: "`id`".into(), port: 22 },
            SshTarget { user: "".into(), host: "-oProxyCommand=id".into(), port: 22 },
            SshTarget { user: "user;rm".into(), host: "host".into(), port: 22 },
            SshTarget { user: "-u".into(), host: "host".into(), port: 22 },
            SshTarget { user: "".into(), host: "host\nid".into(), port: 22 },
            SshTarget { user: "".into(), host: "host".into(), port: 0 },
        ];
        for bad in bad_cases {
            assert!(validate_ssh_target(&bad).is_err(), "Should reject {:?}", bad);
            assert!(build_ssh_command(&bad).is_err(), "Should refuse to build {:?}", bad);
        }
    }
}
