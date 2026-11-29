//! PTY Session management, raw ring buffer, event history, and reconnection matching sessions.ts.

use crate::annotator::{AnnotatorEvent, Osc133Annotator};
use crate::completion::compute_completions_for_shell;
pub use crate::protocol::SessionSummary;
use crate::protocol::{ServerMessage, SshTarget};
use crate::pty::PtySession;
use crate::sandbox::{sandbox_command, sandbox_mode_from_env, SandboxMode};
use crate::shell::{prepare_shell_launch, resolve_shell};
use crate::ssh::{build_ssh_command, parse_ssh_target, validate_ssh_target};
use crate::storage::read_settings;
use base64::Engine;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;
use tempfile::TempDir;
use tokio::sync::{broadcast, mpsc};
use uuid::Uuid;

const HISTORY_LIMIT: usize = 3000;
const RAW_LIMIT: usize = 4 * 1024 * 1024;
const IDLE_TIMEOUT_SECS: u64 = 30 * 60; // 30 minutes

#[derive(Clone)]
struct SessionMeta {
    id: String,
    created_at: i64,
    sandbox_mode: SandboxMode,
    shell: String,
}

fn truncate_preview(text: &str, max_chars: usize) -> String {
    let single_line: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = single_line.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{}...", collected)
    } else {
        collected
    }
}

struct InnerSession {
    seq: u64,
    client: Option<mpsc::UnboundedSender<ServerMessage>>,
    event_tx: Option<broadcast::Sender<ServerMessage>>,
    history: VecDeque<ServerMessage>,
    raw_ring: VecDeque<Vec<u8>>,
    raw_bytes: usize,
    cwd: String,
    name: String,
    ssh_target: Option<SshTarget>,
    active_ssh_command_id: Option<String>,
    pending_ssh_command: Option<String>,
    pending_command_text: Option<String>,
    prompt_ready_seen: bool,
    status: String,
    last_command: String,
    last_preview: String,
    last_exit_code: Option<i32>,
    waiting_prompt: Option<String>,
    last_active_at: i64,
    closed: bool,
}

fn build_summary(meta: &SessionMeta, in_lock: &InnerSession) -> SessionSummary {
    SessionSummary {
        id: meta.id.clone(),
        created_at: meta.created_at,
        last_active_at: in_lock.last_active_at,
        cwd: in_lock.cwd.clone(),
        connected: in_lock.client.is_some(),
        sandbox_mode: match meta.sandbox_mode {
            SandboxMode::None => "none".into(),
            SandboxMode::Bwrap => "bwrap".into(),
        },
        name: in_lock.name.clone(),
        ssh_target: in_lock.ssh_target.clone(),
        shell: meta.shell.clone(),
        status: in_lock.status.clone(),
        last_preview: in_lock.last_preview.clone(),
        last_command: in_lock.last_command.clone(),
        last_exit_code: in_lock.last_exit_code,
        waiting_prompt: in_lock.waiting_prompt.clone(),
    }
}

fn prepare_session_event(
    meta: &SessionMeta,
    in_lock: &InnerSession,
    event: &str,
    command: Option<String>,
    exit_code: Option<i32>,
    duration_ms: Option<i64>,
    prompt: Option<String>,
) -> Option<(broadcast::Sender<ServerMessage>, ServerMessage)> {
    let tx = in_lock.event_tx.as_ref()?.clone();
    let summary = build_summary(meta, in_lock);
    Some((
        tx,
        ServerMessage::SessionEvent {
            session_id: meta.id.clone(),
            event: event.to_string(),
            summary: Some(Box::new(summary)),
            command,
            exit_code,
            duration_ms,
            prompt,
            seq: None,
        },
    ))
}

#[derive(Clone)]
pub struct Session {
    pub id: String,
    pub created_at: i64,
    pub sandbox_mode: SandboxMode,
    pub shell: String,
    inner: Arc<RwLock<InnerSession>>,
    pty: Arc<PtySession>,
    _annotator: Osc133Annotator,
    _temp_dir: Arc<TempDir>,
    idle_cancel: Arc<Mutex<Option<tokio::sync::oneshot::Sender<()>>>>,
}

impl Session {
    pub fn new(
        ssh_target_opt: Option<SshTarget>,
        on_dispose: impl Fn(String) + Send + Sync + 'static,
    ) -> Result<Self, anyhow::Error> {
        Self::new_with_options(ssh_target_opt, None, None, on_dispose)
    }

