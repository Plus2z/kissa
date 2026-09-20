//! System user avatar detection matching userAvatar.ts.

use base64::Engine;
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct SystemAvatar {
    pub data: Vec<u8>,
    pub content_type: String,
}

impl SystemAvatar {
    pub fn to_data_url(&self) -> String {
        let b64 = base64::engine::general_purpose::STANDARD.encode(&self.data);
        format!("data:{};base64,{}", self.content_type, b64)
    }
}

pub fn sniff_mime(buf: &[u8]) -> Option<&'static str> {
    if buf.len() > 8 && buf[0] == 0x89 && buf[1] == 0x50 && buf[2] == 0x4e && buf[3] == 0x47 {
        return Some("image/png");
    }
    if buf.len() > 3 && buf[0] == 0xff && buf[1] == 0xd8 {
        return Some("image/jpeg");
    }
    if buf.len() > 6 && buf.starts_with(b"GIF8") {
        return Some("image/gif");
    }
    if buf.len() > 12 && buf.starts_with(b"RIFF") && &buf[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    if buf.len() > 4 {
        let trimmed_start = buf.iter().position(|&b| !b.is_ascii_whitespace()).unwrap_or(0);
        let slice = &buf[trimmed_start..];
        if slice.starts_with(b"<svg") || slice.starts_with(b"<?xml") {
            return Some("image/svg+xml");
        }
    }
    None
}

pub fn find_system_user_avatar() -> Option<SystemAvatar> {
    let user = std::env::var("USER")
        .or_else(|_| std::env::var("LOGNAME"))
        .unwrap_or_default();

    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/tmp"));
    let mut candidates: Vec<PathBuf> = vec![
        home.join(".face"),
        PathBuf::from(format!("/var/lib/AccountsService/icons/{user}")),
        home.join(".face.icon"),
    ];

    if !user.is_empty() {
        let user_file = PathBuf::from(format!("/var/lib/AccountsService/users/{user}"));
        if let Ok(content) = fs::read_to_string(&user_file) {
            for line in content.lines() {
                let trimmed = line.trim();
                if let Some(rest) = trimmed.strip_prefix("Icon=") {
                    let mut p = rest.trim();
                    if let Some(stripped) = p.strip_prefix("file://") {
                        p = stripped;
                    }
                    if !p.is_empty() {
                        candidates.push(PathBuf::from(p));
                    }
                }
            }
        }
    }

    for path in candidates {
        if path.exists() {
            if let Ok(meta) = fs::metadata(&path) {
                if meta.len() > 1_500_000 {
                    continue;
                }
            }
            if let Ok(data) = fs::read(&path) {
                if data.len() <= 1_500_000 {
                    if let Some(mime) = sniff_mime(&data) {
                        return Some(SystemAvatar {
                            data,
                            content_type: mime.to_string(),
                        });
                    }
                }
            }
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sniff_mime() {
        let png = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00];
        assert_eq!(sniff_mime(&png), Some("image/png"));

        let jpg = [0xff, 0xd8, 0xff, 0xe0];
        assert_eq!(sniff_mime(&jpg), Some("image/jpeg"));

        let gif = b"GIF89a...";
        assert_eq!(sniff_mime(gif), Some("image/gif"));

        let svg = b"<svg width='100'></svg>";
        assert_eq!(sniff_mime(svg), Some("image/svg+xml"));

        assert_eq!(sniff_mime(b"invalid text"), None);
    }
}
