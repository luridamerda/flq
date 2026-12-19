use super::app::*;
use super::help;
use super::keys;
use crate::img::{badge_lines, glyph_grid, grid_to_lines};
use crate::model::*;
use crate::theme::Theme;
use crate::util::*;
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Margin, Rect},
    prelude::*,
    widgets::*,
};
use ratatui_image::StatefulImage;
use serde_json::Value;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

pub fn centered(area: Rect, w: u16, h: u16) -> Rect {
    let w = w.min(area.width);
    let h = h.min(area.height);
    Rect::new(area.x + (area.width - w) / 2, area.y + (area.height - h) / 2, w, h)
}

pub fn trunc(s: &str, w: usize) -> String {
    if UnicodeWidthStr::width(s) <= w {
        return s.to_string();
    }
    let mut out = String::new();
    let mut cur = 0;
    for c in s.chars() {
        let cw = UnicodeWidthChar::width(c).unwrap_or(0);
        if cur + cw + 1 > w {
            break;
        }
        out.push(c);
        cur += cw;
    }
    out.push('…');
    out
}
fn wrap(s: &str, w: usize) -> Vec<String> {
    if w == 0 {
        return vec![];
    }
    let mut out = vec![];
    for para in s.split('\n') {
        let v = textwrap::wrap(para, w);
        if v.is_empty() {
            out.push(String::new());
        }
        out.extend(v.into_iter().map(|c| c.into_owned()));
    }
    out
}
fn spinner(app: &App) -> &'static str {
    const F: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
    F[(app.started.elapsed().as_millis() / 80) as usize % F.len()]
}
fn nc(name: &str) -> Color {
    let (r, g, b) = name_color(name);
    Color::Rgb(r, g, b)
}

fn avatar_lines(imgs: &mut Imgs, url: Option<&str>, name: &str, cols: u16, rows: u16) -> Vec<Line<'static>> {
    if imgs.kind != ImgKind::Off
        && let Some(Av::Ready(im)) = url.and_then(|u| imgs.av.get(u)) {
            let key = (url.unwrap().to_string(), cols, rows);
            return imgs.glyph.entry(key).or_insert_with(|| grid_to_lines(&glyph_grid(im, cols as u32, rows as u32, true))).clone();
        }
    badge_lines(name, cols, rows)
}

fn draw_avatar(f: &mut Frame, app: &mut App, area: Rect, url: Option<&str>, name: &str) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    if let Some(u) = url {
        app.want_avatar(u);
        if app.imgs.kind == ImgKind::Protocol
            && let Some(p) = app.imgs.protos.get_mut(u) {
                f.render_stateful_widget(StatefulImage::default(), area, p);
                return;
            }
    }
    let lines = avatar_lines(&mut app.imgs, url, name, area.width, area.height);
    f.render_widget(Paragraph::new(lines), area);
}

pub fn draw(f: &mut Frame, app: &mut App) {
    let area = f.area();
    if app.redraw_all {
        app.redraw_all = false;
        f.render_widget(Clear, area);
    }
    f.render_widget(Block::new().style(app.theme.base()), area);
    if area.width < 40 || area.height < 10 {
        f.render_widget(Paragraph::new("terminal too small (min 40×10)").style(app.theme.dim()), area);
        return;
    }
    let [head, body, foot] = Layout::vertical([Constraint::Length(1), Constraint::Min(1), Constraint::Length(1)]).areas(area);
    draw_header(f, app, head);
    app.narrow = body.width < 100;
    match app.tab {
        0 => draw_quotes(f, app, body),
        1 => draw_authors(f, app, body),
        2 => draw_notifs(f, app, body),
        3 => draw_profile(f, app, body),
        _ => draw_recap(f, app, body),
    }
    draw_foot(f, app, foot);
    if app.leader {
        draw_leader(f, app, body);
    }
    if let Some(t) = &app.toast {
        let th = &app.theme;
        let (icon, st) = if t.err { ("✗", Style::new().fg(th.chip_fg).bg(th.down).bold()) } else { ("✓", Style::new().fg(th.chip_fg).bg(th.up).bold()) };
        let text = format!(" {icon} {} ", trunc(&t.text, body.width.saturating_sub(8) as usize));
        let w = UnicodeWidthStr::width(text.as_str()) as u16;
        let r = Rect::new(body.right().saturating_sub(w + 1), body.y, w, 1);
        f.render_widget(Clear, r);
        f.render_widget(Paragraph::new(Span::styled(text, st)), r);
    }
    // modals
    match app.modal.take() {
        Some(Modal::Help(st)) => {
            help::draw_help(f, app, &st);
            app.modal = Some(Modal::Help(st));
        }
        Some(Modal::Palette { input, sel }) => {
            help::draw_palette(f, app, &input, sel);
            app.modal = Some(Modal::Palette { input, sel });
        }
        Some(Modal::Tour(s)) => {
            help::draw_tour(f, app, s);
            app.modal = Some(Modal::Tour(s));
        }
        Some(Modal::Avatar(p)) => {
            draw_avatar_confirm(f, app, &p);
            app.modal = Some(Modal::Avatar(p));
        }
        None => {}
    }
    if let Some((_, _)) = &app.prompt {
        set_prompt_cursor(f, app, foot);
    }
}

