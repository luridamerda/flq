//! The Profile tab (yours or someone else's) and its three editors: sections layout,
//! notification settings and signed-in devices.
use super::app::*;
use super::ui::{block, centered, draw_avatar, empty_state, nc, trunc, wrap};
use crate::model::*;
use crate::profile::{self, QTABS};
use crate::theme::Theme;
use crossterm::event::{KeyCode, KeyEvent};
use unicode_width::UnicodeWidthStr;
use ratatui::{
    layout::{Constraint, Layout, Margin, Rect},
    prelude::*,
    widgets::*,
};
use serde_json::Value;

pub fn draw(f: &mut Frame, app: &mut App, body: Rect) {
    let t = app.theme.clone();
    let other = app.viewing.is_some();
    let title = if other { " Profile · esc to go back " } else { " Profile " };
    let blk = block(&t, Line::from(vec![Span::styled(title, t.bold())]));
    let inner = blk.inner(body);
    f.render_widget(blk, body);
    let Some(me) = app.viewing.clone().or_else(|| app.me.clone()) else {
        empty_state(f, &t, inner, "☺", if app.client.logged_in() { "loading your profile…" } else { "log in to see your profile" }, "press L");
        return;
    };
    let name = text(&me["username"]).unwrap_or_default();
    let url = abs_url(&me["avatar_url"]);
    let wide = inner.width >= 70;
    let (aw, ah) = if wide { (26u16, 13u16) } else { (12, 6) };
    let [left, right] = if wide { Layout::horizontal([Constraint::Length(aw + 4), Constraint::Min(20)]).areas(inner) } else { Layout::vertical([Constraint::Length(ah + 1), Constraint::Min(5)]).areas(inner) };
    let ar = Rect::new(left.x + 2, left.y + 1, aw.min(left.width.saturating_sub(2)), ah.min(left.height.saturating_sub(1)));
    draw_avatar(f, app, ar, url.as_deref(), &name);
    if !other {
        let cap = if url.is_some() { "v view · u replace · x remove" } else { "no picture yet - press u to upload" };
        if wide && left.height > ah + 2 {
            f.render_widget(Paragraph::new(Span::styled(cap, t.dim())), Rect::new(left.x + 2, ar.bottom(), left.width.saturating_sub(2), 1));
        }
    }
    let area = right.inner(Margin::new(2, 1));
    let lines = lines(app, &me, &name, area.width as usize, &t);
    let max = lines.len().saturating_sub(area.height as usize) as u16;
    app.pscroll = app.pscroll.min(max);
    f.render_widget(Paragraph::new(lines).scroll((app.pscroll, 0)), area);
}

// ------------------------------------------------------------------ cards