    pub fn new_with_options(
        ssh_target_opt: Option<SshTarget>,
        requested_shell: Option<String>,
        event_tx: Option<broadcast::Sender<ServerMessage>>,
        on_dispose: impl Fn(String) + Send + Sync + 'static,
    ) -> Result<Self, anyhow::Error> {
        let id = Uuid::new_v4().to_string();
        let created_at = chrono::Utc::now().timestamp_millis();
        let sandbox_mode = sandbox_mode_from_env().unwrap_or(SandboxMode::None);

        let initial_cwd = if sandbox_mode == SandboxMode::Bwrap {
            std::env::var("KISSA_WORKSPACE")
                .or_else(|_| std::env::var("LIMINAL_WORKSPACE"))
                .unwrap_or_else(|_| "/tmp".to_string())
        } else {
            dirs::home_dir()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|| "/tmp".to_string())
        };

        let temp_dir = tempfile::Builder::new().prefix("kissa-").tempdir()?;
        let configured_shell = read_settings().shell;
        let (shell_kind, shell) =
            resolve_shell(requested_shell.as_deref(), configured_shell.as_deref());
        let launch_plan = prepare_shell_launch(shell_kind, &shell, temp_dir.path())?;

        let meta = SessionMeta {
            id: id.clone(),
            created_at,
            sandbox_mode,
            shell: shell.clone(),
        };

        let mut pending_ssh_cmd = None;
        let mut pending_cmd_text = None;
        if let Some(ref target) = ssh_target_opt {
            validate_ssh_target(target).map_err(|e| anyhow::anyhow!(e))?;
            let cmd = build_ssh_command(target);
            pending_ssh_cmd = Some(cmd.clone());
            pending_cmd_text = Some(cmd);
        }
        let has_pending_ssh = pending_ssh_cmd.is_some();

        let inner = Arc::new(RwLock::new(InnerSession {
            seq: 0,
            client: None,
            event_tx,
            history: VecDeque::new(),
            raw_ring: VecDeque::new(),
            raw_bytes: 0,
            cwd: initial_cwd.clone(),
            name: String::new(),
            ssh_target: ssh_target_opt,
            active_ssh_command_id: None,
            pending_ssh_command: pending_ssh_cmd,
            pending_command_text: pending_cmd_text,
            prompt_ready_seen: false,
            status: "idle".to_string(),
            last_command: String::new(),
            last_preview: String::new(),
            last_exit_code: None,
            waiting_prompt: None,
            last_active_at: created_at,
            closed: false,
        }));

        let inner_for_annotator = Arc::clone(&inner);
        let inner_for_fallback = Arc::clone(&inner);
        let meta_for_annotator = meta.clone();

        let pty_ref: Arc<Mutex<Option<Arc<PtySession>>>> = Arc::new(Mutex::new(None));
        let pty_ref_for_annotator = Arc::clone(&pty_ref);

        let annotator = Osc133Annotator::new_with_fallback(
            move |ev| {
                Self::handle_annotator_event(
                    &meta_for_annotator,
                    &inner_for_annotator,
                    &pty_ref_for_annotator,
                    ev,
                );
            },
            move || {
                let mut in_lock = inner_for_fallback
                    .write()
                    .unwrap_or_else(|e| e.into_inner());
                in_lock.pending_command_text.take()
            },
        );

        let inner_for_data = Arc::clone(&inner);
        let annotator_for_data = annotator.clone();

        let on_dispose_arc = Arc::new(on_dispose);
        let on_dispose_exit = Arc::clone(&on_dispose_arc);
        let id_exit = id.clone();
        let inner_for_exit = Arc::clone(&inner);
        let annotator_for_exit = annotator.clone();

        let launch_arg_refs: Vec<&str> = launch_plan.args.iter().map(|s| s.as_str()).collect();
        let (launch_file, launch_args) = sandbox_command(
            sandbox_mode,
            &launch_plan.shell_path,
            &launch_arg_refs,
            &initial_cwd,
            &temp_dir.path().to_string_lossy(),
        )
        .map_err(|e| anyhow::anyhow!(e))?;

        let mut env_pairs: Vec<(&str, &str)> = vec![
            ("TERM", "xterm-256color"),
            ("COLORTERM", "truecolor"),
            ("CLICOLOR", "1"),
        ];
        for (k, v) in &launch_plan.env {
            env_pairs.push((k.as_str(), v.as_str()));
        }

        let utf8_buf = Arc::new(Mutex::new(Vec::new()));
        let utf8_buf_data = Arc::clone(&utf8_buf);
        let utf8_buf_exit = Arc::clone(&utf8_buf);

