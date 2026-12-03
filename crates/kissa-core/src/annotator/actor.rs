//! OSC 133 and boundary mode actor matching osc133.ts.

use super::nested::{
    build_sentinel_injection, create_sentinel_matcher, generate_sentinel_token,
    parse_nested_shell_command, NestedShellInfo,
};
use super::parser::{
    classify_prompt, is_remote_prompt, render_for_annotation, strip_ansi,
};
use super::programs::{invoked_program, is_pager_command, TUI_PROGRAMS};
use super::screen::CommandScreen;
use crate::structured::{parse_diff, parse_json};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::Duration;
use tokio::sync::mpsc;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BoundaryMode {
    Osc133,
    Sentinel,
    Passthrough,
}

impl BoundaryMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            BoundaryMode::Osc133 => "osc133",
            BoundaryMode::Sentinel => "sentinel",
            BoundaryMode::Passthrough => "passthrough",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum AnnotatorEvent {
    #[serde(rename = "cwd")]
    Cwd { cwd: String },
    #[serde(rename = "command_start")]
    CommandStart {
        #[serde(rename = "commandId")]
        command_id: String,
        text: String,
        cwd: Option<String>,
        #[serde(rename = "startedAt")]
        started_at: i64,
    },
    #[serde(rename = "output")]
    Output {
        #[serde(rename = "commandId")]
        command_id: String,
        content: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        live: Option<String>,
    },
    #[serde(rename = "command_end")]
    CommandEnd {
        #[serde(rename = "commandId")]
        command_id: String,
        #[serde(rename = "exitCode")]
        exit_code: Option<i32>,
        #[serde(rename = "durationMs")]
        duration_ms: i64,
    },
    #[serde(rename = "fullscreen")]
    Fullscreen {
        #[serde(rename = "commandId")]
        command_id: Option<String>,
        status: String, // "active" | "exited"
        #[serde(skip_serializing_if = "Option::is_none")]
        mode: Option<String>, // "tui" | "pager"
        #[serde(skip_serializing_if = "Option::is_none")]
        program: Option<String>,
    },
    #[serde(rename = "input_request")]
    InputRequest {
        #[serde(rename = "commandId")]
        command_id: String,
        mode: String, // "password" | "confirm" | "text"
        prompt: String,
    },
    #[serde(rename = "input_request_end")]
    InputRequestEnd {
        #[serde(rename = "commandId")]
        command_id: String,
    },
    #[serde(rename = "structured")]
    Structured {
        #[serde(rename = "commandId")]
        command_id: String,
        view: String, // "diff" | "json"
        data: serde_json::Value,
    },
    #[serde(rename = "boundary_mode")]
    BoundaryModeMsg {
        mode: String, // "osc133" | "sentinel" | "passthrough"
        depth: usize,
        #[serde(rename = "targetName", skip_serializing_if = "Option::is_none")]
        target_name: Option<String>,
    },
    #[serde(rename = "inject_stdin")]
    InjectStdin { data: String },
    #[serde(rename = "prompt_ready")]
    PromptReady,
}

const MAX_OUTPUT_CHARS: usize = 200_000;
const MAX_RAW_OUT_BUF_BYTES: usize = 512 * 1024;
const INPUT_SILENCE_MS: i64 = 600;

