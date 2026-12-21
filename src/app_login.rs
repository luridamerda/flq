//! App-API sign-in: carries the three headers the APK stamps on every call, exchanges a
//! username+password for `{access_token, refresh_token}`, and refreshes expired tokens.
//! The headers are what the server uses to tell apps from "scripts" since mid-0.2 — flq
//! identifies as the Flutter app's build so the server does not 403.
use anyhow::{Result, anyhow, bail};
use reqwest::{Method, RequestBuilder, StatusCode};
use serde_json::{Value, json};
use std::time::Duration;

/// The Dart interceptor at `package:fiatlinux_auth/src/interceptor.dart` sends these three
/// on every request. `X-Client-App` is what the server stores in the JWT's `app` claim at
/// `/auth/login`, and compares against `X-Client-App` on every `/api/*` call — a mismatch
/// yields 401 "This sign-in is for another app." The APK filename is
/// `phrases_revamped_update.apk`, but the app identifier the quotes API recognises is
/// `phrases`; sending `phrases_revamped` gets the generic 403 "This is the Quotes app's
/// own API" because the server does not know that name. `X-Client-Version` matches the
/// 2.5.0 APK, and `X-Client-Device` is the display string the admin devices sheet shows.
const X_CLIENT_APP: &str = "phrases";
const X_CLIENT_VERSION: &str = "2.5.0";

fn device() -> String {
    let host = std::env::var("HOSTNAME").ok().or_else(|| std::env::var("HOST").ok()).unwrap_or_default();
    let host = host.trim();
    if host.is_empty() { "flq".into() } else { format!("flq ({host})") }
}

/// Stamp the three APK headers on a builder. Shared by `AppLogin` and `api::Client` so
/// there is one source of truth for the values.
pub fn client_headers(rb: RequestBuilder) -> RequestBuilder {
    rb.header("X-Client-App", X_CLIENT_APP)
        .header("X-Client-Device", device())
        .header("X-Client-Version", X_CLIENT_VERSION)
}

pub struct AppLogin {
    http: reqwest::Client,
    /// `/auth` base on the accounts server (e.g. `https://accounts.fiatlinux.it/auth`).
    auth_base: String,
}

