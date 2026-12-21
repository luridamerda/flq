//! `flq card` - print a quote like fastfetch prints system info.
//!
//! Hot path = no network: a local queue of pre-fetched quotes (`queue.json`). Each run pops one
//! (and remembers its id so it never repeats), and when the queue runs low a detached
//! `flq card --refill` tops it up in the background with ONE page request.
use crate::api::Client;
use crate::config::Config;
use crate::img::{self, Proto};
use crate::model::*;
use crate::theme::{Theme, sgr_fg};
use crate::util::*;
use anyhow::{Result, bail};
use clap::{Args, ValueEnum};
use image::DynamicImage;
use std::io::{IsTerminal, Write};
use std::path::PathBuf;
use std::time::Duration;
use unicode_width::UnicodeWidthStr;

const SEEN_MAX: usize = 500;
const AVATAR_PX: u32 = 160;

#[derive(Clone, Copy, ValueEnum, PartialEq, Eq, Debug)]
pub enum CardStyle {
    Fetch,
    Box,
    Minimal,
    Plain,
}

#[derive(Args, Clone)]
pub struct CardArgs {
    /// Layout: fetch (image + info), box, minimal, plain
    #[arg(short, long, value_enum, default_value_t = CardStyle::Fetch)]
    pub style: CardStyle,
    /// Don't draw the avatar/logo
    #[arg(long)]
    pub no_image: bool,
    /// Total width (default: terminal width, max 100)
    #[arg(long)]
    pub width: Option<usize>,
    /// Theme: terminal | purple | light | mono
    #[arg(long)]
    pub theme: Option<String>,
    /// A random quote by this author (live request)
    #[arg(long)]
    pub author: Option<String>,
    /// A specific quote (live request)
    #[arg(long)]
    pub id: Option<i64>,
    /// Show the next quote without consuming it
    #[arg(long)]
    pub peek: bool,
    /// How many cards to print
    #[arg(short = 'n', long, default_value_t = 1)]
    pub count: usize,
    /// Print a new card every SECS seconds
    #[arg(long, value_name = "SECS")]
    pub watch: Option<u64>,
    /// Top up the queue now (what the background job runs)
    #[arg(long)]
    pub refill: bool,
    /// Forget the queue and the seen-list
    #[arg(long)]
    pub reset: bool,
    /// Show queue status
    #[arg(long)]
    pub status: bool,
}

// ------------------------------------------------------------------ queue

#[derive(serde::Serialize, serde::Deserialize, Default)]
#[serde(default)]
struct Queue {
    total: Option<usize>,
    locked_total: Option<usize>,
    queue: Vec<Quote>,
    seen: Vec<i64>,
    refilling_since: u64,
}

fn qpath() -> PathBuf {
    Config::data_dir().join("queue.json")
}
fn avatar_path(url: &str) -> PathBuf {
    Config::data_dir().join("avatars").join(format!("{:016x}.png", fnv(url)))
}

/// Run `f` on the queue under an exclusive file lock; the result is written back.
fn with_queue<T>(f: impl FnOnce(&mut Queue) -> T) -> Result<T> {
    use std::io::{Read, Seek, SeekFrom};
    std::fs::create_dir_all(Config::data_dir())?;
    let mut file = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(qpath())?;
    file.lock()?;
    let mut s = String::new();
    file.read_to_string(&mut s)?;
    let mut q: Queue = serde_json::from_str(&s).unwrap_or_default();
    let r = f(&mut q);
    let out = serde_json::to_vec(&q)?;
    file.set_len(0)?;
    file.seek(SeekFrom::Start(0))?;
    file.write_all(&out)?;
    let _ = file.unlock();
    Ok(r)
}