pub fn truncate_utf8(s: &mut String, max_bytes: usize) -> bool {
    if s.len() <= max_bytes {
        return false;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    s.truncate(end);
    true
}

fn append_capped_output(buf: &mut String, truncated: &mut bool, text: &str) {
    if *truncated || text.is_empty() {
        return;
    }
    let remaining = MAX_RAW_OUT_BUF_BYTES.saturating_sub(buf.len());
    if text.len() <= remaining {
        buf.push_str(text);
    } else {
        let mut take = remaining;
        while take > 0 && !text.is_char_boundary(take) {
            take -= 1;
        }
        buf.push_str(&text[..take]);
        *truncated = true;
    }
}

static OSC133_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\x1b\]133;(A|B|C|D)(?:;([^\x07\x1b]*))?(?:\x07|\x1b\\)").unwrap());
static ALT_SCREEN_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\x1b\[\?(?:1049|1047|47)([hl])").unwrap());
static CSI_COMPLETE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\x1b\[[0-9;?]*[a-zA-Z~]").unwrap());
static OSC_COMPLETE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)").unwrap());

#[derive(Debug, PartialEq, Eq)]
enum Phase {
    Prompt,
    Echo,
    Output,
}

#[derive(Debug, PartialEq, Eq)]
enum FrameMode {
    Probing,
    Osc133,
    Sentinel,
    Passthrough,
}

#[derive(Debug, PartialEq, Eq)]
enum FrameStage {
    Pre,
    Idle,
    Out,
}

struct NestedFrame {
    info: NestedShellInfo,
    parent_command_id: String,
    mode: FrameMode,
    token: String,
    sentinel_matcher: Regex,
    active_cmd_id: Option<String>,
    active_cmd_started_at: i64,
    out_buf: String,
    out_truncated: bool,
    line_buf: String,
    stage: FrameStage,
}

pub struct Osc133State<F: FnMut(AnnotatorEvent)> {
    on_event: F,
    fallback_text: Option<Box<dyn Fn() -> Option<String> + Send + Sync>>,
    phase: Phase,
    last_cwd: Option<String>,
    echo_buf: String,
    out_buf: String,
    out_truncated: bool,
    out_dirty: bool,
    command_id: Option<String>,
    started_at: i64,
    seq: u64,
    last_flush: i64,

    // Fullscreen state
    alt_screen: bool,
    tui_listed: bool,
    current_program: String,
    current_is_pager: bool,
    fs_emitted: bool,

    // Waiting input state
    last_data_at: i64,
    awaiting: bool,

    last_command_text: String,
    nested_stack: Vec<NestedFrame>,
    buf: String,
    alt_scan_pos: usize,
    fs_grace_epoch: u64,
    command_screen: Option<CommandScreen>,
}

impl<F: FnMut(AnnotatorEvent)> Osc133State<F> {
    pub fn new(on_event: F, fallback_text: Option<Box<dyn Fn() -> Option<String> + Send + Sync>>) -> Self {
        Self {
            on_event,
            fallback_text,
            phase: Phase::Prompt,
            last_cwd: None,
            echo_buf: String::new(),
            out_buf: String::new(),
            out_truncated: false,
            out_dirty: false,
            command_id: None,
            started_at: 0,
            seq: 0,
            last_flush: 0,
            alt_screen: false,
            tui_listed: false,
            current_program: String::new(),
            current_is_pager: false,
            fs_emitted: false,
            last_data_at: 0,
            awaiting: false,
            last_command_text: String::new(),
            nested_stack: Vec::new(),
            buf: String::new(),
            alt_scan_pos: 0,
            fs_grace_epoch: 0,
            command_screen: None,
        }
    }

    pub fn write(&mut self, chunk: &str) -> (bool, u64, bool, String) {
        self.buf.push_str(chunk);
        self.process()
    }

    pub fn close(&mut self, exit_code: Option<i32>) {
        for frame in &self.nested_stack {
            if let Some(cmd_id) = &frame.active_cmd_id {
                let now = chrono::Utc::now().timestamp_millis();
                (self.on_event)(AnnotatorEvent::CommandEnd {
                    command_id: cmd_id.clone(),
                    exit_code: None,
                    duration_ms: now - frame.active_cmd_started_at,
                });
            }
        }
        self.nested_stack.clear();

        if self.awaiting && self.command_id.is_some() {
            (self.on_event)(AnnotatorEvent::InputRequestEnd {
                command_id: self.command_id.clone().unwrap(),
            });
            self.awaiting = false;
        }

        if self.tui_listed || self.alt_screen {
            self.tui_listed = false;
            self.alt_screen = false;
            self.emit_fullscreen_edge(true);
            self.current_program.clear();
            self.current_is_pager = false;
        }

        self.flush_output(true);

        if let Some(cmd_id) = self.command_id.take() {
            let now = chrono::Utc::now().timestamp_millis();
            (self.on_event)(AnnotatorEvent::CommandEnd {
                command_id: cmd_id,
                exit_code,
                duration_ms: now - self.started_at,
            });
        }
        self.command_screen = None;
    }

    pub fn tick(&mut self) {
        if self.phase != Phase::Output
            || self.command_id.is_none()
            || self.awaiting
            || (self.out_buf.is_empty() && self.command_screen.is_none())
        {
            return;
        }

        if let Some(top) = self.nested_stack.last() {
            if top.stage == FrameStage::Idle {
                return;
            }
            if top.mode == FrameMode::Sentinel && top.stage != FrameStage::Out {
                return;
            }
        }

        let now = chrono::Utc::now().timestamp_millis();
        if now - self.last_data_at < INPUT_SILENCE_MS {
            return;
        }

        let prompt_line = if let Some(screen) = &self.command_screen {
            let line = screen.cursor_line();
            if !line.is_empty() {
                line
            } else {
                let rendered = render_for_annotation(&self.out_buf);
                if rendered.ends_with('\n') || rendered.is_empty() {
                    return;
                }
                rendered.lines().last().unwrap_or("").to_string()
            }
        } else {
            let rendered = render_for_annotation(&self.out_buf);
            if rendered.ends_with('\n') || rendered.is_empty() {
                return;
            }
            rendered.lines().last().unwrap_or("").to_string()
        };

        if let Some(mode) = classify_prompt(&prompt_line) {
            self.awaiting = true;
            let prompt = prompt_line.trim().chars().take(200).collect::<String>();
            (self.on_event)(AnnotatorEvent::InputRequest {
                command_id: self.command_id.clone().unwrap(),
                mode: mode.to_string(),
                prompt,
            });
        }
    }

    pub fn handle_fs_grace_fired(&mut self, epoch: u64) {
        if epoch != self.fs_grace_epoch {
            return;
        }
        let now_active = self.alt_screen || self.tui_listed;
        if now_active != self.fs_emitted {
            self.fs_emitted = now_active;
            let mode = if self.current_is_pager { "pager" } else { "tui" };
            let program = if !self.current_program.is_empty() {
                Some(self.current_program.clone())
            } else {
                None
            };
            let status = if now_active { "active" } else { "exited" };
            (self.on_event)(AnnotatorEvent::Fullscreen {
                command_id: self.command_id.clone(),
                status: status.to_string(),
                mode: Some(mode.to_string()),
                program,
            });
        }
    }

    pub fn handle_sentinel_timeout(&mut self, token: &str) {
        let depth = self.nested_stack.len();
        if let Some(top) = self.nested_stack.last_mut() {
            if top.token == token && top.mode == FrameMode::Sentinel && top.stage == FrameStage::Pre {
                top.mode = FrameMode::Passthrough;
                let target_name = Some(top.info.target_name.clone());
                (self.on_event)(AnnotatorEvent::BoundaryModeMsg {
                    mode: "passthrough".into(),
                    depth,
                    target_name,
                });
            }
        }
    }

    fn process(&mut self) -> (bool, u64, bool, String) {
        let mut handled = 0;
        let mut need_grace_timer = false;
        let mut need_sentinel_timer = false;
        let mut sentinel_token = String::new();

        // Process all OSC 133 markers in buf
        let matches: Vec<(usize, usize, String, Option<String>)> = OSC133_RE
            .captures_iter(&self.buf)
            .map(|cap| {
                let m = cap.get(0).unwrap();
                let marker = cap.get(1).unwrap().as_str().to_string();
                let param = cap.get(2).map(|p| p.as_str().to_string());
                (m.start(), m.end(), marker, param)
            })
            .collect();

        for (start, end, marker, param) in matches {
            let text = self.buf[handled..start].to_string();
            let (g, s, tok) = self.route_text(&text);
            if g { need_grace_timer = true; }
            if s { need_sentinel_timer = true; sentinel_token = tok; }
            self.handle_marker(&marker, param.as_deref());
            handled = end;
        }

        // Tail truncation retention
        let mut keep = self.buf.len();
        let tail = &self.buf[handled..];
        if let Some(last_esc_rel) = tail.rfind('\x1b') {
            if last_esc_rel >= tail.len().saturating_sub(128) {
                let rest = &tail[last_esc_rel..];
                let is_complete_csi = CSI_COMPLETE_RE.is_match(rest);
                let is_complete_osc = OSC_COMPLETE_RE.is_match(rest);
                if !is_complete_csi && !is_complete_osc {
                    keep = handled + last_esc_rel;
                }
            }
        }

        // Alt screen scan
        let mut scan_from = handled.max(self.alt_scan_pos.saturating_sub(8));
        while scan_from < keep && !self.buf.is_char_boundary(scan_from) {
            scan_from += 1;
        }
        while keep > scan_from && !self.buf.is_char_boundary(keep) {
            keep -= 1;
        }
        let scan_text = self.buf[scan_from..keep].to_string();
        if self.scan_alt_screen(&scan_text) {
            need_grace_timer = true;
        }
        self.alt_scan_pos = keep;

        let output_tail = self.buf[handled..keep].to_string();
        let (g, s, tok) = self.route_text(&output_tail);
        if g { need_grace_timer = true; }
        if s { need_sentinel_timer = true; sentinel_token = tok; }

        self.buf = self.buf[keep..].to_string();
        self.alt_scan_pos = self.alt_scan_pos.saturating_sub(keep);

        if self.buf.len() > 4096 {
            let b = std::mem::take(&mut self.buf);
            if self.scan_alt_screen(&b) {
                need_grace_timer = true;
            }
            let (g, s, tok) = self.route_text(&b);
            if g { need_grace_timer = true; }
            if s { need_sentinel_timer = true; sentinel_token = tok; }
            self.alt_scan_pos = 0;
        }

        self.flush_output(false);

        (need_grace_timer, self.fs_grace_epoch, need_sentinel_timer, sentinel_token)
    }

    fn scan_alt_screen(&mut self, text: &str) -> bool {
        if text.is_empty() {
            return false;
        }
        let mut need_timer = false;
        for cap in ALT_SCREEN_RE.captures_iter(text) {
            let want = cap.get(1).unwrap().as_str() == "h";
            if want == self.alt_screen {
                continue;
            }
            self.alt_screen = want;
            if self.emit_fullscreen_edge(false) {
                need_timer = true;
            }
            if !want {
                self.flush_output(true);
            }
        }
        need_timer
    }

    fn emit_fullscreen_edge(&mut self, force: bool) -> bool {
        let active = self.alt_screen || self.tui_listed;
        let mode = if self.current_is_pager { "pager" } else { "tui" };
        let program = if !self.current_program.is_empty() {
            Some(self.current_program.clone())
        } else {
            None
        };

        if active == self.fs_emitted {
            return false;
        }

        if active {
            self.fs_grace_epoch += 1;
            self.fs_emitted = true;
            (self.on_event)(AnnotatorEvent::Fullscreen {
                command_id: self.command_id.clone(),
                status: "active".into(),
                mode: Some(mode.into()),
                program,
            });
            return false;
        }

        if force {
            self.fs_grace_epoch += 1;
            self.fs_emitted = false;
            (self.on_event)(AnnotatorEvent::Fullscreen {
                command_id: self.command_id.clone(),
                status: "exited".into(),
                mode: Some(mode.into()),
                program,
            });
            return false;
        }

        // Start 400ms grace timer with incremented epoch
        self.fs_grace_epoch += 1;
        true
    }

    fn handle_marker(&mut self, marker: &str, param: Option<&str>) {
        let depth = self.nested_stack.len();
        if let Some(top) = self.nested_stack.last_mut() {
            if matches!(top.mode, FrameMode::Probing | FrameMode::Sentinel | FrameMode::Passthrough) {
                top.mode = FrameMode::Osc133;
                let target_name = Some(top.info.target_name.clone());
                (self.on_event)(AnnotatorEvent::BoundaryModeMsg {
                    mode: "osc133".into(),
                    depth,
                    target_name,
                });
            }
        }

        match marker {
            "A" => {
                self.echo_buf.clear();
                self.phase = Phase::Prompt;
                if let Some(p) = param {
                    if !p.is_empty() {
                        self.last_cwd = Some(p.to_string());
                        (self.on_event)(AnnotatorEvent::Cwd { cwd: p.to_string() });
                    }
                }
                if self.alt_screen {
                    self.alt_screen = false;
                    self.emit_fullscreen_edge(true);
                }
            }
            "B" => {
                let should_emit = self.phase != Phase::Echo;
                self.phase = Phase::Echo;
                self.echo_buf.clear();
                if should_emit {
                    (self.on_event)(AnnotatorEvent::PromptReady);
                }
            }
            "C" => {
                self.flush_output(true);
                let echoed = strip_ansi(&self.echo_buf)
                    .replace("\r\n", "\n")
                    .trim_end_matches('\n')
                    .trim()
                    .to_string();
                let fallback = self.fallback_text.as_ref().and_then(|f| f()).map(|s| {
                    s.replace("\r\n", "\n")
                        .replace('\r', "\n")
                        .trim()
                        .to_string()
                });
                let text = match fallback {
                    Some(ref fb) if fb.contains('\n') && !fb.is_empty() => fb.clone(),
                    _ if !echoed.is_empty() => echoed,
                    _ => fallback.unwrap_or_default(),
                };

                self.echo_buf.clear();
                self.phase = Phase::Output;
                self.out_buf.clear();
                self.out_truncated = false;
                self.command_screen = Some(CommandScreen::new(24, 100));
                self.awaiting = false;
                self.last_data_at = chrono::Utc::now().timestamp_millis();
                self.last_command_text = text.clone();

                if !text.is_empty() {
                    self.seq += 1;
                    let cid = format!("cmd-{}", self.seq);
                    self.command_id = Some(cid.clone());
                    self.started_at = chrono::Utc::now().timestamp_millis();

                    (self.on_event)(AnnotatorEvent::CommandStart {
                        command_id: cid.clone(),
                        text: text.clone(),
                        cwd: self.last_cwd.clone(),
                        started_at: self.started_at,
                    });

                    self.current_program = invoked_program(&text);
                    self.current_is_pager = is_pager_command(&text);
                    self.tui_listed = TUI_PROGRAMS.contains(self.current_program.as_str()) || self.current_is_pager;
                    self.emit_fullscreen_edge(false);

                    if let Some(nested_info) = parse_nested_shell_command(&text) {
                        self.push_nested_frame(nested_info, &cid);
                    }
                } else {
                    self.command_id = None;
                }
            }
            "D" => {
                self.end_awaiting();
                if let Some(top) = self.nested_stack.last() {
                    if Some(&top.parent_command_id) == self.command_id.as_ref() {
                        self.pop_nested_frame();
                    }
                }
                self.flush_output(true);
                self.command_screen = None;
                self.alt_screen = false;
                self.tui_listed = false;
                self.emit_fullscreen_edge(true);
                self.current_program.clear();
                self.current_is_pager = false;

                if let Some(cid) = self.command_id.take() {
                    self.detect_structured(&cid);
                    let ec = param.and_then(|p| p.parse::<i32>().ok());
                    let duration_ms = chrono::Utc::now().timestamp_millis() - self.started_at;
                    (self.on_event)(AnnotatorEvent::CommandEnd {
                        command_id: cid,
                        exit_code: ec,
                        duration_ms,
                    });
                }
                self.phase = Phase::Prompt;
            }
            _ => {}
        }
    }

    fn push_nested_frame(&mut self, info: NestedShellInfo, parent_command_id: &str) {
        let token = generate_sentinel_token();
        let frame = NestedFrame {
            info: info.clone(),
            parent_command_id: parent_command_id.to_string(),
            mode: FrameMode::Probing,
            sentinel_matcher: create_sentinel_matcher(&token),
            token,
            active_cmd_id: None,
            active_cmd_started_at: 0,
            out_buf: String::new(),
            out_truncated: false,
            line_buf: String::new(),
            stage: FrameStage::Pre,
        };

        self.nested_stack.push(frame);
        let depth = self.nested_stack.len();
        (self.on_event)(AnnotatorEvent::BoundaryModeMsg {
            mode: "osc133".into(),
            depth,
            target_name: Some(info.target_name),
        });
    }

    fn pop_nested_frame(&mut self) {
        let Some(frame) = self.nested_stack.pop() else {
            return;
        };
        if let Some(cmd_id) = frame.active_cmd_id {
            let duration_ms = chrono::Utc::now().timestamp_millis() - frame.active_cmd_started_at;
            (self.on_event)(AnnotatorEvent::CommandEnd {
                command_id: cmd_id,
                exit_code: None,
                duration_ms,
            });
        }
        let current = self.nested_stack.last();
        let mode = match current {
            Some(c) => match c.mode {
                FrameMode::Probing => "osc133",
                FrameMode::Osc133 => "osc133",
                FrameMode::Sentinel => "sentinel",
                FrameMode::Passthrough => "passthrough",
            },
            None => "osc133",
        };
        let depth = self.nested_stack.len();
        let target_name = current.map(|c| c.info.target_name.clone());
        (self.on_event)(AnnotatorEvent::BoundaryModeMsg {
            mode: mode.into(),
            depth,
            target_name,
        });
    }

    fn route_text(&mut self, text: &str) -> (bool, bool, String) {
        if text.is_empty() {
            return (false, false, String::new());
        }

        self.end_awaiting();

        let mut need_grace = false;
        let mut need_sentinel = false;
        let mut sentinel_token = String::new();

        match self.phase {
            Phase::Echo => {
                self.echo_buf.push_str(text);
            }
            Phase::Output => {
                if let Some(top_idx) = self.nested_stack.len().checked_sub(1) {
                    let mode = &self.nested_stack[top_idx].mode;
                    match mode {
                        FrameMode::Sentinel => {
                            let g = self.handle_sentinel_output(top_idx, text);
                            if g { need_grace = true; }
                            return (need_grace, need_sentinel, sentinel_token);
                        }
                        FrameMode::Passthrough => {
                            let was_truncated = self.out_truncated;
                            append_capped_output(&mut self.out_buf, &mut self.out_truncated, text);
                            if !was_truncated {
                                if self.command_screen.is_none() && self.command_id.is_some() {
                                    self.command_screen = Some(CommandScreen::new(24, 100));
                                }
                                if let Some(screen) = &mut self.command_screen {
                                    screen.process(text.as_bytes());
                                }
                                self.out_dirty = true;
                            }
                            self.last_data_at = chrono::Utc::now().timestamp_millis();
                            return (need_grace, need_sentinel, sentinel_token);
                        }
                        FrameMode::Probing => {
                            let (g, s, tok) = self.handle_probing_output(top_idx, text);
                            if g { need_grace = true; }
                            if s { need_sentinel = true; sentinel_token = tok; }
                            return (need_grace, need_sentinel, sentinel_token);
                        }
                        FrameMode::Osc133 => {}
                    }
                }
                let was_truncated = self.out_truncated;
                append_capped_output(&mut self.out_buf, &mut self.out_truncated, text);
                if !was_truncated {
                    if self.command_screen.is_none() && self.command_id.is_some() {
                        self.command_screen = Some(CommandScreen::new(24, 100));
                    }
                    if let Some(screen) = &mut self.command_screen {
                        screen.process(text.as_bytes());
                    }
                    self.out_dirty = true;
                }
                self.last_data_at = chrono::Utc::now().timestamp_millis();
            }
            Phase::Prompt => {}
        }

        (need_grace, need_sentinel, sentinel_token)
    }

    fn handle_probing_output(&mut self, frame_idx: usize, text: &str) -> (bool, bool, String) {
        self.nested_stack[frame_idx].line_buf.push_str(text);
        let was_truncated = self.out_truncated;
        append_capped_output(&mut self.out_buf, &mut self.out_truncated, text);
        if !was_truncated {
            if self.command_screen.is_none() && self.command_id.is_some() {
                self.command_screen = Some(CommandScreen::new(24, 100));
            }
            if let Some(screen) = &mut self.command_screen {
                screen.process(text.as_bytes());
            }
            self.out_dirty = true;
        }
        self.last_data_at = chrono::Utc::now().timestamp_millis();

        let mut need_grace = false;
        let mut need_sentinel = false;
        let mut sentinel_token = String::new();

        if is_remote_prompt(&self.nested_stack[frame_idx].line_buf) {
            self.end_awaiting();
            self.nested_stack[frame_idx].stage = FrameStage::Idle;
            if self.alt_screen {
                self.alt_screen = false;
                if self.emit_fullscreen_edge(true) {
                    need_grace = true;
                }
            }
            sentinel_token = self.try_sentinel_injection(frame_idx);
            need_sentinel = true;
        }

        (need_grace, need_sentinel, sentinel_token)
    }

    fn try_sentinel_injection(&mut self, frame_idx: usize) -> String {
        let frame = &mut self.nested_stack[frame_idx];
        frame.mode = FrameMode::Sentinel;
        let token = frame.token.clone();
        let target_name = frame.info.target_name.clone();
        let depth = self.nested_stack.len();

        (self.on_event)(AnnotatorEvent::BoundaryModeMsg {
            mode: "sentinel".into(),
            depth,
            target_name: Some(target_name),
        });

        let injection_cmd = build_sentinel_injection(&token);
        (self.on_event)(AnnotatorEvent::InjectStdin {
            data: format!(" {}\n", injection_cmd),
        });

        token
    }

    fn handle_sentinel_output(&mut self, frame_idx: usize, text: &str) -> bool {
        self.nested_stack[frame_idx].line_buf.push_str(text);
        let token = self.nested_stack[frame_idx].token.clone();
        let marker_prefix = format!("@@CTI_{}_", token);
        let mut need_grace = false;

        while !self.nested_stack[frame_idx].line_buf.is_empty() {
            let stage = &self.nested_stack[frame_idx].stage;
            match stage {
                FrameStage::Pre => {
                    let match_end = self.nested_stack[frame_idx]
                        .sentinel_matcher
                        .find(&self.nested_stack[frame_idx].line_buf)
                        .map(|m| m.end());
                    if let Some(end) = match_end {
                        self.nested_stack[frame_idx].stage = FrameStage::Idle;
                        self.end_awaiting();
                        if self.alt_screen {
                            self.alt_screen = false;
                            if self.emit_fullscreen_edge(true) {
                                need_grace = true;
                            }
                        }
                        self.nested_stack[frame_idx].line_buf.drain(..end);
                        continue;
                    }
                    if is_remote_prompt(&self.nested_stack[frame_idx].line_buf) {
                        self.nested_stack[frame_idx].stage = FrameStage::Idle;
                        self.end_awaiting();
                        if self.alt_screen {
                            self.alt_screen = false;
                            if self.emit_fullscreen_edge(true) {
                                need_grace = true;
                            }
                        }
                    }
                    break;
                }
                FrameStage::Idle => {
                    self.end_awaiting();
                    if self.alt_screen {
                        self.alt_screen = false;
                        if self.emit_fullscreen_edge(true) {
                            need_grace = true;
                        }
                    }

                    let Some(nl) = self.nested_stack[frame_idx].line_buf.find('\n') else {
                        break;
                    };

                    let raw_line = &self.nested_stack[frame_idx].line_buf[..nl];
                    let line = strip_ansi(raw_line).trim_end_matches('\r').trim().to_string();
                    self.nested_stack[frame_idx].line_buf =
                        self.nested_stack[frame_idx].line_buf[nl + 1..].to_string();

                    if line.is_empty() || line.contains(&marker_prefix) || is_remote_prompt(&line) {
                        continue;
                    }

                    self.start_nested_command(frame_idx, line);
                    self.nested_stack[frame_idx].stage = FrameStage::Out;
                    continue;
                }
                FrameStage::Out => {
                    let match_info = self.nested_stack[frame_idx]
                        .sentinel_matcher
                        .captures(&self.nested_stack[frame_idx].line_buf)
                        .map(|cap| {
                            let full = cap.get(0).unwrap();
                            let before = self.nested_stack[frame_idx].line_buf[..full.start()].to_string();
                            let exit_code = cap.get(1).and_then(|c| c.as_str().parse::<i32>().ok());
                            let end = full.end();
                            (before, exit_code, end)
                        });
                    if let Some((before, exit_code, end)) = match_info {
                        {
                            let frame = &mut self.nested_stack[frame_idx];
                            frame.line_buf.drain(..end);

                            if !frame.out_buf.is_empty() && !before.is_empty() {
                                append_capped_output(&mut frame.out_buf, &mut frame.out_truncated, "\n");
                            }
                            append_capped_output(&mut frame.out_buf, &mut frame.out_truncated, &before);
                        }

                        self.end_nested_command(frame_idx, exit_code);
                        self.nested_stack[frame_idx].stage = FrameStage::Idle;
                        self.end_awaiting();
                        if self.alt_screen {
                            self.alt_screen = false;
                            if self.emit_fullscreen_edge(true) {
                                need_grace = true;
                            }
                        }
                        continue;
                    } else {
                        if let Some(last_nl) = self.nested_stack[frame_idx].line_buf.rfind('\n') {
                            let output_to_emit = {
                                let frame = &mut self.nested_stack[frame_idx];
                                let lines = frame.line_buf[..last_nl].to_string();
                                frame.line_buf = frame.line_buf[last_nl + 1..].to_string();
                                let was_truncated = frame.out_truncated;
                                if !frame.out_buf.is_empty() && !lines.is_empty() {
                                    append_capped_output(&mut frame.out_buf, &mut frame.out_truncated, "\n");
                                }
                                append_capped_output(&mut frame.out_buf, &mut frame.out_truncated, &lines);

                                if !was_truncated {
                                    if let Some(cid) = &frame.active_cmd_id {
                                        if !frame.out_buf.is_empty() {
                                            let mut content = render_for_annotation(&frame.out_buf);
                                            let truncated =
                                                truncate_utf8(&mut content, MAX_OUTPUT_CHARS) || frame.out_truncated;
                                            let text = if truncated {
                                                format!("{}\n…[输出超长,已截断]", content)
                                            } else {
                                                content
                                            };
                                            Some((cid.clone(), text))
                                        } else {
                                            None
                                        }
                                    } else {
                                        None
                                    }
                                } else {
                                    None
                                }
                            };

                            if let Some((command_id, content)) = output_to_emit {
                                (self.on_event)(AnnotatorEvent::Output {
                                    command_id,
                                    content,
                                    live: None,
                                });
                            }
                        }
                        break;
                    }
                }
            }
        }

        need_grace
    }

    fn start_nested_command(&mut self, frame_idx: usize, text: String) {
        self.seq += 1;
        let cid = format!("nest-{}", self.seq);
        let now = chrono::Utc::now().timestamp_millis();
        let frame = &mut self.nested_stack[frame_idx];
        frame.active_cmd_id = Some(cid.clone());
        frame.active_cmd_started_at = now;
        frame.out_buf.clear();
        frame.out_truncated = false;

        (self.on_event)(AnnotatorEvent::CommandStart {
            command_id: cid,
            text,
            cwd: None,
            started_at: now,
        });
    }

    fn end_nested_command(&mut self, frame_idx: usize, exit_code: Option<i32>) {
        let frame = &mut self.nested_stack[frame_idx];
        let Some(cid) = frame.active_cmd_id.take() else {
            return;
        };

        let mut content = render_for_annotation(&frame.out_buf);
        let truncated = truncate_utf8(&mut content, MAX_OUTPUT_CHARS) || frame.out_truncated;
        if !content.is_empty() || truncated {
            let text = if truncated {
                format!("{}\n…[输出超长,已截断]", content)
            } else {
                content
            };
            (self.on_event)(AnnotatorEvent::Output {
                command_id: cid.clone(),
                content: text,
                live: None,
            });
        }

        let duration_ms = chrono::Utc::now().timestamp_millis() - frame.active_cmd_started_at;
        (self.on_event)(AnnotatorEvent::CommandEnd {
            command_id: cid,
            exit_code,
            duration_ms,
        });

        frame.out_buf.clear();
        frame.out_truncated = false;
    }

    fn end_awaiting(&mut self) {
        if self.awaiting {
            if let Some(cid) = &self.command_id {
                self.awaiting = false;
                (self.on_event)(AnnotatorEvent::InputRequestEnd {
                    command_id: cid.clone(),
                });
            }
        }
    }

    fn detect_structured(&mut self, command_id: &str) {
        if self.out_buf.is_empty() || self.out_truncated {
            return;
        }
        let rendered = render_for_annotation(&self.out_buf);
        let plain = strip_ansi(&rendered);

        if plain.starts_with("diff --git ")
            || self.last_command_text.starts_with("git diff")
            || self.last_command_text.starts_with("git show")
            || self.last_command_text.starts_with("git log -p")
        {
            if let Some(diff) = parse_diff(&plain) {
                if let Ok(data) = serde_json::to_value(diff) {
                    (self.on_event)(AnnotatorEvent::Structured {
                        command_id: command_id.to_string(),
                        view: "diff".into(),
                        data,
                    });
                    return;
                }
            }
        }

        if let Some(json) = parse_json(&plain, 200_000) {
            (self.on_event)(AnnotatorEvent::Structured {
                command_id: command_id.to_string(),
                view: "json".into(),
                data: json,
            });
        }
    }

    fn flush_output(&mut self, force: bool) {
        if self.command_id.is_none() {
            return;
        }
        if !force && !self.out_dirty {
            return;
        }

        let now = chrono::Utc::now().timestamp_millis();
        if !force && now - self.last_flush < 80 {
            return;
        }

        self.last_flush = now;
        self.out_dirty = false;

        let (mut content, live) = if let Some(screen) = &mut self.command_screen {
            if force {
                (screen.flush_final(), None)
            } else {
                (screen.committed_text(), screen.live_text())
            }
        } else {
            (render_for_annotation(&self.out_buf), None)
        };
        let truncated = truncate_utf8(&mut content, MAX_OUTPUT_CHARS) || self.out_truncated;
        let text = if truncated {
            format!("{}\n…[输出超长,已截断]", content)
        } else {
            content
        };

        if let Some(cid) = &self.command_id {
            (self.on_event)(AnnotatorEvent::Output {
                command_id: cid.clone(),
                content: text,
                live,
            });
        }
    }
}

enum ActorMessage {
    Write(String),
    Close(Option<i32>),
    GraceTimerFired(u64),
    SentinelTimerFired(String),
}

#[derive(Clone)]
pub struct Osc133Annotator {
    tx: mpsc::UnboundedSender<ActorMessage>,
    closed: Arc<AtomicBool>,
}

impl Osc133Annotator {
    pub fn new(on_event: impl Fn(AnnotatorEvent) + Send + Sync + 'static) -> Self {
        Self::new_with_fallback(on_event, || None)
    }

    pub fn new_with_fallback<F, FB>(on_event: F, fallback: FB) -> Self
    where
        F: Fn(AnnotatorEvent) + Send + Sync + 'static,
        FB: Fn() -> Option<String> + Send + Sync + 'static,
    {
        let (tx, mut rx) = mpsc::unbounded_channel::<ActorMessage>();
        let closed = Arc::new(AtomicBool::new(false));
        let closed_clone = Arc::clone(&closed);

        let tx_timer_weak = tx.downgrade();
        let runner = async move {
            let mut state = Osc133State::new(on_event, Some(Box::new(fallback)));
            let mut tick_interval = tokio::time::interval(Duration::from_millis(100));

            loop {
                tokio::select! {
                    biased;
                    msg = rx.recv() => {
                        match msg {
                            Some(ActorMessage::Write(data)) => {
                                let (need_grace, grace_epoch, need_sentinel, sentinel_token) = state.write(&data);
                                if need_grace {
                                    let tx_g = tx_timer_weak.clone();
                                    tokio::spawn(async move {
                                        tokio::time::sleep(Duration::from_millis(400)).await;
                                        if let Some(tx) = tx_g.upgrade() {
                                            let _ = tx.send(ActorMessage::GraceTimerFired(grace_epoch));
                                        }
                                    });
                                }
                                if need_sentinel {
                                    let tx_s = tx_timer_weak.clone();
                                    tokio::spawn(async move {
                                        tokio::time::sleep(Duration::from_millis(6000)).await;
                                        if let Some(tx) = tx_s.upgrade() {
                                            let _ = tx.send(ActorMessage::SentinelTimerFired(sentinel_token));
                                        }
                                    });
                                }
                            }
                            Some(ActorMessage::Close(code)) => {
                                state.close(code);
                                closed_clone.store(true, Ordering::SeqCst);
                                break;
                            }
                            Some(ActorMessage::GraceTimerFired(epoch)) => {
                                state.handle_fs_grace_fired(epoch);
                            }
                            Some(ActorMessage::SentinelTimerFired(token)) => {
                                state.handle_sentinel_timeout(&token);
                            }
                            None => {
                                closed_clone.store(true, Ordering::SeqCst);
                                break;
                            }
                        }
                    }
                    _ = tick_interval.tick() => {
                        state.tick();
                    }
                }
            }
        };

        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(runner);
        } else {
            std::thread::Builder::new()
                .name("kissa-annotator".into())
                .spawn(move || {
                    if let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() {
                        rt.block_on(runner);
                    }
                })
                .expect("Failed to spawn annotator runner thread");
        }

        Self { tx, closed }
    }

    pub fn write(&self, data: &str) {
        let _ = self.tx.send(ActorMessage::Write(data.to_string()));
    }

    pub fn close(&self, exit_code: Option<i32>) {
        let _ = self.tx.send(ActorMessage::Close(exit_code));
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_annotator_actor_terminates_on_drop() {
        let annotator = Osc133Annotator::new(|_| {});
        let closed_flag = Arc::clone(&annotator.closed);
        assert!(!annotator.is_closed());
        drop(annotator);
        // Wait for tokio to schedule the runner and process None from rx
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(closed_flag.load(Ordering::SeqCst), "Actor should be terminated after drop");
    }

    #[test]
    fn test_truncate_utf8_multibyte_boundary() {
        let mut ascii = "hello".to_string();
        assert!(!truncate_utf8(&mut ascii, 5));
        assert_eq!(ascii, "hello");
        assert!(truncate_utf8(&mut ascii, 3));
        assert_eq!(ascii, "hel");

        // 3-byte UTF-8 Chinese characters ("你好世界" = 12 bytes)
        let mut zh = "你好世界".to_string();
        assert!(truncate_utf8(&mut zh, 5));
        assert_eq!(zh, "你");

        let mut zh2 = "你好世界".to_string();
        assert!(truncate_utf8(&mut zh2, 2));
        assert_eq!(zh2, "");

        // 4-byte UTF-8 emojis ("🚀🎉" = 8 bytes)
        let mut emoji = "🚀🎉".to_string();
        assert!(truncate_utf8(&mut emoji, 5));
        assert_eq!(emoji, "🚀");

        let mut emoji2 = "🚀🎉".to_string();
        assert!(truncate_utf8(&mut emoji2, 0));
        assert_eq!(emoji2, "");
    }

    #[test]
    fn test_out_buf_cap_and_skip_structured() {
        let mut events = Vec::new();
        {
            let mut state = Osc133State::new(|ev| events.push(ev), None);
            state.write("\x1b]133;A;/tmp\x07\x1b]133;B\x07cat big.json\x1b]133;C\x07");

            // Push > MAX_RAW_OUT_BUF_BYTES of multi-byte UTF-8 JSON-like data
            state.write("{\"k\":\"");
            let chunk = "中".repeat(20_000); // 60,000 bytes per chunk
            for _ in 0..10 {
                state.write(&chunk);
            }
            state.write("\"}");
            assert!(state.out_buf.len() <= MAX_RAW_OUT_BUF_BYTES);
            assert!(state.out_truncated);

            state.write("\x1b]133;D;0\x07");
        }

        let has_trunc_notice = events.iter().any(|e| {
            matches!(e, AnnotatorEvent::Output { content, .. } if content.contains("输出超长,已截断"))
        });
        assert!(has_trunc_notice, "Expected truncation notice in Output event");

        let has_structured = events
            .iter()
            .any(|e| matches!(e, AnnotatorEvent::Structured { .. }));
        assert!(!has_structured, "Structured detection must be skipped when truncated");
    }

    #[test]
    fn test_prompt_ready_emitted_once_per_prompt() {
        let mut events = Vec::new();
        {
            let mut state = Osc133State::new(|ev| events.push(ev), None);
            state.write("\x1b]133;A;/tmp\x07\x1b]133;B\x07\x1b]133;B\x07");
            state.write("echo hi\x1b]133;C\x07hi\n\x1b]133;D;0\x07");
            state.write("\x1b]133;A;/tmp\x07\x1b]133;B\x07");
        }

        let prompt_ready_count = events
            .iter()
            .filter(|e| matches!(e, AnnotatorEvent::PromptReady))
            .count();
        assert_eq!(prompt_ready_count, 2);
    }
}
