use anyhow::Result;
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub api: String,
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

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Tokens {
    pub access: Option<String>,
    pub refresh: Option<String>,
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
        Self::path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| toml::from_str(&s).ok())
            .unwrap_or_default()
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
    pub fn path() -> Option<PathBuf> {
        dirs().map(|d| d.data_dir().join("tokens.json"))
    }
    pub fn load() -> Self {
        Self::path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }
    pub fn save(&self) -> Result<()> {
        if let Some(p) = Self::path() {
            if let Some(dir) = p.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let data = serde_json::to_vec(self)?;
            #[cfg(unix)]
            {
                use std::io::Write;
                use std::os::unix::fs::OpenOptionsExt;
                let mut f = std::fs::OpenOptions::new()
                    .write(true)
                    .create(true)
                    .truncate(true)
                    .mode(0o600)
                    .open(&p)?;
                f.write_all(&data)?;
            }
            #[cfg(not(unix))]
            std::fs::write(&p, data)?;
        }
        Ok(())
    }
    pub fn clear() {
        if let Some(p) = Self::path() {
            let _ = std::fs::remove_file(p);
        }
    }
}