        let pty = PtySession::spawn(
            &launch_file,
            &launch_args,
            &initial_cwd,
            &env_pairs,
            80,
            24,
            move |bytes| {
                {
                    let mut in_lock = inner_for_data.write().unwrap_or_else(|e| e.into_inner());
                    in_lock.raw_ring.push_back(bytes.clone());
                    in_lock.raw_bytes += bytes.len();
                    while in_lock.raw_bytes > RAW_LIMIT && in_lock.raw_ring.len() > 1 {
                        if let Some(popped) = in_lock.raw_ring.pop_front() {
                            in_lock.raw_bytes -= popped.len();
                        }
                    }
                }

                let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
                Self::send_internal(&inner_for_data, ServerMessage::Raw { data: b64, seq: None });

                let mut buf = utf8_buf_data.lock().unwrap_or_else(|e| e.into_inner());
                process_utf8_chunk(&mut buf, &bytes, |text| {
                    annotator_for_data.write(text);
                });
            },
            move |exit_code| {
                {
                    let mut buf = utf8_buf_exit.lock().unwrap_or_else(|e| e.into_inner());
                    if !buf.is_empty() {
                        let text = String::from_utf8_lossy(&buf);
                        annotator_for_exit.write(&text);
                        buf.clear();
                    }
                }
                annotator_for_exit.close(exit_code);
                let text = format!("会话已结束(exit {})", exit_code.map_or("signal".to_string(), |c| c.to_string()));
                Self::send_internal(&inner_for_exit, ServerMessage::System { text, seq: None });
                on_dispose_exit(id_exit.clone());
            },
        )?;

