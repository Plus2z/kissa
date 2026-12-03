//! Protocol definitions matching TypeScript protocol.ts exactly.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SshTarget {
    #[serde(default)]
    pub user: String,
    pub host: String,
    #[serde(default = "default_ssh_port")]
    pub port: u16,
}

fn default_ssh_port() -> u16 {
    22
}

fn default_session_status() -> String {
    "idle".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SessionSummary {
    pub id: String,
    #[serde(rename = "createdAt")]
    pub created_at: i64,
    #[serde(rename = "lastActiveAt")]
    pub last_active_at: i64,
    pub cwd: String,
    pub connected: bool,
    #[serde(rename = "sandboxMode")]
    pub sandbox_mode: String,
    pub name: String,
    #[serde(rename = "sshTarget")]
    pub ssh_target: Option<SshTarget>,
    #[serde(default)]
    pub shell: String,
    #[serde(default = "default_session_status")]
    pub status: String, // "idle" | "running" | "waiting_input" | "failed"
    #[serde(rename = "lastPreview", default)]
    pub last_preview: String,
    #[serde(rename = "lastCommand", default)]
    pub last_command: String,
    #[serde(rename = "lastExitCode", default)]
    pub last_exit_code: Option<i32>,
    #[serde(rename = "waitingPrompt", default)]
    pub waiting_prompt: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type")]
pub enum ClientMessage {
    #[serde(rename = "command")]
    Command {
        text: String,
        #[serde(rename = "clientMsgId")]
        client_msg_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        confirmed: Option<bool>,
    },
    #[serde(rename = "stdin")]
    Stdin { data: String },
    #[serde(rename = "resize")]
    Resize { cols: u16, rows: u16 },
    #[serde(rename = "complete")]
    Complete {
        token: u64,
        text: String,
        cursor: usize,
    },
    #[serde(rename = "attach")]
    Attach {
        #[serde(rename = "sessionId", default)]
        session_id: Option<String>,
        #[serde(rename = "lastSeq", default)]
        last_seq: u64,
        #[serde(rename = "wantRaw", default)]
        want_raw: bool,
    },
    #[serde(rename = "rename")]
    Rename {
        #[serde(rename = "sessionId")]
        session_id: String,
        name: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type")]
pub enum ServerMessage {
    #[serde(rename = "ready")]
    Ready {
        #[serde(rename = "sessionId")]
        session_id: String,
        resumed: bool,
        cols: u16,
        rows: u16,
        shell: String,
        hostname: String,
        #[serde(default)]
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seq: Option<u64>,
    },
    #[serde(rename = "raw")]
    Raw {
        data: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seq: Option<u64>,
    },
    #[serde(rename = "command_start")]
    CommandStart {
        #[serde(rename = "commandId")]
        command_id: String,
        text: String,
        cwd: Option<String>,
        #[serde(rename = "startedAt")]
        started_at: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seq: Option<u64>,
    },
    #[serde(rename = "output")]
    Output {
        #[serde(rename = "commandId")]
        command_id: String,
        content: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        live: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seq: Option<u64>,
    },
    #[serde(rename = "command_end")]
    CommandEnd {
        #[serde(rename = "commandId")]
        command_id: String,
        #[serde(rename = "exitCode")]
        exit_code: Option<i32>,
        #[serde(rename = "durationMs")]
        duration_ms: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seq: Option<u64>,
    },
    #[serde(rename = "fullscreen")]
    Fullscreen {
        #[serde(rename = "commandId")]
        command_id: Option<String>,
        status: String, // "active" | "exited"
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mode: Option<String>, // "tui" | "pager"
        #[serde(default, skip_serializing_if = "Option::is_none")]
        program: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seq: Option<u64>,
    },
    #[serde(rename = "input_request")]
    InputRequest {
        #[serde(rename = "commandId")]
        command_id: String,
        kind: String, // "password" | "confirm" | "text"
        prompt: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seq: Option<u64>,
    },
    #[serde(rename = "input_request_end")]
    InputRequestEnd {
        #[serde(rename = "commandId")]
        command_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seq: Option<u64>,
    },
    #[serde(rename = "output_structured")]
    OutputStructured {
        #[serde(rename = "commandId")]
        command_id: String,
        kind: String, // "diff" | "json"
        data: serde_json::Value,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seq: Option<u64>,
    },
    #[serde(rename = "completion")]
    Completion {
        token: u64,
        items: Vec<String>,
        dirs: Vec<String>,
        start: usize,
        end: usize,
        mode: String, // "command" | "file"
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seq: Option<u64>,
    },
    #[serde(rename = "replay")]
    Replay {
        raw: String,
        events: Vec<ServerMessage>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seq: Option<u64>,
    },
    #[serde(rename = "cwd")]
    Cwd {
        cwd: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seq: Option<u64>,
    },
    #[serde(rename = "ssh_target")]
    SshTargetMsg {
        target: Option<SshTarget>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seq: Option<u64>,
    },
    #[serde(rename = "boundary_mode")]
    BoundaryMode {
        mode: String, // "osc133" | "sentinel" | "passthrough"
        depth: usize,
        #[serde(rename = "targetName", default, skip_serializing_if = "Option::is_none")]
        target_name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seq: Option<u64>,
    },
    #[serde(rename = "system")]
    System {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seq: Option<u64>,
    },
    #[serde(rename = "error")]
    Error {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seq: Option<u64>,
    },
    #[serde(rename = "session_event")]
    SessionEvent {
        #[serde(rename = "sessionId")]
        session_id: String,
        event: String, // "created" | "updated" | "removed" | "command_start" | "command_end" | "input_request"
        #[serde(default, skip_serializing_if = "Option::is_none")]
        summary: Option<Box<SessionSummary>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        command: Option<String>,
        #[serde(rename = "exitCode", default, skip_serializing_if = "Option::is_none")]
        exit_code: Option<i32>,
        #[serde(rename = "durationMs", default, skip_serializing_if = "Option::is_none")]
        duration_ms: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        prompt: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seq: Option<u64>,
    },
}

impl ServerMessage {
    pub fn seq(&self) -> Option<u64> {
        match self {
            ServerMessage::Ready { seq, .. } => *seq,
            ServerMessage::Raw { seq, .. } => *seq,
            ServerMessage::CommandStart { seq, .. } => *seq,
            ServerMessage::Output { seq, .. } => *seq,
            ServerMessage::CommandEnd { seq, .. } => *seq,
            ServerMessage::Fullscreen { seq, .. } => *seq,
            ServerMessage::InputRequest { seq, .. } => *seq,
            ServerMessage::InputRequestEnd { seq, .. } => *seq,
            ServerMessage::OutputStructured { seq, .. } => *seq,
            ServerMessage::Completion { seq, .. } => *seq,
            ServerMessage::Replay { seq, .. } => *seq,
            ServerMessage::Cwd { seq, .. } => *seq,
            ServerMessage::SshTargetMsg { seq, .. } => *seq,
            ServerMessage::BoundaryMode { seq, .. } => *seq,
            ServerMessage::System { seq, .. } => *seq,
            ServerMessage::Error { seq, .. } => *seq,
            ServerMessage::SessionEvent { seq, .. } => *seq,
        }
    }

    pub fn set_seq(&mut self, new_seq: u64) {
        match self {
            ServerMessage::Ready { seq, .. } => *seq = Some(new_seq),
            ServerMessage::Raw { seq, .. } => *seq = Some(new_seq),
            ServerMessage::CommandStart { seq, .. } => *seq = Some(new_seq),
            ServerMessage::Output { seq, .. } => *seq = Some(new_seq),
            ServerMessage::CommandEnd { seq, .. } => *seq = Some(new_seq),
            ServerMessage::Fullscreen { seq, .. } => *seq = Some(new_seq),
            ServerMessage::InputRequest { seq, .. } => *seq = Some(new_seq),
            ServerMessage::InputRequestEnd { seq, .. } => *seq = Some(new_seq),
            ServerMessage::OutputStructured { seq, .. } => *seq = Some(new_seq),
            ServerMessage::Completion { seq, .. } => *seq = Some(new_seq),
            ServerMessage::Replay { seq, .. } => *seq = Some(new_seq),
            ServerMessage::Cwd { seq, .. } => *seq = Some(new_seq),
            ServerMessage::SshTargetMsg { seq, .. } => *seq = Some(new_seq),
            ServerMessage::BoundaryMode { seq, .. } => *seq = Some(new_seq),
            ServerMessage::System { seq, .. } => *seq = Some(new_seq),
            ServerMessage::Error { seq, .. } => *seq = Some(new_seq),
            ServerMessage::SessionEvent { seq, .. } => *seq = Some(new_seq),
        }
    }

    pub fn with_seq(mut self, new_seq: u64) -> Self {
        self.set_seq(new_seq);
        self
    }

    pub fn is_raw(&self) -> bool {
        matches!(self, ServerMessage::Raw { .. })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_client_messages_serde() {
        let json_cmd = r#"{"type":"command","text":"echo 123","clientMsgId":"c1"}"#;
        let msg: ClientMessage = serde_json::from_str(json_cmd).unwrap();
        match msg {
            ClientMessage::Command { text, client_msg_id, confirmed } => {
                assert_eq!(text, "echo 123");
                assert_eq!(client_msg_id, "c1");
                assert_eq!(confirmed, None);
            }
            _ => panic!("Expected Command"),
        }

        let json_attach = r#"{"type":"attach","sessionId":"s-123","lastSeq":10,"wantRaw":true}"#;
        let msg: ClientMessage = serde_json::from_str(json_attach).unwrap();
        match msg {
            ClientMessage::Attach { session_id, last_seq, want_raw } => {
                assert_eq!(session_id, Some("s-123".to_string()));
                assert_eq!(last_seq, 10);
                assert!(want_raw);
            }
            _ => panic!("Expected Attach"),
        }
    }

    #[test]
    fn test_server_messages_serde() {
        let ready = ServerMessage::Ready {
            session_id: "sid-1".to_string(),
            resumed: false,
            cols: 80,
            rows: 24,
            shell: "/bin/bash".to_string(),
            hostname: "my-host".to_string(),
            name: "work".to_string(),
            seq: Some(0),
        };
        let s = serde_json::to_string(&ready).unwrap();
        assert!(s.contains(r#""type":"ready""#));
        assert!(s.contains(r#""sessionId":"sid-1""#));
        assert!(s.contains(r#""name":"work""#));
        assert!(s.contains(r#""seq":0"#));

        let parsed: ServerMessage = serde_json::from_str(&s).unwrap();
        assert_eq!(ready, parsed);

        let legacy_json = r#"{"type":"ready","sessionId":"sid-2","resumed":true,"cols":80,"rows":24,"shell":"/bin/bash","hostname":"my-host"}"#;
        let legacy: ServerMessage = serde_json::from_str(legacy_json).unwrap();
        match legacy {
            ServerMessage::Ready { name, .. } => assert_eq!(name, ""),
            _ => panic!("Expected Ready"),
        }

        let summary = SessionSummary {
            id: "sid-1".to_string(),
            created_at: 100,
            last_active_at: 200,
            cwd: "/tmp".to_string(),
            connected: true,
            sandbox_mode: "none".to_string(),
            name: "work".to_string(),
            ssh_target: None,
            shell: "/bin/zsh".to_string(),
            status: "running".to_string(),
            last_preview: "⏳ cargo test".to_string(),
            last_command: "cargo test".to_string(),
            last_exit_code: None,
            waiting_prompt: None,
        };
        let ev = ServerMessage::SessionEvent {
            session_id: "sid-1".to_string(),
            event: "command_start".to_string(),
            summary: Some(Box::new(summary)),
            command: Some("cargo test".to_string()),
            exit_code: None,
            duration_ms: None,
            prompt: None,
            seq: None,
        };
        let ev_json = serde_json::to_string(&ev).unwrap();
        assert!(ev_json.contains(r#""type":"session_event""#));
        assert!(ev_json.contains(r#""sessionId":"sid-1""#));
        let parsed_ev: ServerMessage = serde_json::from_str(&ev_json).unwrap();
        assert_eq!(ev, parsed_ev);
    }
}
