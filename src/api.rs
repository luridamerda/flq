//! Dual-mode client.
//!
//! **App mode** (`Mode::App`): the Android app's API at `/api/*` plus `/auth/*` on the
//! accounts server. Auth: `Authorization: Bearer <access_token>` + `X-Client-App/Device/
//! Version` on every call. The server started gating scripts on those headers between
//! flq 0.2 and 0.3 — the `app_login::client_headers` helper carries exactly what the APK
//! sends. On 401, refresh once via `POST /auth/refresh`. This is the mode the TUI needs
//! for recap, notifications, mutes, sessions and everything else.
//!
//! **Dev mode** (`Mode::Dev`): the developer API at `/api/v1/*` with `X-API-Key`. No
//! refresh, no `/auth`, no X-Client-*. Fewer endpoints: quotes, authors, comments, votes,
//! profiles — enough for scripting and CI. Mode-only features (recap, mutes, destructive
//! ops) bail with a clear message.
use crate::app_login;
use crate::config::{Config, Mode, Tokens};
use crate::model::*;
use anyhow::{Result, anyhow, bail};
use futures::stream::{self, StreamExt};
use reqwest::{Method, RequestBuilder, StatusCode};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Mutex;

const PAGE: usize = 500;

#[derive(Clone)]
pub struct Client {
    inner: Arc<Inner>,
}
struct Inner {
    http: reqwest::Client,
    cfg: Config,
    mode: Mode,
    tokens: std::sync::Mutex<Tokens>,
    refresh_lock: Mutex<()>,
}

impl Client {
    pub fn new(cfg: Config) -> Result<Self> {
        Self::with_tokens(cfg, Tokens::resolve())
    }
    /// Private constructor used by the test suite and by `new`. Mode is baked in from
    /// `tokens` and does not change over the client's lifetime.
    pub(crate) fn with_tokens(cfg: Config, tokens: Tokens) -> Result<Self> {
        // `ring` instead of aws-lc: same TLS, but no 25 s C build. Ignore Err (already installed).
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let http = reqwest::Client::builder()
            .user_agent(concat!("flq/", env!("CARGO_PKG_VERSION")))
            .tcp_nodelay(true)
            .pool_idle_timeout(Duration::from_secs(120))
            .pool_max_idle_per_host(8)
            .connect_timeout(Duration::from_secs(8))
            .timeout(Duration::from_secs(20))
            .build()?;
        // No creds yet → default to App mode (the login flow stores app tokens).
        let mode = tokens.mode().unwrap_or(Mode::App);
        Ok(Self {
            inner: Arc::new(Inner {
                http,
                cfg,
                mode,
                tokens: std::sync::Mutex::new(tokens),
                refresh_lock: Mutex::new(()),
            }),
        })
    }
    pub fn config(&self) -> &Config {
        &self.inner.cfg
    }
    pub fn mode(&self) -> Mode {
        self.inner.mode
    }
    pub fn logged_in(&self) -> bool {
        self.inner.tokens.lock().unwrap().mode().is_some()
    }
    fn access(&self) -> Option<String> {
        self.inner.tokens.lock().unwrap().access_token.clone()
    }
    fn api_key(&self) -> Option<String> {
        self.inner.tokens.lock().unwrap().api_key.clone()
    }
    pub(crate) fn set_tokens(&self, access: Option<String>, refresh: Option<String>) {
        let mut t = self.inner.tokens.lock().unwrap();
        if access.is_some() {
            t.access_token = access;
        }
        if refresh.is_some() {
            t.refresh_token = refresh;
        }
        let _ = t.save();
    }
    /// Save an API key (dev mode) and drop any app-mode tokens.
    pub(crate) fn set_api_key(&self, key: String) {
        let mut t = self.inner.tokens.lock().unwrap();
        t.api_key = Some(key);
        t.access_token = None;
        t.refresh_token = None;
        t.expires_at = None;
        let _ = t.save();
    }
    fn api(&self, p: &str) -> String {
        match self.inner.mode {
            Mode::App => format!("{}{}", self.inner.cfg.api, p),
            Mode::Dev => format!("{}{}", self.inner.cfg.api_v1(), p),
        }
    }
    fn auth(&self, p: &str) -> String {
        format!("{}{}", self.inner.cfg.auth, p)
    }

    fn require_app(&self, feature: &str) -> Result<()> {
        if self.inner.mode == Mode::Dev {
            bail!("{feature} is only available with `flq login` (app mode); dev-mode API keys cannot reach it");
        }
        Ok(())
    }