        let pty_arc = Arc::new(pty);
        *pty_ref.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::clone(&pty_arc));

        if has_pending_ssh {
            let already_ready = inner
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .prompt_ready_seen;
            if already_ready {
                Self::try_inject_pending_ssh(&inner, &pty_ref);
            } else {
                let inner_fallback = Arc::clone(&inner);
                let pty_ref_fallback = Arc::clone(&pty_ref);
                if let Ok(handle) = tokio::runtime::Handle::try_current() {
                    handle.spawn(async move {
                        tokio::time::sleep(Duration::from_secs(2)).await;
                        Self::try_inject_pending_ssh(&inner_fallback, &pty_ref_fallback);
                    });
                } else {
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_secs(2));
                        Self::try_inject_pending_ssh(&inner_fallback, &pty_ref_fallback);
                    });
                }
            }
        }

        Ok(Self {
            id,
            created_at,
            sandbox_mode,
            shell,
            inner,
            pty: pty_arc,
            _annotator: annotator,
            _temp_dir: Arc::new(temp_dir),
            idle_cancel: Arc::new(Mutex::new(None)),
        })

    }

    fn try_inject_pending_ssh(
        inner: &Arc<RwLock<InnerSession>>,
        pty_ref: &Arc<Mutex<Option<Arc<PtySession>>>>,
    ) {
        let pty_opt = pty_ref.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let Some(p) = pty_opt else {
            return;
        };
        let pending_ssh = {
            let mut in_lock = inner.write().unwrap_or_else(|e| e.into_inner());
            if in_lock.closed {
                return;
            }
            in_lock.pending_ssh_command.take()
        };
        if let Some(cmd) = pending_ssh {
            let _ = p.write(format!("{}\r", cmd).as_bytes());
        }
    }

    fn send_internal(inner: &Arc<RwLock<InnerSession>>, mut msg: ServerMessage) {
        let mut in_lock = inner.write().unwrap_or_else(|e| e.into_inner());
        if in_lock.closed {
            return;
        }

        if !msg.is_raw() {
            in_lock.seq += 1;
            msg.set_seq(in_lock.seq);
            if let ServerMessage::Output { ref command_id, .. } = msg {
                let target_id = command_id.as_str();
                in_lock.history.retain(|m| {
                    !matches!(m, ServerMessage::Output { command_id: cid, .. } if cid == target_id)
                });
            }
            in_lock.history.push_back(msg.clone());
            while in_lock.history.len() > HISTORY_LIMIT {
                in_lock.history.pop_front();
            }
        }

        if let Some(client) = &in_lock.client {
            let _ = client.send(msg);
        }
    }

    fn handle_annotator_event(
        meta: &SessionMeta,
        inner: &Arc<RwLock<InnerSession>>,
        pty_ref: &Arc<Mutex<Option<Arc<PtySession>>>>,
        ev: AnnotatorEvent,
    ) {
        match ev {
            AnnotatorEvent::Cwd { cwd } => {
                let ev_opt = {
                    let mut in_lock = inner.write().unwrap_or_else(|e| e.into_inner());
                    in_lock.cwd = cwd.clone();
                    prepare_session_event(meta, &in_lock, "updated", None, None, None, None)
                };
                Self::send_internal(inner, ServerMessage::Cwd { cwd, seq: None });
                if let Some((tx, ev)) = ev_opt {
                    let _ = tx.send(ev);
                }
            }
            AnnotatorEvent::CommandStart { command_id, text, cwd, started_at } => {
                let (ev_start, ev_ssh) = {
                    let mut in_lock = inner.write().unwrap_or_else(|e| e.into_inner());
                    in_lock.status = "running".to_string();
                    in_lock.last_command = text.clone();
                    in_lock.last_preview = format!("⏳ {}", truncate_preview(&text, 60));
                    in_lock.waiting_prompt = None;
                    in_lock.last_active_at = chrono::Utc::now().timestamp_millis();
                    let ev_start = prepare_session_event(
                        meta,
                        &in_lock,
                        "command_start",
                        Some(text.clone()),
                        None,
                        None,
                        None,
                    );
                    let parsed_ssh = parse_ssh_target(&text);
                    if let Some(ref target) = parsed_ssh {
                        in_lock.ssh_target = Some(target.clone());
                        in_lock.active_ssh_command_id = Some(command_id.clone());
                    }
                    let ev_ssh = if parsed_ssh.is_some() {
                        prepare_session_event(meta, &in_lock, "updated", None, None, None, None)
                    } else {
                        None
                    };
                    (ev_start, (parsed_ssh, ev_ssh))
                };
                Self::send_internal(
                    inner,
                    ServerMessage::CommandStart {
                        command_id,
                        text,
                        cwd,
                        started_at,
                        seq: None,
                    },
                );
                if let Some((tx, ev)) = ev_start {
                    let _ = tx.send(ev);
                }
                if let (Some(target), ssh_ev_opt) = ev_ssh {
                    Self::send_internal(inner, ServerMessage::SshTargetMsg { target: Some(target), seq: None });
                    if let Some((tx, ev)) = ssh_ev_opt {
                        let _ = tx.send(ev);
                    }
                }
            }
            AnnotatorEvent::Output { command_id, content, live } => {
                Self::send_internal(inner, ServerMessage::Output { command_id, content, live, seq: None });
            }
            AnnotatorEvent::CommandEnd { command_id, exit_code, duration_ms } => {
                let (ev_end, should_clear_ssh) = {
                    let mut in_lock = inner.write().unwrap_or_else(|e| e.into_inner());
                    in_lock.waiting_prompt = None;
                    in_lock.last_exit_code = exit_code;
                    in_lock.last_active_at = chrono::Utc::now().timestamp_millis();
                    let last_cmd = in_lock.last_command.clone();
                    if let Some(code) = exit_code.filter(|&c| c != 0) {
                        in_lock.status = "failed".to_string();
                        in_lock.last_preview =
                            format!("[Exit {}] {}", code, truncate_preview(&last_cmd, 50));
                    } else {
                        in_lock.status = "idle".to_string();
                        in_lock.last_preview = format!("✓ {}", truncate_preview(&last_cmd, 60));
                    }

                    let cleared = if in_lock.active_ssh_command_id.as_deref() == Some(&command_id) {
                        in_lock.active_ssh_command_id = None;
                        in_lock.ssh_target = None;
                        true
                    } else {
                        false
                    };
                    let ev_end = prepare_session_event(
                        meta,
                        &in_lock,
                        "command_end",
                        Some(last_cmd),
                        exit_code,
                        Some(duration_ms),
                        None,
                    );
                    (ev_end, cleared)
                };

                Self::send_internal(
                    inner,
                    ServerMessage::CommandEnd { command_id, exit_code, duration_ms, seq: None },
                );
                if should_clear_ssh {
                    Self::send_internal(inner, ServerMessage::SshTargetMsg { target: None, seq: None });
                }
                if let Some((tx, ev)) = ev_end {
                    let _ = tx.send(ev);
                }
            }
            AnnotatorEvent::Fullscreen { command_id, status, mode, program } => {
                Self::send_internal(
                    inner,
                    ServerMessage::Fullscreen { command_id, status, mode, program, seq: None },
                );
            }
            AnnotatorEvent::InputRequest { command_id, mode, prompt } => {
                let ev_opt = {
                    let mut in_lock = inner.write().unwrap_or_else(|e| e.into_inner());
                    in_lock.status = "waiting_input".to_string();
                    in_lock.waiting_prompt = Some(prompt.clone());
                    in_lock.last_preview = truncate_preview(&prompt, 60);
                    in_lock.last_active_at = chrono::Utc::now().timestamp_millis();
                    prepare_session_event(
                        meta,
                        &in_lock,
                        "input_request",
                        None,
                        None,
                        None,
                        Some(prompt.clone()),
                    )
                };
                Self::send_internal(
                    inner,
                    ServerMessage::InputRequest { command_id, kind: mode, prompt, seq: None },
                );
                if let Some((tx, ev)) = ev_opt {
                    let _ = tx.send(ev);
                }
            }
            AnnotatorEvent::InputRequestEnd { command_id } => {
                let ev_opt = {
                    let mut in_lock = inner.write().unwrap_or_else(|e| e.into_inner());
                    if in_lock.status == "waiting_input" {
                        in_lock.status = "running".to_string();
                        in_lock.waiting_prompt = None;
                        let cmd = in_lock.last_command.clone();
                        in_lock.last_preview = format!("⏳ {}", truncate_preview(&cmd, 60));
                        prepare_session_event(meta, &in_lock, "updated", None, None, None, None)
                    } else {
                        None
                    }
                };
                Self::send_internal(inner, ServerMessage::InputRequestEnd { command_id, seq: None });
                if let Some((tx, ev)) = ev_opt {
                    let _ = tx.send(ev);
                }
            }
            AnnotatorEvent::Structured { command_id, view, data } => {
                Self::send_internal(
                    inner,
                    ServerMessage::OutputStructured { command_id, kind: view, data, seq: None },
                );
            }
            AnnotatorEvent::BoundaryModeMsg { mode, depth, target_name } => {
                Self::send_internal(
                    inner,
                    ServerMessage::BoundaryMode { mode, depth, target_name, seq: None },
                );
            }
            AnnotatorEvent::InjectStdin { data } => {
                let pty_opt = pty_ref.lock().unwrap_or_else(|e| e.into_inner()).clone();
                if let Some(p) = pty_opt {
                    let _ = p.write(data.as_bytes());
                }
            }
            AnnotatorEvent::PromptReady => {
                {
                    let mut in_lock = inner.write().unwrap_or_else(|e| e.into_inner());
                    in_lock.prompt_ready_seen = true;
                }
                Self::try_inject_pending_ssh(inner, pty_ref);
            }
        }
    }

    fn meta(&self) -> SessionMeta {
        SessionMeta {
            id: self.id.clone(),
            created_at: self.created_at,
            sandbox_mode: self.sandbox_mode,
            shell: self.shell.clone(),
        }
    }

    pub fn summary(&self) -> SessionSummary {
        let in_lock = self.inner.read().unwrap_or_else(|e| e.into_inner());
        build_summary(&self.meta(), &in_lock)
    }

    pub fn name(&self) -> String {
        self.inner
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .name
            .clone()
    }

    pub fn rename(&self, name: &str) {
        let ev_opt = {
            let mut in_lock = self.inner.write().unwrap_or_else(|e| e.into_inner());
            in_lock.name = name.trim().to_string();
            in_lock.last_active_at = chrono::Utc::now().timestamp_millis();
            prepare_session_event(&self.meta(), &in_lock, "updated", None, None, None, None)
        };
        if let Some((tx, ev)) = ev_opt {
            let _ = tx.send(ev);
        }
    }

    pub fn attach(
        &self,
        sender: mpsc::UnboundedSender<ServerMessage>,
        last_seq: u64,
        want_raw: bool,
    ) -> Vec<ServerMessage> {
        let (result, ev_opt) = {
            let mut in_lock = self.inner.write().unwrap_or_else(|e| e.into_inner());
            in_lock.last_active_at = chrono::Utc::now().timestamp_millis();
            in_lock.client = Some(sender.clone());

            if let Some(cancel) = self
                .idle_cancel
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take()
            {
                let _ = cancel.send(());
            }

            let res = if want_raw || last_seq > 0 {
                in_lock
                    .history
                    .iter()
                    .filter(|m| m.seq().unwrap_or(0) > last_seq)
                    .cloned()
                    .collect()
            } else {
                for m in &in_lock.history {
                    let _ = sender.send(m.clone());
                }
                Vec::new()
            };
            let ev_opt =
                prepare_session_event(&self.meta(), &in_lock, "updated", None, None, None, None);
            (res, ev_opt)
        };
        if let Some((tx, ev)) = ev_opt {
            let _ = tx.send(ev);
        }
        result
    }

    pub fn raw_backlog_b64(&self) -> String {
        let in_lock = self.inner.read().unwrap_or_else(|e| e.into_inner());
        let mut combined = Vec::with_capacity(in_lock.raw_bytes);
        for chunk in &in_lock.raw_ring {
            combined.extend_from_slice(chunk);
        }
        base64::engine::general_purpose::STANDARD.encode(&combined)
    }

    pub fn detach(&self, on_timeout_dispose: impl Fn(String) + Send + Sync + 'static) {
        let session_id = self.id.clone();
        let ev_opt = {
            let mut in_lock = self.inner.write().unwrap_or_else(|e| e.into_inner());
            in_lock.last_active_at = chrono::Utc::now().timestamp_millis();
            in_lock.client = None;
            if in_lock.closed {
                return;
            }
            prepare_session_event(&self.meta(), &in_lock, "updated", None, None, None, None)
        };
        if let Some((tx, ev)) = ev_opt {
            let _ = tx.send(ev);
        }

        let (tx, mut rx) = tokio::sync::oneshot::channel::<()>();
        *self.idle_cancel.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);

        tokio::spawn(async move {
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(IDLE_TIMEOUT_SECS)) => {
                    on_timeout_dispose(session_id);
                }
                _ = &mut rx => {
                    // Cancelled by re-attach
                }
            }
        });
    }

    pub fn write_command(&self, text: &str) {
        let normalized = text
            .replace("\r\n", "\n")
            .replace('\r', "\n")
            .trim_end_matches('\n')
            .to_string();
        {
            let mut in_lock = self.inner.write().unwrap_or_else(|e| e.into_inner());
            in_lock.last_active_at = chrono::Utc::now().timestamp_millis();
            in_lock.pending_command_text = Some(normalized.clone());
        }
        let line = format!("{}\r", normalized);
        let _ = self.pty.write(line.as_bytes());
    }

    pub fn write_stdin(&self, data: &str) {
        {
            let mut in_lock = self.inner.write().unwrap_or_else(|e| e.into_inner());
            in_lock.last_active_at = chrono::Utc::now().timestamp_millis();
        }
        let _ = self.pty.write(data.as_bytes());
    }

    pub fn resize(&self, cols: u16, rows: u16) {
        let _ = self.pty.resize(cols, rows);
    }

    pub fn complete(&self, token: u64, text: String, cursor: usize) {
        let cwd = self
            .inner
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .cwd
            .clone();
        let shell_path = self.shell.clone();
        let inner_clone = Arc::clone(&self.inner);

        tokio::spawn(async move {
            let res = compute_completions_for_shell(&text, cursor, &cwd, &shell_path).await;
            Self::send_internal(
                &inner_clone,
                ServerMessage::Completion {
                    token,
                    items: res.items,
                    dirs: res.dirs,
                    start: res.start,
                    end: res.end,
                    mode: res.mode,
                    seq: None,
                },
            );
        });
    }

    pub fn send_system(&self, text: &str) {
        Self::send_internal(&self.inner, ServerMessage::System { text: text.to_string(), seq: None });
    }

    pub fn get_size(&self) -> (u16, u16) {
        self.pty.get_size()
    }

    pub fn dispose(&self) {
        {
            let mut in_lock = self.inner.write().unwrap_or_else(|e| e.into_inner());
            if in_lock.closed {
                return;
            }
            in_lock.closed = true;
            in_lock.client = None;
        }
        if let Some(cancel) = self
            .idle_cancel
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            let _ = cancel.send(());
        }
        self._annotator.close(None);
        self.pty.kill();
    }
}