fn spawn_refill() {
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    if let Ok(exe) = std::env::current_exe() {
        let _ = Command::new(exe)
            .args(["card", "--refill"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn();
    }
}

/// Take the next quote from the queue (None if empty). Triggers a background refill when low.
fn pop(cfg: &Config, peek: bool) -> Result<Option<Quote>> {
    let low = (cfg.card_queue / 2).max(1);
    let (quote, refill) = with_queue(|q| {
        let now = unix_now();
        let quote = if peek { q.queue.first().cloned() } else if q.queue.is_empty() { None } else { Some(q.queue.remove(0)) };
        if let (Some(x), false) = (&quote, peek) {
            q.seen.push(x.id);
            if q.seen.len() > SEEN_MAX {
                q.seen.drain(..q.seen.len() - SEEN_MAX);
            }
        }
        let need = !peek && q.queue.len() < low && now.saturating_sub(q.refilling_since) > 45;
        if need {
            q.refilling_since = now;
        }
        (quote, need)
    })?;
    if refill && !cfg!(test) {
        spawn_refill();
    }
    Ok(quote)
}

/// Fetch one random page, keep unseen quotes, top the queue up to `card_queue`.
pub async fn refill(cfg: &Config) -> Result<usize> {
    let client = Client::new(cfg.clone())?;
    let want = cfg.card_queue.max(5);
    let (total, seen, have) = with_queue(|q| (q.total, q.seen.clone(), q.queue.iter().map(|x| x.id).collect::<Vec<_>>()))?;
    let need = want.saturating_sub(have.len());
    let result = async {
        let limit = (want * 4).clamp(20, 500);
        let mut rng = Rng::new();
        let offset = total.map(|t| rng.below(t.saturating_sub(limit) + 1)).unwrap_or(0);
        let (mut page, mut tot, mut locked) = client.page(limit, offset, None).await?;
        // First run: we only just learned the total - re-draw from a random window.
        if total.is_none() && tot.is_some_and(|t| t > limit) {
            let off = rng.below(tot.unwrap() - limit + 1);
            (page, tot, locked) = client.page(limit, off, None).await?;
        }
        let mut cand: Vec<Quote> = page.iter().filter(|x| !seen.contains(&x.id) && !have.contains(&x.id)).cloned().collect();
        let mut reset = false;
        if cand.len() < need.min(3) {
            // Everything in this window was already shown: start a new cycle.
            reset = true;
            cand = page.into_iter().filter(|x| !have.contains(&x.id)).collect();
        }
        rng.shuffle(&mut cand);
        cand.truncate(need);
        // Download + shrink avatars so rendering later is instant.
        let dir = Config::data_dir().join("avatars");
        std::fs::create_dir_all(&dir)?;
        let mut urls: Vec<String> = cand.iter().filter_map(|c| c.authors.first().and_then(|a| a.avatar_url.clone())).collect();
        urls.sort();
        urls.dedup();
        let fetches = urls.into_iter().filter(|u| !avatar_path(u).exists()).map(|u| {
            let c = client.clone();
            async move {
                if let Ok(b) = c.fetch_bytes(&u, 4 << 20).await
                    && let Ok(png) = img::thumbnail_png(&b, AVATAR_PX) {
                        let _ = std::fs::write(avatar_path(&u), png);
                    }
            }
        });
        futures::future::join_all(fetches).await;
        anyhow::Ok((cand, tot, locked, reset))
    }
    .await;
    // Always clear the "refilling" flag, even on failure.
    let (cand, tot, locked, reset) = match result {
        Ok(r) => r,
        Err(e) => {
            let _ = with_queue(|q| q.refilling_since = 0);
            return Err(e);
        }
    };
    let added = with_queue(|q| {
        if reset {
            q.seen.clear();
        }
        let mut n = 0;
        for c in cand {
            if !q.queue.iter().any(|x| x.id == c.id) && !q.seen.contains(&c.id) {
                q.queue.push(c);
                n += 1;
            }
        }
        q.total = tot.or(q.total);
        q.locked_total = locked;
        q.refilling_since = 0;
        n
    })?;
    Ok(added)
}

// ------------------------------------------------------------------ rendering

#[derive(Clone, Copy, PartialEq, Eq)]
enum ImgMode {
    Proto(Proto),
    Glyph,
    Off,
}

struct Ctx {
    width: usize,
    color: bool,
    theme: Theme,
    img: ImgMode,
}

fn term_width() -> usize {
    ratatui::crossterm::terminal::size()
        .map(|(w, _)| w as usize)
        .ok()
        .or_else(|| std::env::var("COLUMNS").ok().and_then(|c| c.parse().ok()))
        .unwrap_or(80)
}

fn img_mode(cfg: &Config, a: &CardArgs, tty: bool) -> ImgMode {
    if a.no_image || !tty || cfg.image == "off" || a.style != CardStyle::Fetch {
        return ImgMode::Off;
    }
    let truecolor = std::env::var("COLORTERM").map(|c| c.contains("truecolor") || c.contains("24bit")).unwrap_or(false);
    match (cfg.image.as_str(), img::detect_proto()) {
        ("glyph", _) => ImgMode::Glyph,
        (_, p) if p != Proto::None => ImgMode::Proto(p),
        _ if truecolor => ImgMode::Glyph,
        _ => ImgMode::Off,
    }
}

impl Ctx {
    fn paint(&self, s: &str, sgr: &str) -> String {
        if self.color && !s.is_empty() { format!("\x1b[{sgr}m{s}\x1b[0m") } else { s.to_string() }
    }
    fn acc(&self, s: &str) -> String {
        self.paint(s, &format!("1;{}", sgr_fg(self.theme.accent)))
    }
    fn dim(&self, s: &str) -> String {
        self.paint(s, &sgr_fg(self.theme.dim))
    }
}

fn pad(s: &str, w: usize) -> String {
    let cur = UnicodeWidthStr::width(strip_ansi(s).as_str());
    format!("{s}{}", " ".repeat(w.saturating_sub(cur)))
}
fn strip_ansi(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\x1b' {
            for n in it.by_ref() {
                if n.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

const LOGO: [&str; 6] = [
    "  ▄████▄  ▄████▄ ",
    "  ██▀▀██  ██▀▀██ ",
    "  ██  ██  ██  ██ ",
    "  ▀█▄▄█▀  ▀█▄▄█▀ ",
    "    ██      ██   ",
    "   ██▀     ██▀   ",
];

fn info_rows(q: &Quote, c: &Ctx, w: usize) -> Vec<String> {
    let mut out = vec![];
    let who = if q.authors.is_empty() { "unknown".to_string() } else { q.author_names() };
    let head = format!("{who}@flq");
    out.push(c.acc(&head));
    out.push(c.dim(&"─".repeat(UnicodeWidthStr::width(head.as_str()).min(w))));
    let qw = w.saturating_sub(2).max(10);
    let flat = q.content.replace('\n', " ");
    let wrapped = textwrap::wrap(&flat, qw);
    let n = wrapped.len();
    for (i, l) in wrapped.iter().enumerate() {
        let open = if i == 0 { c.acc("“") } else { " ".into() };
        let close = if i + 1 == n { c.acc("”") } else { String::new() };
        out.push(format!("{open}{}{close}", c.paint(l, "1")));
    }
    out.push(String::new());
    let mut kv = |k: &str, v: String| out.push(format!("{} {}", c.acc(&pad(k, 8)), v));
    kv("Author", who);
    if let Some(d) = &q.date {
        kv("Date", d.clone());
    }
    if let Some(x) = q.context.as_ref().filter(|x| !x.is_empty()) {
        kv("Context", textwrap::wrap(x, w.saturating_sub(9).max(10)).first().map(|s| s.to_string()).unwrap_or_default());
    }
    kv("Score", format!("{} {}", c.paint(&format!("▲{}", q.up), &sgr_fg(c.theme.up)), c.paint(&format!("▼{}", q.down), &sgr_fg(c.theme.down))));
    kv("Replies", q.comments.to_string());
    if let Some(u) = &q.creator {
        kv("Added by", u.clone());
    }
    kv("Id", format!("#{}", q.id));
    out.push(String::new());
    let sw: Vec<String> = [c.theme.accent, c.theme.accent2, c.theme.up, c.theme.down, c.theme.warn, c.theme.dim]
        .iter()
        .map(|col| c.paint("███", &sgr_fg(*col)))
        .collect();
    out.push(sw.join(" "));
    out
}

fn gradient_logo(c: &Ctx) -> Vec<String> {
    LOGO.iter()
        .enumerate()
        .map(|(i, l)| {
            let col = if i < 3 { c.theme.accent } else { c.theme.accent2 };
            c.paint(l, &format!("1;{}", sgr_fg(col)))
        })
        .collect()
}

fn render_fetch(q: &Quote, avatar: Option<&DynamicImage>, c: &Ctx) -> String {
    let (icols, irows) = (16u32, 8u32);
    let show_img = c.img != ImgMode::Off && c.width >= 60;
    let lw = if show_img { icols as usize + 3 } else { 0 };
    let info = info_rows(q, c, c.width.saturating_sub(lw).max(24));
    let mut out = String::new();
    let rows = if show_img { info.len().max(irows as usize) } else { info.len() };
    // Left column content.
    let mut left: Vec<String> = vec![];
    let mut proto: Option<String> = None;
    if show_img {
        match (c.img, avatar) {
            (ImgMode::Proto(p), Some(im)) => {
                proto = Some(img::proto_seq(p, im, icols, irows));
            }
            (ImgMode::Glyph, Some(im)) => left = img::grid_to_ansi(&img::glyph_grid(im, icols, irows, true)),
            _ => left = gradient_logo(c),
        }
        if proto.is_none() && left.len() < rows {
            let top = (rows - left.len()).min(1);
            for _ in 0..top {
                left.insert(0, String::new());
            }
        }
    }
    if let Some(seq) = &proto {
        // Reserve room (scroll if at the bottom), jump back, draw the image, then the text beside it.
        out.push_str(&"\n".repeat(rows));
        out.push_str(&format!("\x1b[{rows}A\r\x1b7{seq}\x1b8"));
    }
    for i in 0..rows {
        if proto.is_some() {
            if lw > 0 {
                out.push_str(&format!("\x1b[{lw}C"));
            }
        } else if show_img {
            let l = left.get(i).cloned().unwrap_or_default();
            out.push_str(&pad(&l, lw));
        }
        out.push_str(info.get(i).map(|s| s.as_str()).unwrap_or(""));
        out.push('\n');
    }
    out
}

fn render_box(q: &Quote, c: &Ctx) -> String {
    let w = c.width.clamp(30, 76);
    let inner = w - 4;
    let who = q.author_names();
    let mut lines: Vec<String> = textwrap::wrap(&q.content.replace('\n', " "), inner).iter().map(|l| c.paint(l, "1")).collect();
    lines.push(String::new());
    let foot = format!(" - {}{}", if who.is_empty() { "unknown".into() } else { who }, q.date.as_ref().map(|d| format!(" · {d}")).unwrap_or_default());
    let fw = UnicodeWidthStr::width(foot.as_str());
    lines.push(format!("{}{}", " ".repeat(inner.saturating_sub(fw)), c.acc(&foot)));
    let b = |s: &str| c.paint(s, &sgr_fg(c.theme.border));
    let meta = format!(" ▲{} ▼{} · {} replies · #{} ", q.up, q.down, q.comments, q.id);
    let mw = UnicodeWidthStr::width(meta.as_str());
    let mut out = format!("{}\n", b(&format!("╭{}╮", "─".repeat(w - 2))));
    for l in lines {
        out.push_str(&format!("{} {} {}\n", b("│"), pad(&l, inner), b("│")));
    }
    out.push_str(&format!("{}{}{}\n", b("╰─"), c.dim(&meta), b(&format!("{}╯", "─".repeat((w - 3).saturating_sub(mw))))));
    out
}

fn render_minimal(q: &Quote, c: &Ctx) -> String {
    let w = c.width.clamp(20, 90);
    let who = q.author_names();
    let mut out = String::new();
    let flat = q.content.replace('\n', " ");
    let wrapped = textwrap::wrap(&flat, w.saturating_sub(2));
    let n = wrapped.len();
    for (i, l) in wrapped.iter().enumerate() {
        out.push_str(&format!("{}{}{}\n", if i == 0 { c.acc("“") } else { " ".into() }, c.paint(l, "1"), if i + 1 == n { c.acc("”") } else { String::new() }));
    }
    out.push_str(&format!("  {}{}\n", c.acc(&format!(" - {who}")), c.dim(&q.date.as_ref().map(|d| format!(", {d}")).unwrap_or_default())));
    out
}

fn load_avatar(q: &Quote) -> Option<DynamicImage> {
    let url = q.authors.iter().find_map(|a| a.avatar_url.clone())?;
    image::open(avatar_path(&url)).ok()
}

fn render(q: &Quote, c: &Ctx) -> String {
    match c.img_style() {
        CardStyle::Fetch => {
            let av = if c.img == ImgMode::Off { None } else { load_avatar(q) };
            render_fetch(q, av.as_ref(), c)
        }
        CardStyle::Box => render_box(q, c),
        CardStyle::Minimal | CardStyle::Plain => render_minimal(q, c),
    }
}
impl Ctx {
    fn img_style(&self) -> CardStyle {
        STYLE.with(|s| s.get())
    }
}
thread_local! { static STYLE: std::cell::Cell<CardStyle> = const { std::cell::Cell::new(CardStyle::Fetch) }; }

fn offline_card(c: &Ctx, why: &str) -> String {
    let q = Quote {
        content: format!("No quote available ({why}). Run `flq card --refill` when online."),
        authors: vec![AuthorRef { name: "flq".into(), ..Default::default() }],
        ..Default::default()
    };
    render(&q, c)
}

// ------------------------------------------------------------------ entry point

pub async fn run(cfg: Config, a: CardArgs, json: bool) -> Result<()> {
    if a.reset {
        let _ = std::fs::remove_file(qpath());
        println!("queue cleared");
        return Ok(());
    }
    if a.refill {
        let n = refill(&cfg).await?;
        println!("queue refilled (+{n})");
        return Ok(());
    }
    if a.status {
        let (len, seen, total, locked) = with_queue(|q| (q.queue.len(), q.seen.len(), q.total, q.locked_total))?;
        println!("queue: {len}/{} · seen: {seen} · total: {} {}", cfg.card_queue, total.map(|t| t.to_string()).unwrap_or("?".into()), locked.map(|l| format!("(preview only, {l} total - log in)")).unwrap_or_default());
        return Ok(());
    }
    let tty = std::io::stdout().is_terminal();
    let color = tty && std::env::var_os("NO_COLOR").is_none() && a.style != CardStyle::Plain;
    let theme = Theme::by_name(a.theme.as_deref().unwrap_or(&cfg.theme));
    let ctx = Ctx { width: a.width.unwrap_or_else(term_width).clamp(20, 100), color, theme, img: img_mode(&cfg, &a, tty) };
    STYLE.with(|s| s.set(a.style));
    let mut first = true;
    loop {
        if a.watch.is_some() && tty {
            print!("\x1b[2J\x1b[H");
        }
        for i in 0..a.count.max(1) {
            if i > 0 {
                println!();
            }
            let (quote, note) = next_quote(&cfg, &a).await;
            if json {
                match &quote {
                    Some(q) => println!("{}", serde_json::to_string_pretty(q)?),
                    None => println!("null"),
                }
            } else {
                match quote {
                    Some(q) => print!("{}", render(&q, &ctx)),
                    None => print!("{}", offline_card(&ctx, &note)),
                }
                if first && !note.is_empty() && tty && std::env::var_os("FLQ_QUIET").is_none() {
                    eprintln!("{}", ctx.dim(&format!("note: {note}")));
                }
            }
            first = false;
        }
        std::io::stdout().flush().ok();
        match a.watch {
            Some(s) => tokio::time::sleep(Duration::from_secs(s.max(1))).await,
            None => break,
        }
    }
    Ok(())
}

/// Returns the quote plus a short note when something is off (offline, preview only, …).
async fn next_quote(cfg: &Config, a: &CardArgs) -> (Option<Quote>, String) {
    if a.id.is_some() || a.author.is_some() {
        return match live(cfg, a).await {
            Ok(q) => (Some(q), String::new()),
            Err(e) => (None, format!("{e}")),
        };
    }
    match pop(cfg, a.peek) {
        Ok(Some(q)) => (Some(q), String::new()),
        Ok(None) => {
            // Cold start: one live request with a short timeout, and start filling the queue.
            let seen = with_queue(|q| {
                let now = unix_now();
                let spawn = now.saturating_sub(q.refilling_since) > 45;
                if spawn {
                    q.refilling_since = now;
                }
                (q.seen.iter().rev().take(60).cloned().collect::<Vec<_>>(), spawn)
            })
            .unwrap_or_default();
            if seen.1 {
                spawn_refill();
            }
            match tokio::time::timeout(Duration::from_millis(1500), async {
                let c = Client::new(cfg.clone())?;
                c.random(&seen.0).await
            })
            .await
            {
                Ok(Ok(q)) => {
                    let _ = with_queue(|qq| qq.seen.push(q.id));
                    (Some(q), String::new())
                }
                Ok(Err(e)) => (None, format!("{e}")),
                Err(_) => (None, "timed out".into()),
            }
        }
        Err(e) => (None, format!("queue error: {e}")),
    }
}

async fn live(cfg: &Config, a: &CardArgs) -> Result<Quote> {
    let c = Client::new(cfg.clone())?;
    if let Some(id) = a.id {
        return c.quote(id).await;
    }
    let name = a.author.clone().unwrap_or_default().to_lowercase();
    let authors = c.authors().await?;
    let Some(au) = authors.iter().find(|x| x.name.to_lowercase() == name || x.aliases.iter().any(|y| y.to_lowercase() == name)) else {
        bail!("no such author: {name}");
    };
    let (mut page, _, _) = c.page(500, 0, Some(au.id)).await?;
    if page.is_empty() {
        bail!("{} has no quotes", au.name);
    }
    let i = Rng::new().below(page.len());
    Ok(page.swap_remove(i))
}

// ------------------------------------------------------------------ standalone image (avatar show)

pub fn print_image(im: &DynamicImage, cols: u32, rows: u32, cfg: &Config) {
    let tty = std::io::stdout().is_terminal();
    let proto = if cfg.image == "glyph" || !tty { Proto::None } else { img::detect_proto() };
    match proto {
        Proto::None => {
            for l in img::grid_to_ansi(&img::glyph_grid(im, cols, rows, true)) {
                println!("{l}");
            }
        }
        p => {
            let seq = img::proto_seq(p, im, cols, rows);
            print!("{}\x1b[{rows}A\r\x1b7{seq}\x1b8{}", "\n".repeat(rows as usize), "\n".repeat(rows as usize));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn q(id: i64) -> Quote {
        Quote { id, content: "Ciao a tutti, questa è una citazione abbastanza lunga da andare a capo nel terminale".into(), authors: vec![AuthorRef { name: "Cavo".into(), ..Default::default() }], date: Some("2026-01-01".into()), up: 3, comments: 2, ..Default::default() }
    }
    fn ctx(w: usize, color: bool) -> Ctx {
        Ctx { width: w, color, theme: Theme::by_name("purple"), img: ImgMode::Glyph }
    }
    #[test]
    fn styles_render_and_fit() {
        for st in [CardStyle::Fetch, CardStyle::Box, CardStyle::Minimal, CardStyle::Plain] {
            STYLE.with(|s| s.set(st));
            for w in [40usize, 80, 100] {
                let out = render(&q(1), &ctx(w, false));
                assert!(out.contains("Cavo"), "{st:?}");
                for l in out.lines() {
                    assert!(UnicodeWidthStr::width(l) <= w.clamp(20, 100) + 1, "{st:?} w={w}: {l:?}");
                }
            }
        }
    }
    #[test]
    fn color_off_has_no_escapes() {
        STYLE.with(|s| s.set(CardStyle::Box));
        assert!(!render(&q(1), &ctx(80, false)).contains('\x1b'));
        assert!(render(&q(1), &ctx(80, true)).contains('\x1b'));
    }
    #[test]
    fn queue_pops_fifo_never_repeats_and_persists() {
        let dir = std::env::temp_dir().join(format!("flq-queue-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // SAFETY: only this test touches FLQ_DATA_DIR.
        unsafe { std::env::set_var("FLQ_DATA_DIR", &dir) };
        let cfg = Config { card_queue: 4, ..Default::default() };
        assert!(pop(&cfg, false).unwrap().is_none(), "empty queue → None (caller falls back to live)");
        with_queue(|qu| qu.queue = (1..=5).map(q).collect()).unwrap();
        assert_eq!(pop(&cfg, true).unwrap().unwrap().id, 1, "peek doesn't consume");
        let got: Vec<i64> = (0..5).map(|_| pop(&cfg, false).unwrap().unwrap().id).collect();
        assert_eq!(got, vec![1, 2, 3, 4, 5]);
        assert!(pop(&cfg, false).unwrap().is_none());
        let (seen, left) = with_queue(|qu| (qu.seen.clone(), qu.queue.len())).unwrap();
        assert_eq!((seen, left), (vec![1, 2, 3, 4, 5], 0), "ids are remembered so they are never shown twice");
        // seen list is bounded
        with_queue(|qu| qu.seen = (0..SEEN_MAX as i64 + 50).collect()).unwrap();
        with_queue(|qu| qu.queue = vec![q(9_999)]).unwrap();
        pop(&cfg, false).unwrap();
        assert_eq!(with_queue(|qu| qu.seen.len()).unwrap(), SEEN_MAX);
        let _ = std::fs::remove_dir_all(dir);
    }
}
