use anyhow::Result;
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// App API base (`/api` under the quotes host); dev mode uses `{api}/v1`.
    pub api: String,
    /// Separate accounts server for `/auth/*` (login, refresh, sessions).
    pub auth: String,
    pub site: String,
    /// Report usage (scrolled/opened/seconds) to /me/usage like the official apps.
    pub telemetry: bool,
    /// Theme name: terminal | purple | light | mono
    pub theme: String,
    /// Image mode: auto | glyph | off
    pub image: String,
    /// Number of quotes kept ready for `flq card`.
    pub card_queue: usize,
    /// First-run tour finished.
    pub tour_done: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            api: "https://quotes.fiatlinux.it/api".into(),
            auth: "https://accounts.fiatlinux.it/auth".into(),
            site: "https://quotes.fiatlinux.it".into(),
            telemetry: true,
            theme: "terminal".into(),
            image: "auto".into(),
            card_queue: 30,
            tour_done: false,
        }
    }
}

impl Config {
    /// Base for the developer API, which is `/api/v1` under `api`. Strips any `/v1` the
    /// user already wrote so an old-style `/api/v1` base keeps working.
    pub fn api_v1(&self) -> String {
        let base = self.api.trim_end_matches('/').trim_end_matches("/v1");
        format!("{base}/v1")
    }
    /// Config files written by flq ≤ 0.2 pin `api` to `/api/v1` (a 0.3.0-only shape).
    /// Trim it back to the app API base; app mode adds `/v1` when needed.
    pub fn migrate(&mut self) {
        if let Some(stripped) = self.api.trim_end_matches('/').strip_suffix("/v1") {
            self.api = stripped.to_string();
        }
    }
}

/// Two credential shapes fit here. App mode saves `access_token` + `refresh_token` after
/// `flq login`; dev mode saves `api_key` after `flq key`. `FLQ_API_KEY` in the environment
/// wins over both and forces dev mode. Mode selection is "whatever the file holds", so no
/// user-visible knob in config.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Tokens {
    #[serde(alias = "access")]
    pub access_token: Option<String>,
    #[serde(alias = "refresh")]
    pub refresh_token: Option<String>,
    /// Access-token expiry (seconds since epoch); None means "don't preempt".
    pub expires_at: Option<i64>,
    pub api_key: Option<String>,
}
// Never print tokens by accident (`{:?}` in a log or panic).
impl std::fmt::Debug for Tokens {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tokens")
            .field("access_token", &self.access_token.as_ref().map(|_| "<redacted>"))
            .field("refresh_token", &self.refresh_token.as_ref().map(|_| "<redacted>"))
            .field("expires_at", &self.expires_at)
            .field("api_key", &self.api_key.as_ref().map(|_| "<redacted>"))
            .finish()
    }
}

/// Which API the Client is talking to for this process. Chosen once in `Client::new`
/// from whichever credentials `Tokens::load` returned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// App API (`/api/*`) with `Authorization: Bearer <access>` and `X-Client-*` headers.
    App,
    /// Developer API (`/api/v1/*`) with `X-API-Key`.
    Dev,
}
impl Tokens {
    pub fn mode(&self) -> Option<Mode> {
        if self.api_key.as_deref().is_some_and(|s| !s.trim().is_empty()) {
            Some(Mode::Dev)
        } else if self.access_token.as_deref().is_some_and(|s| !s.trim().is_empty()) {
            Some(Mode::App)
        } else {
            None
        }
    }
}

fn dirs() -> Option<ProjectDirs> {
    ProjectDirs::from("it", "fiatlinux", "flq")
}

impl Config {
    pub fn path() -> Option<PathBuf> {
        #[cfg(test)]
        // Tests exercise actions that call save() (theme cycling, finishing the tour).
        // Never let those overwrite the user's real config.
        return Some(std::env::temp_dir().join(format!("flq-test-{}.toml", std::process::id())));
        #[cfg(not(test))]
        return dirs().map(|d| d.config_dir().join("config.toml"));
    }
    pub fn load() -> Self {
        let mut c: Self = Self::path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| toml::from_str(&s).ok())
            .unwrap_or_default();
        c.migrate();
        c
    }
    pub fn save(&self) -> Result<()> {
        if let Some(p) = Self::path() {
            if let Some(dir) = p.parent() {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(p, toml::to_string_pretty(self)?)?;
        }
        Ok(())
    }
    pub fn data_dir() -> PathBuf {
        if let Some(d) = std::env::var_os("FLQ_DATA_DIR") {
            return d.into();
        }
        dirs().map(|d| d.data_dir().to_path_buf()).unwrap_or_else(|| PathBuf::from("."))
    }
    pub fn cache_dir() -> PathBuf {
        dirs().map(|d| d.cache_dir().to_path_buf()).unwrap_or_else(|| std::env::temp_dir().join("flq"))
    }
}

impl Tokens {
    pub fn path() -> PathBuf {
        Config::data_dir().join("tokens.json")
    }
    pub fn load() -> Self {
        std::fs::read_to_string(Self::path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }
    /// `FLQ_API_KEY` wins and always means dev mode; otherwise read whatever the file holds.
    pub fn resolve() -> Self {
        if let Ok(k) = std::env::var("FLQ_API_KEY") {
            let k = k.trim();
            if !k.is_empty() {
                return Tokens { api_key: Some(k.to_string()), ..Default::default() };
            }
        }
        Self::load()
    }
    pub fn save(&self) -> Result<()> {
        let p = Self::path();
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let data = serde_json::to_vec(self)?;
        #[cfg(unix)]
        {
            use std::io::Write;
            use std::os::unix::fs::OpenOptionsExt;
            let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&p)?;
            f.write_all(&data)?;
        }
        #[cfg(not(unix))]
        std::fs::write(&p, data)?;
        Ok(())
    }
    pub fn clear() {
        let _ = std::fs::remove_file(Self::path());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_accept_old_access_refresh_aliases() {
        let t: Tokens = serde_json::from_str(r#"{"access":"a.b.c","refresh":"r"}"#).unwrap();
        assert_eq!(t.access_token.as_deref(), Some("a.b.c"));
        assert_eq!(t.refresh_token.as_deref(), Some("r"));
        assert_eq!(t.mode(), Some(Mode::App));
    }
    #[test]
    fn api_key_in_file_wins_mode() {
        let t: Tokens = serde_json::from_str(r#"{"api_key":"k","access":"a"}"#).unwrap();
        assert_eq!(t.mode(), Some(Mode::Dev));
    }
    #[test]
    fn debug_redacts_every_secret() {
        let t: Tokens = serde_json::from_str(r#"{"access":"secretA","refresh":"secretR","api_key":"K"}"#).unwrap();
        let s = format!("{t:?}");
        assert!(!s.contains("secretA") && !s.contains("secretR") && !s.contains("K"), "{s}");
    }
    #[test]
    fn config_with_v1_base_is_trimmed_back_to_api() {
        let mut c: Config = toml::from_str(r#"api = "https://quotes.fiatlinux.it/api/v1""#).unwrap();
        c.migrate();
        assert_eq!(c.api, "https://quotes.fiatlinux.it/api");
        assert_eq!(c.api_v1(), "https://quotes.fiatlinux.it/api/v1");
    }
    #[test]
    fn api_v1_adds_v1_once() {
        let c = Config { api: "https://quotes.fiatlinux.it/api".into(), ..Default::default() };
        assert_eq!(c.api_v1(), "https://quotes.fiatlinux.it/api/v1");
    }
}