// ------------------------------------------------------------------ chrome

fn draw_header(f: &mut Frame, app: &mut App, area: Rect) {
    let t = app.theme.clone();
    let mut spans: Vec<Span> = vec![Span::styled(" ❝ flq ", t.chip()), Span::raw(" ")];
    let mut x = area.x + 8;
    app.rects.tabs.clear();
    for (i, name) in TABS.iter().enumerate() {
        let mut label = format!(" {} {} ", i + 1, name);
        if i == 2 && app.unread > 0 {
            label = format!(" {} {} ●{} ", i + 1, name, app.unread);
        }
        let w = UnicodeWidthStr::width(label.as_str()) as u16;
        if x + w > area.right().saturating_sub(18) {
            // compact: just the number
            label = format!(" {} ", i + 1);
        }
        let w = UnicodeWidthStr::width(label.as_str()) as u16;
        app.rects.tabs.push((Rect::new(x, area.y, w, 1), i));
        x += w + 1;
        let st = if i == app.tab {
            t.chip()
        } else if i == 2 && app.unread > 0 {
            Style::new().fg(t.warn)
        } else {
            t.dim()
        };
        spans.push(Span::styled(label, st));
        spans.push(Span::raw(" "));
    }
    f.render_widget(Paragraph::new(Line::from(spans)), area);
    // right: user chip
    let user = match app.my_name() {
        Some(n) => Line::from(vec![Span::styled(format!("@{n}"), Style::new().fg(nc(&n)).bold()), Span::styled(" ", t.dim())]),
        None if app.client.logged_in() => Line::from(Span::styled("logged in ", t.dim())),
        None => Line::from(vec![Span::styled("guest", Style::new().fg(t.warn)), Span::styled(" · L to log in ", t.dim())]),
    };
    let spin = if app.loading { format!("{} ", spinner(app)) } else { String::new() };
    let mut right = vec![Span::styled(spin, Style::new().fg(t.accent))];
    right.extend(user.spans);
    f.render_widget(Paragraph::new(Line::from(right)).alignment(Alignment::Right), area);
}

fn prompt_label(p: &Prompt) -> &'static str {
    match p {
        Prompt::Search => "search",
        Prompt::QuoteText => "new quote",
        Prompt::QuoteAuthors(_) => "authors (comma-separated, e.g. Cavo, Max)",
        Prompt::Comment(_, None) => "comment",
        Prompt::Comment(_, Some(_)) => "reply",
        Prompt::EditComment(..) => "edit comment",
        Prompt::ConfirmDelete(_) => "delete this quote? type y",
        Prompt::ConfirmDeleteComment(..) => "delete this comment? type y",
        Prompt::ConfirmRemoveAvatar => "remove your picture? type y",
        Prompt::Bio => "bio",
        Prompt::AvatarPath => "picture file (Tab completes)",
        Prompt::LoginUser => "username or email",
        Prompt::LoginPass(_) => "password",
    }
}

fn prompt_geometry(app: &App, area: Rect) -> Option<(String, String, u16)> {
    let (p, buf) = app.prompt.as_ref()?;
    let label = format!(" {} ❯ ", prompt_label(p));
    let shown_full = if matches!(p, Prompt::LoginPass(_)) { "•".repeat(buf.chars().count()) } else { buf.clone() };
    let avail = (area.width as usize).saturating_sub(UnicodeWidthStr::width(label.as_str()) + 1);
    // show the tail of the input if it is too long
    let mut shown = shown_full.clone();
    while UnicodeWidthStr::width(shown.as_str()) > avail {
        shown.remove(0);
    }
    let x = area.x + (UnicodeWidthStr::width(label.as_str()) + UnicodeWidthStr::width(shown.as_str())) as u16;
    Some((label, shown, x))
}
fn set_prompt_cursor(f: &mut Frame, app: &App, foot: Rect) {
    if let Some((_, _, x)) = prompt_geometry(app, foot) {
        f.set_cursor_position((x.min(foot.right().saturating_sub(1)), foot.y));
    }
}

