//! One table drives everything: key handling, the hint bar, the help screen and the palette.
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Ctx {
    Global,
    Quotes,
    Authors,
    Notifs,
    Profile,
    Recap,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Act {
    Quit,
    Help,
    Palette,
    Leader,
    NextTab,
    PrevTab,
    GoTab(u8),
    Down,
    Up,
    PageDown,
    PageUp,
    HalfDown,
    HalfUp,
    Top,
    Bottom,
    Reload,
    Redraw,
    Login,
    Logout,
    Theme,
    Tour,
    Search,
    ClearSearch,
    Open,
    Random,
    VoteUp,
    VoteDown,
    AddQuote,
    EditQuote,
    Daily,
    DeleteQuote,
    HideQuote,
    Comment,
    Reply,
    EditComment,
    DeleteComment,
    CommentVoteUp,
    CommentVoteDown,
    NextComment,
    PrevComment,
    ScrollDown,
    ScrollUp,
    FilterAuthor,
    SameAuthorNext,
    SameAuthorPrev,
    Sort,
    Filter,
    Copy,
    CopyCard,
    OpenWeb,
    ViewAvatar,
    MuteAuthor,
    UnmuteAuthor,
    ShowAuthorQuotes,
    MarkAllRead,
    OpenNotif,
    EditBio,
    UploadAvatar,
    RemoveAvatar,
    PrevYear,
    NextYear,
    NextSlide,
    PrevSlide,
    FirstSlide,
    LastSlide,
    AutoPlay,
    ToggleOverview,
    PinQuote,
    OpenProfile,
    ProfileTab,
    Unpin,
    EditLayout,
    NotifPrefs,
    SessionsView,
    CloseProfile,
    PinPick,
    ShowSaid,
    ShowAdded,
    ChipNext,
    ChipPrev,
    OpenChip,
    LinkYes,
    LinkNo,
    UnmuteProfile,
}

pub struct Bind {
    pub ctx: Ctx,
    /// Comma-separated key specs ("" = palette only).
    pub keys: &'static str,
    pub act: Act,
    pub label: &'static str,
    pub group: &'static str,
    /// Shown in the footer hint bar.
    pub hint: bool,
}

const fn b(ctx: Ctx, keys: &'static str, act: Act, label: &'static str, group: &'static str, hint: bool) -> Bind {
    Bind { ctx, keys, act, label, group, hint }
}
use Act::*;
use Ctx::*;

pub static BINDS: &[Bind] = &[
    // ---- general
    b(Global, "?", Help, "Help & shortcuts", "General", true),
    b(Global, "ctrl-p,:", Palette, "Command palette", "General", true),
    b(Global, "space", Leader, "Leader menu (which-key)", "General", true),
    b(Global, "q", Quit, "Quit", "General", false),
    b(Global, "T", Theme, "Cycle theme", "General", false),
    b(Global, "L", Login, "Log in", "General", false),
    b(Global, "", Logout, "Log out", "General", false),
    b(Global, "", Tour, "Replay the welcome tour", "General", false),
    b(Global, "R,ctrl-r", Reload, "Reload everything", "General", false),
    b(Global, "ctrl-l", Redraw, "Redraw screen", "General", false),
    // ---- navigation
    b(Global, "tab", NextTab, "Next tab", "Navigate", false),
    b(Global, "backtab", PrevTab, "Previous tab", "Navigate", false),
    b(Global, "1", GoTab(0), "Go to Quotes", "Navigate", false),
    b(Global, "2", GoTab(1), "Go to Authors", "Navigate", false),
    b(Global, "3", GoTab(2), "Go to Notifications", "Navigate", false),
    b(Global, "4", GoTab(3), "Go to Profile", "Navigate", false),
    b(Global, "5", GoTab(4), "Go to Recap", "Navigate", false),
    b(Global, "j,down", Down, "Move down", "Navigate", false),
    b(Global, "k,up", Up, "Move up", "Navigate", false),
    b(Global, "pgdn", PageDown, "Page down", "Navigate", false),
    b(Global, "pgup", PageUp, "Page up", "Navigate", false),
    b(Global, "ctrl-d", HalfDown, "Half page down", "Navigate", false),
    b(Global, "ctrl-u", HalfUp, "Half page up", "Navigate", false),
    b(Global, "g,home", Top, "Jump to top", "Navigate", false),
    b(Global, "G,end", Bottom, "Jump to bottom", "Navigate", false),
    // ---- quotes
    b(Quotes, "/", Search, "Search (live)", "Quotes", true),
    b(Quotes, "esc", ClearSearch, "Clear search / filter / close", "Quotes", false),
    b(Quotes, "enter", Open, "Open quote + load comments", "Quotes", true),
    b(Quotes, "r", Random, "Random quote", "Quotes", true),
    b(Quotes, "u", VoteUp, "Upvote (again = clear)", "Quotes", true),
    b(Quotes, "d", VoteDown, "Downvote (again = clear)", "Quotes", true),
    b(Quotes, "a", AddQuote, "Add a quote", "Quotes", true),
    b(Quotes, "E", EditQuote, "Edit quote (yours)", "Quotes", false),
    b(Quotes, "D", Daily, "Quote of the day", "Quotes", false),
    b(Quotes, "x", DeleteQuote, "Delete quote (yours)", "Quotes", false),
    b(Quotes, "H", HideQuote, "Hide / unhide quote", "Quotes", false),
    b(Quotes, "s", Sort, "Cycle sort (new/old/score/replies)", "Quotes", false),
    b(Quotes, "F", Filter, "Cycle filter (mine/unvoted/replied/hidden)", "Quotes", false),
    b(Quotes, "f", FilterAuthor, "Only this author (toggle)", "Quotes", false),
    b(Quotes, "n", SameAuthorNext, "Next quote by same author", "Quotes", false),
    b(Quotes, "N", SameAuthorPrev, "Previous quote by same author", "Quotes", false),
    b(Quotes, "y", Copy, "Copy quote to clipboard", "Quotes", false),
    b(Quotes, "Y", CopyCard, "Copy quote as formatted card", "Quotes", false),
    b(Quotes, "o", OpenWeb, "Open the website", "Quotes", false),
    b(Quotes, "i,v", ViewAvatar, "View author picture (avatar) in your image viewer", "Quotes", false),
    b(Quotes, "m", MuteAuthor, "Mute this author", "Quotes", false),
    b(Quotes, "P", PinQuote, "Pin quote to your profile (again = unpin)", "Quotes", false),
    b(Quotes, "w", OpenProfile, "Open the profile of this quote's author", "Quotes", false),
    b(Quotes, "J", ScrollDown, "Scroll quote pane down", "Quotes", false),
    b(Quotes, "K", ScrollUp, "Scroll quote pane up", "Quotes", false),
    // ---- comments
    b(Quotes, "c", Comment, "Write a comment", "Comments", true),
    b(Quotes, "]", NextComment, "Next comment", "Comments", false),
    b(Quotes, "[", PrevComment, "Previous comment", "Comments", false),
    b(Quotes, "+,=", CommentVoteUp, "Upvote selected comment", "Comments", false),
    b(Quotes, "-", CommentVoteDown, "Downvote selected comment", "Comments", false),
    b(Quotes, "p", Reply, "Reply to selected comment", "Comments", false),
    b(Quotes, "e", EditComment, "Edit selected comment", "Comments", false),
    b(Quotes, "X", DeleteComment, "Delete selected comment", "Comments", false),
    // ---- authors
    b(Authors, "enter", ShowAuthorQuotes, "Show this author's quotes", "Authors", true),
    b(Authors, "m", MuteAuthor, "Mute author", "Authors", true),
    b(Authors, "M", UnmuteAuthor, "Unmute author", "Authors", true),
    // ---- notifications
    b(Notifs, "enter", OpenNotif, "Open (marks read)", "Notifications", true),
    b(Notifs, "m", MarkAllRead, "Mark all as read", "Notifications", true),
    // ---- profile
    b(Profile, "u", UploadAvatar, "Upload profile picture (avatar)", "Profile", true),
    b(Profile, "x", RemoveAvatar, "Remove profile picture (avatar)", "Profile", true),
    b(Profile, "v", ViewAvatar, "View picture (avatar) in your image viewer", "Profile", true),
    b(Profile, "b", EditBio, "Edit bio", "Profile", true),
    b(Profile, "t", ProfileTab, "Quotes tab: top / recent / added", "Profile", true),
    b(Profile, "p", PinPick, "Pin one of your quotes (or change the pinned one)", "Profile", true),
    b(Profile, "s", ShowSaid, "Show all quotes said by this person", "Profile", false),
    b(Profile, "a", ShowAdded, "Show all quotes added by this person", "Profile", false),
    b(Profile, "right", ChipNext, "Next in \"Often quoted with\"", "Profile", false),
    b(Profile, "left", ChipPrev, "Previous in \"Often quoted with\"", "Profile", false),
    b(Profile, "enter", OpenChip, "Open the selected \"Often quoted with\" person", "Profile", false),
    b(Profile, "Y", LinkYes, "Yes, that author is me", "Profile", false),
    b(Profile, "N", LinkNo, "No, that author is not me", "Profile", false),
    b(Profile, "M", UnmuteProfile, "Unmute this author", "Profile", false),
    b(Profile, "U", Unpin, "Unpin your pinned quote", "Profile", false),
    b(Profile, "l", EditLayout, "Customise sections (show, hide, reorder)", "Profile", true),
    b(Profile, "n", NotifPrefs, "Notification settings", "Profile", false),
    b(Profile, "S", SessionsView, "Devices signed in to your account", "Profile", false),
    b(Profile, "esc", CloseProfile, "Back to your own profile", "Profile", false),
    // ---- recap
    b(Recap, "right,l,enter", NextSlide, "Next slide", "Recap", true),
    b(Recap, "left,h", PrevSlide, "Previous slide", "Recap", true),
    b(Recap, "", FirstSlide, "First slide (also Home)", "Recap", false),
    b(Recap, "", LastSlide, "Last slide (also End)", "Recap", false),
    b(Recap, "p", AutoPlay, "Auto-play the stories (7 s a slide)", "Recap", true),
    b(Recap, "o", ToggleOverview, "Overview page ↔ stories", "Recap", true),
    b(Recap, "[", PrevYear, "Previous year", "Recap", true),
    b(Recap, "]", NextYear, "Next year", "Recap", true),
];

/// `Space` then a key — which-key style (the popup lists these).
pub static LEADER: &[(char, Act, &str)] = &[
    ('t', Theme, "theme"),
    ('s', Sort, "sort"),
    ('f', Filter, "filter"),
    ('a', AddQuote, "add quote"),
    ('d', Daily, "quote of the day"),
    ('r', Random, "random"),
    ('y', Copy, "copy"),
    ('o', OpenWeb, "website"),
    ('i', ViewAvatar, "picture"),
    ('u', UploadAvatar, "upload avatar"),
    ('l', Login, "login"),
    ('R', Reload, "reload"),
    ('p', Palette, "palette"),
    ('h', Help, "help"),
    ('1', GoTab(0), "quotes"),
    ('2', GoTab(1), "authors"),
    ('3', GoTab(2), "notifs"),
    ('4', GoTab(3), "profile"),
    ('5', GoTab(4), "recap"),
    ('q', Quit, "quit"),
];

pub fn ctx_of_tab(t: usize) -> Ctx {
    [Quotes, Authors, Notifs, Profile, Recap][t.min(4)]
}

pub fn parse(spec: &str) -> Option<(KeyCode, KeyModifiers)> {
    if let Some(rest) = spec.strip_prefix("ctrl-") {
        return Some((KeyCode::Char(rest.chars().next()?), KeyModifiers::CONTROL));
    }
    let code = match spec {
        "space" => KeyCode::Char(' '),
        "enter" => KeyCode::Enter,
        "esc" => KeyCode::Esc,
        "tab" => KeyCode::Tab,
        "backtab" => KeyCode::BackTab,
        "up" => KeyCode::Up,
        "down" => KeyCode::Down,
        "left" => KeyCode::Left,
        "right" => KeyCode::Right,
        "pgup" => KeyCode::PageUp,
        "pgdn" => KeyCode::PageDown,
        "home" => KeyCode::Home,
        "end" => KeyCode::End,
        s if s.chars().count() == 1 => KeyCode::Char(s.chars().next()?),
        _ => return None,
    };
    Some((code, KeyModifiers::NONE))
}

fn spec_matches(spec: &str, ev: &KeyEvent) -> bool {
    let Some((code, mods)) = parse(spec) else { return false };
    let ctrl = ev.modifiers.contains(KeyModifiers::CONTROL);
    if mods.contains(KeyModifiers::CONTROL) {
        return ctrl && ev.code == code;
    }
    !ctrl && !ev.modifiers.contains(KeyModifiers::ALT) && ev.code == code
}

fn bind_matches(b: &Bind, ev: &KeyEvent) -> bool {
    !b.keys.is_empty() && b.keys.split(',').any(|k| spec_matches(k, ev))
}

/// Context-specific bindings win over global ones.
pub fn lookup(ctx: Ctx, ev: &KeyEvent) -> Option<Act> {
    BINDS
        .iter()
        .filter(|b| b.ctx == ctx)
        .chain(BINDS.iter().filter(|b| b.ctx == Global))
        .find(|b| bind_matches(b, ev))
        .map(|b| b.act)
}

pub fn leader_lookup(ev: &KeyEvent) -> Option<Act> {
    if let KeyCode::Char(c) = ev.code {
        LEADER.iter().find(|(k, _, _)| *k == c).map(|(_, a, _)| *a)
    } else {
        None
    }
}

/// Human-friendly key name for display.
pub fn pretty(spec: &str) -> String {
    if let Some(r) = spec.strip_prefix("ctrl-") {
        return format!("^{}", r.to_uppercase());
    }
    match spec {
        "space" => "␣".into(),
        "enter" => "⏎".into(),
        "esc" => "Esc".into(),
        "tab" => "Tab".into(),
        "backtab" => "⇧Tab".into(),
        "up" => "↑".into(),
        "down" => "↓".into(),
        "left" => "←".into(),
        "right" => "→".into(),
        "pgup" => "PgUp".into(),
        "pgdn" => "PgDn".into(),
        "home" => "Home".into(),
        "end" => "End".into(),
        s => s.into(),
    }
}
pub fn keys_label(b: &Bind) -> String {
    b.keys.split(',').filter(|k| !k.is_empty()).map(pretty).collect::<Vec<_>>().join(" / ")
}

fn hint_name(b: &Bind) -> &'static str {
    match b.act {
        Help => "help",
        Palette => "palette",
        Leader => "menu",
        Search => "search",
        Open => "open",
        Random => "random",
        VoteUp => "upvote",
        VoteDown => "downvote",
        AddQuote => "add",
        Comment => "comment",
        ShowAuthorQuotes => "quotes",
        MuteAuthor => "mute",
        UnmuteAuthor => "unmute",
        OpenNotif => "open",
        MarkAllRead => "read all",
        UploadAvatar => "upload picture",
        RemoveAvatar => "remove",
        ViewAvatar => "view",
        EditBio => "bio",
        PrevYear => "prev year",
        NextYear => "next year",
        PinQuote => "pin",
        ProfileTab => "tab",
        PinPick => "pin",
        EditLayout => "layout",
        NextSlide => "next",
        PrevSlide => "back",
        AutoPlay => "auto-play",
        ToggleOverview => "overview",
        _ => b.label,
    }
}