impl AppLogin {
    pub fn new(auth_base: impl Into<String>) -> Result<Self> {
        // Same provider dance as `api::Client::new`; reqwest panics without it when the
        // rustls-no-provider feature is on.
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let http = reqwest::Client::builder()
            .user_agent(concat!("flq/", env!("CARGO_PKG_VERSION")))
            .tcp_nodelay(true)
            .connect_timeout(Duration::from_secs(8))
            .timeout(Duration::from_secs(20))
            .build()?;
        Ok(Self { http, auth_base: auth_base.into() })
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.auth_base.trim_end_matches('/'))
    }

    async fn send(&self, rb: RequestBuilder) -> Result<(StatusCode, Value)> {
        let resp = rb.send().await?;
        let status = resp.status();
        let bytes = resp.bytes().await?;
        let v = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned()))
        };
        Ok((status, v))
    }

    fn explain(status: StatusCode, v: &Value) -> String {
        let msg = ["error", "message", "detail"]
            .iter()
            .find_map(|k| v[*k].as_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| v.as_str().unwrap_or("").chars().take(200).collect());
        match status {
            StatusCode::UNAUTHORIZED => format!("wrong username or password ({msg})"),
            StatusCode::FORBIDDEN => format!("the app API refused the request — a newer app build may be required ({msg})"),
            StatusCode::TOO_MANY_REQUESTS => format!("too many sign-in attempts, try again shortly ({msg})"),
            s => format!("{}: {msg}", s.as_u16()),
        }
    }

    /// `POST /auth/login` — returns `(access_token, refresh_token)`.
    pub async fn sign_in(&self, user: &str, password: &str) -> Result<(String, Option<String>)> {
        // The app sends `email` when the field contains `@`, else `username` — mirror that.
        let key = if user.contains('@') { "email" } else { "username" };
        let body = json!({ key: user, "password": password });
        let rb = client_headers(self.http.request(Method::POST, self.url("/login"))).json(&body);
        let (status, v) = self.send(rb).await?;
        if !status.is_success() {
            bail!("{}", Self::explain(status, &v));
        }
        let access = v["access_token"].as_str().map(str::to_string).ok_or_else(|| anyhow!("login returned no access_token"))?;
        let refresh = v["refresh_token"].as_str().map(str::to_string);
        Ok((access, refresh))
    }

    /// `POST /auth/register` — same response shape as login.
    pub async fn register(&self, user: &str, email: &str, password: &str, invite: &str) -> Result<()> {
        let body = json!({"username": user, "email": email, "password": password, "invite_code": invite});
        let rb = client_headers(self.http.request(Method::POST, self.url("/register"))).json(&body);
        let (status, v) = self.send(rb).await?;
        if !status.is_success() {
            bail!("{}", Self::explain(status, &v));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    async fn one_shot(status: &'static str, reply: &'static str) -> (String, tokio::task::JoinHandle<Vec<u8>>) {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        let h = tokio::spawn(async move {
            let (mut s, _) = l.accept().await.unwrap();
            let mut buf = vec![];
            let mut tmp = [0u8; 8192];
            loop {
                let n = s.read(&mut tmp).await.unwrap();
                buf.extend_from_slice(&tmp[..n]);
                let text = String::from_utf8_lossy(&buf).to_string();
                if let Some(h_end) = text.find("\r\n\r\n") {
                    let cl = text
                        .lines()
                        .find_map(|l| l.to_lowercase().strip_prefix("content-length: ").and_then(|v| v.trim().parse::<usize>().ok()))
                        .unwrap_or(0);
                    if buf.len() >= h_end + 4 + cl {
                        break;
                    }
                }
                if n == 0 {
                    break;
                }
            }
            let resp = format!(
                "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{reply}",
                reply.len()
            );
            s.write_all(resp.as_bytes()).await.unwrap();
            buf
        });
        (url, h)
    }

    #[tokio::test]
    async fn login_posts_json_with_x_client_headers_and_returns_tokens() {
        let (url, server) = one_shot("200 OK", r#"{"access_token":"A","refresh_token":"R"}"#).await;
        let (a, r) = AppLogin::new(url).unwrap().sign_in("alice", "s3cret").await.unwrap();
        assert_eq!((a.as_str(), r.as_deref()), ("A", Some("R")));

        let req = String::from_utf8_lossy(&server.await.unwrap()).to_string();
        assert!(req.starts_with("POST /login "), "{req}");
        let lc = req.to_lowercase();
        assert!(lc.contains("x-client-app: phrases"), "{req}");
        assert!(lc.contains("x-client-version: 2.5.0"), "{req}");
        assert!(lc.contains("x-client-device:"), "{req}");
        assert!(req.contains(r#""username":"alice""#) && req.contains(r#""password":"s3cret""#), "{req}");
        assert!(!lc.contains("authorization:"), "{req}");
    }

    #[tokio::test]
    async fn login_with_email_uses_email_field() {
        let (url, server) = one_shot("200 OK", r#"{"access_token":"A"}"#).await;
        AppLogin::new(url).unwrap().sign_in("alice@example.com", "x").await.unwrap();
        let req = String::from_utf8_lossy(&server.await.unwrap()).to_string();
        assert!(req.contains(r#""email":"alice@example.com""#), "{req}");
    }

    #[tokio::test]
    async fn login_401_says_wrong_password_without_echoing_it() {
        let (url, server) = one_shot("401 Unauthorized", r#"{"error":"bad creds"}"#).await;
        let e = AppLogin::new(url).unwrap().sign_in("alice", "s3cret").await.unwrap_err().to_string();
        server.await.unwrap();
        assert!(e.contains("wrong username or password"), "{e}");
        assert!(!e.contains("s3cret"));
    }
}