fn draw_foot(f: &mut Frame, app: &App, area: Rect) {
    let t = &app.theme;
    if let Some((label, shown, _)) = prompt_geometry(app, area) {
        let line = Line::from(vec![Span::styled(label, t.chip()), Span::styled(" ", t.base()), Span::styled(shown, t.base())]);
        f.render_widget(Paragraph::new(line).style(Style::new().bg(t.sel_bg)), area);
        let hint = if matches!(app.prompt, Some((Prompt::AvatarPath, _))) { "Enter ok · Esc cancel · ^U clear " } else { "Enter ok · Esc cancel " };
        f.render_widget(Paragraph::new(Span::styled(hint, t.dim())).alignment(Alignment::Right), area);
        return;
    }
    let mut spans: Vec<Span> = vec![];
    if app.tab == 0 {
        if app.sort != Sort::Newest {
            spans.push(Span::styled(format!(" ⇅ {} ", app.sort.name()), Style::new().fg(t.accent2)));
        }
        if app.filt != Filt::None {
            spans.push(Span::styled(format!(" ◎ {} ", app.filt.name()), Style::new().fg(t.warn)));
        }
    }
    let mut used: usize = spans.iter().map(|s| UnicodeWidthStr::width(s.content.as_ref())).sum();
    let avail = area.width as usize;
    for (k, l) in keys::hints(app.ctx()) {
        let w = UnicodeWidthStr::width(k.as_str()) + UnicodeWidthStr::width(l) + 4;
        if used + w > avail {
            break;
        }
        used += w;
        spans.push(Span::styled(format!(" {k} "), t.keycap()));
        spans.push(Span::styled(format!("{l} "), t.dim()));
    }
    f.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn draw_leader(f: &mut Frame, app: &App, body: Rect) {
    let t = &app.theme;
    let cols = 3usize;
    let cw = 19usize;
    let rows = keys::LEADER.len().div_ceil(cols);
    let area = Rect::new(body.right().saturating_sub((cols * cw + 4) as u16), body.bottom().saturating_sub(rows as u16 + 2), (cols * cw + 4) as u16, rows as u16 + 2).intersection(body);
    f.render_widget(Clear, area);
    let block = Block::bordered().border_type(BorderType::Rounded).border_style(t.accent()).style(t.base()).title(Span::styled(" ␣ leader ", t.chip()));
    let inner = block.inner(area);
    f.render_widget(block, area);
    let lines: Vec<Line> = (0..rows)
        .map(|r| {
            let mut sp = vec![];
            for c in 0..cols {
                if let Some((k, _, l)) = keys::LEADER.get(c * rows + r) {
                    sp.push(Span::styled(format!(" {k} "), t.chip()));
                    sp.push(Span::styled(format!(" {:<13}", l), t.base()));
                }
            }
            Line::from(sp)
        })
        .collect();
    f.render_widget(Paragraph::new(lines), inner);
}

fn scrollbar(f: &mut Frame, area: Rect, total: usize, pos: usize, t: &Theme) {
    if total == 0 {
        return;
    }
    let sb = Scrollbar::new(ScrollbarOrientation::VerticalRight).begin_symbol(None).end_symbol(None).track_symbol(None).thumb_symbol("┃").style(t.dim());
    let mut st = ScrollbarState::new(total).position(pos);
    f.render_stateful_widget(sb, area.inner(Margin::new(0, 1)), &mut st);
}

fn block<'a>(t: &Theme, title: Line<'a>) -> Block<'a> {
    Block::bordered().border_type(BorderType::Rounded).border_style(t.border()).title(title)
}
fn empty_state(f: &mut Frame, t: &Theme, area: Rect, icon: &str, msg: &str, sub: &str) {
    let lines = vec![Line::from(Span::styled(icon.to_string(), t.accent())).centered(), Line::raw(""), Line::from(Span::styled(msg.to_string(), t.base())).centered(), Line::from(Span::styled(sub.to_string(), t.dim())).centered()];
    let r = centered(area, area.width.saturating_sub(2), 4);
    f.render_widget(Paragraph::new(lines), r);
}

// ------------------------------------------------------------------ quotes

