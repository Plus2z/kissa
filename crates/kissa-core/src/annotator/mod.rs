//! OSC 133 and boundary mode state machine

pub mod actor;
pub mod nested;
pub mod parser;
pub mod programs;
pub mod screen;

pub use actor::{AnnotatorEvent, BoundaryMode, Osc133Annotator, Osc133State};
pub use nested::{build_sentinel_injection, parse_nested_shell_command, NestedShellInfo};
pub use parser::{clean_ansi_for_output, collapse_cr, render_for_annotation, strip_ansi};
pub use programs::{invoked_program, is_pager_command, PAGER_PROGRAMS, TUI_PROGRAMS};
pub use screen::CommandScreen;

#[cfg(test)]
mod tests {
    use super::*;
    use regex::Regex;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    // Test 1: 嵌套 Shell 触发规则
    #[test]
    fn test_nested_command_parsing() {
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

    // Test 2: 第一级 OSC 133 命中
    #[tokio::test]
    async fn test_level1_osc133_integration() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let ev_clone = Arc::clone(&events);
        let annotator = Osc133Annotator::new(move |ev| {
            ev_clone.lock().unwrap().push(ev);
        });

        // 1. 发起 SSH 命令
        annotator.write("\x1b]133;A;/home/user\x07\x1b]133;B\x07ssh root@remote-node\x1b]133;C\x07");
        tokio::time::sleep(Duration::from_millis(50)).await;

        {
            let evs = events.lock().unwrap();
            let probing_ev = evs.iter().find(|e| matches!(e, AnnotatorEvent::BoundaryModeMsg { .. }));
            assert!(probing_ev.is_some());
            if let Some(AnnotatorEvent::BoundaryModeMsg { depth, .. }) = probing_ev {
                assert_eq!(*depth, 1);
            }
        }

        // 2. 远程 shell 输出 OSC 133
        annotator.write("\x1b]133;A;/root\x07\x1b]133;B\x07uname -a\x1b]133;C\x07Linux remote-node 6.1.0\n\x1b]133;D;0\x07");
        tokio::time::sleep(Duration::from_millis(50)).await;

        {
            let evs = events.lock().unwrap();
            let osc133_modes: Vec<_> = evs
                .iter()
                .filter(|e| matches!(e, AnnotatorEvent::BoundaryModeMsg { mode, .. } if mode == "osc133"))
                .collect();
            assert!(!osc133_modes.is_empty());

            let has_uname = evs.iter().any(|e| matches!(e, AnnotatorEvent::CommandStart { text, .. } if text == "uname -a"));
            assert!(has_uname);

            let has_end = evs.iter().any(|e| matches!(e, AnnotatorEvent::CommandEnd { exit_code: Some(0), .. }));
            assert!(has_end);
        }

        annotator.close(Some(0));
    }

    // Test 3: 第二级 提示符识别即时触发哨兵注入与全屏收敛
    #[tokio::test]
    async fn test_level2_prompt_triggers_sentinel_and_clears_fullscreen() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let ev_clone = Arc::clone(&events);
        let injected_stdin = Arc::new(Mutex::new(String::new()));
        let inj_clone = Arc::clone(&injected_stdin);

        let annotator = Osc133Annotator::new(move |ev| {
            if let AnnotatorEvent::InjectStdin { data } = &ev {
                *inj_clone.lock().unwrap() = data.clone();
            }
            ev_clone.lock().unwrap().push(ev);
        });

        // 启动 SSH 命令, 远程连接时先发了一个备用屏序列
        annotator.write("\x1b]133;A;/home/user\x07\x1b]133;B\x07ssh unmanaged-host\x1b]133;C\x07\x1b[?1049h");
        // 远程输出登录横幅和提示符: user@server:~$
        annotator.write("Welcome to server\r\nuser@unmanaged-host:~$ ");
        tokio::time::sleep(Duration::from_millis(50)).await;

        let token = {
            let stdin = injected_stdin.lock().unwrap().clone();
            assert!(stdin.contains("export PS1=") || stdin.contains("@@CTI_"));
            let re = Regex::new(r"@@CTI_([0-9a-f]+)_\$?\?@@").unwrap();
            let caps = re.captures(&stdin).expect("Sentinel token in stdin injection");
            caps.get(1).unwrap().as_str().to_string()
        };

        // 模拟远程 shell 响应哨兵 Prompt
        annotator.write(&format!("\n@@CTI_{}_0@@\n", token));
        tokio::time::sleep(Duration::from_millis(50)).await;