pub(crate) fn process_utf8_chunk(
    buf: &mut Vec<u8>,
    bytes: &[u8],
    mut on_str: impl FnMut(&str),
) {
    buf.extend_from_slice(bytes);

    let mut valid_end = 0;
    while valid_end < buf.len() {
        match std::str::from_utf8(&buf[valid_end..]) {
            Ok(valid_str) => {
                if !valid_str.is_empty() {
                    on_str(valid_str);
                }
                valid_end = buf.len();
                break;
            }
            Err(e) => {
                let valid_up_to = e.valid_up_to();
                if valid_up_to > 0 {
                    let valid_str = unsafe {
                        std::str::from_utf8_unchecked(&buf[valid_end..valid_end + valid_up_to])
                    };
                    on_str(valid_str);
                    valid_end += valid_up_to;
                }
                if let Some(error_len) = e.error_len() {
                    on_str("\u{FFFD}");
                    valid_end += error_len;
                } else {
                    // Incomplete UTF-8 sequence at the end of buffer
                    break;
                }
            }
        }
    }
    buf.drain(..valid_end);
    if buf.len() > 4 {
        let text = String::from_utf8_lossy(buf);
        on_str(&text);
        buf.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_process_utf8_chunk_streaming() {
        let mut buf = Vec::new();
        let mut output = String::new();

        // "你好" is [0xE4, 0xBD, 0xA0, 0xE5, 0xA5, 0xBD]
        // Split across chunks
        process_utf8_chunk(&mut buf, &[0xE4, 0xBD], |s| output.push_str(s));
        assert_eq!(output, "");
        assert_eq!(buf.len(), 2);

        process_utf8_chunk(&mut buf, &[0xA0, 0xE5], |s| output.push_str(s));
        assert_eq!(output, "你");
        assert_eq!(buf.len(), 1);

        process_utf8_chunk(&mut buf, &[0xA5, 0xBD], |s| output.push_str(s));
        assert_eq!(output, "你好");
        assert!(buf.is_empty());
    }

    #[test]
    fn test_process_utf8_chunk_invalid_bytes_drain() {
        let mut buf = Vec::new();
        let mut output = String::new();

        // Invalid bytes chunk: [0xFF, 0xFF]
        process_utf8_chunk(&mut buf, &[0xFF, 0xFF], |s| output.push_str(s));
        assert_eq!(output, "\u{FFFD}\u{FFFD}");
        assert!(buf.is_empty(), "Buffer must be drained of invalid error bytes");

        // Next chunk arrives, should NOT re-emit previous invalid bytes
        process_utf8_chunk(&mut buf, b"abc", |s| output.push_str(s));
        assert_eq!(output, "\u{FFFD}\u{FFFD}abc");
        assert!(buf.is_empty());
    }

    #[test]
    fn test_output_history_coalescing() {
        let (tx, mut rx) = mpsc::unbounded_channel::<ServerMessage>();
        let inner = Arc::new(RwLock::new(InnerSession {
            seq: 0,
            client: Some(tx),
            event_tx: None,
            history: VecDeque::new(),
            raw_ring: VecDeque::new(),
            raw_bytes: 0,
            cwd: "/tmp".to_string(),
            name: String::new(),
            ssh_target: None,
            active_ssh_command_id: None,
            pending_ssh_command: None,
            pending_command_text: None,
            prompt_ready_seen: false,
            status: "idle".to_string(),
            last_command: String::new(),
            last_preview: String::new(),
            last_exit_code: None,
            waiting_prompt: None,
            last_active_at: 0,
            closed: false,
        }));

        Session::send_internal(
            &inner,
            ServerMessage::CommandStart {
                command_id: "cmd-1".into(),
                text: "seq 1 3".into(),
                cwd: Some("/tmp".into()),
                started_at: 100,
                seq: None,
            },
        );
        Session::send_internal(
            &inner,
            ServerMessage::Output {
                command_id: "cmd-1".into(),
                content: "1\n".into(),
                live: None,
                seq: None,
            },
        );
        Session::send_internal(
            &inner,
            ServerMessage::Output {
                command_id: "cmd-1".into(),
                content: "1\n2\n3".into(),
                live: None,
                seq: None,
            },
        );
        Session::send_internal(
            &inner,
            ServerMessage::Output {
                command_id: "cmd-2".into(),
                content: "other".into(),
                live: None,
                seq: None,
            },
        );
        Session::send_internal(
            &inner,
            ServerMessage::CommandEnd {
                command_id: "cmd-1".into(),
                exit_code: Some(0),
                duration_ms: 10,
                seq: None,
            },
        );

        let guard = inner.read().unwrap_or_else(|e| e.into_inner());
        assert_eq!(guard.seq, 5);
        assert_eq!(guard.history.len(), 4);

        let seqs: Vec<u64> = guard.history.iter().filter_map(|m| m.seq()).collect();
        assert_eq!(seqs, vec![1, 3, 4, 5]);

        let cmd1_outputs: Vec<&str> = guard
            .history
            .iter()
            .filter_map(|m| match m {
                ServerMessage::Output { command_id, content, .. } if command_id == "cmd-1" => {
                    Some(content.as_str())
                }
                _ => None,
            })
            .collect();
        assert_eq!(cmd1_outputs, vec!["1\n2\n3"]);

        let mut received_seqs = Vec::new();
        while let Ok(m) = rx.try_recv() {
            if let Some(s) = m.seq() {
                received_seqs.push(s);
            }
        }
        assert_eq!(received_seqs, vec![1, 2, 3, 4, 5]);
    }

    async fn wait_for_event<F>(
        rx: &mut mpsc::UnboundedReceiver<ServerMessage>,
        events: &mut Vec<ServerMessage>,
        start_idx: usize,
        timeout: Duration,
        mut predicate: F,
    ) -> Option<ServerMessage>
    where
        F: FnMut(&ServerMessage) -> bool,
    {
        if let Some(existing) = events[start_idx..].iter().find(|m| predicate(m)) {
            return Some(existing.clone());
        }
        let deadline = tokio::time::Instant::now() + timeout;
        loop {
            let now = tokio::time::Instant::now();
            if now >= deadline {
                return None;
            }
            match tokio::time::timeout(deadline - now, rx.recv()).await {
                Ok(Some(msg)) => {
                    let matched = predicate(&msg);
                    events.push(msg.clone());
                    if matched {
                        return Some(msg);
                    }
                }
                _ => return None,
            }
        }
    }

    #[tokio::test]
    async fn test_session_commands() {
        let (tx, mut rx) = mpsc::unbounded_channel::<ServerMessage>();
        let session = Session::new(None, |_| {}).expect("Create session");
        session.attach(tx, 0, false);

        let mut events = Vec::new();
        let timeout = Duration::from_secs(5);

        // Wait for initial Cwd from shell startup
        assert!(
            wait_for_event(&mut rx, &mut events, 0, timeout, |m| {
                matches!(m, ServerMessage::Cwd { .. })
            })
            .await
            .is_some(),
            "Expected initial Cwd event"
        );

        // 1. Echo command -> CommandStart + Output + CommandEnd(0)
        let mark = events.len();
        session.write_command("echo hello-liminal");
        let start1 = wait_for_event(&mut rx, &mut events, mark, timeout, |m| {
            matches!(m, ServerMessage::CommandStart { text, .. } if text.contains("echo hello-liminal"))
        })
        .await
        .expect("Expected CommandStart for echo hello-liminal");
        let cmd1_id = match start1 {
            ServerMessage::CommandStart { command_id, .. } => command_id,
            _ => unreachable!(),
        };

        assert!(
            wait_for_event(&mut rx, &mut events, mark, timeout, |m| {
                matches!(m, ServerMessage::Output { command_id, content, .. } if command_id.as_str() == cmd1_id.as_str() && content.contains("hello-liminal"))
            })
            .await
            .is_some(),
            "Expected Output containing hello-liminal"
        );
        assert!(
            wait_for_event(&mut rx, &mut events, mark, timeout, |m| {
                matches!(m, ServerMessage::CommandEnd { command_id, exit_code: Some(0), .. } if command_id.as_str() == cmd1_id.as_str())
            })
            .await
            .is_some(),
            "Expected CommandEnd with exit_code 0 for echo"
        );

        // 2. Non-zero exit code -> CommandEnd(exitCode 3)
        let mark = events.len();
        session.write_command("bash -c \"exit 3\"");
        let start2 = wait_for_event(&mut rx, &mut events, mark, timeout, |m| {
            matches!(m, ServerMessage::CommandStart { text, .. } if text.contains("exit 3"))
        })
        .await
        .expect("Expected CommandStart for exit 3");
        let cmd2_id = match start2 {
            ServerMessage::CommandStart { command_id, .. } => command_id,
            _ => unreachable!(),
        };
        assert!(
            wait_for_event(&mut rx, &mut events, mark, timeout, |m| {
                matches!(m, ServerMessage::CommandEnd { command_id, exit_code: Some(3), .. } if command_id.as_str() == cmd2_id.as_str())
            })
            .await
            .is_some(),
            "Expected CommandEnd with exit_code 3"
        );

        // 3. Change directory -> Cwd /tmp
        let mark = events.len();
        session.write_command("cd /tmp");
        assert!(
            wait_for_event(&mut rx, &mut events, mark, timeout, |m| {
                matches!(m, ServerMessage::Cwd { cwd, .. } if cwd == "/tmp" || cwd == "/private/tmp")
            })
            .await
            .is_some(),
            "Expected Cwd /tmp after cd /tmp"
        );

        // 4. Password prompt -> InputRequest(password) + response
        let mark = events.len();
        session.write_command("read -s -p \"Password: \" x");
        let req = wait_for_event(&mut rx, &mut events, mark, timeout, |m| {
            matches!(m, ServerMessage::InputRequest { kind, .. } if kind == "password")
        })
        .await
        .expect("Expected InputRequest with kind password");
        let req_cmd_id = match req {
            ServerMessage::InputRequest { command_id, .. } => command_id,
            _ => unreachable!(),
        };

        session.write_stdin("mysecret\n");
        assert!(
            wait_for_event(&mut rx, &mut events, mark, timeout, |m| {
                matches!(m, ServerMessage::CommandEnd { command_id, .. } if command_id.as_str() == req_cmd_id.as_str())
            })
            .await
            .is_some(),
            "Expected CommandEnd after answering password prompt"
        );

        session.dispose();
    }

    #[tokio::test]
    async fn test_session_size_and_dispose() {
        let session = Session::new(None, |_| {}).expect("Create session");
        assert_eq!(session.get_size(), (80, 24));
        session.resize(120, 40);
        assert_eq!(session.get_size(), (120, 40));
        session.dispose();
    }
}

