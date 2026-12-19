use crate::config::{Config, Tokens};
use crate::model::*;
use anyhow::{Result, anyhow, bail};
use futures::stream::{self, StreamExt};
use reqwest::{Method, StatusCode};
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
    tokens: std::sync::Mutex<Tokens>,
    refresh_lock: Mutex<()>,
}

impl Client {
    pub fn new(cfg: Config) -> Result<Self> {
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
        Ok(Self {
            inner: Arc::new(Inner {
                http,
                cfg,
                tokens: std::sync::Mutex::new(Tokens::load()),
                refresh_lock: Mutex::new(()),
            }),
        })
    }
    pub fn config(&self) -> &Config {
        &self.inner.cfg
    }
    pub fn logged_in(&self) -> bool {
        self.inner.tokens.lock().unwrap().access.is_some()
    }
    fn access(&self) -> Option<String> {
        self.inner.tokens.lock().unwrap().access.clone()
    }
    fn set_tokens(&self, access: Option<String>, refresh: Option<String>) {
        let mut t = self.inner.tokens.lock().unwrap();
        if access.is_some() {
            t.access = access;
        }
        if refresh.is_some() {
            t.refresh = refresh;
        }
        let _ = t.save();
    }
    fn api(&self, p: &str) -> String {
        format!("{}{}", self.inner.cfg.api, p)
    }
    fn auth(&self, p: &str) -> String {
        format!("{}{}", self.inner.cfg.auth, p)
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
        if let Some(t) = token {
            rb = rb.bearer_auth(t);
        }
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

    async fn refresh(&self, stale: Option<&str>) -> bool {
        let _g = self.inner.refresh_lock.lock().await;
        // Another task may have refreshed while we waited.
        if self.access().as_deref() != stale {
            return true;
        }
        let rt = self.inner.tokens.lock().unwrap().refresh.clone();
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
            if status == StatusCode::UNAUTHORIZED && !tried_refresh {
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
                bail!("not logged in or session expired — run `flq login` ({msg})");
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
    async fn del(&self, p: &str) -> Result<Value> {
        self.request(Method::DELETE, self.api(p), &[], None).await
    }

    // ---- auth ----
    pub async fn login(&self, user: &str, password: &str) -> Result<()> {
        let key = if user.contains('@') { "email" } else { "username" };
        let v = self
            .request(Method::POST, self.auth("/login"), &[], Some(json!({ key: user, "password": password })))
            .await
            .map_err(|e| anyhow!("login failed: {e}"))?;
        let a = v["access_token"].as_str().ok_or_else(|| anyhow!("login: no access_token in response"))?;
        self.set_tokens(Some(a.into()), v["refresh_token"].as_str().map(String::from));
        Ok(())
    }
    pub async fn register(&self, user: &str, email: &str, password: &str, invite: &str) -> Result<()> {
        self.request(
            Method::POST,
            self.auth("/register"),
            &[],
            Some(json!({"username":user,"email":email,"password":password,"invite_code":invite})),
        )
        .await?;
        self.login(user, password).await
    }
    pub async fn change_password(&self, old: &str, new: &str) -> Result<()> {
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
        self.get("/health", &[]).await
    }

    // ---- quotes ----
    pub async fn random(&self, exclude: &[i64]) -> Result<Quote> {
        let q: Vec<(&str, String)> = if exclude.is_empty() {
            vec![]
        } else {
            vec![("exclude", exclude.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(","))]
        };
        Ok(Quote::from_value(&self.get("/getRandomPhrase", &q).await?))
    }
    pub async fn quote(&self, id: i64) -> Result<Quote> {
        Ok(Quote::from_value(&self.get(&format!("/getPhrase/{id}"), &[]).await?))
    }
    pub async fn page(&self, limit: usize, offset: usize, author_id: Option<i64>) -> Result<(Vec<Quote>, Option<usize>, Option<usize>)> {
        let mut q = vec![("limit", limit.to_string()), ("offset", offset.to_string())];
        if let Some(a) = author_id {
            q.push(("author_id", a.to_string()));
        }
        let v = self.get("/getPhrases", &q).await?;
        let total = int(&v["total"]).map(|t| t as usize);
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
        self.post("/addPhrase", b).await
    }
    pub async fn update_quote(&self, id: i64, body: Value) -> Result<Value> {
        self.put(&format!("/updatePhrase/{id}"), body).await
    }
    pub async fn delete_quote(&self, id: i64) -> Result<Value> {
        self.del(&format!("/deletePhrase/{id}")).await
    }
    pub async fn hide_quote(&self, id: i64, hidden: bool) -> Result<Value> {
        self.put(&format!("/hidePhrase/{id}"), json!({"hidden":hidden})).await
    }
    /// Returns (up, down, my_vote).
    pub async fn vote_quote(&self, id: i64, value: i64) -> Result<(i64, i64, i64)> {
        let v = self.put(&format!("/votePhrase/{id}"), json!({"value":value})).await?;
        Ok((int(&v["upvotes"]).unwrap_or(0), int(&v["downvotes"]).unwrap_or(0), int(&v["my_vote"]).unwrap_or(0)))
    }

    // ---- authors ----
    pub async fn authors(&self) -> Result<Vec<Author>> {
        let mut out: Vec<Author> = vec![];
        loop {
            let v = self
                .get("/getAuthors", &[("limit", PAGE.to_string()), ("offset", out.len().to_string())])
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
        self.put(&format!("/updateAuthor/{id}"), json!({"name":name})).await
    }
    pub async fn delete_author(&self, id: i64) -> Result<Value> {
        self.del(&format!("/deleteAuthor/{id}")).await
    }

    // ---- comments ----
    pub async fn comments(&self, phrase: i64) -> Result<Vec<Comment>> {
        Ok(list_of(&self.get(&format!("/getComments/{phrase}"), &[]).await?).iter().map(Comment::from_value).collect())
    }
    pub async fn add_comment(&self, phrase: i64, content: &str, parent: Option<i64>) -> Result<Comment> {
        let mut b = json!({"content":content});
        if let Some(p) = parent {
            b["parent_id"] = json!(p);
        }
        Ok(Comment::from_value(&self.post(&format!("/addComment/{phrase}"), b).await?))
    }
    pub async fn edit_comment(&self, id: i64, content: &str) -> Result<Comment> {
        Ok(Comment::from_value(&self.put(&format!("/updateComment/{id}"), json!({"content":content})).await?))
    }
    pub async fn delete_comment(&self, id: i64) -> Result<Value> {
        self.del(&format!("/deleteComment/{id}")).await
    }
    pub async fn vote_comment(&self, id: i64, value: i64) -> Result<(i64, i64, i64)> {
        let v = self.put(&format!("/voteComment/{id}"), json!({"value":value})).await?;
        Ok((int(&v["upvotes"]).unwrap_or(0), int(&v["downvotes"]).unwrap_or(0), int(&v["my_vote"]).unwrap_or(0)))
    }

    // ---- users / profile ----
    pub async fn me(&self) -> Result<Value> {
        self.get("/me", &[]).await
    }
    pub async fn profile(&self, id: i64) -> Result<Value> {
        self.get(&format!("/profile/{id}"), &[]).await
    }
    /// Every quote credited to an author (what the app's pin picker lists), 500 per page.
    pub async fn author_quotes(&self, author_id: i64) -> Result<Vec<Quote>> {
        let mut out = vec![];
        loop {
            let v = self.get("/getPhrases", &[("limit", "500".into()), ("offset", out.len().to_string()), ("author_id", author_id.to_string())]).await?;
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
        self.post(&format!("/respondAuthorLink/{author_id}"), json!({"accept":accept})).await
    }
    pub async fn users(&self) -> Result<Vec<Value>> {
        Ok(list_of(&self.get("/getUsers", &[]).await?))
    }
    pub async fn set_bio(&self, bio: &str) -> Result<Value> {
        self.put("/me/profile", json!({"bio":bio})).await
    }
    /// Pin a quote to your profile; `None` unpins (the app's "Unpin" sends a null id).
    pub async fn pin(&self, phrase_id: Option<i64>) -> Result<Value> {
        self.put("/me/pin", json!({"phrase_id":phrase_id})).await
    }
    /// Which profile sections are shown and in what order (`PUT /me/profileLayout`).
    pub async fn set_layout(&self, order: &[String], hidden: &[String], hidden_tabs: &[String]) -> Result<Value> {
        self.put("/me/profileLayout", json!({"order":order,"hidden":hidden,"hidden_tabs":hidden_tabs})).await
    }
    pub async fn notif_prefs(&self) -> Result<Value> {
        self.get("/me/notificationPrefs", &[]).await
    }
    /// `categories` maps a category name to on/off.
    pub async fn set_notif_prefs(&self, categories: &serde_json::Map<String, Value>) -> Result<Value> {
        self.put("/me/notificationPrefs", Value::Object(categories.clone())).await
    }
    pub async fn mutes(&self) -> Result<Vec<Value>> {
        Ok(list_of(&self.get("/me/mutes", &[]).await?))
    }
    pub async fn set_mute(&self, author: i64, muted: bool) -> Result<Value> {
        self.put(&format!("/me/mutes/{author}"), json!({"muted":muted})).await
    }
    /// Upload a profile picture (multipart, field `avatar`). Returns the updated profile.
    pub async fn upload_avatar(&self, bytes: Vec<u8>, filename: &str, mime: &str) -> Result<Value> {
        let url = self.api("/me/avatar");
        let mut tried = false;
        loop {
            let token = self.access();
            let part = reqwest::multipart::Part::bytes(bytes.clone())
                .file_name(filename.to_string())
                .mime_str(mime)?;
            let form = reqwest::multipart::Form::new().part("avatar", part);
            let mut rb = self.inner.http.post(&url).multipart(form).timeout(Duration::from_secs(60));
            if let Some(t) = &token {
                rb = rb.bearer_auth(t);
            }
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
        self.request(Method::GET, self.auth("/me/sessions"), &[], None).await
    }
    pub async fn revoke_session(&self, id: i64) -> Result<Value> {
        self.request(Method::DELETE, self.auth(&format!("/sessions/{id}")), &[], None).await
    }
    /// Sign out every other device; returns how many were revoked.
    pub async fn revoke_other_sessions(&self) -> Result<i64> {
        let v = self.request(Method::DELETE, self.auth("/me/sessions"), &[], None).await?;
        Ok(int(&v["revoked"]).unwrap_or(0))
    }

    // ---- notifications / recap / usage ----
    pub async fn notifications(&self, limit: usize, before: Option<i64>) -> Result<(Vec<Notif>, i64)> {
        let mut q = vec![("limit", limit.to_string())];
        if let Some(b) = before {
            q.push(("before", b.to_string()));
        }
        let v = self.get("/notifications", &q).await?;
        Ok((list_of(&v).iter().map(Notif::from_value).collect(), int(&v["unread"]).unwrap_or(0)))
    }
    #[allow(dead_code)]
    pub async fn unread(&self) -> Result<i64> {
        Ok(int(&self.get("/notifications/unread", &[]).await?["unread"]).unwrap_or(0))
    }
    pub async fn mark_read(&self, ids: Option<Vec<i64>>) -> Result<i64> {
        let b = match ids {
            Some(i) => json!({"ids":i}),
            None => json!({"all":true}),
        };
        Ok(int(&self.post("/notifications/read", b).await?["unread"]).unwrap_or(0))
    }
    /// `GET /recap` is only the index (`{featured_year, years}`), not a recap.
    pub async fn recap_index(&self) -> Result<Value> {
        self.get("/recap", &[]).await
    }
    /// `GET /recap/{year}` is the actual recap (`user_id` = someone else's, like the app's profile link).
    pub async fn recap_year(&self, year: i32, user: Option<i64>) -> Result<Value> {
        let q: Vec<(&str, String)> = user.map(|u| vec![("user_id", u.to_string())]).unwrap_or_default();
        self.get(&format!("/recap/{year}"), &q).await
    }
    /// The recap for `year`, or for the featured (else newest) year when none is given.
    pub async fn recap(&self, year: Option<i32>, user: Option<i64>) -> Result<Value> {
        let y = match year {
            Some(y) => y,
            None => crate::recap::Index::from_value(&self.recap_index().await?).default_year().ok_or_else(|| anyhow!("no recap yet — your first one arrives in December"))?,
        };
        self.recap_year(y, user).await
    }
    pub async fn usage(&self, scrolled: u32, opened: &[i64], shared: &[i64], seconds: u64) -> Result<()> {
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

    #[tokio::test]
    async fn avatar_upload_is_multipart_field_avatar_with_bearer() {
        let (url, server) = one_shot(r#"{"id":1,"username":"x","avatar_url":"/avatars/1.png"}"#).await;
        let cfg = Config { api: url, ..Default::default() };
        let c = Client::new(cfg).unwrap();
        *c.inner.tokens.lock().unwrap() = Tokens { access: Some("tok123".into()), refresh: None };
        let v = c.upload_avatar(vec![1, 2, 3, 4], "avatar.png", "image/png").await.unwrap();
        assert_eq!(v["avatar_url"], "/avatars/1.png");
        let req = String::from_utf8_lossy(&server.await.unwrap()).to_string();
        assert!(req.starts_with("POST /me/avatar "), "{req}");
        assert!(req.to_lowercase().contains("authorization: bearer tok123"));
        assert!(req.to_lowercase().contains("content-type: multipart/form-data; boundary="));
        assert!(req.contains(r#"name="avatar"; filename="avatar.png""#), "{req}");
        assert!(req.to_lowercase().contains("content-type: image/png"));
    }
}