        {
            let evs = events.lock().unwrap();
            let fs_exited = evs.iter().any(|e| matches!(e, AnnotatorEvent::Fullscreen { status, .. } if status == "exited"));
            assert!(fs_exited, "Fullscreen must be exited once shell prompt is ready");
        }

        // 用户执行命令与回显: date
        annotator.write(&format!("date\nSun Aug 23 17:30:00 CST 2026\n@@CTI_{}_0@@\n", token));
        tokio::time::sleep(Duration::from_millis(50)).await;

        {
            let evs = events.lock().unwrap();
            let date_cmd = evs.iter().find(|e| matches!(e, AnnotatorEvent::CommandStart { text, .. } if text == "date"));
            assert!(date_cmd.is_some(), "date command should be started");

            let date_end = evs.iter().find(|e| matches!(e, AnnotatorEvent::CommandEnd { exit_code: Some(0), .. }));
            assert!(date_end.is_some(), "date command should end with code 0");
        }

        annotator.close(Some(0));
    }

    // Test 4: 密码认证与登录成功后 input_request 清理
    #[tokio::test]
    async fn test_level3_password_prompt_flow() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let ev_clone = Arc::clone(&events);
        let injected_stdin = Arc::new(Mutex::new(String::new()));
        let inj_clone = Arc::clone(&injected_stdin);

        let annotator = Osc133Annotator::new(move |ev| {
            if let AnnotatorEvent::InjectStdin { data } = &ev {
                *inj_clone.lock().unwrap() = data.clone();
            }
            ev_clone.lock().unwrap().push(ev);
        });

        // 1. 发起 SSH
        annotator.write("\x1b]133;A;/home\x07\x1b]133;B\x07ssh root@192.168.0.105\x1b]133;C\x07");
        // 2. 远程要求密码
        annotator.write("root@192.168.0.105's password: ");
        tokio::time::sleep(Duration::from_millis(900)).await; // 等待 tick() 触发 input_request

        {
            let evs = events.lock().unwrap();
            let req = evs.iter().find(|e| matches!(e, AnnotatorEvent::InputRequest { mode, .. } if mode == "password"));
            assert!(req.is_some(), "Password input_request should be triggered");

            let stdin = injected_stdin.lock().unwrap().clone();
            assert!(stdin.is_empty(), "Must NOT inject sentinel while awaiting password!");
        }

        // 3. 用户输入密码后登录成功，远程返回 banner 和提示符
        annotator.write("\r\nLinux Melange 6.17.2-1-pve\r\nLast login: Sun Aug 23 18:44:41\r\nroot@Melange:~# ");
        tokio::time::sleep(Duration::from_millis(50)).await;

        let token = {
            let evs = events.lock().unwrap();
            let req_end = evs.iter().find(|e| matches!(e, AnnotatorEvent::InputRequestEnd { .. }));
            assert!(req_end.is_some(), "input_request_end must be emitted as soon as login succeeds");

            let stdin = injected_stdin.lock().unwrap().clone();
            assert!(stdin.contains("export PS1="), "Sentinel injection should be triggered after prompt appears");
            let re = Regex::new(r"@@CTI_([0-9a-f]+)_\$?\?@@").unwrap();
            let caps = re.captures(&stdin).expect("Sentinel token");
            caps.get(1).unwrap().as_str().to_string()
        };

        // 4. 哨兵生效并执行 ls /
        annotator.write(&format!("\n@@CTI_{}_0@@\n", token));
        annotator.write(&format!("ls /\nbin  boot  dev  etc  home  lib\n@@CTI_{}_0@@\n", token));
        tokio::time::sleep(Duration::from_millis(50)).await;

        {
            let evs = events.lock().unwrap();
            let ls_cmd = evs.iter().find(|e| matches!(e, AnnotatorEvent::CommandStart { text, .. } if text == "ls /"));
            assert!(ls_cmd.is_some(), "ls / should start as an independent command");

            let ls_end = evs.iter().find(|e| matches!(e, AnnotatorEvent::CommandEnd { .. }));
            assert!(ls_end.is_some(), "ls / should end properly");
        }

        annotator.close(Some(0));
    }

    // Test 5: 全屏/备用屏在降级模式下的独立性
    #[tokio::test]
    async fn test_fullscreen_independence() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let ev_clone = Arc::clone(&events);
        let annotator = Osc133Annotator::new(move |ev| {
            ev_clone.lock().unwrap().push(ev);
        });

        annotator.write("\x1b]133;A;/home\x07\x1b]133;B\x07ssh node\x1b]133;C\x07");
        annotator.write("vim test.txt\r\n\x1b[?1049h");
        tokio::time::sleep(Duration::from_millis(50)).await;

        {
            let evs = events.lock().unwrap();
            let fs_active = evs.iter().find(|e| matches!(e, AnnotatorEvent::Fullscreen { status, .. } if status == "active"));
            assert!(fs_active.is_some(), "Fullscreen should be triggered by vim alternate screen buffer sequence");
        }

        annotator.write("\x1b[?1049l");
        tokio::time::sleep(Duration::from_millis(450)).await;

        {
            let evs = events.lock().unwrap();
            let fs_exited = evs.iter().find(|e| matches!(e, AnnotatorEvent::Fullscreen { status, .. } if status == "exited"));
            assert!(fs_exited.is_some(), "Fullscreen should be exited after grace period");
        }

        annotator.close(Some(0));
    }

    // Test 6: stripAnsi 字符集序列过滤与中文交互提示符匹配
    #[tokio::test]
    async fn test_strip_ansi_and_chinese_prompts() {
        let raw_with_charset = "\x1b(B\x1b[0m\x1b[32mhello world\x1b(B";
        assert_eq!(strip_ansi(raw_with_charset), "hello world");

        let events = Arc::new(Mutex::new(Vec::new()));
        let ev_clone = Arc::clone(&events);
        let annotator = Osc133Annotator::new(move |ev| {
            ev_clone.lock().unwrap().push(ev);
        });

        annotator.write("\x1b]133;A;/home\x07\x1b]133;B\x07python install.py\x1b]133;C\x07");
        annotator.write("请输入目标端口：");
        tokio::time::sleep(Duration::from_millis(800)).await;

        {
            let evs = events.lock().unwrap();
            let prompt_req = evs.iter().find(|e| matches!(e, AnnotatorEvent::InputRequest { mode, prompt, .. } if mode == "text" && prompt.contains("请输入目标端口：")));
            assert!(prompt_req.is_some(), "Chinese full-width colon prompt must trigger input_request");
        }

        annotator.close(Some(0));
    }

    // Test 7: 分页阅读程序与真正全屏 TUI 的 mode 区分
    #[tokio::test]
    async fn test_pager_vs_tui_mode_classification() {
        assert!(is_pager_command("man ls"));
        assert!(is_pager_command("less /var/log/syslog"));
        assert!(is_pager_command("git log -n 20"));
        assert!(is_pager_command("git diff HEAD~1"));
        assert!(is_pager_command("journalctl -u nginx"));
        assert!(!is_pager_command("vim app.js"));
        assert!(!is_pager_command("htop"));

        let events = Arc::new(Mutex::new(Vec::new()));
        let ev_clone = Arc::clone(&events);
        let annotator = Osc133Annotator::new(move |ev| {
            ev_clone.lock().unwrap().push(ev);
        });

        // 验证 annotator 对 man 发出 mode: 'pager'
        annotator.write("\x1b]133;A;/home\x07\x1b]133;B\x07man ls\x1b]133;C\x07");
        tokio::time::sleep(Duration::from_millis(50)).await;

        {
            let evs = events.lock().unwrap();
            let man_fs = evs.iter().find(|e| matches!(e, AnnotatorEvent::Fullscreen { status, mode: Some(m), program: Some(p), .. } if status == "active" && m == "pager" && p == "man"));
            assert!(man_fs.is_some(), "man must trigger fullscreen event with mode pager");
        }

        // 退出 man
        annotator.write("\x1b]133;D;0\x07");
        tokio::time::sleep(Duration::from_millis(50)).await;

        {
            let evs = events.lock().unwrap();
            let man_exit = evs.iter().find(|e| matches!(e, AnnotatorEvent::Fullscreen { status, mode: Some(m), .. } if status == "exited" && m == "pager"));
            assert!(man_exit.is_some(), "man exit must trigger exited event");
        }

        // 验证 annotator 对 vim 发出 mode: 'tui'
        annotator.write("\x1b]133;A;/home\x07\x1b]133;B\x07vim foo.txt\x1b]133;C\x07");
        tokio::time::sleep(Duration::from_millis(50)).await;

        {
            let evs = events.lock().unwrap();
            let vim_fs = evs.iter().find(|e| matches!(e, AnnotatorEvent::Fullscreen { status, mode: Some(m), program: Some(p), .. } if status == "active" && m == "tui" && p == "vim"));
            assert!(vim_fs.is_some(), "vim must trigger fullscreen event with mode tui");
        }

        annotator.close(Some(0));
    }

    #[tokio::test]
    async fn test_multibyte_utf8_streaming() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let ev_clone = Arc::clone(&events);
        let annotator = Osc133Annotator::new(move |ev| {
            ev_clone.lock().unwrap().push(ev);
        });

        // Write OSC 133 with multi-byte text that crosses scan boundaries
        annotator.write("\x1b]133;A;/home\x07\x1b]133;B\x07echo 你好世界\x1b]133;C\x07");
        annotator.write("你好世界\x1b[");
        tokio::time::sleep(Duration::from_millis(50)).await;
        annotator.write("?1049h\x1b]133;D;0\x07");
        tokio::time::sleep(Duration::from_millis(50)).await;

        {
            let evs = events.lock().unwrap();
            assert!(evs.iter().any(|e| matches!(e, AnnotatorEvent::CommandStart { .. })));
            assert!(evs.iter().any(|e| matches!(e, AnnotatorEvent::CommandEnd { .. })));
        }

        annotator.close(Some(0));
    }

    #[tokio::test]
    async fn test_refresh_card_multiline_overwrite_flow() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let ev_clone = Arc::clone(&events);
        let annotator = Osc133Annotator::new(move |ev| {
            ev_clone.lock().unwrap().push(ev);
        });

        // 1. 命令启动
        annotator.write("\x1b]133;A;/home\x07\x1b]133;B\x07sudo dnf update\x1b]133;C\x07");
        annotator.write("正在移除: kernel-modules...\r\n");

        // 2. 模拟第一帧进度面板
        annotator.write("[ 3/42] kernel-modules  8% | 6.3 MiB/s\r\n[ 4/42] kernel          0% | 0.0  B/s\r\n");
        tokio::time::sleep(Duration::from_millis(100)).await;

        // 3. 模拟第二帧覆盖重绘 (光标上移2行 + 清除行)
        annotator.write("\x1b[2A\x1b[2K[ 3/42] kernel-modules 10% | 6.3 MiB/s\r\n\x1b[2K[ 4/42] kernel        100% | 66.5 KiB/s\r\n");
        tokio::time::sleep(Duration::from_millis(100)).await;

        // 4. 命令结束
        annotator.write("\x1b]133;D;0\x07");
        tokio::time::sleep(Duration::from_millis(50)).await;

        {
            let evs = events.lock().unwrap();
            let outputs: Vec<&AnnotatorEvent> = evs
                .iter()
                .filter(|e| matches!(e, AnnotatorEvent::Output { .. }))
                .collect();

            assert!(!outputs.is_empty(), "Must emit output events");
            for (idx, o) in outputs.iter().enumerate() {
                if let AnnotatorEvent::Output { content, live, .. } = o {
                    println!("output [{}]: content={:?}, live={:?}", idx, content, live);
                }
            }
            if let Some(AnnotatorEvent::Output { content, .. }) = outputs.last() {
                assert!(content.contains("正在移除: kernel-modules..."));
                assert!(content.contains("kernel-modules 10%"));
                // 核心断言：第1帧的 8% 已经被原地覆写，绝不留在最终输出中
                assert!(!content.contains("kernel-modules  8%"));
                assert!(content.contains("kernel        100%"));
            } else {
                panic!("Last output is not Output event");
            }
        }

        annotator.close(Some(0));
    }

    #[tokio::test]
    async fn test_multibyte_output_truncation_no_panic() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let ev_clone = Arc::clone(&events);
        let annotator = Osc133Annotator::new(move |ev| {
            ev_clone.lock().unwrap().push(ev);
        });

        // 70,000 * 3 bytes = 210,000 bytes; 200,000 % 3 == 2 falls inside a UTF-8 char
        let big_chinese = "你".repeat(70_000);
        annotator.write("\x1b]133;A;/home\x07\x1b]133;B\x07cat big.txt\x1b]133;C\x07");
        annotator.write(&big_chinese);
        annotator.write("\r\n\x1b]133;D;0\x07");
        tokio::time::sleep(Duration::from_millis(120)).await;

        let evs = events.lock().unwrap();
        let out = evs.iter().rev().find_map(|e| match e {
            AnnotatorEvent::Output { content, .. } => Some(content),
            _ => None,
        });
        let content = out.expect("Must emit Output event without panicking");
        assert!(content.contains("…[输出超长,已截断]"));
        assert!(evs
            .iter()
            .any(|e| matches!(e, AnnotatorEvent::CommandEnd { exit_code: Some(0), .. })));

        annotator.close(Some(0));
    }
}
