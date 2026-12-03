//! Authentication and origin validation middleware for kissa-server.

use axum::extract::Request;
use axum::http::{header, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::Json;
use std::sync::OnceLock;
use subtle::ConstantTimeEq;

static AUTH_TOKEN: OnceLock<String> = OnceLock::new();
static ALLOWED_ORIGINS: OnceLock<Vec<String>> = OnceLock::new();

pub fn get_auth_token() -> &'static str {
    AUTH_TOKEN
        .get_or_init(|| {
            std::env::var("KISSA_AUTH_TOKEN")
                .or_else(|_| std::env::var("LIMINAL_AUTH_TOKEN"))
                .unwrap_or_default()
        })
        .as_str()
}

fn get_configured_allowed_origins() -> &'static [String] {
    ALLOWED_ORIGINS
        .get_or_init(|| {
            std::env::var("KISSA_ALLOWED_ORIGINS")
                .unwrap_or_default()
                .split(',')
                .map(|s| s.trim().trim_end_matches('/').to_string())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .as_slice()
}

pub fn is_allowed_origin(origin: &str, host_header: Option<&str>) -> bool {
    is_allowed_origin_with_extra(origin, host_header, get_configured_allowed_origins())
}

fn is_valid_port(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) && s.parse::<u16>().is_ok()
}

fn is_allowed_origin_with_extra(
    origin: &str,
    host_header: Option<&str>,
    extra_allowed: &[String],
) -> bool {
    let origin = origin.trim();
    if origin.is_empty() {
        return false;
    }

    let normalized_for_extra = origin.trim_end_matches('/');
    if extra_allowed
        .iter()
        .any(|allowed| allowed.eq_ignore_ascii_case(normalized_for_extra))
    {
        return true;
    }

    let Some((scheme, authority)) = origin.split_once("://") else {
        return false;
    };
    let scheme_lower = scheme.to_ascii_lowercase();
    if scheme_lower != "http" && scheme_lower != "https" {
        return false;
    }
    if authority.is_empty()
        || authority.contains('/')
        || authority.contains('@')
        || authority.contains('?')
        || authority.contains('#')
        || authority.chars().any(|c| c.is_whitespace())
    {
        return false;
    }

    if let Some(host) = host_header.map(str::trim).filter(|h| !h.is_empty()) {
        if authority.eq_ignore_ascii_case(host) {
            return true;
        }
        let default_port = if scheme_lower == "http" { ":80" } else { ":443" };
        if host
            .strip_suffix(default_port)
            .is_some_and(|stripped| authority.eq_ignore_ascii_case(stripped))
            || authority
                .strip_suffix(default_port)
                .is_some_and(|stripped| stripped.eq_ignore_ascii_case(host))
        {
            return true;
        }
    }

    if authority.starts_with('[') {
        let Some(end_bracket) = authority.find(']') else {
            return false;
        };
        let host_part = &authority[..=end_bracket];
        let rest = &authority[end_bracket + 1..];
        let valid_port = rest.is_empty()
            || rest
                .strip_prefix(':')
                .is_some_and(is_valid_port);
        valid_port && host_part.eq_ignore_ascii_case("[::1]")
    } else {
        let (host_part, port_opt) = match authority.split_once(':') {
            Some((h, p)) => (h, Some(p)),
            None => (authority, None),
        };
        if port_opt.is_some_and(|p| !is_valid_port(p)) {
            return false;
        }
        host_part.eq_ignore_ascii_case("localhost") || host_part == "127.0.0.1"
    }
}

pub async fn auth_middleware(req: Request, next: Next) -> Response {
    let path = req.uri().path();
    let is_protected = path.starts_with("/api/") || path == "/api" || path.starts_with("/ws");

    if is_protected {
        if let Some(origin_val) = req
            .headers()
            .get(header::ORIGIN)
            .filter(|v| !v.is_empty())
        {
            let allowed = match origin_val.to_str() {
                Ok(origin_str) => {
                    let host_header = req
                        .headers()
                        .get(header::HOST)
                        .and_then(|v| v.to_str().ok());
                    is_allowed_origin(origin_str, host_header)
                }
                Err(_) => false,
            };
            if !allowed {
                return (
                    StatusCode::FORBIDDEN,
                    Json(serde_json::json!({ "error": "forbidden origin" })),
                )
                    .into_response();
            }
        }

        let auth_token = get_auth_token();
        if !auth_token.is_empty() {
            let mut candidate = String::new();

            if let Some(header_val) = req
                .headers()
                .get("x-kissa-token")
                .or_else(|| req.headers().get("x-liminal-token"))
            {
                if let Ok(s) = header_val.to_str() {
                    candidate = s.to_string();
                }
            }

            if candidate.is_empty() {
                if let Some(query) = req.uri().query() {
                    for pair in query.split('&') {
                        if let Some((k, v)) = pair.split_once('=') {
                            if k == "token" {
                                candidate = urlencoding_decode(v);
                                break;
                            }
                        }
                    }
                }
            }

            let authorized = if candidate.is_empty() {
                false
            } else {
                bool::from(candidate.as_bytes().ct_eq(auth_token.as_bytes()))
            };

            if !authorized {
                return (
                    StatusCode::UNAUTHORIZED,
                    Json(serde_json::json!({ "error": "unauthorized" })),
                )
                    .into_response();
            }
        }
    }

    next.run(req).await
}