fn quote_row(q: &Quote, w: usize, t: &Theme) -> ListItem<'static> {
    let sc = q.score();
    let score = if sc == 0 { "   0".to_string() } else { format!("{sc:>+4}") };
    let marker = match q.my_vote {
        1 => Span::styled("▌", Style::new().fg(t.up)),
        -1 => Span::styled("▌", Style::new().fg(t.down)),
        _ => Span::raw(" "),
    };
    let who = if q.authors.is_empty() { "unknown".to_string() } else { q.author_names() };
    let right = if q.comments > 0 { format!("✉ {} ", q.comments) } else { String::new() };
    let left_w = w.saturating_sub(UnicodeWidthStr::width(right.as_str()) + 7);
    let who_t = trunc(&who, (left_w * 2 / 3).max(6));
    let date = q.date.clone().unwrap_or_default();
    let used = 6 + UnicodeWidthStr::width(who_t.as_str()) + 2 + date.len();
    let gap = w.saturating_sub(used + UnicodeWidthStr::width(right.as_str()));
    let mut l1 = vec![marker, Span::styled(score, t.vote(q.my_vote)), Span::raw("  "), Span::styled(who_t, Style::new().fg(t.accent).bold())];
    if gap > 0 {
        l1.push(Span::styled(format!("  {date}"), t.dim()));
        l1.push(Span::raw(" ".repeat(gap.saturating_sub(0))));
    }
    l1.push(Span::styled(right, Style::new().fg(t.accent2)));
    let prev = trunc(&q.content.replace('\n', " "), w.saturating_sub(7));
    let pst = if q.hidden { t.dim().add_modifier(Modifier::CROSSED_OUT) } else { Style::new().fg(t.fg) };
    ListItem::new(vec![Line::from(l1), Line::from(vec![Span::raw("      "), Span::styled(prev, pst)])])
}

fn draw_quotes(f: &mut Frame, app: &mut App, body: Rect) {
    let (list, detail) = if body.width >= 100 {
        let [a, b] = Layout::horizontal([Constraint::Percentage(42), Constraint::Min(40)]).areas(body);
        (Some(a), Some(b))
    } else if body.width >= 60 {
        let [a, b] = Layout::vertical([Constraint::Percentage(42), Constraint::Percentage(58)]).areas(body);
        (Some(a), Some(b))
    } else if app.zoom {
        (None, Some(body))
    } else {
        (Some(body), None)
    };
    app.rects.list = Rect::default();
    app.rects.detail = Rect::default();
    if let Some(l) = list {
        draw_list(f, app, l);
    }
    if let Some(d) = detail {
        app.rects.detail = d;
        draw_card(f, app, d);
    }
}

fn draw_list(f: &mut Frame, app: &mut App, area: Rect) {
    let t = app.theme.clone();
    let mut title = vec![Span::styled(" Quotes ", t.bold()), Span::styled(format!("{} ", app.view.len()), t.dim())];
    if !app.query.is_empty() {
        title.push(Span::styled(format!(" / {} ", app.query), Style::new().fg(t.chip_fg).bg(t.accent2)));
    }
    let blk = block(&t, Line::from(title));
    let inner = blk.inner(area);
    f.render_widget(blk, area);
    app.rects.list = inner;
    if app.view.is_empty() {
        if app.loading {
            empty_state(f, &t, inner, spinner(app), "loading quotes…", "streaming pages in parallel");
        } else if !app.query.is_empty() || app.filt != Filt::None {
            empty_state(f, &t, inner, "∅", "no quotes match", "Esc clears the search and filters");
        } else {
            empty_state(f, &t, inner, "❝", "nothing here yet", "press R to reload");
        }
        return;
    }
    let w = inner.width.saturating_sub(1) as usize;
    let rows: Vec<ListItem> = app.view.iter().map(|&i| quote_row(&app.items[i].q, w, &t)).collect();
    let total = rows.len();
    f.render_stateful_widget(List::new(rows).highlight_style(t.selected()), inner, &mut app.qs);
    scrollbar(f, area, total, app.qs.selected().unwrap_or(0), &t);
}

fn vote_pill(q_up: i64, q_down: i64, my: i64, t: &Theme) -> Vec<Span<'static>> {
    let up = if my == 1 { Style::new().fg(t.chip_fg).bg(t.up).bold() } else { Style::new().fg(t.up) };
    let dn = if my == -1 { Style::new().fg(t.chip_fg).bg(t.down).bold() } else { Style::new().fg(t.down) };
    vec![Span::styled(format!(" ▲ {q_up} "), up), Span::raw(" "), Span::styled(format!(" ▼ {q_down} "), dn)]
}

