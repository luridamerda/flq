//! Help screen, command palette, first-run tour.
use super::app::{App, ImgKind, Modal, ProtoSource};
use super::keys::{self, Act, BINDS, Ctx, LEADER};
use super::ui::centered;
use crate::config::Config;
use ratatui::{
    Frame,
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers},
    layout::{Constraint, Layout},
    prelude::*,
    widgets::*,
};

#[derive(Default)]
pub struct HelpState {
    pub section: usize,
    pub scroll: u16,
    pub filter: String,
    pub filtering: bool,
}

pub fn sections() -> Vec<&'static str> {
    let mut v: Vec<&'static str> = vec![];
    for b in BINDS {
        if !v.contains(&b.group) {
            v.push(b.group);
        }
    }
    v.extend(["Leader", "CLI", "About"]);
    v
}

const CLI: &[(&str, &str)] = &[
    ("flq", "launch this TUI"),
    ("flq card", "fastfetch-style random quote - instant, queue-backed"),
    ("flq card -s box|minimal", "other layouts; also --theme purple, -n 3, --watch 30"),
    ("flq random | get ID | list | search TERM", "plain text, or --json for scripts"),
    ("flq vote ID up|down|clear", "vote from the shell"),
    ("flq add \"text\" -a Author", "add a quote (-d date, -c context)"),
    ("flq comments ID · flq comment add ID \"…\"", "read and write comments"),
    ("flq avatar set FILE · rm · show", "profile picture (auto-resized to ≤512px)"),
    ("flq login USER · logout · whoami", "session management"),
    ("flq notifications · recap · profile", "your activity"),
    ("echo 'flq card' >> ~/.bashrc", "a quote on every new shell (fish: config.fish)"),
];

/// Lines for one help section (or everything matching `filter`).
fn entries(app: &App, st: &HelpState) -> Vec<(String, String, String)> {
    // (group, keys, label)
    let secs = sections();
    let mut all: Vec<(String, String, String)> = vec![];
    for b in BINDS {
        all.push((b.group.into(), if b.keys.is_empty() { "palette".into() } else { keys::keys_label(b) }, b.label.into()));
    }
    for (k, a, l) in LEADER {
        let _ = a;
        all.push(("Leader".into(), format!("␣ {k}"), (*l).into()));
    }
    for (k, l) in CLI {
        all.push(("CLI".into(), (*k).into(), (*l).into()));
    }
    let f = st.filter.to_lowercase();
    if !f.is_empty() {
        return all.into_iter().filter(|(g, k, l)| format!("{g} {k} {l}").to_lowercase().contains(&f)).collect();
    }
    let name = secs[st.section.min(secs.len() - 1)];
    if name == "About" {
        let img = match app.imgs.kind {
            ImgKind::Protocol => {
                let proto = app.imgs.source.as_ref().map(ProtoSource::label).unwrap_or("unknown");
                format!("graphics protocol ({proto})")
            }
            ImgKind::Glyph => "hi-res glyphs (braille, truecolor) - this terminal has no image protocol".into(),
            ImgKind::Off => "off".into(),
        };
        let p = |x: Option<std::path::PathBuf>| x.map(|p| p.display().to_string()).unwrap_or_default();
        return vec![
            ("About".into(), "version".into(), env!("CARGO_PKG_VERSION").into()),
            ("About".into(), "theme".into(), format!("{} (T cycles: terminal, purple, light, mono)", app.theme.name)),
            ("About".into(), "images".into(), img),
            ("About".into(), "telemetry".into(), if app.cfg.telemetry { "on (usage counts for Recap) - config: telemetry = false".into() } else { "off".into() }),
            ("About".into(), "config".into(), p(Config::path())),
            ("About".into(), "data".into(), Config::data_dir().display().to_string()),
            ("About".into(), "server".into(), app.cfg.api.clone()),
        ];
    }
    all.into_iter().filter(|(g, _, _)| g == name).collect()
}

