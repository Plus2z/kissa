//! Authentication and cross-origin security middleware.

use axum::extract::Request;
use axum::http::{header, HeaderMap, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::Json;
use base64::Engine;
use rand::RngCore;
use std::sync::OnceLock;
use subtle::ConstantTimeEq;

static RUNTIME_TOKEN: OnceLock<String> = OnceLock::new();

fn read_env_auth_token() -> String {
    std::env::var("KISSA_AUTH_TOKEN")
        .or_else(|_| std::env::var("LIMINAL_AUTH_TOKEN"))
        .unwrap_or_default()
}

pub fn resolve_auth_token_for(env_token: &str, is_loopback: bool) -> (String, bool) {
    if !env_token.is_empty() {
        return (env_token.to_string(), false);
    }
    if !is_loopback {
        let mut bytes = [0u8; 32];
        rand::rngs::OsRng.fill_bytes(&mut bytes);
        let token = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes);
        return (token, true);
    }
    (String::new(), false)
}

pub fn init_auth_token(is_loopback: bool) -> (String, bool) {
    let env_token = read_env_auth_token();
    let (token, generated) = resolve_auth_token_for(&env_token, is_loopback);
    let stored = RUNTIME_TOKEN.get_or_init(|| token.clone());
    (stored.clone(), generated && stored == &token)
}

pub fn get_auth_token() -> String {
    RUNTIME_TOKEN
        .get()
        .cloned()
        .unwrap_or_else(read_env_auth_token)
}

fn is_valid_authority(authority: &str) -> bool {
    !authority.is_empty()
        && !authority
            .chars()
            .any(|c| matches!(c, '/' | '?' | '#' | '@') || c.is_whitespace() || c.is_control())
}

fn normalize_authority(scheme: &str, authority: &str) -> String {
    let lower = authority.trim().to_ascii_lowercase();
    if lower.starts_with('[') {
        if let Some(end_bracket) = lower.find(']') {
            let host_part = &lower[..=end_bracket];
            let rest = &lower[end_bracket + 1..];
            if (scheme == "http" && rest == ":80") || (scheme == "https" && rest == ":443") {
                return host_part.to_string();
            }
        }
        return lower;
    }

    if let Some((host, port)) = lower.rsplit_once(':') {
        if (scheme == "http" && port == "80") || (scheme == "https" && port == "443") {
            return host.to_string();
        }
    }
    lower
}

fn is_loopback_host(host_header: &str) -> bool {
    let trimmed = host_header.trim().to_ascii_lowercase();
    let host_only = if trimmed.starts_with('[') {
        trimmed
            .find(']')
            .map(|idx| &trimmed[..=idx])
            .unwrap_or(&trimmed)
    } else {
        trimmed.split(':').next().unwrap_or(&trimmed)
    };
    matches!(host_only, "localhost" | "127.0.0.1" | "[::1]")
}

fn is_origin_in_allowlist(origin: &str, allowlist_raw: &str) -> bool {
    allowlist_raw
        .split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .any(|allowed| allowed == origin)
}

pub fn is_explicitly_allowlisted_origin(origin: &str) -> bool {
    let allowlist = std::env::var("KISSA_ALLOWED_ORIGINS").unwrap_or_default();
    is_origin_in_allowlist(origin, &allowlist)
}

pub fn is_origin_allowed(origin: &str, host_header: Option<&str>) -> bool {
    is_origin_allowed_with_allowlist(
        origin,
        host_header,
        &std::env::var("KISSA_ALLOWED_ORIGINS").unwrap_or_default(),
    )
}

fn is_origin_allowed_with_allowlist(
    origin: &str,
    host_header: Option<&str>,
    allowlist_raw: &str,
) -> bool {
    if origin.is_empty() || origin.eq_ignore_ascii_case("null") {
        return false;
    }

    let (scheme, authority) = if let Some(rest) = origin.strip_prefix("http://") {
        ("http", rest)
    } else if let Some(rest) = origin.strip_prefix("https://") {
        ("https", rest)
    } else {
        return false;
    };

    if !is_valid_authority(authority) {
        return false;
    }

    if is_origin_in_allowlist(origin, allowlist_raw) {
        return true;
    }

    if let Some(host) = host_header {
        let host_trimmed = host.trim();
        if is_valid_authority(host_trimmed)
            && normalize_authority(scheme, authority) == normalize_authority(scheme, host_trimmed)
        {
            return true;
        }
        if cfg!(debug_assertions)
            && is_loopback_host(host_trimmed)
            && (origin.eq_ignore_ascii_case("http://localhost:5173")
                || origin.eq_ignore_ascii_case("http://127.0.0.1:5173"))
        {
            return true;
        }
    }

    false
}

pub fn check_origin_headers(headers: &HeaderMap) -> Result<(), Box<Response>> {
    let host_header = headers.get(header::HOST).and_then(|v| v.to_str().ok());
    let mut explicitly_allowed = false;

    if let Some(origin_val) = headers.get(header::ORIGIN) {
        let Ok(origin_str) = origin_val.to_str() else {
            return Err(Box::new(
                (
                    StatusCode::FORBIDDEN,
                    Json(serde_json::json!({ "error": "forbidden origin" })),
                )
                    .into_response(),
            ));
        };
        if !is_origin_allowed(origin_str, host_header) {
            return Err(Box::new(
                (
                    StatusCode::FORBIDDEN,
                    Json(serde_json::json!({ "error": "forbidden origin" })),
                )
                    .into_response(),
            ));
        }
        explicitly_allowed = is_explicitly_allowlisted_origin(origin_str);
    }

    if let Some(sfs) = headers.get("sec-fetch-site").and_then(|v| v.to_str().ok()) {
        if sfs.eq_ignore_ascii_case("cross-site") && !explicitly_allowed {
            return Err(Box::new(
                (
                    StatusCode::FORBIDDEN,
                    Json(serde_json::json!({ "error": "cross-site request blocked" })),
                )
                    .into_response(),
            ));
        }
    }

    Ok(())
}