fn draw_card(f: &mut Frame, app: &mut App, area: Rect) {
    let t = app.theme.clone();
    let Some(q) = app.cur().cloned() else {
        let blk = block(&t, Line::from(Span::styled(" Quote ", t.bold())));
        let inner = blk.inner(area);
        f.render_widget(blk, area);
        empty_state(f, &t, inner, "❝", if app.loading { "loading…" } else { "no quote selected" }, "j/k to move · Enter to open · ? for help");
        return;
    };
    let mut title = vec![Span::styled(" ❝ ", Style::new().fg(t.accent)), Span::styled(format!("#{} ", q.id), t.dim())];
    if q.hidden {
        title.push(Span::styled(" hidden ", Style::new().fg(t.chip_fg).bg(t.warn)));
    }
    let blk = block(&t, Line::from(title));
    let inner = blk.inner(area);
    f.render_widget(blk, area);
    let with_head = inner.height >= 12;
    let head_h = if with_head { 4 } else { 0 };
    let [head, _gap, bodyr] = Layout::vertical([Constraint::Length(head_h), Constraint::Length(if with_head { 1 } else { 0 }), Constraint::Min(1)]).areas(inner.inner(Margin::new(1, 0)));

    // ---- header: avatars + meta
    let mut x = head.x;
    if with_head {
        for a in q.authors.iter().take(3) {
            let r = Rect::new(x, head.y, 8, 4);
            draw_avatar(f, app, r, a.avatar_url.as_deref(), &a.name);
            x += 9;
        }
        let who = if q.authors.is_empty() { "unknown".to_string() } else { q.author_names() };
        let mut meta: Vec<Line> = vec![Line::from(Span::styled(trunc(&who, head.right().saturating_sub(x) as usize), Style::new().fg(t.accent).bold()))];
        let mut l2 = q.date.clone().unwrap_or_default();
        if let Some(c) = &q.context {
            l2.push_str(&format!(" · {c}"));
        }
        meta.push(Line::from(Span::styled(trunc(&l2, head.right().saturating_sub(x) as usize), t.dim())));
        meta.push(Line::from(vote_pill(q.up, q.down, q.my_vote, &t)));
        let mut l4 = format!("by {}", q.creator.as_deref().unwrap_or("?"));
        if let Some(c) = &q.category {
            l4.push_str(&format!(" · {c}"));
        }
        l4.push_str(&format!(" · ✉ {}", q.comments));
        meta.push(Line::from(Span::styled(trunc(&l4, head.right().saturating_sub(x) as usize), t.dim())));
        f.render_widget(Paragraph::new(meta), Rect::new(x, head.y, head.right().saturating_sub(x), 4));
    }

    // ---- body: quote text + comments
    let bw = bodyr.width.saturating_sub(2) as usize;
    let mut lines: Vec<Line> = vec![];
    if !with_head {
        lines.push(Line::from(vec![Span::styled(trunc(&q.author_names(), bw), Style::new().fg(t.accent).bold()), Span::raw("  ")].into_iter().chain(vote_pill(q.up, q.down, q.my_vote, &t)).collect::<Vec<_>>()));
        lines.push(Line::raw(""));
    }
    let wrapped = wrap(&q.content, bw.saturating_sub(4).max(8));
    let n = wrapped.len();
    for (i, l) in wrapped.into_iter().enumerate() {
        let open = if i == 0 { Span::styled("“ ", Style::new().fg(t.accent).bold()) } else { Span::raw("  ") };
        let mut sp = vec![open, Span::styled(l, t.bold())];
        if i + 1 == n {
            sp.push(Span::styled(" ”", Style::new().fg(t.accent).bold()));
        }
        lines.push(Line::from(sp));
    }
    lines.push(Line::raw(""));
    let mut starts: Vec<usize> = vec![];
    match app.comments.get(&q.id).cloned() {
        None => lines.push(Line::from(Span::styled(if q.comments > 0 { format!("✉ {} comments — press Enter to load", q.comments) } else { "no comments yet — press c to write the first".to_string() }, t.dim()))),
        Some(cs) if cs.is_empty() => lines.push(Line::from(Span::styled("no comments yet — press c to write the first", t.dim()))),
        Some(cs) => {
            lines.push(Line::from(vec![Span::styled("── ", t.border()), Span::styled(format!("{} comments", cs.len()), t.dim()), Span::styled(" ─────────────", t.border())]));
            lines.push(Line::raw(""));
            for (i, c) in cs.iter().enumerate() {
                if let Some(u) = c.avatar_url.as_deref() {
                    app.want_avatar(u);
                }
                let sel = app.csel == Some(i);
                let indent = if c.parent_id.is_some() { 4 } else { 0 };
                let av = avatar_lines(&mut app.imgs, c.avatar_url.as_deref(), &c.username, 4, 2);
                let tw = bw.saturating_sub(indent + 8).max(8);
                let body = wrap(&c.content, tw);
                starts.push(lines.len());
                for r in 0..(1 + body.len()).max(2) {
                    let mut sp: Vec<Span> = vec![Span::styled(if sel && r == 0 { "▶ " } else { "  " }, Style::new().fg(t.warn))];
                    sp.push(Span::raw(" ".repeat(indent)));
                    match av.get(r) {
                        Some(l) => sp.extend(l.spans.iter().cloned()),
                        None => sp.push(Span::raw("    ")),
                    }
                    sp.push(Span::raw(" "));
                    if r == 0 {
                        sp.push(Span::styled(c.username.clone(), Style::new().fg(nc(&c.username)).bold()));
                        sp.push(Span::styled(format!("  {}  ", c.created_at.as_deref().unwrap_or("")), t.dim()));
                        sp.push(Span::styled(format!("▲{} ▼{}", c.up, c.down), t.vote(c.my_vote)));
                    } else if let Some(l) = body.get(r - 1) {
                        sp.push(Span::styled(l.clone(), if sel { t.bold() } else { t.base() }));
                    }
                    lines.push(Line::from(sp));
                }
                lines.push(Line::raw(""));
            }
        }
    }
    let h = bodyr.height as usize;
    let max = lines.len().saturating_sub(h);
    if app.reveal {
        app.reveal = false;
        if let Some(&s) = app.csel.and_then(|c| starts.get(c)) {
            let d = app.dscroll as usize;
            if s < d {
                app.dscroll = s as u16;
            } else if s + 3 > d + h {
                app.dscroll = (s + 3).saturating_sub(h) as u16;
            }
        }
    }
    app.dscroll = (app.dscroll as usize).min(max) as u16;
    let total = lines.len();
    f.render_widget(Paragraph::new(lines).scroll((app.dscroll, 0)), bodyr);
    if total > h {
        let sb = Scrollbar::new(ScrollbarOrientation::VerticalRight).begin_symbol(None).end_symbol(None).track_symbol(None).thumb_symbol("┃").style(t.dim());
        let mut st = ScrollbarState::new(max).position(app.dscroll as usize);
        f.render_stateful_widget(sb, bodyr, &mut st);
    }
}

