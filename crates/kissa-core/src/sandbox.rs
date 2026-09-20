//! Sandbox command construction matching sandbox.ts.

use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SandboxMode {
    None,
    Bwrap,
}

pub fn sandbox_mode_from_env() -> Result<SandboxMode, String> {
    let mode = std::env::var("KISSA_SANDBOX")
        .or_else(|_| std::env::var("LIMINAL_SANDBOX"))
        .unwrap_or_else(|_| "none".to_string());

    match mode.as_str() {
        "none" => Ok(SandboxMode::None),
        "bwrap" => Ok(SandboxMode::Bwrap),
        _ => Err("KISSA_SANDBOX 仅支持 none 或 bwrap".to_string()),
    }
}

pub fn bwrap_available() -> bool {
    Path::new("/usr/bin/bwrap").exists() || Path::new("/bin/bwrap").exists()
}

fn bwrap_path() -> &'static str {
    if Path::new("/usr/bin/bwrap").exists() {
        "/usr/bin/bwrap"
    } else if Path::new("/bin/bwrap").exists() {
        "/bin/bwrap"
    } else {
        "/usr/bin/bwrap"
    }
}

pub fn sandbox_command(
    mode: SandboxMode,
    shell: &str,
    shell_args: &[&str],
    workspace: &str,
    runtime_dir: &str,
) -> Result<(String, Vec<String>), String> {
    if mode == SandboxMode::None {
        let args = shell_args.iter().map(|s| s.to_string()).collect();
        return Ok((shell.to_string(), args));
    }

    if !bwrap_available() {
        return Err("已请求 bwrap 沙箱，但系统未安装 bwrap".to_string());
    }

    let mut args = vec![
        "--die-with-parent".to_string(),
        "--unshare-all".to_string(),
        "--as-pid-1".to_string(),
        "--ro-bind".to_string(),
        "/".to_string(),
        "/".to_string(),
        "--dev".to_string(),
        "/dev".to_string(),
        "--proc".to_string(),
        "/proc".to_string(),
        "--tmpfs".to_string(),
        "/tmp".to_string(),
        "--bind".to_string(),
        workspace.to_string(),
        workspace.to_string(),
        "--bind".to_string(),
        runtime_dir.to_string(),
        runtime_dir.to_string(),
        "--setenv".to_string(),
        "HOME".to_string(),
        runtime_dir.to_string(),
        "--setenv".to_string(),
        "TMPDIR".to_string(),
        "/tmp".to_string(),
        "--chdir".to_string(),
        workspace.to_string(),
        shell.to_string(),
    ];

    for a in shell_args {
        args.push(a.to_string());
    }

    Ok((bwrap_path().to_string(), args))
}