pub fn draw_help(f: &mut Frame, app: &App, st: &HelpState) {
    let t = &app.theme;
    let area = centered(f.area(), f.area().width.saturating_sub(6).min(110), f.area().height.saturating_sub(4));
    f.render_widget(Clear, area);
    let block = Block::bordered().border_type(BorderType::Rounded).border_style(t.accent()).style(t.base()).title(Line::from(vec![
        Span::styled(" Help ", t.chip()),
        Span::styled("  guide to every shortcut ", t.dim()),
    ]));
    let inner = block.inner(area);
    f.render_widget(block, area);
    let [main, foot] = Layout::vertical([Constraint::Min(1), Constraint::Length(1)]).areas(inner);
    let [left, right] = Layout::horizontal([Constraint::Length(18), Constraint::Min(20)]).areas(main);
    let secs = sections();
    let items: Vec<ListItem> = secs
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let on = i == st.section && st.filter.is_empty();
            ListItem::new(Line::from(vec![Span::styled(if on { "▌" } else { " " }, t.accent()), Span::styled(format!(" {s}"), if on { t.bold() } else { t.dim() })]))
        })
        .collect();
    f.render_widget(List::new(items).block(Block::new().borders(Borders::RIGHT).border_style(t.border())), left);

    let rows = entries(app, st);
    let kw = rows.iter().map(|(_, k, _)| k.chars().count()).max().unwrap_or(8).clamp(8, 38);
    let mut lines: Vec<Line> = vec![];
    if !st.filter.is_empty() {
        lines.push(Line::from(Span::styled(format!("{} match(es) for “{}”", rows.len(), st.filter), t.dim())));
        lines.push(Line::raw(""));
    }
    for (g, k, l) in &rows {
        let mut spans = vec![Span::styled(format!(" {:<w$}  ", k, w = kw), t.keycap()), Span::styled(l.clone(), t.base())];
        if !st.filter.is_empty() {
            spans.push(Span::styled(format!("  · {g}"), t.dim()));
        }
        lines.push(Line::from(spans));
    }
    f.render_widget(Paragraph::new(lines).scroll((st.scroll, 0)).wrap(Wrap { trim: false }), right.inner(Margin::new(1, 0)));
    let hint = if st.filtering {
        Line::from(vec![Span::styled(" filter: ", t.keycap()), Span::raw(st.filter.clone()), Span::styled("█", t.dim())])
    } else {
        Line::from(vec![
            Span::styled(" ←/→ ", t.keycap()), Span::styled("section  ", t.dim()),
            Span::styled("j/k ", t.keycap()), Span::styled("scroll  ", t.dim()),
            Span::styled("/ ", t.keycap()), Span::styled("search all  ", t.dim()),
            Span::styled("Esc ", t.keycap()), Span::styled("close", t.dim()),
        ])
    };
    f.render_widget(Paragraph::new(hint), foot);
}

pub fn help_key(app: &mut App, k: KeyEvent) {
    let n = sections().len();
    let Some(Modal::Help(st)) = &mut app.modal else { return };
    if st.filtering {
        match k.code {
            KeyCode::Esc => {
                st.filtering = false;
                st.filter.clear();
            }
            KeyCode::Enter => st.filtering = false,
            KeyCode::Backspace => {
                st.filter.pop();
            }
            KeyCode::Char(c) => {
                st.filter.push(c);
                st.scroll = 0;
            }
            _ => {}
        }
        return;
    }
    match k.code {
        KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('?') => {
            if st.filter.is_empty() {
                app.modal = None;
            } else {
                st.filter.clear();
            }
        }
        KeyCode::Char('/') => {
            st.filtering = true;
            st.filter.clear();
        }
        KeyCode::Right | KeyCode::Char('l') | KeyCode::Tab => {
            st.section = (st.section + 1) % n;
            st.scroll = 0;
        }
        KeyCode::Left | KeyCode::Char('h') | KeyCode::BackTab => {
            st.section = (st.section + n - 1) % n;
            st.scroll = 0;
        }
        KeyCode::Down | KeyCode::Char('j') => st.scroll = st.scroll.saturating_add(1),
        KeyCode::Up | KeyCode::Char('k') => st.scroll = st.scroll.saturating_sub(1),
        KeyCode::PageDown => st.scroll = st.scroll.saturating_add(10),
        KeyCode::PageUp => st.scroll = st.scroll.saturating_sub(10),
        KeyCode::Char(c @ '1'..='9') => {
            st.section = (c as usize - '1' as usize).min(n - 1);
            st.scroll = 0;
        }
        _ => {}
    }
}