/// A bordered section card, like the app's: `╭─ Title ───── action ─╮` around `body`.
fn card(title: &str, action: Option<&str>, body: Vec<Line<'static>>, w: usize, t: &Theme) -> Vec<Line<'static>> {
    let inner = w.saturating_sub(4);
    let head_l = format!("╭─ {title} ");
    let head_r = action.map(|a| format!(" {a} ─")).unwrap_or_default();
    let fill = w.saturating_sub(UnicodeWidthStr::width(head_l.as_str()) + UnicodeWidthStr::width(head_r.as_str()) + 1);
    let mut out = vec![Line::from(vec![
        Span::styled(head_l, Style::new().fg(t.accent).bold()),
        Span::styled("─".repeat(fill), t.border()),
        Span::styled(head_r, t.dim()),
        Span::styled("╮", t.border()),
    ])];
    for mut l in body {
        let used: usize = l.spans.iter().map(|s| UnicodeWidthStr::width(s.content.as_ref())).sum();
        let mut spans = vec![Span::styled("│ ", t.border())];
        spans.append(&mut l.spans);
        spans.push(Span::raw(" ".repeat(inner.saturating_sub(used))));
        spans.push(Span::styled(" │", t.border()));
        out.push(Line::from(spans));
    }
    out.push(Line::from(Span::styled(format!("╰{}╯", "─".repeat(w.saturating_sub(2))), t.border())));
    out
}
fn dim(s: impl Into<String>, t: &Theme) -> Line<'static> {
    Line::from(Span::styled(s.into(), t.dim()))
}
/// A stat tile: big value, label, dim subtitle lines.
fn tile(value: i64, label: &str, sub: &str, t: &Theme) -> Vec<Line<'static>> {
    let mut l = vec![Line::from(Span::styled(value.to_string(), t.accent().bold())), Line::from(Span::styled(label.to_string(), t.bold()))];
    l.extend(sub.split('\n').filter(|s| !s.is_empty()).map(|s| dim(s.to_string(), t)));
    l
}
fn side_by_side(a: Vec<Line<'static>>, b: Vec<Line<'static>>, half: usize) -> Vec<Line<'static>> {
    (0..a.len().max(b.len()))
        .map(|i| {
            let mut spans = vec![];
            let mut used = 0;
            if let Some(l) = a.get(i) {
                used = l.spans.iter().map(|s| UnicodeWidthStr::width(s.content.as_ref())).sum();
                spans.extend(l.spans.clone());
            }
            spans.push(Span::raw(" ".repeat(half.saturating_sub(used))));
            if let Some(l) = b.get(i) {
                spans.extend(l.spans.clone());
            }
            Line::from(spans)
        })
        .collect()
}
fn quote_tile(q: &Quote, w: usize, t: &Theme) -> Vec<Line<'static>> {
    let mut out = vec![];
    for l in wrap(&q.content.replace('\n', " "), w.saturating_sub(2).max(10)).into_iter().take(4) {
        out.push(Line::from(vec![Span::styled("▎ ", t.accent()), Span::styled(l, t.base())]));
    }
    let mut a = format!(" - {}", if q.authors.is_empty() { "Unknown".to_string() } else { q.author_names() });
    if let Some(d) = &q.date {
        a.push_str(&format!(" · {d}"));
    }
    let score = q.score();
    let mut meta = vec![Span::styled(trunc(&a, w.saturating_sub(16)), t.dim()), Span::styled(format!("  {}{}", if score > 0 { "▲" } else if score < 0 { "▼" } else { "•" }, score.abs()), Style::new().fg(if score >= 0 { t.up } else { t.down }))];
    if q.comments > 0 {
        meta.push(Span::styled(format!("  ↳{}", q.comments), t.dim()));
    }
    out.push(Line::from(meta));
    out
}
fn quotes_of(v: &Value) -> Vec<Quote> {
    v.as_array().map(|a| a.iter().map(Quote::from_value).collect()).unwrap_or_default()
}
fn month3(created: &str) -> Option<String> {
    let mut it = created.get(..10)?.split('-');
    let y = it.next()?;
    let m: usize = it.next()?.parse().ok()?;
    Some(format!("{} {y}", crate::recap::month_name(m as u32).get(..3)?))
}

/// Per-year histogram: every year between the first and the last, tallest = peak.
fn year_chart(years: &[(i64, i64)], wi: usize, t: &Theme) -> Vec<Line<'static>> {
    const L: [&str; 9] = [" ", "▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"];
    let (Some(first), Some(last)) = (years.iter().map(|y| y.0).min(), years.iter().map(|y| y.0).max()) else { return vec![] };
    let mut all: Vec<(i64, i64)> = (first..=last).map(|y| (y, years.iter().find(|x| x.0 == y).map_or(0, |x| x.1))).collect();
    let cols = (wi / 6).max(1);
    if all.len() > cols {
        all = all.split_off(all.len() - cols);
    }
    let max = all.iter().map(|y| y.1).max().unwrap_or(0).max(1);
    let peak = all.iter().position(|y| y.1 == max && y.1 > 0);
    let rows = 5usize;
    let mut out = vec![];
    for r in 0..rows {
        let below = (rows - 1 - r) * 8;
        let mut sp = vec![];
        for (i, (_, n)) in all.iter().enumerate() {
            let lvl = if *n <= 0 { 0 } else { (((*n as f64 / max as f64) * (rows * 8) as f64).ceil() as usize).max(1) };
            let c = lvl.saturating_sub(below).min(8);
            let st = if Some(i) == peak { t.accent().bold() } else { Style::new().fg(t.accent2) };
            sp.push(Span::styled(format!("  {}  ", L[c].repeat(2)), st));
        }
        out.push(Line::from(sp));
    }
    out.push(Line::from(all.iter().map(|(_, n)| Span::styled(format!("{n:^6}"), t.bold())).collect::<Vec<_>>()));
    out.push(Line::from(all.iter().map(|(y, _)| Span::styled(format!("{y:^6}"), t.dim())).collect::<Vec<_>>()));
    out
}

