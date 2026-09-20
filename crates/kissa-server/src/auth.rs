//! Authentication middleware matching server/src/index.ts.

use axum::extract::Request;
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::Json;
use subtle::ConstantTimeEq;

pub fn get_auth_token() -> String {
    std::env::var("KISSA_AUTH_TOKEN")
        .or_else(|_| std::env::var("LIMINAL_AUTH_TOKEN"))
        .unwrap_or_default()
}

pub async fn auth_middleware(req: Request, next: Next) -> Response {
    let auth_token = get_auth_token();
    let path = req.uri().path();

    if !auth_token.is_empty() && (path.starts_with("/api/") || path.starts_with("/ws")) {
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
}