/// Hint-bar entries for a context: (key, label). Context keys first, global ones last.
pub fn hints(ctx: Ctx) -> Vec<(String, &'static str)> {
    BINDS
        .iter()
        .filter(|b| b.hint && b.ctx == ctx)
        .chain(BINDS.iter().filter(|b| b.hint && b.ctx == Global && ctx != Global))
        .map(|b| (pretty(b.keys.split(',').next().unwrap_or("")), hint_name(b)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_spec_parses() {
        for b in BINDS {
            for k in b.keys.split(',').filter(|k| !k.is_empty()) {
                assert!(parse(k).is_some(), "bad key spec {k:?} for {:?}", b.act);
            }
            assert!(!b.label.is_empty() && !b.group.is_empty());
        }
    }
    #[test]
    fn no_duplicate_or_shadowing_bindings() {
        let mut seen: HashSet<(Ctx, String)> = HashSet::new();
        for b in BINDS {
            for k in b.keys.split(',').filter(|k| !k.is_empty()) {
                assert!(seen.insert((b.ctx, k.to_string())), "duplicate {k:?} in {:?}", b.ctx);
            }
        }
        for b in BINDS.iter().filter(|b| b.ctx != Global) {
            for k in b.keys.split(',').filter(|k| !k.is_empty()) {
                assert!(!seen.contains(&(Global, k.to_string())), "{k:?} in {:?} shadows a global binding", b.ctx);
            }
        }
    }
    #[test]
    fn leader_keys_unique_and_documented() {
        let mut s = HashSet::new();
        for (k, _, l) in LEADER {
            assert!(s.insert(*k), "duplicate leader key {k}");
            assert!(!l.is_empty());
        }
    }
    #[test]
    fn lookup_prefers_context_and_handles_ctrl() {
        let ev = |c, m| KeyEvent::new(KeyCode::Char(c), m);
        assert_eq!(lookup(Quotes, &ev('u', KeyModifiers::NONE)), Some(VoteUp));
        assert_eq!(lookup(Profile, &ev('u', KeyModifiers::NONE)), Some(UploadAvatar));
        assert_eq!(lookup(Quotes, &ev('d', KeyModifiers::NONE)), Some(VoteDown));
        assert_eq!(lookup(Quotes, &ev('d', KeyModifiers::CONTROL)), Some(HalfDown));
        assert_eq!(lookup(Quotes, &ev('J', KeyModifiers::SHIFT)), Some(ScrollDown));
        assert_eq!(lookup(Notifs, &ev('z', KeyModifiers::NONE)), None);
        assert!(!hints(Quotes).is_empty());
    }
}
