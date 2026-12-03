//! Stored user settings and migration matching settingsFile.ts.

use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::sync::LazyLock;

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct StoredSettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
    #[serde(rename = "bubbleTheme", skip_serializing_if = "Option::is_none")]
    pub bubble_theme: Option<String>,
    #[serde(rename = "fontSize", skip_serializing_if = "Option::is_none")]
    pub font_size: Option<f64>,
    #[serde(rename = "fontFamily", skip_serializing_if = "Option::is_none")]
    pub font_family: Option<String>,
    #[serde(rename = "colorScheme", skip_serializing_if = "Option::is_none")]
    pub color_scheme: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shell: Option<String>,
    #[serde(rename = "notificationsEnabled", skip_serializing_if = "Option::is_none")]
    pub notifications_enabled: Option<bool>,
    #[serde(rename = "userAvatar", skip_serializing_if = "Option::is_none")]
    pub user_avatar: Option<serde_json::Value>,
    #[serde(rename = "termAvatar", skip_serializing_if = "Option::is_none")]
    pub term_avatar: Option<serde_json::Value>,
}

static THEMES: LazyLock<HashSet<&'static str>> =
    LazyLock::new(|| ["light", "dark", "auto"].into_iter().collect());
static BUBBLES: LazyLock<HashSet<&'static str>> =
    LazyLock::new(|| ["wechat", "whatsapp", "imessage"].into_iter().collect());
static FONTS: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    [
        "default",
        "JetBrains Mono",
        "Fira Code",
        "Cascadia Code",
        "Source Code Pro",
        "monospace",
    ]
    .into_iter()
    .collect()
});
static COLOR_SCHEMES: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    [
        "default",
        "dracula",
        "one-dark",
        "monokai",
        "nord",
        "solarized",
    ]
    .into_iter()
    .collect()
});
static LANGUAGES: LazyLock<HashSet<&'static str>> =
    LazyLock::new(|| ["zh", "en"].into_iter().collect());

fn sanitize_avatar(v: &serde_json::Value) -> Option<serde_json::Value> {
    if v.is_null() {
        return Some(serde_json::Value::Null);
    }
    if let Some(obj) = v.as_object() {
        let kind = obj.get("kind")?.as_str()?;
        if kind == "emoji" || kind == "image" {
            let val = obj.get("value")?.as_str()?;
            if val.len() < 1_500_000 {
                return Some(v.clone());
            }
        }
    }
    None
}

pub fn sanitize(raw: serde_json::Value) -> StoredSettings {
    let mut out = StoredSettings::default();
    let Some(obj) = raw.as_object() else {
        return out;
    };

    if let Some(theme) = obj.get("theme").and_then(|v| v.as_str()) {
        if THEMES.contains(theme) {
            out.theme = Some(theme.to_string());
        }
    }
    if let Some(bubble) = obj.get("bubbleTheme").and_then(|v| v.as_str()) {
        if BUBBLES.contains(bubble) {
            out.bubble_theme = Some(bubble.to_string());
        }
    }
    if let Some(font) = obj.get("fontFamily").and_then(|v| v.as_str()) {
        if FONTS.contains(font) {
            out.font_family = Some(font.to_string());
        }
    }
    if let Some(scheme) = obj.get("colorScheme").and_then(|v| v.as_str()) {
        if COLOR_SCHEMES.contains(scheme) {
            out.color_scheme = Some(scheme.to_string());
        }
    }
    if let Some(lang) = obj.get("language").and_then(|v| v.as_str()) {
        if LANGUAGES.contains(lang) {
            out.language = Some(lang.to_string());
        }
    }
    if let Some(shell) = obj.get("shell").and_then(|v| v.as_str()) {
        let trimmed = shell.trim();
        let valid_named = matches!(trimmed, "auto" | "bash" | "zsh" | "fish");
        let valid_abs = trimmed.starts_with('/') && crate::shell::detect_shell_kind(trimmed).is_some();
        if valid_named || valid_abs {
            out.shell = Some(trimmed.to_string());
        }
    }
    if let Some(notif) = obj.get("notificationsEnabled").and_then(|v| v.as_bool()) {
        out.notifications_enabled = Some(notif);
    }
    if let Some(fs) = obj.get("fontSize").and_then(|v| v.as_f64()) {
        if fs.is_finite() {
            out.font_size = Some(fs.clamp(11.0, 22.0));
        }
    }
    if let Some(ua) = obj.get("userAvatar") {
        out.user_avatar = sanitize_avatar(ua);
    }
    if let Some(ta) = obj.get("termAvatar") {
        out.term_avatar = sanitize_avatar(ta);
    }

    out
}

fn get_config_files() -> (PathBuf, PathBuf) {
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/tmp"));
    let new_file = home.join(".config/kissa/settings.json");
    let old_file = home.join(".config/liminal/settings.json");
    (new_file, old_file)
}

pub fn read_settings() -> StoredSettings {
    let (new_file, old_file) = get_config_files();
    let target_file = if new_file.exists() {
        new_file
    } else if old_file.exists() {
        old_file
    } else {
        new_file
    };

    if let Ok(content) = fs::read_to_string(&target_file) {
        if let Ok(raw) = serde_json::from_str::<serde_json::Value>(&content) {
            return sanitize(raw);
        }
    }
    StoredSettings::default()
}

pub fn write_settings(raw: serde_json::Value) -> StoredSettings {
    let sanitized = sanitize(raw);
    let (new_file, _) = get_config_files();
    if let Some(parent) = new_file.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let tmp_file = new_file.with_extension("tmp");
    if let Ok(json) = serde_json::to_string_pretty(&sanitized) {
        if fs::write(&tmp_file, json).is_ok() {
            let _ = fs::rename(&tmp_file, &new_file);
        }
    }
    sanitized
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sanitize_settings() {
        let raw = serde_json::json!({
            "theme": "dark",
            "bubbleTheme": "wechat",
            "fontSize": 30.0,
            "fontFamily": "Fira Code",
            "shell": "zsh",
            "notificationsEnabled": false,
            "userAvatar": { "kind": "emoji", "value": "🤖" },
            "invalidField": "drop me"
        });
        let s = sanitize(raw);
        assert_eq!(s.theme.as_deref(), Some("dark"));
        assert_eq!(s.bubble_theme.as_deref(), Some("wechat"));
        assert_eq!(s.font_size, Some(22.0)); // clamped
        assert_eq!(s.font_family.as_deref(), Some("Fira Code"));
        assert_eq!(s.shell.as_deref(), Some("zsh"));
        assert_eq!(s.notifications_enabled, Some(false));
        assert!(s.user_avatar.is_some());

        let invalid_shell = sanitize(serde_json::json!({ "shell": "evilsh" }));
        assert_eq!(invalid_shell.shell, None);
    }
}