// ------------------------------------------------------------------ authors / notifications

fn draw_authors(f: &mut Frame, app: &mut App, body: Rect) {
    let t = app.theme.clone();
    let [l, r] = if body.width >= 80 { Layout::horizontal([Constraint::Percentage(58), Constraint::Min(30)]).areas(body) } else { [body, Rect::default()] };
    let blk = block(&t, Line::from(vec![Span::styled(" Authors ", t.bold()), Span::styled(format!("{} ", app.authors.len()), t.dim())]));
    let inner = blk.inner(l);
    f.render_widget(blk, l);
    app.rects.list = inner;
    if app.authors.is_empty() {
        empty_state(f, &t, inner, spinner(app), "loading authors…", "");
        return;
    }
    let max = app.authors.iter().map(|a| a.phrase_count).max().unwrap_or(1).max(1);
    let w = inner.width.saturating_sub(1) as usize;
    let barw = 12usize;
    let rows: Vec<ListItem> = app
        .authors
        .iter()
        .map(|a| {
            let fill = ((a.phrase_count as f64 / max as f64) * barw as f64).ceil() as usize;
            let name = trunc(&a.name, w.saturating_sub(barw + 12).max(8));
            let pad = w.saturating_sub(UnicodeWidthStr::width(name.as_str()) + barw + 9);
            ListItem::new(Line::from(vec![
                Span::styled(" ● ", Style::new().fg(nc(&a.name))),
                Span::styled(name, t.bold()),
                Span::raw(" ".repeat(pad)),
                Span::styled("█".repeat(fill.min(barw)), Style::new().fg(t.accent)),
                Span::styled("░".repeat(barw - fill.min(barw)), t.border()),
                Span::styled(format!(" {:>4}", a.phrase_count), t.dim()),
            ]))
        })
        .collect();
    let total = rows.len();
    f.render_stateful_widget(List::new(rows).highlight_style(t.selected()), inner, &mut app.asel);
    scrollbar(f, l, total, app.asel.selected().unwrap_or(0), &t);
    if r.width > 0 {
        let blk = block(&t, Line::from(Span::styled(" Author ", t.bold())));
        let ri = blk.inner(r);
        f.render_widget(blk, r);
        if let Some(a) = app.asel.selected().and_then(|i| app.authors.get(i)).cloned() {
            let [av, info] = Layout::horizontal([Constraint::Length(10), Constraint::Min(10)]).areas(ri.inner(Margin::new(1, 1)));
            f.render_widget(Paragraph::new(badge_lines(&a.name, 8, 4)), Rect::new(av.x, av.y, 8, 4));
            let mut lines = vec![Line::from(Span::styled(a.name.clone(), Style::new().fg(t.accent).bold())), Line::from(Span::styled(format!("{} quotes", a.phrase_count), t.dim()))];
            if let Some(u) = &a.username {
                lines.push(Line::from(Span::styled(format!("linked to @{u}"), Style::new().fg(t.accent2))));
            }
            lines.push(Line::raw(""));
            if !a.aliases.is_empty() {
                lines.push(Line::from(Span::styled(format!("aka {}", a.aliases.join(", ")), t.dim())));
            }
            if let Some(b) = &a.bio {
                lines.push(Line::raw(""));
                lines.extend(wrap(b, info.width as usize).into_iter().map(|l| Line::from(Span::styled(l, t.base()))));
            }
            f.render_widget(Paragraph::new(lines), info);
            let hint = Rect::new(ri.x + 1, ri.bottom().saturating_sub(2), ri.width.saturating_sub(2), 2);
            f.render_widget(Paragraph::new(vec![Line::from(vec![Span::styled("⏎ ", t.keycap()), Span::styled("show quotes", t.dim())]), Line::from(vec![Span::styled("m/M ", t.keycap()), Span::styled("mute / unmute", t.dim())])]), hint);
        }
    }
}