fn lines(app: &App, me: &Value, name: &str, w: usize, t: &Theme) -> Vec<Line<'static>> {
    let other = app.viewing.is_some();
    let wi = w.saturating_sub(4);
    let linked = me["author"].is_object();
    let st = &me["stats"];
    let said = int(&st["quotes_said"]).unwrap_or(0);

    // ---- header
    let mut o: Vec<Line> = vec![Line::from(vec![Span::styled(name.to_string(), Style::new().fg(nc(name)).bold())])];
    if int(&me["original_fiatlinux"]) == Some(1) || me["original_fiatlinux"].as_bool() == Some(true) {
        o[0].spans.push(Span::styled("  ★ original member", Style::new().fg(t.warn)));
    }
    if int(&me["is_admin"]) == Some(1) || me["is_admin"].as_bool() == Some(true) {
        o[0].spans.push(Span::styled("  ⚙ admin", Style::new().fg(t.accent2)));
    }
    let mut sub = vec![];
    if let Some(a) = me["author"]["name"].as_str() {
        sub.push(format!("Quoted as {}", clean(a)));
    }
    if let Some(j) = text(&me["created_at"]).as_deref().and_then(month3) {
        sub.push(format!("joined {j}"));
    }
    if !sub.is_empty() {
        o.push(dim(sub.join(" · "), t));
    }
    o.push(Line::raw(""));
    if let Some(b) = text(&me["bio"]) {
        o.extend(wrap(&b, w).into_iter().map(|l| Line::from(Span::styled(l, t.base()))));
    }
    if !other {
        o.push(dim(if me["bio"].is_null() || text(&me["bio"]).is_none() { "b  Add a bio" } else { "b  Edit bio" }, t));
    }
    if other && app.viewing_muted {
        o.push(Line::raw(""));
        o.extend(card("Muted", Some("M unmute"), vec![dim(format!("{}'s quotes are hidden from your feed and the list.", me["author"]["name"].as_str().map(clean).unwrap_or_else(|| name.to_string())), t)], w, t));
    }
    // ---- "Are you … in the quotes?"
    if !other && let Some(links) = me["pending_author_links"].as_array() {
        for a in links {
            o.push(Line::raw(""));
            let mut body: Vec<Line> = vec![];
            body.extend(wrap("An admin suggested linking this author to your account. Its quotes then count as yours and you can pin one.", wi).into_iter().map(|l| dim(l, t)));
            o.extend(card(&format!("Are you “{}” in the quotes?", text(&a["name"]).unwrap_or_default()), Some("Y yes · N no"), body, w, t));
        }
    }

    // ---- sections, in the user's layout order, with the app's visibility rules
    let layout = app.profile_layout();
    let tabs = app.profile_tabs();
    let year = app.recap.index.as_ref().and_then(|i| i.default_year());
    let years: Vec<(i64, i64)> = st["quotes_per_year"].as_array().map(|a| a.iter().map(|y| (int(&y["year"]).unwrap_or(0), int(&y["count"]).unwrap_or(0))).collect()).unwrap_or_default();
    let with = app.quoted_with();
    let no_links = me["pending_author_links"].as_array().is_none_or(|a| a.is_empty());
    for sec in layout.visible() {
        let visible = match sec {
            "recap" => !other && year.is_some(),
            "pinned" => {
                if !linked {
                    !other && no_links
                } else {
                    !other || me["pinned"].is_object()
                }
            }
            "stats" => true,
            "per_year" => !years.is_empty(),
            "likes" => linked && said > 0,
            "quotes" => !tabs.is_empty(),
            "quoted_with" => !with.is_empty(),
            _ => false,
        };
        if !visible {
            continue;
        }
        o.push(Line::raw(""));
        match sec {
            "recap" => {
                let y = year.unwrap_or(0);
                let body = vec![Line::from(Span::styled(format!("Your {y} Recap is here"), t.bold())), dim("Your year in quotes, and the group's.", t)];
                o.extend(card("Recap", Some("5 open"), body, w, t));
            }
            "pinned" => {
                let mut body: Vec<Line> = vec![];
                if !linked {
                    body.extend(wrap("Not linked to an author yet. Once an admin links you to your name in the quotes, your stats appear and you can pin one.", wi).into_iter().map(|l| dim(l, t)));
                } else if me["pinned"].is_object() {
                    body.extend(quote_tile(&Quote::from_value(&me["pinned"]), wi, t));
                } else {
                    body.push(dim("Pin one of your quotes to show it here.", t));
                }
                let act = (!other && linked).then_some(if me["pinned"].is_object() { "p change" } else { "p pin one" });
                o.extend(card("Pinned quote", act, body, w, t));
            }
            "stats" => {
                let half = wi / 2;
                let said_t = tile(said, "Quotes said", &crate::profile::said_range(st["first_quote_date"].as_str(), st["latest_quote_date"].as_str(), crate::profile::today()).unwrap_or_default(), t);
                let added_t = tile(int(&st["quotes_added"]).unwrap_or(0), "Quotes added", "to the collection", t);
                let n = int(&st["commented_quotes"]).unwrap_or(0);
                let on = match n {
                    0 => "on quotes".to_string(),
                    1 => "on 1 quote".to_string(),
                    n => format!("on {n} quotes"),
                };
                let c = int(&st["comments"]).unwrap_or(0);
                let mut body = side_by_side(said_t, added_t, half);
                body.push(Line::raw(""));
                body.extend(tile(c, if c == 1 { "Comment" } else { "Comments" }, &on, t));
                o.extend(card("Quotes and comments", Some("s said · a added"), body, w, t));
            }
            "per_year" => o.extend(card("Quotes said per year", None, year_chart(&years, wi, t), w, t)),
            "likes" => {
                let up = int(&st["upvotes_received"]).unwrap_or(0);
                let mut body = side_by_side(tile(up, if up == 1 { "Upvote" } else { "Upvotes" }, "on quotes said", t), tile(int(&st["score_received"]).unwrap_or(0), "Net score", "upvotes minus downvotes", t), wi / 2);
                if me["most_commented"].is_object() {
                    let q = Quote::from_value(&me["most_commented"]);
                    body.push(Line::raw(""));
                    body.push(Line::from(Span::styled(format!("Most commented · {} {}", q.comments, if q.comments == 1 { "comment" } else { "comments" }), t.accent())));
                    body.extend(quote_tile(&q, wi, t));
                }
                o.extend(card("Likes received", None, body, w, t));
            }
            "quotes" => {
                let cur = if tabs.contains(&app.ptab) { app.ptab } else { tabs[0] };
                let mut body: Vec<Line> = vec![];
                if tabs.len() > 1 {
                    let mut chips = vec![];
                    for i in &tabs {
                        chips.push(Span::styled(format!(" {} ", QTABS[*i].1), if *i == cur { t.chip() } else { t.dim() }));
                        chips.push(Span::raw(" "));
                    }
                    body.push(Line::from(chips));
                    body.push(Line::raw(""));
                }
                let key = ["top_quotes", "recent_quotes", "recently_added"][cur];
                for (i, q) in quotes_of(&me[key]).iter().enumerate() {
                    if i > 0 {
                        body.push(Line::raw(""));
                    }
                    body.extend(quote_tile(q, wi, t));
                }
                let action = if tabs.len() > 1 { "t switch · s/a view all" } else { "s/a view all" };
                let title = if tabs.len() > 1 { "Quotes".to_string() } else { QTABS[cur].2.to_string() };
                o.extend(card(&title, Some(action), body, w, t));
            }
            "quoted_with" => {
                let mut body: Vec<Line> = vec![];
                for (i, x) in with.iter().enumerate() {
                    let n = text(&x["name"]).unwrap_or_default();
                    let c = int(&x["count"]).unwrap_or(0);
                    let sel = i == app.pchip;
                    let st = if sel { t.selected() } else { Style::new() };
                    body.push(Line::from(vec![
                        Span::styled(if sel { "› " } else { "  " }, t.accent()),
                        Span::styled(n.clone(), st.fg(nc(&n))),
                        Span::styled(format!(" · {c}"), st),
                        Span::styled(if c == 1 { "   1 quote together".to_string() } else { format!("   {c} quotes together") }, t.dim()),
                    ]));
                }
                o.extend(card("Often quoted with", Some("←/→ ⏎ open"), body, w, t));
            }
            _ => {}
        }
    }
    if !other {
        o.push(Line::raw(""));
        o.push(dim("l  Customize profile · S devices · n notification settings", t));
    }
    o
}