fn urlencoding_decode(s: &str) -> String {
    let mut bytes = Vec::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '%' {
            let h1 = chars.next().unwrap_or('0');
            let h2 = chars.next().unwrap_or('0');
            if let Ok(b) = u8::from_str_radix(&format!("{}{}", h1, h2), 16) {
                bytes.push(b);
            }
        } else if c == '+' {
            bytes.push(b' ');
        } else {
            let mut buf = [0u8; 4];
            bytes.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
        }
    }
    String::from_utf8_lossy(&bytes).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_urlencoding_decode_unicode() {
        assert_eq!(urlencoding_decode("hello+world"), "hello world");
        assert_eq!(urlencoding_decode("%E4%BD%A0%E5%A5%BD"), "你好");
        assert_eq!(urlencoding_decode("token_你好_123"), "token_你好_123");
    }

    #[test]
    fn test_is_allowed_origin_loopback() {
        assert!(is_allowed_origin("http://localhost", None));
        assert!(is_allowed_origin("https://localhost", None));
        assert!(is_allowed_origin("http://localhost:5173", None));
        assert!(is_allowed_origin("https://localhost:7788", None));
        assert!(is_allowed_origin("http://127.0.0.1", None));
        assert!(is_allowed_origin("https://127.0.0.1:7788", None));
        assert!(is_allowed_origin("http://[::1]", None));
        assert!(is_allowed_origin("https://[::1]:7788", None));
    }

    #[test]
    fn test_is_allowed_origin_same_origin() {
        assert!(is_allowed_origin("http://kissa.local:7788", Some("kissa.local:7788")));
        assert!(is_allowed_origin("https://kissa.example.com", Some("kissa.example.com")));
        assert!(is_allowed_origin("https://kissa.example.com", Some("kissa.example.com:443")));
        assert!(is_allowed_origin("http://kissa.example.com", Some("kissa.example.com:80")));
        assert!(!is_allowed_origin("http://evil.com", Some("kissa.local:7788")));
    }

    #[test]
    fn test_is_allowed_origin_extra_allowed() {
        let extra = vec![
            "https://terminal.example.com".to_string(),
            "https://dev.internal:8443".to_string(),
        ];
        assert!(is_allowed_origin_with_extra(
            "https://terminal.example.com",
            None,
            &extra
        ));
        assert!(is_allowed_origin_with_extra(
            "https://dev.internal:8443",
            None,
            &extra
        ));
        assert!(!is_allowed_origin_with_extra(
            "https://terminal.example.com.evil.com",
            None,
            &extra
        ));
    }

    #[test]
    fn test_is_allowed_origin_rejects_invalid_and_spoofed() {
        assert!(!is_allowed_origin("", None));
        assert!(!is_allowed_origin("null", None));
        assert!(!is_allowed_origin("file://", None));
        assert!(!is_allowed_origin("http://evil.com", None));
        assert!(!is_allowed_origin("http://localhost.evil.com", None));
        assert!(!is_allowed_origin("http://127.0.0.1.evil.com", None));
        assert!(!is_allowed_origin("http://evil.com@localhost", None));
        assert!(!is_allowed_origin("http://localhost:abc", None));
        assert!(!is_allowed_origin("http://localhost:+80", None));
        assert!(!is_allowed_origin("http://localhost:99999", None));
        assert!(!is_allowed_origin("http://localhost/path", None));
        assert!(!is_allowed_origin("http://[::1]evil", None));
        assert!(!is_allowed_origin("javascript:alert(1)", None));
    }
}