pub fn check_request_security(req: &Request, auth_token: &str) -> Result<(), Box<Response>> {
    let path = req.uri().path();
    let is_protected =
        path == "/api" || path.starts_with("/api/") || path == "/ws" || path.starts_with("/ws/");

    if !is_protected {
        return Ok(());
    }

    check_origin_headers(req.headers())?;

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
            return Err(Box::new(
                (
                    StatusCode::UNAUTHORIZED,
                    Json(serde_json::json!({ "error": "unauthorized" })),
                )
                    .into_response(),
            ));
        }
    }

    Ok(())
}

pub async fn auth_middleware(req: Request, next: Next) -> Response {
    let auth_token = get_auth_token();
    if let Err(resp) = check_request_security(&req, &auth_token) {
        return *resp;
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
    use axum::body::Body;
    use axum::routing::get;
    use axum::Router;
    use tower::ServiceExt;

    #[test]
    fn test_urlencoding_decode_unicode() {
        assert_eq!(urlencoding_decode("hello+world"), "hello world");
        assert_eq!(urlencoding_decode("%E4%BD%A0%E5%A5%BD"), "你好");
        assert_eq!(urlencoding_decode("token_你好_123"), "token_你好_123");
    }

    #[test]
    fn test_resolve_auth_token_for_loopback_and_non_loopback() {
        let (tok_loopback, gen_loopback) = resolve_auth_token_for("", true);
        assert!(tok_loopback.is_empty());
        assert!(!gen_loopback);

        let (tok_remote, gen_remote) = resolve_auth_token_for("", false);
        assert!(!tok_remote.is_empty());
        assert!(gen_remote);

        let (tok_explicit, gen_explicit) = resolve_auth_token_for("secret123", false);
        assert_eq!(tok_explicit, "secret123");
        assert!(!gen_explicit);
    }

    #[test]
    fn test_is_origin_allowed() {
        // Same-origin matching
        assert!(is_origin_allowed_with_allowlist(
            "http://127.0.0.1:7788",
            Some("127.0.0.1:7788"),
            ""
        ));
        assert!(is_origin_allowed_with_allowlist(
            "http://localhost:80",
            Some("localhost"),
            ""
        ));
        assert!(is_origin_allowed_with_allowlist(
            "http://[::1]:7788",
            Some("[::1]:7788"),
            ""
        ));

        // Cross-origin & malformed rejections
        assert!(!is_origin_allowed_with_allowlist(
            "https://evil.com",
            Some("127.0.0.1:7788"),
            ""
        ));
        assert!(!is_origin_allowed_with_allowlist(
            "http://127.0.0.1:9999",
            Some("127.0.0.1:7788"),
            ""
        ));
        assert!(!is_origin_allowed_with_allowlist(
            "null",
            Some("127.0.0.1:7788"),
            ""
        ));
        assert!(!is_origin_allowed_with_allowlist(
            "http://127.0.0.1:7788@evil.com",
            Some("127.0.0.1:7788"),
            ""
        ));
        assert!(!is_origin_allowed_with_allowlist(
            "http://127.0.0.1:7788/path",
            Some("127.0.0.1:7788"),
            ""
        ));
        assert!(!is_origin_allowed_with_allowlist(
            "file://localhost",
            Some("localhost"),
            ""
        ));

        // Explicit allowlist
        assert!(is_origin_allowed_with_allowlist(
            "https://app.example.com",
            Some("127.0.0.1:7788"),
            "https://other.example.com, https://app.example.com"
        ));
    }

    #[tokio::test]
    async fn test_security_middleware_blocks_cross_origin_and_cross_site() {
        let app = Router::new()
            .route("/api/sessions", get(|| async { StatusCode::OK }))
            .route("/ws", get(|| async { StatusCode::OK }))
            .layer(axum::middleware::from_fn(|req: Request, next: Next| async move {
                if let Err(resp) = check_request_security(&req, "") {
                    return *resp;
                }
                next.run(req).await
            }));

        // Same-origin passes
        let res_ok = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/sessions")
                    .header("host", "127.0.0.1:7788")
                    .header("origin", "http://127.0.0.1:7788")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res_ok.status(), StatusCode::OK);

        // No-Origin CLI request passes when token is empty
        let res_cli = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/ws")
                    .header("host", "127.0.0.1:7788")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res_cli.status(), StatusCode::OK);

        // Evil Origin blocked with 403
        let res_evil = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/ws")
                    .header("host", "127.0.0.1:7788")
                    .header("origin", "https://evil.com")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res_evil.status(), StatusCode::FORBIDDEN);

        // Sec-Fetch-Site: cross-site blocked with 403 even without Origin
        let res_sfs = app
            .oneshot(
                Request::builder()
                    .uri("/api/sessions")
                    .header("host", "127.0.0.1:7788")
                    .header("sec-fetch-site", "cross-site")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res_sfs.status(), StatusCode::FORBIDDEN);
    }
}