// ------------------------------------------------------------------ modals

fn frame(f: &mut Frame, t: &Theme, w: u16, h: u16, title: &str) -> Rect {
    let area = centered(f.area(), w, h);
    f.render_widget(Clear, area);
    let blk = Block::bordered().border_type(BorderType::Rounded).border_style(t.accent()).style(t.base()).title(Span::styled(format!(" {title} "), t.chip()));
    let inner = blk.inner(area);
    f.render_widget(blk, area);
    inner.inner(Margin::new(1, 0))
}
fn row(sel: bool, mark: &str, label: String, t: &Theme) -> Line<'static> {
    let st = if sel { t.selected() } else { t.base() };
    Line::from(vec![Span::styled(if sel { "› " } else { "  " }, t.accent()), Span::styled(format!("{mark} {label}"), st)])
}
fn check(on: bool) -> &'static str {
    if on { "[x]" } else { "[ ]" }
}

pub fn draw_modal(f: &mut Frame, app: &App, m: &Modal) {
    let t = &app.theme;
    match m {
        Modal::Layout(e) => {
            let area = frame(f, t, 56, (e.rows.len() + e.tabs.len() + 7) as u16, "Customize profile");
            let mut l = vec![];
            for (i, (id, on)) in e.rows.iter().enumerate() {
                let locked = profile::SECTIONS.iter().any(|s| s.0 == *id && s.2);
                l.push(row(e.sel == i, if locked { "[•]" } else { check(*on) }, format!("{}{}", profile::section_title(id), if locked { "  (always shown)" } else { "" }), t));
            }
            l.push(Line::from(Span::styled("  quote tabs", t.dim())));
            for (i, (id, on)) in e.tabs.iter().enumerate() {
                let name = QTABS.iter().find(|q| q.0 == *id).map(|q| q.2).unwrap_or("");
                l.push(row(e.sel == e.rows.len() + i, check(*on), name.to_string(), t));
            }
            l.push(Line::raw(""));
            l.push(Line::from(Span::styled("Everyone who opens your profile sees it this way.", t.dim())));
            l.push(Line::from(Span::styled("Sections with nothing to show stay hidden.", t.dim())));
            l.push(Line::from(Span::styled("space show/hide · J/K reorder · ⏎ save · esc cancel", t.dim())));
            f.render_widget(Paragraph::new(l), area);
        }
        Modal::Prefs(e) => {
            let area = frame(f, t, 54, (e.items.len() + 6) as u16, "Notification settings");
            let mut l: Vec<Line> = e.items.iter().enumerate().map(|(i, (k, on))| row(e.sel == i, check(*on), k.replace('_', " "), t)).collect();
            if e.items.is_empty() {
                l.push(Line::from(Span::styled("no categories", t.dim())));
            }
            l.push(Line::raw(""));
            l.push(Line::from(Span::styled(if e.push { "push is available on this server (mobile app)" } else { "push not set up on the server" }, t.dim())));
            l.push(Line::from(Span::styled("space toggle · ⏎ save · esc cancel", t.dim())));
            f.render_widget(Paragraph::new(l), area);
        }
        Modal::Sessions(sv) => {
            let n = sv.list.as_ref().map_or(1, |l| l.len().max(1));
            let area = frame(f, t, 78, (n as u16 * 2 + 5).min(f.area().height), "Devices signed in");
            let mut l: Vec<Line> = vec![];
            match &sv.list {
                None => l.push(Line::from(Span::styled("loading…", t.dim()))),
                Some(list) if list.is_empty() => l.push(Line::from(Span::styled("no sessions", t.dim()))),
                Some(list) => {
                    for (i, s) in list.iter().enumerate() {
                        let cur = if s.current { "  ← this device" } else { "" };
                        let v = s.version.as_deref().map(|v| format!(" {v}")).unwrap_or_default();
                        l.push(row(sv.sel == i, "•", format!("{} · {}{}{}", crate::model::clean(&s.app), crate::model::clean(&s.device), crate::model::clean(&v), cur), t));
                        let when = s.last_used.as_deref().or(s.created.as_deref()).unwrap_or("");
                        l.push(Line::from(Span::styled(format!("      {} · last used {}", s.ip.as_deref().map(crate::model::clean).unwrap_or_default(), when), t.dim())));
                    }
                }
            }
            l.push(Line::raw(""));
            l.push(Line::from(Span::styled("x sign out selected · D sign out all others · r refresh · esc close", t.dim())));
            f.render_widget(Paragraph::new(l), area);
        }
        Modal::Pin(pk) => draw_pin(f, app, pk),
        _ => {}
    }
}

