use super::keys::{self, Act, Ctx};
use crate::api::Client;
use crate::config::Config;
use crate::img::{self, Prepared};
use crate::model::*;
use crate::theme::Theme;
use crate::util::*;
use image::DynamicImage;
use ratatui::{crossterm::event::{KeyCode, KeyEvent}, layout::Rect, text::Line, widgets::ListState};
use ratatui_image::{
    FontSize,
    picker::{Picker, ProtocolType},
    protocol::{StatefulProtocol, StatefulProtocolType, sixel::Sixel},
};
use serde_json::Value;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use tokio::sync::mpsc::UnboundedSender;

pub type Votes = (i64, i64, i64);

pub enum Msg {
    Page(Vec<Quote>),
    QuotesDone(Result<(usize, Option<usize>), String>),
    Authors(Vec<Author>),
    Me(Value),
    Notifs(Vec<Notif>, i64),
    Unread(i64),
    Comments(i64, Vec<Comment>),
    Voted { id: i64, res: Result<Votes, String>, prev: Votes },
    CVoted { phrase: i64, id: i64, res: Result<Votes, String> },
    Quote(Quote),
    Recap(Result<Box<RecapLoaded>, String>),
    Ok(String),
    Err(String),
    Reload,
    ReloadComments(i64),
    Avatar(String, Option<DynamicImage>),
    Prepared(Result<Box<Prepared>, String>),
    ReloadMe(String),
    RecapIndex(crate::recap::Index),
    Profile(Value, bool),
    PinList(Vec<Quote>),
    Prefs(Value),
    Sessions(Value),
}

pub struct RecapLoaded {
    pub index: Option<crate::recap::Index>,
    pub recap: crate::recap::Recap,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RecapMode {
    Stories,
    Overview,
}
pub enum RecapLoad {
    Idle,
    Loading,
    Failed(String),
}
/// Everything the Recap tab needs: what the server has, the built slides and where we are in them.
pub struct RecapState {
    pub index: Option<crate::recap::Index>,
    pub year: Option<i32>,
    pub data: Option<crate::recap::Recap>,
    pub slides: Vec<crate::recap::Slide>,
    pub idx: usize,
    pub mode: RecapMode,
    pub auto: bool,
    /// When the current slide appeared (drives auto-play and its progress bar).
    pub since: Instant,
    pub load: RecapLoad,
}
/// The app advances a story every 7 seconds.
pub const SLIDE_SECS: f32 = 7.0;
impl RecapState {
    fn new() -> Self {
        RecapState { index: None, year: None, data: None, slides: vec![], idx: 0, mode: RecapMode::Stories, auto: false, since: Instant::now(), load: RecapLoad::Idle }
    }
    pub fn goto(&mut self, i: usize) {
        let i = i.min(self.slides.len().saturating_sub(1));
        if i != self.idx {
            self.idx = i;
        }
        self.since = Instant::now();
    }
    /// Seconds of the current slide already shown (0..=SLIDE_SECS), for the progress bar.
    pub fn progress(&self) -> f32 {
        (self.since.elapsed().as_secs_f32() / SLIDE_SECS).clamp(0.0, 1.0)
    }
}

pub struct Item {
    pub q: Quote,
    pub hay: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    Newest,
    Oldest,
    Score,
    Replies,
}
impl Sort {
    pub fn name(self) -> &'static str {
        match self {
            Sort::Newest => "newest",
            Sort::Oldest => "oldest",
            Sort::Score => "top score",
            Sort::Replies => "most replies",
        }
    }
    fn next(self) -> Sort {
        match self {
            Sort::Newest => Sort::Oldest,
            Sort::Oldest => Sort::Score,
            Sort::Score => Sort::Replies,
            Sort::Replies => Sort::Newest,
        }
    }
}
#[derive(Clone, PartialEq, Eq)]
pub enum Filt {
    None,
    Mine,
    NotVoted,
    Replied,
    Hidden,
    Author(String),
    Creator(String),
}
impl Filt {
    pub fn name(&self) -> String {
        match self {
            Filt::None => "all".into(),
            Filt::Mine => "mine".into(),
            Filt::NotVoted => "not voted".into(),
            Filt::Replied => "with replies".into(),
            Filt::Hidden => "hidden".into(),
            Filt::Author(a) => format!("by {a}"),
            Filt::Creator(a) => format!("added by {a}"),
        }
    }
}

#[derive(Clone)]
pub enum Prompt {
    Search,
    QuoteText,
    QuoteAuthors(String),
    EditQuote(i64),
    Comment(i64, Option<i64>),
    EditComment(i64, i64),
    ConfirmDelete(i64),
    ConfirmDeleteComment(i64, i64),
    ConfirmRemoveAvatar,
    ConfirmSignOutOthers,
    Bio,
    AvatarPath,
    LoginUser,
    LoginPass(String),
}

pub enum Modal {
    Palette { input: String, sel: usize },
    Help(super::help::HelpState),
    Tour(u8),
    Avatar(Box<Prepared>),
    Layout(LayoutEdit),
    Prefs(PrefsEdit),
    Sessions(SessionsView),
    Pin(Box<PinPicker>),
}