fn draw_notifs(f: &mut Frame, app: &mut App, body: Rect) {
    let t = app.theme.clone();
    let blk = block(&t, Line::from(vec![Span::styled(" Notifications ", t.bold()), Span::styled(format!("{} unread ", app.unread), Style::new().fg(if app.unread > 0 { t.warn } else { t.dim }))]));
    let inner = blk.inner(body);
    f.render_widget(blk, body);
    app.rects.list = inner;
    if !app.client.logged_in() {
        empty_state(f, &t, inner, "✉", "log in to see your notifications", "press L");
        return;
    }
    if app.notifs.is_empty() {
        empty_state(f, &t, inner, "✓", "all caught up", "nothing new");
        return;
    }
    let w = inner.width.saturating_sub(1) as usize;
    let rows: Vec<ListItem> = app
        .notifs
        .iter()
        .map(|n| {
            let dot = if n.read { Span::raw("  ") } else { Span::styled("● ", Style::new().fg(t.warn)) };
            let actor = n.actor.clone().map(|a| Span::styled(format!("{a} "), Style::new().fg(nc(&a)).bold()));
            let mut l1 = vec![dot];
            l1.extend(actor);
            l1.push(Span::styled(trunc(&n.title, w.saturating_sub(24)), if n.read { t.base() } else { t.bold() }));
            l1.push(Span::styled(format!("  {}", n.created_at.clone().unwrap_or_default()), t.dim()));
            ListItem::new(vec![Line::from(l1), Line::from(vec![Span::raw("  "), Span::styled(trunc(&n.body, w.saturating_sub(3)), t.dim())])])
        })
        .collect();
    let total = rows.len();
    f.render_stateful_widget(List::new(rows).highlight_style(t.selected()), inner, &mut app.nsel);
    scrollbar(f, body, total, app.nsel.selected().unwrap_or(0), &t);
}

// ------------------------------------------------------------------ profile / recap