fn draw_pin(f: &mut Frame, app: &App, pk: &PinPicker) {
    let t = &app.theme;
    let area = f.area();
    let (w, h) = (area.width.saturating_sub(4).min(92), area.height.saturating_sub(2));
    let inner = frame(f, t, w, h, "Pin a quote");
    let wi = inner.width as usize;
    let list = pk.list();
    let total = pk.all.as_ref().map_or(0, |a| a.len());
    let mut head: Vec<Line> = vec![];
    if let Some(q) = &pk.pinned {
        head.push(Line::from(vec![Span::styled("◆ ", t.accent()), Span::styled("Pinned now", t.bold()), Span::styled("   U unpin", t.dim())]));
        head.extend(quote_tile(q, wi, t));
        head.push(Line::raw(""));
    }
    if total > 5 {
        let q = if pk.searching { format!("{}▏", pk.query) } else if pk.query.is_empty() { "Search your quotes  (/)".to_string() } else { pk.query.clone() };
        head.push(Line::from(vec![Span::styled("⌕ ", t.accent()), Span::styled(q, if pk.searching { t.base() } else { t.dim() })]));
    }
    let hint = if pk.query.is_empty() {
        if pk.pinned.is_some() { "Press ⏎ on a quote to pin it instead".to_string() } else { "Press ⏎ on a quote to pin it".to_string() }
    } else {
        format!("{} {}", list.len(), if list.len() == 1 { "match" } else { "matches" })
    };
    let sort = if list.len() > 1 || pk.sort != 0 { format!("   ⇅ {} · s", crate::profile::PIN_SORTS[pk.sort].1) } else { String::new() };
    head.push(Line::from(vec![Span::styled(hint, t.dim()), Span::styled(sort, t.dim())]));
    head.push(Line::raw(""));
    let hh = (head.len() as u16).min(inner.height.saturating_sub(3));
    let [top, rest] = Layout::vertical([Constraint::Length(hh), Constraint::Min(1)]).areas(inner);
    f.render_widget(Paragraph::new(head), top);
    let [listarea, foot] = Layout::vertical([Constraint::Min(1), Constraint::Length(1)]).areas(rest);
    f.render_widget(Paragraph::new(Span::styled("↑↓ move · ⏎ pin · / search · s sort · U unpin · esc close", t.dim())), foot);
    let Some(all) = &pk.all else {
        return f.render_widget(Paragraph::new(Span::styled("loading your quotes…", t.dim())), listarea);
    };
    if list.is_empty() {
        let (title, sub) = if all.is_empty() && pk.pinned.is_none() {
            ("No quotes to pin yet", "Quotes credited to you show up here.")
        } else if pk.query.is_empty() {
            ("No other quotes", "Your pinned quote is the only one credited to you.")
        } else {
            ("No matching quotes", "")
        };
        return empty_state(f, t, listarea, "◆", title, sub);
    }
    let mut lines: Vec<Line> = vec![];
    let mut sel_span = (0usize, 0usize);
    for (n, &i) in list.iter().enumerate() {
        let mut tl = quote_tile(&all[i], wi.saturating_sub(2), t);
        let on = n == pk.sel.min(list.len() - 1);
        let start = lines.len();
        for l in tl.iter_mut() {
            let mut sp = vec![Span::styled(if on { "› " } else { "  " }, t.accent())];
            sp.append(&mut l.spans);
            *l = Line::from(sp);
        }
        lines.extend(tl);
        if on {
            sel_span = (start, lines.len());
        }
        lines.push(Line::raw(""));
    }
    let avail = listarea.height as usize;
    let offset = sel_span.1.saturating_sub(avail);
    f.render_widget(Paragraph::new(lines).scroll((offset as u16, 0)), listarea);
}