// ------------------------------------------------------------------ palette

pub struct PItem {
    pub ctx: Ctx,
    pub act: Act,
    pub label: &'static str,
    pub group: &'static str,
    pub keys: String,
}

fn subseq_score(hay: &str, needle: &str) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    let h: Vec<char> = hay.to_lowercase().chars().collect();
    let (mut i, mut score, mut last) = (0usize, 0usize, 0usize);
    for nc in needle.to_lowercase().chars().filter(|c| !c.is_whitespace()) {
        let pos = h[i..].iter().position(|c| *c == nc)? + i;
        score += pos - last;
        last = pos + 1;
        i = pos + 1;
    }
    Some(score)
}

pub fn palette_items(query: &str) -> Vec<PItem> {
    let mut seen: Vec<Act> = vec![];
    let mut out: Vec<(usize, PItem)> = vec![];
    for b in BINDS {
        if seen.contains(&b.act) {
            continue;
        }
        seen.push(b.act);
        if let Some(s) = subseq_score(&format!("{} {}", b.group, b.label), query) {
            let keys = if b.keys.is_empty() { String::new() } else { keys::keys_label(b) };
            out.push((s, PItem { ctx: b.ctx, act: b.act, label: b.label, group: b.group, keys }));
        }
    }
    out.sort_by_key(|(s, _)| *s);
    out.into_iter().map(|(_, p)| p).collect()
}

pub fn draw_palette(f: &mut Frame, app: &App, input: &str, sel: usize) {
    let t = &app.theme;
    let h = 16.min(f.area().height.saturating_sub(2));
    let area = centered(f.area(), 66.min(f.area().width.saturating_sub(2)), h);
    f.render_widget(Clear, area);
    let block = Block::bordered().border_type(BorderType::Rounded).border_style(t.accent()).style(t.base()).title(Span::styled(" Command palette ", t.chip()));
    let inner = block.inner(area);
    f.render_widget(block, area);
    let [inp, list] = Layout::vertical([Constraint::Length(2), Constraint::Min(1)]).areas(inner);
    f.render_widget(Paragraph::new(Line::from(vec![Span::styled(" ❯ ", t.keycap()), Span::raw(input.to_string()), Span::styled("█", t.dim())])).block(Block::new().borders(Borders::BOTTOM).border_style(t.border())), inp);
    let items = palette_items(input);
    let rows: Vec<ListItem> = items
        .iter()
        .map(|p| {
            ListItem::new(Line::from(vec![
                Span::styled(format!(" {:<13}", p.group), t.dim()),
                Span::styled(p.label, t.base()),
                Span::styled(if p.keys.is_empty() { String::new() } else { format!("   {}", p.keys) }, t.keycap()),
            ]))
        })
        .collect();
    let mut st = ListState::default();
    st.select(if items.is_empty() { None } else { Some(sel.min(items.len() - 1)) });
    f.render_stateful_widget(List::new(rows).highlight_style(t.selected()), list, &mut st);
}

pub fn palette_key(app: &mut App, k: KeyEvent) {
    let Some(Modal::Palette { input, sel }) = &mut app.modal else { return };
    let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
    match k.code {
        KeyCode::Esc => app.modal = None,
        KeyCode::Down | KeyCode::Tab => *sel += 1,
        KeyCode::Char('n') if ctrl => *sel += 1,
        KeyCode::Up | KeyCode::BackTab => *sel = sel.saturating_sub(1),
        KeyCode::Char('p') if ctrl => *sel = sel.saturating_sub(1),
        KeyCode::Backspace => {
            input.pop();
            *sel = 0;
        }
        KeyCode::Char(c) if !ctrl => {
            input.push(c);
            *sel = 0;
        }
        KeyCode::Enter => {
            let items = palette_items(input);
            let i = (*sel).min(items.len().saturating_sub(1));
            let pick = items.get(i).map(|p| (p.ctx, p.act));
            app.modal = None;
            if let Some((ctx, act)) = pick {
                let tab = match ctx {
                    Ctx::Quotes => Some(0),
                    Ctx::Authors => Some(1),
                    Ctx::Notifs => Some(2),
                    Ctx::Profile => Some(3),
                    Ctx::Recap => Some(4),
                    Ctx::Global => None,
                };
                if let Some(t) = tab.filter(|t| *t != app.tab) {
                    app.set_tab(t);
                }
                app.act(act);
            }
        }
        _ => {}
    }
}