/// Section editor: all sections in order with their visibility, then the three quote tabs.
pub struct LayoutEdit {
    pub rows: Vec<(&'static str, bool)>,
    pub tabs: Vec<(&'static str, bool)>,
    pub sel: usize,
}
/// The app's "Pin a quote" page: your quotes, searchable (when > 5) and sortable.
pub struct PinPicker {
    pub all: Option<Vec<Quote>>,
    pub pinned: Option<Quote>,
    pub query: String,
    pub searching: bool,
    pub sort: usize,
    pub sel: usize,
}
impl PinPicker {
    pub fn list(&self) -> Vec<usize> {
        crate::profile::pick_list(self.all.as_deref().unwrap_or(&[]), self.pinned.as_ref().map(|q| q.id), &self.query, self.sort)
    }
}
pub struct PrefsEdit {
    pub items: Vec<(String, bool)>,
    pub push: bool,
    pub sel: usize,
}
pub struct SessionsView {
    pub list: Option<Vec<crate::profile::Session>>,
    pub sel: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImgKind {
    Protocol,
    Glyph,
    Off,
}

/// Where a graphics protocol comes from. Normally the stdio probe (`Picker`) decides, but it
/// deliberately blacklists sixel/iTerm2 on Konsole (KDE bugs #529857 and #529742), reporting
/// Halfblocks even where sixel demonstrably works (e.g. with `lsix`). When the environment says
/// the terminal speaks sixel, force the protocol instead of dropping back to glyphs.
#[derive(Clone, Debug)]
pub enum ProtoSource {
    Picker(Picker),
    ForcedSixel { font: FontSize },
}
impl ProtoSource {
    pub fn new_protocol(&self, image: DynamicImage) -> StatefulProtocol {
        match self {
            Self::Picker(p) => p.new_resize_protocol(image),
            Self::ForcedSixel { font } => StatefulProtocol::new(
                image,
                *font,
                None,
                StatefulProtocolType::Sixel(Sixel::default()),
            ),
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Picker(p) => match p.protocol_type() {
                ProtocolType::Kitty => "kitty",
                ProtocolType::Iterm2 => "iTerm2",
                ProtocolType::Sixel => "sixel",
                ProtocolType::Halfblocks => "halfblocks",
            },
            Self::ForcedSixel { .. } => "sixel",
        }
    }
}

pub enum Av {
    Loading,
    Failed,
    Ready(DynamicImage),
}
pub struct Imgs {
    pub kind: ImgKind,
    pub source: Option<ProtoSource>,
    pub av: HashMap<String, Av>,
    pub protos: HashMap<String, StatefulProtocol>,
    pub glyph: HashMap<(String, u16, u16), Vec<Line<'static>>>,
}

#[derive(Default)]
pub struct Rects {
    pub tabs: Vec<(Rect, usize)>,
    pub list: Rect,
    pub detail: Rect,
}

pub struct Toast {
    pub text: String,
    pub err: bool,
    pub at: Instant,
}

pub const TABS: [&str; 5] = ["Quotes", "Authors", "Notifications", "Profile", "Recap"];

pub struct App {
    pub client: Client,
    pub cfg: Config,
    pub tx: UnboundedSender<Msg>,
    pub theme: Theme,
    pub tab: usize,
    pub prompt: Option<(Prompt, String)>,
    pub modal: Option<Modal>,
    pub leader: bool,
    pub quit: bool,
    pub toast: Option<Toast>,
    pub redraw_all: bool,
    pub zoom: bool,
    pub narrow: bool,
    pub rects: Rects,
    pub imgs: Imgs,

    pub items: Vec<Item>,
    pub view: Vec<usize>,
    pub query: String,
    pub saved_query: String,
    pub sort: Sort,
    pub filt: Filt,
    pub qs: ListState,
    pub loading: bool,
    pub locked_total: Option<usize>,
    pub comments: HashMap<i64, Vec<Comment>>,
    pub csel: Option<usize>,
    pub reveal: bool,
    pub dscroll: u16,
    /// False until the user navigates; while false, streaming pages keep the list pinned to the top.
    pub user_moved: bool,

    pub authors: Vec<Author>,
    pub asel: ListState,
    pub notifs: Vec<Notif>,
    pub nsel: ListState,
    pub unread: i64,
    pub me: Option<Value>,
    pub recap: RecapState,
    /// Someone else's profile (opened with `w` on a quote); `None` = your own.
    pub viewing: Option<Value>,
    pub ptab: usize,
    /// Selected chip in "Often quoted with".
    pub pchip: usize,
    /// The opened profile's author is in your mute list.
    pub viewing_muted: bool,
    pub pscroll: u16,

    pub scrolled: u32,
    pub opened: Vec<i64>,
    pub since_flush: Instant,
    pub rng: Rng,
    pub started: Instant,
}

pub fn spawn_msg<F>(tx: &UnboundedSender<Msg>, f: F)
where
    F: std::future::Future<Output = Msg> + Send + 'static,
{
    let tx = tx.clone();
    tokio::spawn(async move {
        let _ = tx.send(f.await);
    });
}
pub fn es(e: anyhow::Error) -> String {
    format!("{e:#}")
}

impl App {
    pub fn new(client: Client, tx: UnboundedSender<Msg>, source: Option<ProtoSource>, kind: ImgKind) -> Self {
        let cfg = client.config().clone();
        App {
            theme: Theme::by_name(&cfg.theme),
            client,
            cfg,
            tx,
            tab: 0,
            prompt: None,
            modal: None,
            leader: false,
            quit: false,
            toast: None,
            redraw_all: false,
            zoom: false,
            narrow: false,
            rects: Rects::default(),
            imgs: Imgs { kind, source, av: HashMap::new(), protos: HashMap::new(), glyph: HashMap::new() },
            items: vec![],
            view: vec![],
            query: String::new(),
            saved_query: String::new(),
            sort: Sort::Newest,
            filt: Filt::None,
            qs: ListState::default(),
            loading: true,
            locked_total: None,
            comments: HashMap::new(),
            csel: None,
            reveal: false,
            dscroll: 0,
            user_moved: false,
            authors: vec![],
            asel: ListState::default(),
            notifs: vec![],
            nsel: ListState::default(),
            unread: 0,
            me: None,
            recap: RecapState::new(),
            viewing: None,
            ptab: 0,
            pchip: 0,
            viewing_muted: false,
            pscroll: 0,
            scrolled: 0,
            opened: vec![],
            since_flush: Instant::now(),
            rng: Rng::new(),
            started: Instant::now(),
        }
    }

    pub fn toast(&mut self, s: impl Into<String>) {
        self.toast = Some(Toast { text: s.into(), err: false, at: Instant::now() });
    }
    pub fn toast_err(&mut self, s: impl Into<String>) {
        self.toast = Some(Toast { text: s.into(), err: true, at: Instant::now() });
    }
    pub fn tick(&mut self) -> bool {
        let mut dirty = self.loading;
        if let Some(t) = &self.toast
            && t.at.elapsed() > Duration::from_millis(if t.err { 6000 } else { 3500 }) {
                self.toast = None;
                dirty = true;
            }
        if self.recap.auto && self.tab == 4 && self.recap.mode == RecapMode::Stories && !self.recap.slides.is_empty() {
            dirty = true; // the progress segment fills smoothly
            if self.recap.progress() >= 1.0 {
                self.recap_next();
            }
        }
        if self.since_flush.elapsed() >= Duration::from_secs(60) {
            let _ = self.flush_usage();
        }
        dirty
    }
    pub fn ctx(&self) -> Ctx {
        keys::ctx_of_tab(self.tab)
    }
    pub fn my_name(&self) -> Option<String> {
        self.me.as_ref().and_then(|m| text(&m["username"]))
    }
    pub fn my_id(&self) -> Option<i64> {
        self.me.as_ref().and_then(|m| int(&m["id"]))
    }
    pub fn my_avatar(&self) -> Option<String> {
        self.me.as_ref().and_then(|m| abs_url(&m["avatar_url"]))
    }

    // ---------- loading ----------
    pub fn load_all(&mut self) {
        self.loading = true;
        self.user_moved = false;
        self.items.clear();
        self.view.clear();
        let c = self.client.clone();
        let tx = self.tx.clone();
        tokio::spawn(async move {
            let tx2 = tx.clone();
            let r = c.all_quotes(None, move |p| { let _ = tx2.send(Msg::Page(p)); }).await;
            let _ = tx.send(Msg::QuotesDone(r.map_err(es)));
        });
        let c = self.client.clone();
        spawn_msg(&self.tx, async move {
            match c.authors().await {
                Ok(a) => Msg::Authors(a),
                Err(e) => Msg::Err(format!("authors: {}", es(e))),
            }
        });
        if self.client.logged_in() {
            self.load_me();
            self.load_notifs();
        }
    }
    pub fn load_me(&self) {
        if self.recap.index.is_none() && self.client.logged_in() {
            let c = self.client.clone();
            spawn_msg(&self.tx, async move {
                match c.recap_index().await {
                    Ok(v) => Msg::RecapIndex(crate::recap::Index::from_value(&v)),
                    Err(e) => Msg::Err(es(e)),
                }
            });
        }
        let c = self.client.clone();
        spawn_msg(&self.tx, async move {
            // `/me` has only the account; pinned quote, stats and layout live in `/profile/{id}`.
            match c.me().await {
                Ok(mut v) => {
                    if let Some(id) = int(&v["id"])
                        && let Ok(p) = c.profile(id).await
                        && let (Some(dst), Some(src)) = (v.as_object_mut(), p.as_object())
                    {
                        for (k, x) in src {
                            dst.entry(k.clone()).or_insert_with(|| x.clone());
                        }
                    }
                    Msg::Me(v)
                }
                Err(e) => Msg::Err(es(e)),
            }
        });
    }
    pub fn sessions_loading(&self) -> SessionsView {
        SessionsView { list: None, sel: 0 }
    }
    pub fn load_sessions(&self) {
        let c = self.client.clone();
        spawn_msg(&self.tx, async move {
            match c.sessions().await {
                Ok(v) => Msg::Sessions(v),
                Err(e) => Msg::Err(es(e)),
            }
        });
    }
    /// The layout of the profile being shown (yours or the one you opened).
    pub fn profile_layout(&self) -> crate::profile::Layout {
        let v = self.viewing.as_ref().or(self.me.as_ref());
        crate::profile::Layout::from_value(v.map(|v| &v["layout"]).unwrap_or(&Value::Null))
    }
    pub fn save_layout(&self, e: &LayoutEdit) {
        let order: Vec<String> = e.rows.iter().map(|r| r.0.to_string()).collect();
        let hidden: Vec<String> = e.rows.iter().filter(|r| !r.1).map(|r| r.0.to_string()).collect();
        let hidden_tabs: Vec<String> = e.tabs.iter().filter(|t| !t.1).map(|t| t.0.to_string()).collect();
        let c = self.client.clone();
        spawn_msg(&self.tx, async move {
            match c.set_layout(&order, &hidden, &hidden_tabs).await {
                Ok(_) => Msg::ReloadMe("profile layout saved".into()),
                Err(e) => Msg::Err(es(e)),
            }
        });
    }
    pub fn save_prefs(&self, e: &PrefsEdit) {
        let cats: serde_json::Map<String, Value> = e.items.iter().map(|(k, v)| (k.clone(), Value::Bool(*v))).collect();
        let c = self.client.clone();
        spawn_msg(&self.tx, async move {
            match c.set_notif_prefs(&cats).await {
                Ok(_) => Msg::Ok("notification settings saved".into()),
                Err(e) => Msg::Err(es(e)),
            }
        });
    }
    pub fn revoke_session(&self, id: i64) {
        let c = self.client.clone();
        spawn_msg(&self.tx, async move {
            match c.revoke_session(id).await {
                Ok(_) => match c.sessions().await {
                    Ok(v) => Msg::Sessions(v),
                    Err(e) => Msg::Err(es(e)),
                },
                Err(e) => Msg::Err(es(e)),
            }
        });
    }
    pub fn open_profile(&self, uid: i64) {
        let c = self.client.clone();
        spawn_msg(&self.tx, async move {
            match c.profile(uid).await {
                Ok(v) => {
                    let aid = int(&v["author"]["id"]);
                    let muted = match (aid, c.mutes().await) {
                        (Some(a), Ok(m)) => m.iter().any(|x| int(&x["id"]) == Some(a) || int(&x["author_id"]) == Some(a)),
                        _ => false,
                    };
                    Msg::Profile(v, muted)
                }
                Err(e) => Msg::Err(es(e)),
            }
        });
    }
    /// The profile being shown (yours, or the one you opened).
    pub fn shown_profile(&self) -> Option<&Value> {
        self.viewing.as_ref().or(self.me.as_ref())
    }
    /// Quote-tab ids that have data, in layout order (the app hides empty tabs).
    pub fn profile_tabs(&self) -> Vec<usize> {
        let Some(v) = self.shown_profile() else { return vec![] };
        let keys = ["top_quotes", "recent_quotes", "recently_added"];
        self.profile_layout().tabs().into_iter().filter(|i| v[keys[*i]].as_array().is_some_and(|a| !a.is_empty())).collect()
    }
    /// People in "Often quoted with".
    pub fn quoted_with(&self) -> Vec<Value> {
        self.shown_profile().and_then(|v| v["quoted_with"].as_array().cloned()).unwrap_or_default()
    }
    pub fn load_pin_picker(&mut self) {
        let Some(me) = self.me.clone() else { return };
        let Some(aid) = int(&me["author"]["id"]) else {
            return self.toast("not linked to an author yet — nothing to pin");
        };
        let pinned = me["pinned"].is_object().then(|| Quote::from_value(&me["pinned"]));
        self.modal = Some(Modal::Pin(Box::new(PinPicker { all: None, pinned, query: String::new(), searching: false, sort: 0, sel: 0 })));
        let c = self.client.clone();
        spawn_msg(&self.tx, async move {
            match c.author_quotes(aid).await {
                Ok(l) => Msg::PinList(l),
                Err(e) => Msg::Err(es(e)),
            }
        });
    }
    pub fn pin_quote(&self, id: Option<i64>) {
        let c = self.client.clone();
        spawn_msg(&self.tx, async move {
            match c.pin(id).await {
                Ok(_) => Msg::ReloadMe(if id.is_some() { "pinned to your profile".into() } else { "unpinned".into() }),
                Err(e) => Msg::Err(es(e)),
            }
        });
    }
    pub fn load_notifs(&self) {
        let c = self.client.clone();
        spawn_msg(&self.tx, async move {
            match c.notifications(50, None).await {
                Ok((n, u)) => Msg::Notifs(n, u),
                Err(e) => Msg::Err(es(e)),
            }
        });
    }
    /// Load a recap: `None` = the featured year (index first). The index is refreshed on every load.
    pub fn load_recap(&mut self, year: Option<i32>) {
        self.recap.load = RecapLoad::Loading;
        let c = self.client.clone();
        spawn_msg(&self.tx, async move {
            let res: anyhow::Result<RecapLoaded> = async {
                let index = crate::recap::Index::from_value(&c.recap_index().await?);
                // No year published yet ("Your first one arrives in December"): not an error.
                let Some(y) = year.or(index.default_year()) else { return Ok(RecapLoaded { index: Some(index), recap: crate::recap::Recap::default() }) };
                let recap = crate::recap::Recap::from_value(&c.recap_year(y, None).await?);
                Ok(RecapLoaded { index: Some(index), recap: crate::recap::Recap { year: if recap.year == 0 { y } else { recap.year }, ..recap } })
            }
            .await;
            Msg::Recap(res.map(Box::new).map_err(es))
        });
    }
    /// Step to the previous/next *available* year (newest first in `index.years`).
    fn recap_year_step(&mut self, older: bool) {
        let Some(ix) = &self.recap.index else { return };
        let Some(cur) = self.recap.year else { return };
        let target = if older { ix.years.iter().copied().filter(|y| *y < cur).max() } else { ix.years.iter().copied().filter(|y| *y > cur).min() };
        match target {
            Some(y) => self.load_recap(Some(y)),
            None => self.toast(if older { "no older recap" } else { "that is the newest recap" }),
        }
    }
    pub fn recap_next(&mut self) {
        let last = self.recap.slides.len().saturating_sub(1);
        if self.recap.idx < last {
            self.recap.goto(self.recap.idx + 1);
            self.pscroll = 0;
        } else {
            self.recap.auto = false; // the last slide stays (no "close" in a TUI)
        }
    }
    pub fn recap_prev(&mut self) {
        if self.recap.idx > 0 {
            self.recap.goto(self.recap.idx - 1);
            self.pscroll = 0;
        } else {
            self.recap.goto(0); // restart the first slide, like the app
        }
    }
    pub fn load_comments(&self, id: i64) {
        let c = self.client.clone();
        spawn_msg(&self.tx, async move {
            match c.comments(id).await {
                Ok(v) => Msg::Comments(id, v),
                Err(e) => Msg::Err(format!("comments: {}", es(e))),
            }
        });
    }
    pub fn flush_usage(&mut self) -> Option<tokio::task::JoinHandle<()>> {
        if !self.cfg.telemetry || !self.client.logged_in() {
            return None;
        }
        let secs = self.since_flush.elapsed().as_secs();
        let opened = std::mem::take(&mut self.opened);
        let scrolled = std::mem::take(&mut self.scrolled);
        self.since_flush = Instant::now();
        if scrolled == 0 && opened.is_empty() {
            return None;
        }
        let c = self.client.clone();
        Some(tokio::spawn(async move {
            let _ = c.usage(scrolled, &opened, &[], secs).await;
        }))
    }

    /// Ask for an avatar picture (deduplicated). Returns the cached state.
    pub fn want_avatar(&mut self, url: &str) {
        if self.imgs.kind == ImgKind::Off || self.imgs.av.contains_key(url) {
            return;
        }
        if self.imgs.av.len() > 120 {
            self.imgs.av.clear();
            self.imgs.protos.clear();
            self.imgs.glyph.clear();
        }
        self.imgs.av.insert(url.to_string(), Av::Loading);
        let c = self.client.clone();
        let u = url.to_string();
        let tx = self.tx.clone();
        tokio::spawn(async move {
            let img = match c.fetch_bytes(&u, 8 << 20).await {
                Ok(b) => tokio::task::spawn_blocking(move || {
                    image::load_from_memory(&b).ok().map(|i| if i.width().max(i.height()) > 384 { i.thumbnail(384, 384) } else { i })
                })
                .await
                .ok()
                .flatten(),
                Err(_) => None,
            };
            let _ = tx.send(Msg::Avatar(u, img));
        });
    }
    pub fn clear_avatars(&mut self) {
        self.imgs.av.clear();
        self.imgs.protos.clear();
        self.imgs.glyph.clear();
    }

    // ---------- model ----------
    pub fn sel_idx(&self) -> Option<usize> {
        self.qs.selected().and_then(|s| self.view.get(s).copied())
    }
    pub fn cur(&self) -> Option<&Quote> {
        self.sel_idx().map(|i| &self.items[i].q)
    }
    pub fn rebuild_view(&mut self, keep: Option<i64>) {
        let keep = keep.or_else(|| self.cur().map(|q| q.id));
        let terms: Vec<String> = self.query.to_lowercase().split_whitespace().map(String::from).collect();
        let (me_name, me_id) = (self.my_name(), self.my_id());
        let filt = self.filt.clone();
        let mut view: Vec<usize> = (0..self.items.len())
            .filter(|&i| {
                let it = &self.items[i];
                if !terms.iter().all(|t| it.hay.contains(t.as_str())) {
                    return false;
                }
                match &filt {
                    Filt::None => true,
                    Filt::Mine => {
                        me_name.is_some() && it.q.creator == me_name || me_id.is_some() && it.q.authors.iter().any(|a| a.user_id == me_id)
                    }
                    Filt::NotVoted => it.q.my_vote == 0,
                    Filt::Replied => it.q.comments > 0,
                    Filt::Hidden => it.q.hidden,
                    Filt::Author(n) => it.q.authors.iter().any(|a| &a.name == n),
                    Filt::Creator(n) => it.q.creator.as_ref() == Some(n),
                }
            })
            .collect();
        match self.sort {
            Sort::Newest => {}
            Sort::Oldest => view.reverse(),
            Sort::Score => view.sort_by_key(|&i| std::cmp::Reverse((self.items[i].q.score(), self.items[i].q.id))),
            Sort::Replies => view.sort_by_key(|&i| std::cmp::Reverse((self.items[i].q.comments, self.items[i].q.id))),
        }
        self.view = view;
        let pos = keep.and_then(|id| self.view.iter().position(|&i| self.items[i].q.id == id));
        self.qs.select(if self.view.is_empty() { None } else { Some(pos.unwrap_or(0)) });
    }
    pub fn add_items(&mut self, qs: Vec<Quote>) {
        let keep = self.cur().map(|q| q.id);
        self.items.extend(qs.into_iter().map(|q| Item { hay: q.haystack(), q }));
        self.items.sort_by(|a, b| b.q.date.cmp(&a.q.date).then(b.q.id.cmp(&a.q.id)));
        self.items.dedup_by_key(|i| i.q.id);
        self.rebuild_view(keep);
        if !self.user_moved && !self.view.is_empty() {
            // Pages arrive oldest-first while the list is newest-first: stay on the top.
            self.qs.select(Some(0));
            *self.qs.offset_mut() = 0;
        }
    }
    pub fn select_quote(&mut self, id: i64) {
        self.tab = 0;
        self.user_moved = true;
        if let Some(p) = self.view.iter().position(|&i| self.items[i].q.id == id) {
            self.qs.select(Some(p));
            self.open_current();
            return;
        }
        self.query.clear();
        self.filt = Filt::None;
        self.rebuild_view(Some(id));
        if self.cur().map(|q| q.id) == Some(id) {
            self.open_current();
        } else {
            let c = self.client.clone();
            spawn_msg(&self.tx, async move {
                match c.quote(id).await {
                    Ok(q) => Msg::Quote(q),
                    Err(e) => Msg::Err(es(e)),
                }
            });
        }
    }
    pub fn open_current(&mut self) {
        self.dscroll = 0;
        self.csel = None;
        if let Some(id) = self.cur().map(|q| q.id) {
            if !self.opened.contains(&id) {
                self.opened.push(id);
            }
            self.load_comments(id);
        }
    }
    fn random(&mut self) {
        self.user_moved = true;
        if self.view.is_empty() {
            let c = self.client.clone();
            spawn_msg(&self.tx, async move {
                match c.random(&[]).await {
                    Ok(q) => Msg::Quote(q),
                    Err(e) => Msg::Err(es(e)),
                }
            });
        } else {
            let n = self.rng.below(self.view.len());
            self.qs.select(Some(n));
            self.dscroll = 0;
            self.csel = None;
            self.open_current();
        }
    }

    pub fn on_msg(&mut self, m: Msg) {
        match m {
            Msg::Page(p) => self.add_items(p),
            Msg::QuotesDone(r) => {
                self.loading = false;
                match r {
                    Ok((n, locked)) => {
                        self.locked_total = locked;
                        match locked {
                            Some(t) => self.toast_err(format!("preview only: {n} of {t} quotes — press L to log in")),
                            None => self.toast(format!("{n} quotes loaded")),
                        }
                    }
                    Err(e) => self.toast_err(format!("load failed: {e}")),
                }
            }
            Msg::Authors(a) => {
                self.authors = a;
                self.authors.sort_by(|a, b| b.phrase_count.cmp(&a.phrase_count).then(a.name.cmp(&b.name)));
                if self.asel.selected().is_none() && !self.authors.is_empty() {
                    self.asel.select(Some(0));
                }
            }
            Msg::Me(v) => {
                self.me = Some(v);
                self.rebuild_view(None);
            }
            Msg::Notifs(n, u) => {
                self.notifs = n;
                self.unread = u;
                if self.nsel.selected().is_none() && !self.notifs.is_empty() {
                    self.nsel.select(Some(0));
                }
            }
            Msg::Unread(u) => self.unread = u,
            Msg::RecapIndex(i) => self.recap.index = Some(i),
            Msg::PinList(l) => {
                if let Some(Modal::Pin(p)) = &mut self.modal {
                    p.all = Some(l);
                }
            }
            Msg::Profile(v, muted) => {
                self.viewing = Some(v);
                self.viewing_muted = muted;
                self.pchip = 0;
                self.ptab = 0;
                self.pscroll = 0;
                self.tab = 3;
            }
            Msg::Prefs(v) => {
                let (items, push) = crate::profile::prefs(&v);
                self.modal = Some(Modal::Prefs(PrefsEdit { items, push, sel: 0 }));
            }
            Msg::Sessions(v) => {
                let list = crate::profile::Session::list(&v);
                match &mut self.modal {
                    Some(Modal::Sessions(sv)) => {
                        sv.sel = sv.sel.min(list.len().saturating_sub(1));
                        sv.list = Some(list);
                    }
                    _ => self.modal = Some(Modal::Sessions(SessionsView { list: Some(list), sel: 0 })),
                }
            }
            Msg::Comments(id, v) => {
                if self.cur().map(|q| q.id) == Some(id) {
                    self.csel = if v.is_empty() { None } else { self.csel.map(|c| c.min(v.len() - 1)) };
                }
                self.comments.insert(id, v);
            }
            Msg::Voted { id, res, prev } => {
                if let Some(it) = self.items.iter_mut().find(|i| i.q.id == id) {
                    match res {
                        Ok((u, d, m)) => (it.q.up, it.q.down, it.q.my_vote) = (u, d, m),
                        Err(e) => {
                            (it.q.up, it.q.down, it.q.my_vote) = prev;
                            self.toast_err(format!("vote failed: {e}"));
                        }
                    }
                }
            }
            Msg::CVoted { phrase, id, res } => match res {
                Ok((u, d, m)) => {
                    if let Some(c) = self.comments.get_mut(&phrase).and_then(|v| v.iter_mut().find(|c| c.id == id)) {
                        (c.up, c.down, c.my_vote) = (u, d, m);
                    }
                }
                Err(e) => self.toast_err(format!("vote failed: {e}")),
            },
            Msg::Quote(q) => {
                let id = q.id;
                self.add_items(vec![q]);
                if self.query.is_empty() {
                    self.rebuild_view(Some(id));
                    self.open_current();
                }
            }
            Msg::Recap(Ok(l)) => {
                if l.index.is_some() {
                    self.recap.index = l.index;
                }
                if l.recap.year == 0 {
                    self.recap.year = None;
                    self.recap.data = None;
                    self.recap.slides.clear();
                    self.recap.load = RecapLoad::Idle;
                    return;
                }
                self.recap.year = Some(l.recap.year);
                self.recap.slides = crate::recap::build_slides(&l.recap, true);
                self.recap.data = Some(l.recap);
                self.recap.idx = 0;
                self.recap.since = Instant::now();
                self.recap.load = RecapLoad::Idle;
                self.pscroll = 0;
            }
            Msg::Recap(Err(e)) => {
                self.recap.load = RecapLoad::Failed(e.clone());
                self.toast_err(format!("recap: {e}"));
            }
            Msg::Ok(s) => self.toast(s),
            Msg::Err(s) => self.toast_err(s),
            Msg::Reload => self.load_all(),
            Msg::ReloadComments(id) => self.load_comments(id),
            Msg::Avatar(url, img) => {
                match img {
                    Some(i) => {
                        if self.imgs.kind == ImgKind::Protocol
                            && let Some(source) = &self.imgs.source {
                                let proto = source.new_protocol(i.clone());
                                self.imgs.protos.insert(url.clone(), proto);
                            }
                        self.imgs.av.insert(url, Av::Ready(i));
                    }
                    None => {
                        self.imgs.av.insert(url, Av::Failed);
                    }
                }
            }
            Msg::Prepared(r) => match r {
                Ok(p) => {
                    self.imgs.glyph.retain(|k, _| k.0 != "__preview__");
                    self.imgs.protos.remove("__preview__");
                    if let (ImgKind::Protocol, Some(source)) = (self.imgs.kind, &self.imgs.source) {
                        self.imgs.protos.insert("__preview__".into(), source.new_protocol(p.preview.clone()));
                    }
                    self.modal = Some(Modal::Avatar(p));
                }
                Err(e) => self.toast_err(e),
            },
            Msg::ReloadMe(s) => {
                self.clear_avatars();
                self.toast(s);
                self.load_me();
            }
        }
    }

    // ---------- actions ----------
    pub fn vote(&mut self, dir: i64) {
        let Some(i) = self.sel_idx() else { return };
        if !self.client.logged_in() {
            self.toast_err("log in first (L)");
            return;
        }
        let q = &mut self.items[i].q;
        let new = if q.my_vote == dir { 0 } else { dir };
        let prev = (q.up, q.down, q.my_vote);
        match q.my_vote {
            1 => q.up -= 1,
            -1 => q.down -= 1,
            _ => {}
        }
        match new {
            1 => q.up += 1,
            -1 => q.down += 1,
            _ => {}
        }
        q.my_vote = new;
        let id = q.id;
        let c = self.client.clone();
        spawn_msg(&self.tx, async move { Msg::Voted { id, res: c.vote_quote(id, new).await.map_err(es), prev } });
    }
    fn vote_comment(&mut self, dir: i64) {
        let Some((q, c)) = self.sel_comment() else { return };
        let new = if c.my_vote == dir { 0 } else { dir };
        let (id, cl) = (c.id, self.client.clone());
        spawn_msg(&self.tx, async move { Msg::CVoted { phrase: q, id, res: cl.vote_comment(id, new).await.map_err(es) } });
    }
    pub fn sel_comment(&self) -> Option<(i64, Comment)> {
        let q = self.cur()?.id;
        Some((q, self.comments.get(&q)?.get(self.csel?)?.clone()))
    }
    fn move_csel(&mut self, d: isize) {
        let Some(id) = self.cur().map(|q| q.id) else { return };
        let n = self.comments.get(&id).map_or(0, |v| v.len());
        if n == 0 {
            return;
        }
        let cur = self.csel.map_or(-1, |c| c as isize);
        self.csel = Some((cur + d).clamp(0, n as isize - 1) as usize);
        self.reveal = true;
    }
    fn author_of_selection(&self) -> Option<AuthorRef> {
        match self.tab {
            1 => self.asel.selected().and_then(|i| self.authors.get(i)).map(|a| AuthorRef { id: a.id, name: a.name.clone(), ..Default::default() }),
            _ => self.cur().and_then(|q| q.authors.first().cloned()),
        }
    }
    fn copy_text(&mut self, card: bool) {
        let Some(q) = self.cur() else { return };
        let who = q.author_names();
        let t = if card {
            format!("❝ {} ❞\n   — {}{}\n   ▲{} ▼{} · #{}", q.content, who, q.date.as_ref().map(|d| format!(", {d}")).unwrap_or_default(), q.up, q.down, q.id)
        } else {
            format!("“{}” — {}", q.content, who)
        };
        use base64::{Engine, engine::general_purpose::STANDARD};
        use std::io::Write;
        let mut out = std::io::stdout();
        let _ = write!(out, "\x1b]52;c;{}\x07", STANDARD.encode(t));
        let _ = out.flush();
        self.toast("copied to clipboard");
    }
    fn view_avatar(&mut self) {
        let url = if self.tab == 3 { self.my_avatar() } else { self.cur().and_then(|q| q.authors.iter().find_map(|a| a.avatar_url.clone())) };
        let Some(url) = url else {
            self.toast_err("no picture to show");
            return;
        };
        let c = self.client.clone();
        spawn_msg(&self.tx, async move {
            let r = async {
                let b = c.fetch_bytes(&url, 16 << 20).await?;
                let ext = match img::sniff(&b) {
                    Some("image/png") => "png",
                    Some("image/jpeg") => "jpg",
                    Some("image/webp") => "webp",
                    Some("image/gif") => "gif",
                    _ => anyhow::bail!("not an image"),
                };
                let dir = Config::cache_dir();
                std::fs::create_dir_all(&dir)?;
                let p = dir.join(format!("view-{:x}.{ext}", fnv(&url)));
                std::fs::write(&p, b)?;
                open_external(&p.to_string_lossy())?;
                anyhow::Ok(())
            }
            .await;
            match r {
                Ok(()) => Msg::Ok("opened in your image viewer".into()),
                Err(e) => Msg::Err(format!("view failed: {}", es(e))),
            }
        });
    }

    pub fn act(&mut self, a: Act) {
        use Act::*;
        match a {
            Quit => self.quit = true,
            Help => self.modal = Some(Modal::Help(super::help::HelpState::default())),
            Palette => self.modal = Some(Modal::Palette { input: String::new(), sel: 0 }),
            Leader => self.leader = true,
            NextTab => self.set_tab((self.tab + 1) % TABS.len()),
            PrevTab => self.set_tab((self.tab + TABS.len() - 1) % TABS.len()),
            GoTab(n) => self.set_tab(n as usize),
            Down => self.step(1),
            Up => self.step(-1),
            PageDown => self.step(10),
            PageUp => self.step(-10),
            HalfDown => self.step(5),
            HalfUp => self.step(-5),
            Top if self.tab == 4 && self.recap.mode == RecapMode::Stories => self.act(FirstSlide),
            Bottom if self.tab == 4 && self.recap.mode == RecapMode::Stories => self.act(LastSlide),
            Top => self.step(isize::MIN / 2),
            Bottom => self.step(isize::MAX / 2),
            Reload => {
                if self.tab == 4 && self.client.logged_in() {
                    self.load_recap(self.recap.year);
                }
                self.load_all()
            }
            Redraw => self.redraw_all = true,
            Login => self.prompt = Some((Prompt::LoginUser, String::new())),
            Logout => {
                self.client.logout();
                self.me = None;
                self.notifs.clear();
                self.unread = 0;
                self.toast("logged out");
                self.load_all();
            }
            Theme => {
                self.theme = self.theme.next();
                self.cfg.theme = self.theme.name.to_string();
                let _ = self.cfg.save();
                self.imgs.glyph.clear();
                self.redraw_all = true;
                self.toast(format!("theme: {}", self.theme.name));
            }
            Tour => self.modal = Some(Modal::Tour(0)),
            Search => {
                self.saved_query = self.query.clone();
                self.prompt = Some((Prompt::Search, self.query.clone()));
            }
            ClearSearch => {
                if self.zoom {
                    self.zoom = false;
                } else if !self.query.is_empty() || self.filt != Filt::None {
                    self.query.clear();
                    self.filt = Filt::None;
                    self.rebuild_view(None);
                } else {
                    self.csel = None;
                }
            }
            Open => {
                self.open_current();
                if self.narrow {
                    self.zoom = true;
                }
            }
            Random => self.random(),
            VoteUp => self.vote(1),
            VoteDown => self.vote(-1),
            AddQuote => {
                if self.client.logged_in() {
                    self.prompt = Some((Prompt::QuoteText, String::new()))
                } else {
                    self.toast_err("log in first (L)")
                }
            }
            EditQuote => {
                // The lenient parser sets `can_edit` whenever the server marks the quote as yours
                // (`mine` on v1, `can_edit` on app), so one check covers both modes.
                if let Some(q) = self.cur().filter(|q| q.can_edit) {
                    self.prompt = Some((Prompt::EditQuote(q.id), q.content.clone()));
                } else {
                    self.toast_err("you can only edit quotes you added");
                }
            }
            Daily => {
                let c = self.client.clone();
                spawn_msg(&self.tx, async move {
                    match c.daily(None).await {
                        Ok(q) => Msg::Quote(q),
                        Err(e) => Msg::Err(es(e)),
                    }
                });
            }
            DeleteQuote => {
                if let Some(id) = self.cur().filter(|q| q.can_edit).map(|q| q.id) {
                    self.prompt = Some((Prompt::ConfirmDelete(id), String::new()));
                } else {
                    self.toast_err("you can't delete this quote");
                }
            }
            HideQuote => {
                if let Some(q) = self.cur().filter(|q| q.can_edit) {
                    let (id, hide) = (q.id, !q.hidden);
                    let c = self.client.clone();
                    spawn_msg(&self.tx, async move {
                        match c.hide_quote(id, hide).await {
                            Ok(_) => Msg::Reload,
                            Err(e) => Msg::Err(es(e)),
                        }
                    });
                } else {
                    self.toast_err("you can't hide this quote");
                }
            }
            Comment => {
                if let Some(id) = self.cur().map(|q| q.id) {
                    if self.client.logged_in() {
                        self.prompt = Some((Prompt::Comment(id, None), String::new()));
                    } else {
                        self.toast_err("log in first (L)");
                    }
                }
            }
            Reply => {
                if let Some((q, c)) = self.sel_comment() {
                    self.prompt = Some((Prompt::Comment(q, Some(c.id)), String::new()));
                } else {
                    self.toast("select a comment first with [ ]");
                }
            }
            EditComment => {
                if let Some((q, c)) = self.sel_comment().filter(|(_, c)| c.can_edit) {
                    self.prompt = Some((Prompt::EditComment(q, c.id), c.content));
                } else {
                    self.toast_err("select one of your comments first ([ ])");
                }
            }
            DeleteComment => {
                if let Some((q, c)) = self.sel_comment().filter(|(_, c)| c.can_delete) {
                    self.prompt = Some((Prompt::ConfirmDeleteComment(q, c.id), String::new()));
                } else {
                    self.toast_err("select one of your comments first ([ ])");
                }
            }
            CommentVoteUp => self.vote_comment(1),
            CommentVoteDown => self.vote_comment(-1),
            NextComment => self.move_csel(1),
            PrevComment => self.move_csel(-1),
            ScrollDown => self.dscroll = self.dscroll.saturating_add(3),
            ScrollUp => self.dscroll = self.dscroll.saturating_sub(3),
            FilterAuthor => {
                if let Filt::Author(_) = self.filt {
                    self.filt = Filt::None;
                } else if let Some(a) = self.cur().and_then(|q| q.authors.first()).map(|a| a.name.clone()) {
                    self.filt = Filt::Author(a);
                }
                self.rebuild_view(None);
            }
            SameAuthorNext | SameAuthorPrev => {
                let Some(name) = self.cur().and_then(|q| q.authors.first()).map(|a| a.name.clone()) else { return };
                let Some(cur) = self.qs.selected() else { return };
                let fwd = a == SameAuthorNext;
                let idxs: Box<dyn Iterator<Item = usize>> = if fwd { Box::new(cur + 1..self.view.len()) } else { Box::new((0..cur).rev()) };
                for i in idxs {
                    if self.items[self.view[i]].q.authors.iter().any(|x| x.name == name) {
                        self.qs.select(Some(i));
                        self.dscroll = 0;
                        self.csel = None;
                        return;
                    }
                }
                self.toast(format!("no more quotes by {name} that way"));
            }
            Sort => {
                self.sort = self.sort.next();
                self.rebuild_view(None);
                self.toast(format!("sort: {}", self.sort.name()));
            }
            Filter => {
                self.filt = match self.filt {
                    Filt::None => Filt::Mine,
                    Filt::Mine => Filt::NotVoted,
                    Filt::NotVoted => Filt::Replied,
                    Filt::Replied => Filt::Hidden,
                    _ => Filt::None,
                };
                self.rebuild_view(None);
                self.toast(format!("filter: {}", self.filt.name()));
            }
            Copy => self.copy_text(false),
            CopyCard => self.copy_text(true),
            OpenWeb => {
                let _ = open_external(SITE);
                self.toast("opening quotes.fiatlinux.it");
            }
            ViewAvatar => self.view_avatar(),
            MuteAuthor | UnmuteAuthor => {
                let mute = a == MuteAuthor;
                let Some(au) = self.author_of_selection().filter(|a| a.id > 0) else {
                    self.toast_err("no author selected");
                    return;
                };
                let c = self.client.clone();
                spawn_msg(&self.tx, async move {
                    match c.set_mute(au.id, mute).await {
                        Ok(_) => Msg::Ok(format!("{} {}", au.name, if mute { "muted" } else { "unmuted" })),
                        Err(e) => Msg::Err(es(e)),
                    }
                });
            }
            ShowAuthorQuotes => {
                if let Some(a) = self.asel.selected().and_then(|i| self.authors.get(i)) {
                    self.filt = Filt::Author(a.name.clone());
                    self.query.clear();
                    self.rebuild_view(None);
                    self.tab = 0;
                }
            }
            MarkAllRead => {
                let c = self.client.clone();
                spawn_msg(&self.tx, async move {
                    match c.mark_read(None).await {
                        Ok(u) => Msg::Unread(u),
                        Err(e) => Msg::Err(es(e)),
                    }
                });
                self.notifs.iter_mut().for_each(|n| n.read = true);
            }
            OpenNotif => {
                if let Some(n) = self.nsel.selected().and_then(|i| self.notifs.get(i)).cloned() {
                    if !n.read {
                        let (c, id) = (self.client.clone(), n.id);
                        spawn_msg(&self.tx, async move {
                            match c.mark_read(Some(vec![id])).await {
                                Ok(u) => Msg::Unread(u),
                                Err(e) => Msg::Err(es(e)),
                            }
                        });
                        if let Some(x) = self.notifs.iter_mut().find(|x| x.id == n.id) {
                            x.read = true;
                        }
                    }
                    if let Some(p) = n.phrase_id {
                        self.select_quote(p);
                    }
                }
            }
            EditBio => {
                let cur = self.me.as_ref().and_then(|m| text(&m["bio"])).unwrap_or_default();
                self.prompt = Some((Prompt::Bio, cur));
            }
            UploadAvatar => {
                if self.client.logged_in() {
                    self.prompt = Some((Prompt::AvatarPath, String::new()));
                } else {
                    self.toast_err("log in first (L)");
                }
            }
            RemoveAvatar => self.prompt = Some((Prompt::ConfirmRemoveAvatar, String::new())),
            PinQuote => {
                let Some(q) = self.cur().map(|q| q.id) else { return };
                if !self.client.logged_in() {
                    return self.toast_err("log in first (L)");
                }
                let pinned = self.me.as_ref().and_then(|m| int(&m["pinned"]["id"]));
                let target = if pinned == Some(q) { None } else { Some(q) };
                let c = self.client.clone();
                spawn_msg(&self.tx, async move {
                    match c.pin(target).await {
                        Ok(_) => Msg::ReloadMe(if target.is_some() { "pinned to your profile".into() } else { "unpinned".into() }),
                        Err(e) => Msg::Err(es(e)),
                    }
                });
            }
            Unpin => {
                if self.viewing.is_some() || self.me.as_ref().is_none_or(|m| m["pinned"].is_null()) {
                    return self.toast("nothing pinned");
                }
                let c = self.client.clone();
                spawn_msg(&self.tx, async move {
                    match c.pin(None).await {
                        Ok(_) => Msg::ReloadMe("unpinned".into()),
                        Err(e) => Msg::Err(es(e)),
                    }
                });
            }
            OpenProfile => {
                let uid = self.cur().and_then(|q| q.authors.iter().find_map(|a| a.user_id));
                let Some(uid) = uid else { return self.toast("this author has no user account") };
                if Some(uid) == self.my_id() {
                    self.viewing = None;
                    return self.set_tab(3);
                }
                self.open_profile(uid);
            }
            CloseProfile => {
                if self.viewing.take().is_some() {
                    self.viewing_muted = false;
                    self.pchip = 0;
                    self.ptab = 0;
                    self.pscroll = 0;
                }
            }
            ProfileTab => {
                let n = self.profile_layout().tabs();
                let pos = n.iter().position(|t| *t == self.ptab).unwrap_or(0);
                self.ptab = n[(pos + 1) % n.len()];
            }
            EditLayout => {
                if self.viewing.is_some() || self.me.is_none() {
                    return self.toast("only your own profile can be customised");
                }
                let l = self.profile_layout();
                self.modal = Some(Modal::Layout(LayoutEdit {
                    rows: l.order.iter().map(|s| (*s, !l.hidden.contains(s))).collect(),
                    tabs: crate::profile::QTABS.iter().map(|t| (t.0, !l.hidden_tabs.contains(&t.0))).collect(),
                    sel: 0,
                }));
            }
            NotifPrefs => {
                if !self.client.logged_in() {
                    return self.toast_err("log in first (L)");
                }
                let c = self.client.clone();
                spawn_msg(&self.tx, async move {
                    match c.notif_prefs().await {
                        Ok(v) => Msg::Prefs(v),
                        Err(e) => Msg::Err(es(e)),
                    }
                });
            }
            SessionsView => {
                if !self.client.logged_in() {
                    return self.toast_err("log in first (L)");
                }
                self.modal = Some(Modal::Sessions(self.sessions_loading()));
                self.load_sessions();
            }
            PinPick => {
                if self.viewing.is_some() {
                    return self.toast("you can only pin on your own profile");
                }
                self.load_pin_picker();
            }
            ShowSaid | ShowAdded => {
                let Some(v) = self.shown_profile().cloned() else { return };
                let f = if a == ShowSaid {
                    text(&v["author"]["name"]).map(Filt::Author)
                } else {
                    text(&v["username"]).map(Filt::Creator)
                };
                match f {
                    Some(f) => {
                        self.filt = f;
                        self.query.clear();
                        self.rebuild_view(None);
                        self.tab = 0;
                    }
                    None => self.toast("not linked to an author yet"),
                }
            }
            ChipNext => self.pchip = (self.pchip + 1).min(self.quoted_with().len().saturating_sub(1)),
            ChipPrev => self.pchip = self.pchip.saturating_sub(1),
            OpenChip => {
                let list = self.quoted_with();
                let Some(x) = list.get(self.pchip) else { return };
                if let Some(uid) = int(&x["user_id"]) {
                    if Some(uid) == self.my_id() {
                        self.viewing = None;
                    } else {
                        self.open_profile(uid);
                    }
                } else if let Some(n) = text(&x["name"]) {
                    self.filt = Filt::Author(n);
                    self.query.clear();
                    self.rebuild_view(None);
                    self.tab = 0;
                }
            }
            LinkYes | LinkNo => {
                let Some(id) = self.me.as_ref().and_then(|m| m["pending_author_links"][0]["id"].as_i64()) else { return };
                if self.viewing.is_some() {
                    return;
                }
                let accept = a == LinkYes;
                let c = self.client.clone();
                spawn_msg(&self.tx, async move {
                    match c.respond_author_link(id, accept).await {
                        Ok(_) => Msg::ReloadMe(if accept { "linked — your quotes now count as yours".into() } else { "ok, not linked".into() }),
                        Err(e) => Msg::Err(es(e)),
                    }
                });
            }
            UnmuteProfile => {
                let Some(id) = self.viewing.as_ref().and_then(|v| int(&v["author"]["id"])) else { return };
                if !self.viewing_muted {
                    return;
                }
                let c = self.client.clone();
                spawn_msg(&self.tx, async move {
                    match c.set_mute(id, false).await {
                        Ok(_) => Msg::Ok("unmuted".into()),
                        Err(e) => Msg::Err(es(e)),
                    }
                });
                self.viewing_muted = false;
            }
            PrevYear => self.recap_year_step(true),
            NextYear => self.recap_year_step(false),
            NextSlide => self.recap_next(),
            PrevSlide => self.recap_prev(),
            FirstSlide => {
                self.recap.goto(0);
                self.pscroll = 0;
            }
            LastSlide => {
                self.recap.goto(usize::MAX);
                self.pscroll = 0;
            }
            AutoPlay => {
                self.recap.auto = !self.recap.auto;
                self.recap.since = Instant::now();
                self.toast(if self.recap.auto { "auto-play on (7 s a slide)" } else { "auto-play off" });
            }
            ToggleOverview => {
                self.recap.mode = if self.recap.mode == RecapMode::Stories { RecapMode::Overview } else { RecapMode::Stories };
                self.pscroll = 0;
            }
        }
    }

    pub fn set_tab(&mut self, t: usize) {
        self.tab = t;
        self.pscroll = 0;
        if t == 4 && self.recap.data.is_none() && self.client.logged_in() && !matches!(self.recap.load, RecapLoad::Loading) {
            self.load_recap(None);
        }
        if t == 2 && self.client.logged_in() {
            self.load_notifs();
        }
    }
    pub fn step(&mut self, d: isize) {
        let (state, len) = match self.tab {
            0 => (&mut self.qs, self.view.len()),
            1 => (&mut self.asel, self.authors.len()),
            2 => (&mut self.nsel, self.notifs.len()),
            _ => {
                self.pscroll = (self.pscroll as isize + d.clamp(-50, 50)).max(0) as u16;
                return;
            }
        };
        if len == 0 {
            return;
        }
        let cur = state.selected().unwrap_or(0) as isize;
        state.select(Some(cur.saturating_add(d).clamp(0, len as isize - 1) as usize));
        if self.tab == 0 {
            self.user_moved = true;
            self.scrolled += 1;
            self.dscroll = 0;
            self.csel = None;
        }
    }

    // ---------- prompts ----------
    pub fn submit(&mut self, p: Prompt, text: String) {
        let text = text.trim().to_string();
        let c = self.client.clone();
        match p {
            Prompt::Search => {}
            Prompt::QuoteText => {
                if !text.is_empty() {
                    self.prompt = Some((Prompt::QuoteAuthors(text), String::new()));
                }
            }
            Prompt::QuoteAuthors(content) => {
                let authors: Vec<String> = text.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
                if authors.is_empty() {
                    self.toast_err("need at least one author");
                    self.prompt = Some((Prompt::QuoteAuthors(content), text));
                    return;
                }
                self.toast("adding…");
                spawn_msg(&self.tx, async move {
                    match c.add_quote(&content, &authors, &today(), None).await {
                        Ok(_) => Msg::Reload,
                        Err(e) => Msg::Err(format!("add failed: {}", es(e))),
                    }
                });
            }
            Prompt::EditQuote(id) => {
                if text.is_empty() {
                    return;
                }
                spawn_msg(&self.tx, async move {
                    match c.update_quote(id, serde_json::json!({"content": text})).await {
                        Ok(_) => Msg::Reload,
                        Err(e) => Msg::Err(format!("edit failed: {}", es(e))),
                    }
                });
            }
            Prompt::Comment(id, parent) => {
                if text.is_empty() {
                    return;
                }
                spawn_msg(&self.tx, async move {
                    match c.add_comment(id, &text, parent).await {
                        Ok(_) => Msg::ReloadComments(id),
                        Err(e) => Msg::Err(format!("comment failed: {}", es(e))),
                    }
                });
            }
            Prompt::EditComment(phrase, id) => spawn_msg(&self.tx, async move {
                match c.edit_comment(id, &text).await {
                    Ok(_) => Msg::ReloadComments(phrase),
                    Err(e) => Msg::Err(es(e)),
                }
            }),
            Prompt::ConfirmDelete(id) => {
                if text.eq_ignore_ascii_case("y") {
                    spawn_msg(&self.tx, async move {
                        match c.delete_quote(id).await {
                            Ok(_) => Msg::Reload,
                            Err(e) => Msg::Err(format!("delete failed: {}", es(e))),
                        }
                    });
                }
            }
            Prompt::ConfirmDeleteComment(phrase, id) => {
                if text.eq_ignore_ascii_case("y") {
                    spawn_msg(&self.tx, async move {
                        match c.delete_comment(id).await {
                            Ok(_) => Msg::ReloadComments(phrase),
                            Err(e) => Msg::Err(es(e)),
                        }
                    });
                }
            }
            Prompt::ConfirmSignOutOthers => {
                if text.eq_ignore_ascii_case("y") {
                    spawn_msg(&self.tx, async move {
                        match c.revoke_other_sessions().await {
                            Ok(_) => match c.sessions().await {
                                Ok(v) => Msg::Sessions(v),
                                Err(e) => Msg::Err(es(e)),
                            },
                            Err(e) => Msg::Err(es(e)),
                        }
                    });
                }
            }
            Prompt::ConfirmRemoveAvatar => {
                if text.eq_ignore_ascii_case("y") {
                    spawn_msg(&self.tx, async move {
                        match c.delete_avatar().await {
                            Ok(_) => Msg::ReloadMe("picture removed".into()),
                            Err(e) => Msg::Err(es(e)),
                        }
                    });
                }
            }
            Prompt::Bio => spawn_msg(&self.tx, async move {
                match c.set_bio(&text).await {
                    Ok(_) => Msg::ReloadMe("bio updated".into()),
                    Err(e) => Msg::Err(es(e)),
                }
            }),
            Prompt::AvatarPath => {
                let path = expand_tilde(text.trim_matches(|c| c == '"' || c == '\''));
                self.toast("reading picture…");
                let tx = self.tx.clone();
                tokio::task::spawn_blocking(move || {
                    let r = std::fs::read(&path)
                        .map_err(|e| format!("cannot read {}: {e}", path.display()))
                        .and_then(|b| img::prepare_avatar(&b, false).map(Box::new).map_err(|e| format!("{e}")));
                    let _ = tx.send(Msg::Prepared(r));
                });
            }
            Prompt::LoginUser => {
                if !text.is_empty() {
                    self.prompt = Some((Prompt::LoginPass(text), String::new()));
                }
            }
            Prompt::LoginPass(user) => {
                self.toast("logging in…");
                spawn_msg(&self.tx, async move {
                    match c.login(&user, &text).await {
                        Ok(_) => Msg::Reload,
                        Err(e) => Msg::Err(es(e)),
                    }
                });
            }
        }
    }

    pub fn confirm_avatar(&mut self, p: Prepared) {
        self.toast("uploading…");
        let c = self.client.clone();
        spawn_msg(&self.tx, async move {
            match c.upload_avatar(p.bytes, &p.filename, p.mime).await {
                Ok(_) => Msg::ReloadMe("profile picture updated ✓".into()),
                Err(e) => Msg::Err(es(e)),
            }
        });
    }

    /// Tab-completion for file paths in the avatar prompt.
    fn complete_path(buf: &mut String) {
        let expanded = expand_tilde(buf);
        let (dir, prefix) = match expanded.to_string_lossy().rsplit_once('/') {
            Some((d, p)) => (std::path::PathBuf::from(if d.is_empty() { "/" } else { d }), p.to_string()),
            None => (std::path::PathBuf::from("."), buf.clone()),
        };
        let Ok(rd) = std::fs::read_dir(&dir) else { return };
        let mut names: Vec<(String, bool)> = rd
            .flatten()
            .filter_map(|e| {
                let n = e.file_name().to_string_lossy().to_string();
                (n.starts_with(&prefix) && !n.starts_with('.') || n.starts_with(&prefix) && prefix.starts_with('.')).then(|| (n, e.path().is_dir()))
            })
            .collect();
        names.sort();
        if names.is_empty() {
            return;
        }
        // longest common prefix
        let first = &names[0].0;
        let mut common = first.clone();
        for (n, _) in &names {
            while !n.starts_with(&common) {
                common.pop();
            }
        }
        let base = match buf.rsplit_once('/') {
            Some((d, _)) => format!("{d}/"),
            None => String::new(),
        };
        let suffix = if names.len() == 1 && names[0].1 { "/" } else { "" };
        *buf = format!("{base}{common}{suffix}");
    }

    pub fn on_prompt_key(&mut self, k: KeyEvent) {
        let Some((p, mut buf)) = self.prompt.take() else { return };
        match k.code {
            KeyCode::Esc => {
                if matches!(p, Prompt::Search) {
                    self.query = std::mem::take(&mut self.saved_query);
                    self.rebuild_view(None);
                }
            }
            KeyCode::Enter => self.submit(p, buf),
            KeyCode::Backspace => {
                buf.pop();
                self.prompt = Some((p, buf));
                self.after_edit();
            }
            KeyCode::Tab if matches!(p, Prompt::AvatarPath) => {
                Self::complete_path(&mut buf);
                self.prompt = Some((p, buf));
            }
            KeyCode::Char('u') if k.modifiers.contains(ratatui::crossterm::event::KeyModifiers::CONTROL) => {
                self.prompt = Some((p, String::new()));
                self.after_edit();
            }
            KeyCode::Char(ch) if !k.modifiers.contains(ratatui::crossterm::event::KeyModifiers::CONTROL) => {
                buf.push(ch);
                self.prompt = Some((p, buf));
                self.after_edit();
            }
            _ => self.prompt = Some((p, buf)),
        }
    }
    fn after_edit(&mut self) {
        if let Some((Prompt::Search, b)) = &self.prompt {
            self.query = b.clone();
            self.rebuild_view(None);
        }
    }
}