pub fn modal_key(app: &mut App, k: KeyEvent) {
    let down = matches!(k.code, KeyCode::Down | KeyCode::Char('j'));
    let up = matches!(k.code, KeyCode::Up | KeyCode::Char('k'));
    let mv = |sel: &mut usize, len: usize| {
        if down {
            *sel = (*sel + 1).min(len.saturating_sub(1));
        } else if up {
            *sel = sel.saturating_sub(1);
        }
    };
    let toggle = matches!(k.code, KeyCode::Char(' '));
    match &mut app.modal {
        Some(Modal::Layout(e)) => {
            let n = e.rows.len();
            match k.code {
                KeyCode::Esc | KeyCode::Char('q') => app.modal = None,
                KeyCode::Enter => {
                    if let Some(Modal::Layout(e)) = app.modal.take() {
                        app.save_layout(&e);
                    }
                }
                KeyCode::Char('J') if e.sel + 1 < n => {
                    e.rows.swap(e.sel, e.sel + 1);
                    e.sel += 1;
                }
                KeyCode::Char('K') if e.sel > 0 && e.sel < n => {
                    e.rows.swap(e.sel, e.sel - 1);
                    e.sel -= 1;
                }
                _ if toggle => {
                    if e.sel < n {
                        let locked = profile::SECTIONS.iter().any(|s| s.0 == e.rows[e.sel].0 && s.2);
                        if !locked {
                            e.rows[e.sel].1 = !e.rows[e.sel].1;
                        }
                    } else if let Some(t) = e.tabs.get_mut(e.sel - n) {
                        t.1 = !t.1;
                    }
                }
                _ => mv(&mut e.sel, n + e.tabs.len()),
            }
        }
        Some(Modal::Prefs(e)) => match k.code {
            KeyCode::Esc | KeyCode::Char('q') => app.modal = None,
            KeyCode::Enter => {
                if let Some(Modal::Prefs(e)) = app.modal.take() {
                    app.save_prefs(&e);
                }
            }
            _ if toggle => {
                if let Some(it) = e.items.get_mut(e.sel) {
                    it.1 = !it.1;
                }
            }
            _ => mv(&mut e.sel, e.items.len()),
        },
        Some(Modal::Pin(pk)) => {
            let list = pk.list();
            let total = pk.all.as_ref().map_or(0, |a| a.len());
            if pk.searching {
                match k.code {
                    KeyCode::Esc => {
                        pk.query.clear();
                        pk.searching = false;
                    }
                    KeyCode::Enter => pk.searching = false,
                    KeyCode::Backspace => {
                        pk.query.pop();
                    }
                    KeyCode::Char(c) => pk.query.push(c),
                    _ => {}
                }
                pk.sel = 0;
                return;
            }
            match k.code {
                KeyCode::Esc | KeyCode::Char('q') => app.modal = None,
                KeyCode::Enter => {
                    if let (Some(&i), Some(all)) = (list.get(pk.sel.min(list.len().saturating_sub(1))), &pk.all) {
                        let id = all[i].id;
                        app.modal = None;
                        app.pin_quote(Some(id));
                    }
                }
                KeyCode::Char('U') if pk.pinned.is_some() => {
                    app.modal = None;
                    app.pin_quote(None);
                }
                KeyCode::Char('/') if total > 5 => pk.searching = true,
                KeyCode::Char('s') => {
                    pk.sort = (pk.sort + 1) % crate::profile::PIN_SORTS.len();
                    pk.sel = 0;
                }
                KeyCode::Char('g') | KeyCode::Home => pk.sel = 0,
                KeyCode::Char('G') | KeyCode::End => pk.sel = list.len().saturating_sub(1),
                KeyCode::PageDown => pk.sel = (pk.sel + 5).min(list.len().saturating_sub(1)),
                KeyCode::PageUp => pk.sel = pk.sel.saturating_sub(5),
                _ => mv(&mut pk.sel, list.len()),
            }
        }
        Some(Modal::Sessions(sv)) => {
            let len = sv.list.as_ref().map_or(0, |l| l.len());
            match k.code {
                KeyCode::Esc | KeyCode::Char('q') => app.modal = None,
                KeyCode::Char('r') => app.load_sessions(),
                KeyCode::Char('x') | KeyCode::Delete => {
                    let s = sv.list.as_ref().and_then(|l| l.get(sv.sel)).cloned();
                    match s {
                        Some(s) if s.current => app.toast("that is this device - use `flq logout` to sign out"),
                        Some(s) => app.revoke_session(s.id),
                        None => {}
                    }
                }
                KeyCode::Char('D') => app.prompt = Some((Prompt::ConfirmSignOutOthers, String::new())),
                _ => mv(&mut sv.sel, len),
            }
        }
        _ => {}
    }
}