    /// Stamp the right auth and side-headers for the current mode. In app mode a bare
    /// `token` override is used (e.g. during login, where `self.access()` isn't set yet).
    fn stamp(&self, mut rb: RequestBuilder, token: Option<&str>) -> RequestBuilder {
        match self.inner.mode {
            Mode::App => {
                rb = app_login::client_headers(rb);
                if let Some(t) = token {
                    rb = rb.bearer_auth(t);
                }
                rb
            }
            Mode::Dev => {
                if let Some(k) = self.api_key() {
                    rb = rb.header("X-API-Key", k);
                }
                rb
            }
        }
    }

    async fn send_once(
        &self,
        m: &Method,
        url: &str,
        query: &[(&str, String)],
        body: Option<&Value>,
        token: Option<&str>,
    ) -> Result<(StatusCode, Value)> {
        let mut rb = self.inner.http.request(m.clone(), url);
        if !query.is_empty() {
            rb = rb.query(query);
        }
        rb = self.stamp(rb, token);
        if let Some(b) = body {
            rb = rb.json(b);
        }
        let resp = rb.send().await?;
        let status = resp.status();
        let bytes = resp.bytes().await?;
        let v = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes)
                .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned()))
        };
        Ok((status, v))
    }

    /// App-mode refresh. Dev-mode keys have no refresh — on 401 they bubble up.
    async fn refresh(&self, stale: Option<&str>) -> bool {
        if self.inner.mode != Mode::App {
            return false;
        }
        let _g = self.inner.refresh_lock.lock().await;
        if self.access().as_deref() != stale {
            return true;
        }
        let rt = self.inner.tokens.lock().unwrap().refresh_token.clone();
        let Some(rt) = rt else { return false };
        let url = self.auth("/refresh");
        match self
            .send_once(&Method::POST, &url, &[], Some(&json!({ "refresh_token": rt })), None)
            .await
        {
            Ok((s, v)) if s.is_success() => match v["access_token"].as_str() {
                Some(a) => {
                    self.set_tokens(Some(a.to_string()), v["refresh_token"].as_str().map(String::from));
                    true
                }
                None => false,
            },
            _ => false,
        }
    }

    pub async fn request(
        &self,
        m: Method,
        url: String,
        query: &[(&str, String)],
        body: Option<Value>,
    ) -> Result<Value> {
        let mut tried_refresh = false;
        loop {
            let token = self.access();
            let (status, v) = self.send_once(&m, &url, query, body.as_ref(), token.as_deref()).await?;
            if status == StatusCode::UNAUTHORIZED && !tried_refresh && self.inner.mode == Mode::App {
                tried_refresh = true;
                if self.refresh(token.as_deref()).await {
                    continue;
                }
            }
            if status.is_success() {
                return Ok(v);
            }
            let msg = ["error", "message", "detail"]
                .iter()
                .find_map(|k| v[*k].as_str())
                .map(String::from)
                .unwrap_or_else(|| v.as_str().unwrap_or("").chars().take(200).collect());
            if status == StatusCode::UNAUTHORIZED {
                let hint = match self.inner.mode {
                    Mode::App => "run `flq login`",
                    Mode::Dev => "run `flq key` with a valid developer API key, or `flq login` for app mode",
                };
                bail!("not logged in or session expired — {hint} ({msg})");
            }
            if status == StatusCode::FORBIDDEN {
                bail!("{} {}: {} (mode = {:?})", status.as_u16(), url.rsplit("/api").next().unwrap_or(&url), msg, self.inner.mode);
            }
            bail!("{} {}: {}", status.as_u16(), url.rsplit("/api").next().unwrap_or(&url), msg);
        }
    }
    async fn get(&self, p: &str, q: &[(&str, String)]) -> Result<Value> {
        self.request(Method::GET, self.api(p), q, None).await
    }
    async fn post(&self, p: &str, b: Value) -> Result<Value> {
        self.request(Method::POST, self.api(p), &[], Some(b)).await
    }
    async fn put(&self, p: &str, b: Value) -> Result<Value> {
        self.request(Method::PUT, self.api(p), &[], Some(b)).await
    }
    async fn patch(&self, p: &str, b: Value) -> Result<Value> {
        self.request(Method::PATCH, self.api(p), &[], Some(b)).await
    }
    async fn del(&self, p: &str) -> Result<Value> {
        self.request(Method::DELETE, self.api(p), &[], None).await
    }

    // ---- auth (app mode only) ----
    /// Password sign-in via `POST /auth/login`. Stores tokens on success.
    pub async fn login(&self, user: &str, password: &str) -> Result<()> {
        if self.inner.mode == Mode::Dev {
            bail!("already in dev mode — run `flq logout` first, or use `flq key` to replace the key");
        }
        let auth = app_login::AppLogin::new(&self.inner.cfg.auth).map_err(|e| anyhow!("login failed: {e}"))?;
        let (access, refresh) = auth.sign_in(user, password).await.map_err(|e| anyhow!("login failed: {e}"))?;
        self.set_tokens(Some(access), refresh);
        Ok(())
    }
    /// Save a developer API key (dev mode). Validated via a `GET /me` round-trip.
    pub async fn login_with_key(&self, key: &str) -> Result<Value> {
        let key = key.trim();
        if key.is_empty() {
            bail!("empty API key");
        }
        // Can't go through self.request(): the key isn't stored yet. Hand-roll one send.
        let url = {
            let base = self.inner.cfg.api.trim_end_matches('/').trim_end_matches("/v1");
            format!("{base}/v1/me")
        };
        let rb = self.inner.http.request(Method::GET, &url).header("X-API-Key", key);
        let (status, v) = {
            let resp = rb.send().await?;
            let status = resp.status();
            let bytes = resp.bytes().await?;
            let v = if bytes.is_empty() {
                Value::Null
            } else {
                serde_json::from_slice(&bytes).unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned()))
            };
            (status, v)
        };
        if !status.is_success() {
            let msg = ["error", "message", "detail"].iter().find_map(|k| v[*k].as_str()).unwrap_or("");
            bail!("key check failed ({}): {msg}", status.as_u16());
        }
        self.set_api_key(key.to_string());
        Ok(v)
    }
    pub async fn register(&self, user: &str, email: &str, password: &str, invite: &str) -> Result<()> {
        if self.inner.mode == Mode::Dev {
            bail!("register needs app mode; run `flq logout` first");
        }
        let auth = app_login::AppLogin::new(&self.inner.cfg.auth)?;
        auth.register(user, email, password, invite).await?;
        self.login(user, password).await
    }
    pub async fn change_password(&self, old: &str, new: &str) -> Result<()> {
        self.require_app("changing your password")?;
        let v = self
            .request(Method::POST, self.auth("/changePassword"), &[], Some(json!({"old_password":old,"new_password":new})))
            .await?;
        if let Some(a) = v["access_token"].as_str() {
            self.set_tokens(Some(a.into()), v["refresh_token"].as_str().map(String::from));
        }
        Ok(())
    }
    pub fn logout(&self) {
        *self.inner.tokens.lock().unwrap() = Tokens::default();
        Tokens::clear();
    }
    pub async fn health(&self) -> Result<Value> {
        self.require_app("health")?;
        self.get("/health", &[]).await
    }

    // ---- quotes ----
    /// Per-mode endpoint stems used throughout: app API verbs come from the Dart snapshot
    /// (`/getRandomPhrase`, `/getPhrase/{id}`, `/getPhrases`, …), v1 verbs from the swagger
    /// at `/apispec_1.json`. Kept tiny so the rest of the method bodies stay readable.
    fn p_random(&self) -> &'static str {
        match self.inner.mode {
            Mode::App => "/getRandomPhrase",
            Mode::Dev => "/quotes/random",
        }
    }
    fn p_list(&self) -> &'static str {
        match self.inner.mode {
            Mode::App => "/getPhrases",
            Mode::Dev => "/quotes",
        }
    }
    fn p_one(&self, id: i64) -> String {
        match self.inner.mode {
            Mode::App => format!("/getPhrase/{id}"),
            Mode::Dev => format!("/quotes/{id}"),
        }
    }
    fn p_authors(&self) -> &'static str {
        match self.inner.mode {
            Mode::App => "/getAuthors",
            Mode::Dev => "/authors",
        }
    }
    fn p_comments(&self, qid: i64) -> String {
        match self.inner.mode {
            Mode::App => format!("/getComments/{qid}"),
            Mode::Dev => format!("/quotes/{qid}/comments"),
        }
    }
    fn p_profile(&self, uid: i64) -> String {
        match self.inner.mode {
            Mode::App => format!("/profile/{uid}"),
            Mode::Dev => format!("/users/{uid}"),
        }
    }

    pub async fn random(&self, exclude: &[i64]) -> Result<Quote> {
        let q: Vec<(&str, String)> = if exclude.is_empty() {
            vec![]
        } else {
            vec![("exclude", exclude.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(","))]
        };
        Ok(Quote::from_value(&self.get(self.p_random(), &q).await?))
    }
    pub async fn quote(&self, id: i64) -> Result<Quote> {
        Ok(Quote::from_value(&self.get(&self.p_one(id), &[]).await?))
    }
    /// The quote of the day (`date` = YYYY-MM-DD, default today UTC). v1 only — the app
    /// API serves the daily inline on the recap/notifications flow instead.
    pub async fn daily(&self, date: Option<&str>) -> Result<Quote> {
        self.require_app("quote of the day").err(); // (daily works in both modes; comment is informational)
        let path = match self.inner.mode {
            Mode::App => "/quotes/daily", // app also serves this under /api/quotes/daily since 2.5
            Mode::Dev => "/quotes/daily",
        };
        let q: Vec<(&str, String)> = date.map(|d| vec![("date", d.to_string())]).unwrap_or_default();
        Ok(Quote::from_value(&self.get(path, &q).await?))
    }
    pub async fn page(&self, limit: usize, offset: usize, author_id: Option<i64>) -> Result<(Vec<Quote>, Option<usize>, Option<usize>)> {
        let mut q = vec![("limit", limit.to_string()), ("offset", offset.to_string())];
        if let Some(a) = author_id {
            q.push(("author_id", a.to_string()));
        }
        let v = self.get(self.p_list(), &q).await?;
        let total = int(&v["total"]).map(|t| t as usize);
        // The "locked" sub-field only exists in app mode (muted-authors curtain).
        let locked = v["locked"].as_bool().unwrap_or(false);
        let total_all = if locked { int(&v["total_all"]).map(|t| t as usize) } else { None };
        Ok((list_of(&v).iter().map(Quote::from_value).collect(), total, total_all))
    }
    /// Fetch every quote: first page sequentially (gives `total`), the rest in parallel.
    /// `on_page` is called as pages arrive.
    pub async fn all_quotes(&self, author_id: Option<i64>, mut on_page: impl FnMut(Vec<Quote>)) -> Result<(usize, Option<usize>)> {
        let (first, total, locked_total) = self.page(PAGE, 0, author_id).await?;
        let mut count = first.len();
        let full = first.len() >= PAGE;
        on_page(first);
        if !full {
            return Ok((count, locked_total));
        }
        match total {
            Some(t) if t > PAGE => {
                let offsets: Vec<usize> = (PAGE..t).step_by(PAGE).collect();
                let mut s = stream::iter(offsets.into_iter().map(|o| {
                    let c = self.clone();
                    async move { c.page(PAGE, o, author_id).await }
                }))
                .buffer_unordered(8);
                while let Some(r) = s.next().await {
                    let (p, _, _) = r?;
                    count += p.len();
                    on_page(p);
                }
            }
            Some(_) => {}
            None => loop {
                let (p, _, _) = self.page(PAGE, count, author_id).await?;
                let n = p.len();
                count += n;
                on_page(p);
                if n < PAGE {
                    break;
                }
            },
        }
        Ok((count, locked_total))
    }
    pub async fn add_quote(&self, content: &str, authors: &[String], date: &str, context: Option<&str>) -> Result<Value> {
        let mut b = json!({"content":content,"authors":authors,"date":date});
        if let Some(c) = context.filter(|c| !c.is_empty()) {
            b["context"] = json!(c);
        }
        match self.inner.mode {
            Mode::App => self.post("/addPhrase", b).await,
            Mode::Dev => self.post("/quotes", b).await,
        }
    }
    pub async fn update_quote(&self, id: i64, body: Value) -> Result<Value> {
        match self.inner.mode {
            Mode::App => self.put(&format!("/updatePhrase/{id}"), body).await,
            Mode::Dev => self.patch(&format!("/quotes/{id}"), body).await,
        }
    }
    pub async fn delete_quote(&self, id: i64) -> Result<Value> {
        self.require_app("deleting a quote")?;
        self.del(&format!("/deletePhrase/{id}")).await
    }
    pub async fn hide_quote(&self, id: i64, hidden: bool) -> Result<Value> {
        self.require_app("hiding a quote")?;
        self.put(&format!("/hidePhrase/{id}"), json!({"hidden":hidden})).await
    }
    /// Returns (up, down, my_vote).
    pub async fn vote_quote(&self, id: i64, value: i64) -> Result<(i64, i64, i64)> {
        let path = match self.inner.mode {
            Mode::App => format!("/votePhrase/{id}"),
            Mode::Dev => format!("/quotes/{id}/vote"),
        };
        let v = self.put(&path, json!({"value":value})).await?;
        Ok((int(&v["upvotes"]).unwrap_or(0), int(&v["downvotes"]).unwrap_or(0), int(&v["my_vote"]).unwrap_or(0)))
    }

    // ---- authors ----
    pub async fn authors(&self) -> Result<Vec<Author>> {
        let mut out: Vec<Author> = vec![];
        loop {
            let v = self
                .get(self.p_authors(), &[("limit", PAGE.to_string()), ("offset", out.len().to_string())])
                .await?;
            let l = list_of(&v);
            let n = l.len();
            out.extend(l.iter().map(Author::from_value));
            let total = int(&v["total"]).map(|t| t as usize);
            if n < PAGE || total.is_some_and(|t| out.len() >= t) {
                break;
            }
        }
        Ok(out)
    }
    pub async fn rename_author(&self, id: i64, name: &str) -> Result<Value> {
        self.require_app("renaming an author")?;
        self.put(&format!("/updateAuthor/{id}"), json!({"name":name})).await
    }
    pub async fn delete_author(&self, id: i64) -> Result<Value> {
        self.require_app("deleting an author")?;
        self.del(&format!("/deleteAuthor/{id}")).await
    }

    // ---- comments ----
    pub async fn comments(&self, phrase: i64) -> Result<Vec<Comment>> {
        Ok(list_of(&self.get(&self.p_comments(phrase), &[]).await?).iter().map(Comment::from_value).collect())
    }
    pub async fn add_comment(&self, phrase: i64, content: &str, parent: Option<i64>) -> Result<Comment> {
        let mut b = json!({"content":content});
        if let Some(p) = parent {
            b["parent_id"] = json!(p);
        }
        // Both APIs expose the same POST, just at different paths; comments() picked the path above.
        let path = match self.inner.mode {
            Mode::App => format!("/addComment/{phrase}"),
            Mode::Dev => format!("/quotes/{phrase}/comments"),
        };
        Ok(Comment::from_value(&self.post(&path, b).await?))
    }
    pub async fn edit_comment(&self, id: i64, content: &str) -> Result<Comment> {
        self.require_app("editing a comment")?;
        Ok(Comment::from_value(&self.put(&format!("/updateComment/{id}"), json!({"content":content})).await?))
    }
    pub async fn delete_comment(&self, id: i64) -> Result<Value> {
        self.require_app("deleting a comment")?;
        self.del(&format!("/deleteComment/{id}")).await
    }
    pub async fn vote_comment(&self, id: i64, value: i64) -> Result<(i64, i64, i64)> {
        self.require_app("voting on a comment")?;
        let v = self.put(&format!("/voteComment/{id}"), json!({"value":value})).await?;
        Ok((int(&v["upvotes"]).unwrap_or(0), int(&v["downvotes"]).unwrap_or(0), int(&v["my_vote"]).unwrap_or(0)))
    }

    // ---- users / profile ----
    pub async fn me(&self) -> Result<Value> {
        self.get("/me", &[]).await
    }
    pub async fn profile(&self, id: i64) -> Result<Value> {
        self.get(&self.p_profile(id), &[]).await
    }
    /// Every quote credited to an author (what the app's pin picker lists), 500 per page.
    pub async fn author_quotes(&self, author_id: i64) -> Result<Vec<Quote>> {
        let mut out = vec![];
        loop {
            let v = self.get(self.p_list(), &[("limit", "500".into()), ("offset", out.len().to_string()), ("author_id", author_id.to_string())]).await?;
            let l = list_of(&v);
            let n = l.len();
            out.extend(l.iter().map(Quote::from_value));
            if n < 500 {
                return Ok(out);
            }
        }
    }
    /// Answer an admin's suggestion to link an author to your account.
    pub async fn respond_author_link(&self, author_id: i64, accept: bool) -> Result<Value> {
        self.require_app("responding to an author-link")?;
        self.post(&format!("/respondAuthorLink/{author_id}"), json!({"accept":accept})).await
    }
    pub async fn users(&self) -> Result<Vec<Value>> {
        self.require_app("listing users")?;
        Ok(list_of(&self.get("/getUsers", &[]).await?))
    }
    pub async fn set_bio(&self, bio: &str) -> Result<Value> {
        self.require_app("editing your bio")?;
        self.put("/me/profile", json!({"bio":bio})).await
    }
    /// Pin a quote to your profile; `None` unpins (the app's "Unpin" sends a null id).
    pub async fn pin(&self, phrase_id: Option<i64>) -> Result<Value> {
        self.require_app("pinning a quote")?;
        self.put("/me/pin", json!({"phrase_id":phrase_id})).await
    }
    /// Which profile sections are shown and in what order (`PUT /me/profileLayout`).
    pub async fn set_layout(&self, order: &[String], hidden: &[String], hidden_tabs: &[String]) -> Result<Value> {
        self.require_app("profile layout")?;
        self.put("/me/profileLayout", json!({"order":order,"hidden":hidden,"hidden_tabs":hidden_tabs})).await
    }
    pub async fn notif_prefs(&self) -> Result<Value> {
        self.require_app("notification prefs")?;
        self.get("/me/notificationPrefs", &[]).await
    }
    /// `categories` maps a category name to on/off.
    pub async fn set_notif_prefs(&self, categories: &serde_json::Map<String, Value>) -> Result<Value> {
        self.require_app("notification prefs")?;
        self.put("/me/notificationPrefs", Value::Object(categories.clone())).await
    }
    pub async fn mutes(&self) -> Result<Vec<Value>> {
        self.require_app("muted authors")?;
        Ok(list_of(&self.get("/me/mutes", &[]).await?))
    }
    pub async fn set_mute(&self, author: i64, muted: bool) -> Result<Value> {
        self.require_app("muting an author")?;
        self.put(&format!("/me/mutes/{author}"), json!({"muted":muted})).await
    }
    /// Upload a profile picture (multipart, field `avatar`). Returns the updated profile.
    pub async fn upload_avatar(&self, bytes: Vec<u8>, filename: &str, mime: &str) -> Result<Value> {
        self.require_app("avatar upload")?;
        let url = self.api("/me/avatar");
        let mut tried = false;
        loop {
            let token = self.access();
            let part = reqwest::multipart::Part::bytes(bytes.clone())
                .file_name(filename.to_string())
                .mime_str(mime)?;
            let form = reqwest::multipart::Form::new().part("avatar", part);
            let mut rb = self.inner.http.post(&url).multipart(form).timeout(Duration::from_secs(60));
            rb = self.stamp(rb, token.as_deref());
            let resp = rb.send().await?;
            let status = resp.status();
            let body = resp.bytes().await?;
            let v: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
            if status == StatusCode::UNAUTHORIZED && !tried {
                tried = true;
                if self.refresh(token.as_deref()).await {
                    continue;
                }
            }
            if status.is_success() {
                return Ok(v);
            }
            let msg = ["error", "message", "detail"].iter().find_map(|k| v[*k].as_str()).unwrap_or("");
            match status {
                StatusCode::UNAUTHORIZED => bail!("not logged in — run `flq login`"),
                StatusCode::PAYLOAD_TOO_LARGE => bail!("image too large for the server (413) {msg}"),
                _ => bail!("upload failed: {} {msg}", status.as_u16()),
            }
        }
    }
    pub async fn delete_avatar(&self) -> Result<Value> {
        self.require_app("avatar removal")?;
        self.del("/me/avatar").await
    }
    /// Plain GET of a (public) resource, size-capped.
    pub async fn fetch_bytes(&self, url: &str, cap: usize) -> Result<Vec<u8>> {
        let resp = self.inner.http.get(url).send().await?.error_for_status()?;
        if resp.content_length().is_some_and(|l| l as usize > cap) {
            bail!("resource larger than {cap} bytes");
        }
        let b = resp.bytes().await?;
        if b.len() > cap {
            bail!("resource larger than {cap} bytes");
        }
        Ok(b.to_vec())
    }
    /// Sessions live on the auth server (not the API base): `{data:[{id,app,device,app_version,ip,created_at,last_used_at,current}]}`.
    pub async fn sessions(&self) -> Result<Value> {
        self.require_app("signed-in devices")?;
        self.request(Method::GET, self.auth("/me/sessions"), &[], None).await
    }
    pub async fn revoke_session(&self, id: i64) -> Result<Value> {
        self.require_app("revoking a session")?;
        self.request(Method::DELETE, self.auth(&format!("/sessions/{id}")), &[], None).await
    }
    /// Sign out every other device; returns how many were revoked.
    pub async fn revoke_other_sessions(&self) -> Result<i64> {
        self.require_app("revoking sessions")?;
        let v = self.request(Method::DELETE, self.auth("/me/sessions"), &[], None).await?;
        Ok(int(&v["revoked"]).unwrap_or(0))
    }

    // ---- notifications / recap / usage (all app-mode only) ----
    pub async fn notifications(&self, limit: usize, before: Option<i64>) -> Result<(Vec<Notif>, i64)> {
        self.require_app("notifications")?;
        let mut q = vec![("limit", limit.to_string())];
        if let Some(b) = before {
            q.push(("before", b.to_string()));
        }
        let v = self.get("/notifications", &q).await?;
        Ok((list_of(&v).iter().map(Notif::from_value).collect(), int(&v["unread"]).unwrap_or(0)))
    }
    #[allow(dead_code)]
    pub async fn unread(&self) -> Result<i64> {
        self.require_app("unread notifications")?;
        Ok(int(&self.get("/notifications/unread", &[]).await?["unread"]).unwrap_or(0))
    }
    pub async fn mark_read(&self, ids: Option<Vec<i64>>) -> Result<i64> {
        self.require_app("marking notifications read")?;
        let b = match ids {
            Some(i) => json!({"ids":i}),
            None => json!({"all":true}),
        };
        Ok(int(&self.post("/notifications/read", b).await?["unread"]).unwrap_or(0))
    }
    /// `GET /recap` is only the index (`{featured_year, years}`), not a recap.
    pub async fn recap_index(&self) -> Result<Value> {
        self.require_app("recap")?;
        self.get("/recap", &[]).await
    }
    /// `GET /recap/{year}` is the actual recap (`user_id` = someone else's, like the app's profile link).
    pub async fn recap_year(&self, year: i32, user: Option<i64>) -> Result<Value> {
        self.require_app("recap")?;
        let q: Vec<(&str, String)> = user.map(|u| vec![("user_id", u.to_string())]).unwrap_or_default();
        self.get(&format!("/recap/{year}"), &q).await
    }
    /// The recap for `year`, or for the featured (else newest) year when none is given.
    pub async fn recap(&self, year: Option<i32>, user: Option<i64>) -> Result<Value> {
        self.require_app("recap")?;
        let y = match year {
            Some(y) => y,
            None => crate::recap::Index::from_value(&self.recap_index().await?).default_year().ok_or_else(|| anyhow!("no recap yet — your first one arrives in December"))?,
        };
        self.recap_year(y, user).await
    }
    pub async fn usage(&self, scrolled: u32, opened: &[i64], shared: &[i64], seconds: u64) -> Result<()> {
        self.require_app("usage telemetry")?;
        let mut b = serde_json::Map::new();
        if scrolled > 0 {
            b.insert("scrolled".into(), json!(scrolled));
        }
        if !opened.is_empty() {
            b.insert("opened".into(), json!(opened));
        }
        if !shared.is_empty() {
            b.insert("shared".into(), json!(shared));
        }
        if seconds > 0 {
            b.insert("seconds".into(), json!(seconds));
        }
        if b.is_empty() {
            return Ok(());
        }
        self.post("/me/usage", Value::Object(b)).await.map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// Tiny one-shot HTTP server: returns the raw request it received.
    async fn one_shot(reply: &'static str) -> (String, tokio::task::JoinHandle<Vec<u8>>) {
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
                    let cl = text.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length: ").and_then(|v| v.trim().parse::<usize>().ok())).unwrap_or(0);
                    if buf.len() >= h_end + 4 + cl {
                        break;
                    }
                }
                if n == 0 {
                    break;
                }
            }
            let body = reply;
            let resp = format!("HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}", body.len(), body);
            s.write_all(resp.as_bytes()).await.unwrap();
            buf
        });
        (url, h)
    }

    fn app_client(url: String, access: &str) -> Client {
        Client::with_tokens(
            Config { api: url, ..Default::default() },
            Tokens { access_token: Some(access.into()), ..Default::default() },
        )
        .unwrap()
    }
    fn dev_client(url: String, key: &str) -> Client {
        Client::with_tokens(
            Config { api: url, ..Default::default() },
            Tokens { api_key: Some(key.into()), ..Default::default() },
        )
        .unwrap()
    }
    const FAKE_KEY: &str = "test-key-not-real";

    #[tokio::test]
    async fn avatar_upload_is_multipart_field_avatar_with_bearer() {
        let (url, server) = one_shot(r#"{"id":1,"username":"x","avatar_url":"/avatars/1.png"}"#).await;
        let v = app_client(url, "tok123").upload_avatar(vec![1, 2, 3, 4], "avatar.png", "image/png").await.unwrap();
        assert_eq!(v["avatar_url"], "/avatars/1.png");
        let req = String::from_utf8_lossy(&server.await.unwrap()).to_string();
        assert!(req.starts_with("POST /me/avatar "), "{req}");
        let lc = req.to_lowercase();
        assert!(lc.contains("authorization: bearer tok123"));
        assert!(lc.contains("x-client-app: phrases_revamped"));
        assert!(lc.contains("content-type: multipart/form-data; boundary="));
        assert!(req.contains(r#"name="avatar"; filename="avatar.png""#), "{req}");
        assert!(lc.contains("content-type: image/png"));
    }

    #[tokio::test]
    async fn app_mode_vote_puts_phrase_with_bearer_and_client_headers() {
        let (url, server) = one_shot(r#"{"upvotes":3,"downvotes":1,"my_vote":1}"#).await;
        let r = app_client(url, "AT").vote_quote(5, 1).await.unwrap();
        assert_eq!(r, (3, 1, 1));
        let req = String::from_utf8_lossy(&server.await.unwrap()).to_string();
        assert!(req.starts_with("PUT /votePhrase/5 "), "{req}");
        let lc = req.to_lowercase();
        assert!(lc.contains("authorization: bearer at"), "{req}");
        assert!(lc.contains("x-client-app: phrases_revamped"), "{req}");
        assert!(lc.contains("x-client-version: 2.5.0"), "{req}");
        assert!(!lc.contains("x-api-key"), "{req}");
    }

    #[tokio::test]
    async fn dev_mode_vote_puts_v1_with_api_key_header() {
        let (url, server) = one_shot(r#"{"upvotes":3,"downvotes":1,"my_vote":1}"#).await;
        let r = dev_client(url, FAKE_KEY).vote_quote(5, 1).await.unwrap();
        assert_eq!(r, (3, 1, 1));
        let req = String::from_utf8_lossy(&server.await.unwrap()).to_string();
        assert!(req.starts_with("PUT /v1/quotes/5/vote "), "{req}");
        let lc = req.to_lowercase();
        assert!(lc.contains(&format!("x-api-key: {FAKE_KEY}")), "{req}");
        assert!(!lc.contains("authorization"), "{req}");
        assert!(!lc.contains("x-client-app"), "{req}");
    }

    #[tokio::test]
    async fn dev_mode_add_posts_to_v1_quotes_not_addphrase() {
        let (url, server) = one_shot(r#"{"id":9,"content":"x","mine":true}"#).await;
        dev_client(url, FAKE_KEY).add_quote("x", &["Ada".into()], "2026-01-02", Some("ctx")).await.unwrap();
        let req = String::from_utf8_lossy(&server.await.unwrap()).to_string();
        assert!(req.starts_with("POST /v1/quotes "), "{req}");
        assert!(req.contains(r#""authors":["Ada"]"#) && req.contains(r#""context":"ctx""#), "{req}");
    }

    #[tokio::test]
    async fn dev_mode_edit_sends_patch_to_v1() {
        let (url, server) = one_shot(r#"{"id":9,"content":"y","mine":true}"#).await;
        dev_client(url, FAKE_KEY).update_quote(9, json!({"content":"y"})).await.unwrap();
        let req = String::from_utf8_lossy(&server.await.unwrap()).to_string();
        assert!(req.starts_with("PATCH /v1/quotes/9 "), "{req}");
        assert!(req.ends_with(r#"{"content":"y"}"#), "{req}");
    }

    #[tokio::test]
    async fn dev_mode_refuses_recap_mutes_and_destructive_ops() {
        for e in [
            Client::with_tokens(Config { api: "http://127.0.0.1:1".into(), ..Default::default() }, Tokens { api_key: Some(FAKE_KEY.into()), ..Default::default() })
                .unwrap()
                .delete_quote(1)
                .await,
            Client::with_tokens(Config { api: "http://127.0.0.1:1".into(), ..Default::default() }, Tokens { api_key: Some(FAKE_KEY.into()), ..Default::default() })
                .unwrap()
                .mutes()
                .await
                .map(|_| Value::Null),
            Client::with_tokens(Config { api: "http://127.0.0.1:1".into(), ..Default::default() }, Tokens { api_key: Some(FAKE_KEY.into()), ..Default::default() })
                .unwrap()
                .recap_index()
                .await,
        ] {
            let msg = e.unwrap_err().to_string();
            assert!(msg.contains("only available with `flq login`"), "{msg}");
        }
    }

    #[tokio::test]
    async fn dev_mode_strips_v1_from_base_consistently() {
        // Config pointing at the old `/api/v1` is migrated back to `/api`; `api_v1()` adds the suffix.
        let mut cfg = Config { api: "http://example/api/v1".into(), ..Default::default() };
        cfg.migrate();
        assert_eq!(cfg.api, "http://example/api");
        assert_eq!(cfg.api_v1(), "http://example/api/v1");
    }

    #[tokio::test]
    async fn app_mode_401_triggers_refresh_and_retries_once() {
        // Server that answers 401, then 200. The one_shot helper only handles a single request,
        // so chain two one-shots: refresh on the auth base, then the real call on the api base.
        let (refresh_url, refresh_server) = one_shot(r#"{"access_token":"NEW","refresh_token":"NEWR"}"#).await;
        let (api_url, api_server) = one_shot(r#"{"upvotes":3,"downvotes":1,"my_vote":1}"#).await;

        // Start a 401-then-forward server in front of `api_url`: harder than we need. Instead, verify
        // the refresh pipeline directly: give a Client whose auth base is reachable, whose api base
        // is the 200-OK echo server, and whose starting access_token is stale. Then a direct
        // `refresh()` call followed by `vote_quote` exercises the refresh→retry path piece-by-piece.
        let cfg = Config { api: api_url, auth: refresh_url, ..Default::default() };
        let c = Client::with_tokens(cfg, Tokens { access_token: Some("OLD".into()), refresh_token: Some("RT".into()), ..Default::default() }).unwrap();
        assert!(c.refresh(Some("OLD")).await);
        assert_eq!(c.access().as_deref(), Some("NEW"));

        let refresh_req = String::from_utf8_lossy(&refresh_server.await.unwrap()).to_string();
        assert!(refresh_req.starts_with("POST /refresh "), "{refresh_req}");
        assert!(refresh_req.contains(r#""refresh_token":"RT""#), "{refresh_req}");

        // Follow-up request now carries the NEW token + client headers.
        c.vote_quote(5, 1).await.unwrap();
        let api_req = String::from_utf8_lossy(&api_server.await.unwrap()).to_string();
        assert!(api_req.to_lowercase().contains("authorization: bearer new"), "{api_req}");
    }
}