fn draw_profile(f: &mut Frame, app: &mut App, body: Rect) {
    let t = app.theme.clone();
    let blk = block(&t, Line::from(vec![Span::styled(" Profile ", t.bold())]));
    let inner = blk.inner(body);
    f.render_widget(blk, body);
    let Some(me) = app.me.clone() else {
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
    let cap = if url.is_some() { "⏎ v view · u replace · x remove" } else { "no picture yet — press u to upload" };
    if wide && left.height > ah + 2 {
        f.render_widget(Paragraph::new(Span::styled(cap, t.dim())), Rect::new(left.x + 2, ar.bottom(), left.width.saturating_sub(2), 1));
    }
    let mut lines: Vec<Line> = vec![Line::from(vec![Span::styled(format!("@{name}"), Style::new().fg(nc(&name)).bold())])];
    if me["is_admin"].as_bool().unwrap_or(false) || int(&me["is_admin"]) == Some(1) {
        lines[0].spans.push(Span::styled("  admin ", Style::new().fg(t.chip_fg).bg(t.accent2)));
    }
    if let Some(c) = text(&me["created_at"]) {
        lines.push(Line::from(Span::styled(format!("member since {}", c.split(' ').next().unwrap_or(&c)), t.dim())));
    }
    lines.push(Line::raw(""));
    match text(&me["bio"]) {
        Some(b) => lines.extend(wrap(&b, right.width.saturating_sub(4) as usize).into_iter().map(|l| Line::from(Span::styled(l, t.base())))),
        None => lines.push(Line::from(Span::styled("no bio — press b to write one", t.dim()))),
    }
    lines.push(Line::raw(""));
    if let Some(st) = me["stats"].as_object() {
        let maxv = st.values().filter_map(int).max().unwrap_or(1).max(1);
        for (k, v) in st {
            let Some(n) = int(v) else {
                if let Some(s) = v.as_str() {
                    lines.push(Line::from(vec![Span::styled(format!("{:<22}", k.replace('_', " ")), t.dim()), Span::styled(s.to_string(), t.base())]));
                }
                continue;
            };
            let fill = ((n as f64 / maxv as f64) * 14.0).round() as usize;
            lines.push(Line::from(vec![
                Span::styled(format!("{:<22}", k.replace('_', " ")), t.dim()),
                Span::styled(format!("{n:>5} "), t.bold()),
                Span::styled("▰".repeat(fill), Style::new().fg(t.accent)),
                Span::styled("▱".repeat(14 - fill.min(14)), t.border()),
            ]));
        }
    }
    f.render_widget(Paragraph::new(lines).scroll((app.pscroll, 0)), right.inner(Margin::new(2, 1)));
}

fn flatten(v: &Value, indent: usize, t: &Theme, out: &mut Vec<Line<'static>>) {
    let pad = " ".repeat(indent);
    let Value::Object(m) = v else {
        out.push(Line::from(Span::styled(format!("{pad}{v}"), t.base())));
        return;
    };
    for (k, val) in m {
        let key = k.replace('_', " ");
        match val {
            Value::Null => {}
            Value::Object(_) => {
                out.push(Line::raw(""));
                out.push(Line::from(Span::styled(format!("{pad}{}", key.to_uppercase()), Style::new().fg(t.accent).bold())));
                flatten(val, indent + 2, t, out);
            }
            Value::Array(a) if a.iter().any(|x| x.is_object()) => {
                out.push(Line::from(Span::styled(format!("{pad}{key} ({})", a.len()), Style::new().fg(t.accent2).bold())));
                for x in a.iter().take(10) {
                    flatten(x, indent + 2, t, out);
                    out.push(Line::raw(""));
                }
            }
            other => {
                let s = match other {
                    Value::String(s) => clean(s),
                    Value::Array(a) => a.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(", "),
                    x => x.to_string(),
                };
                out.push(Line::from(vec![Span::styled(format!("{pad}{key:<22}"), t.dim()), Span::styled(s, t.base())]));
            }
        }
    }
}
fn draw_recap(f: &mut Frame, app: &mut App, body: Rect) {
    let t = app.theme.clone();
    let year = app.recap_year.map(|y| format!(" {y} ")).unwrap_or_default();
    let blk = block(&t, Line::from(vec![Span::styled(" Recap ", t.bold()), Span::styled(year, Style::new().fg(t.accent2)), Span::styled(" [ ] change year ", t.dim())]));
    let inner = blk.inner(body);
    f.render_widget(blk, body);
    let Some(v) = &app.recap else {
        empty_state(f, &t, inner, "✦", if app.client.logged_in() { "loading your recap…" } else { "log in to see your recap" }, "press L");
        return;
    };
    let mut lines = vec![];
    flatten(v, 0, &t, &mut lines);
    let max = lines.len().saturating_sub(inner.height as usize);
    app.pscroll = (app.pscroll as usize).min(max) as u16;
    f.render_widget(Paragraph::new(lines).scroll((app.pscroll, 0)), inner.inner(Margin::new(2, 0)));
}

// ------------------------------------------------------------------ avatar upload confirm

fn draw_avatar_confirm(f: &mut Frame, app: &mut App, p: &crate::img::Prepared) {
    let t = app.theme.clone();
    let area = centered(f.area(), 60.min(f.area().width), 20.min(f.area().height));
    f.render_widget(Clear, area);
    let blk = Block::bordered().border_type(BorderType::Rounded).border_style(t.accent()).style(t.base()).title(Span::styled(" Upload profile picture ", t.chip()));
    let inner = blk.inner(area);
    f.render_widget(blk, area);
    let [pic, info] = Layout::vertical([Constraint::Min(6), Constraint::Length(4)]).areas(inner.inner(Margin::new(2, 1)));
    let (cols, rows) = ((pic.height.saturating_sub(0)) * 2, pic.height);
    let r = Rect::new(pic.x + (pic.width.saturating_sub(cols)) / 2, pic.y, cols.min(pic.width), rows);
    let key = "__preview__".to_string();
    if app.imgs.kind == ImgKind::Protocol {
        if let Some(pr) = app.imgs.protos.get_mut(&key) {
            f.render_stateful_widget(StatefulImage::default(), r, pr);
        }
    } else {
        let lines = app.imgs.glyph.entry((key, r.width, r.height)).or_insert_with(|| grid_to_lines(&glyph_grid(&p.preview, r.width as u32, r.height as u32, true))).clone();
        f.render_widget(Paragraph::new(lines), r);
    }
    let lines = vec![
        Line::from(Span::styled(format!("{}×{} · {} · {} KB (was {} KB)", p.width, p.height, p.mime.trim_start_matches("image/"), p.bytes.len() / 1024, p.orig_len / 1024), t.dim())).centered(),
        Line::raw(""),
        Line::from(vec![Span::styled(" Enter ", t.chip()), Span::styled(" upload   ", t.base()), Span::styled(" Esc ", Style::new().fg(t.chip_fg).bg(t.dim)), Span::styled(" cancel", t.base())]).centered(),
    ];
    f.render_widget(Paragraph::new(lines), info);
}