// ------------------------------------------------------------------ tour

const TOUR: [(&str, &[&str]); 3] = [
    (
        "Welcome to flq ❝",
        &[
            "A fast terminal client for quotes.fiatlinux.it.",
            "",
            "Five tabs - switch with Tab or the keys 1-5:",
            "  1 Quotes   2 Authors   3 Notifications   4 Profile   5 Recap",
            "",
            "Quotes load live, and search filters instantly as you type.",
            "Not logged in? You only see a preview - press L to log in.",
        ],
    ),
    (
        "Moving around",
        &[
            "  j / k  or ↑ / ↓     move          g / G    top / bottom",
            "  /                   search        Esc      clear / back",
            "  Enter               open a quote and load its comments",
            "  u / d               upvote / downvote (again = clear)",
            "  c                   write a comment   [ ]  pick a comment",
            "  r                   random quote      a    add a quote",
            "  s / F               sort / filter     y    copy to clipboard",
            "",
            "Mouse works too: click tabs and rows, scroll with the wheel.",
        ],
    ),
    (
        "You are never lost",
        &[
            "  ?          full help with every shortcut (searchable)",
            "  :  or ^P   command palette - type to find any action",
            "  Space      leader menu: a key hint popup (which-key)",
            "  T          cycle themes: terminal · purple · light · mono",
            "",
            "The bottom bar always shows the keys that matter right now.",
            "Profile tab: u uploads your profile picture.",
        ],
    ),
];

pub fn draw_tour(f: &mut Frame, app: &App, step: u8) {
    let t = &app.theme;
    let (title, body) = TOUR[(step as usize).min(2)];
    let area = centered(f.area(), 74.min(f.area().width.saturating_sub(2)), (body.len() as u16 + 6).min(f.area().height));
    f.render_widget(Clear, area);
    let block = Block::bordered().border_type(BorderType::Rounded).border_style(t.accent()).style(t.base()).title(Span::styled(format!(" {title} "), t.chip()));
    let inner = block.inner(area);
    f.render_widget(block, area);
    let [text, foot] = Layout::vertical([Constraint::Min(1), Constraint::Length(1)]).areas(inner.inner(Margin::new(2, 1)));
    f.render_widget(Paragraph::new(body.iter().map(|l| Line::from(*l)).collect::<Vec<_>>()), text);
    let dots: String = (0..3).map(|i| if i == step as usize { '●' } else { '○' }).collect::<Vec<_>>().iter().map(|c| format!("{c} ")).collect();
    f.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(dots, t.accent()),
            Span::styled("  Enter/→ next · ← back · Esc skip", t.dim()),
        ])),
        foot,
    );
}

pub fn tour_key(app: &mut App, k: KeyEvent) {
    let Some(Modal::Tour(step)) = &mut app.modal else { return };
    match k.code {
        KeyCode::Enter | KeyCode::Right | KeyCode::Char('l') | KeyCode::Char(' ') => {
            if *step >= 2 {
                finish_tour(app);
            } else {
                *step += 1;
            }
        }
        KeyCode::Left | KeyCode::Char('h') => *step = step.saturating_sub(1),
        KeyCode::Esc | KeyCode::Char('q') => finish_tour(app),
        _ => {}
    }
}
fn finish_tour(app: &mut App) {
    app.modal = None;
    if !app.cfg.tour_done {
        app.cfg.tour_done = true;
        let _ = app.cfg.save();
    }
    app.toast("press ? any time for help · : for the command palette");
}
