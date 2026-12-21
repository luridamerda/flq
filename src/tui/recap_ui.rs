//! The Recap tab: the story player (one slide at a time, like the app) and a dense Overview page.
use super::app::*;
use super::ui::{block, centered, draw_avatar, empty_state, spinner, trunc, wrap};
use crate::recap::{self, Block as B, Kind, Recap, Slide};
use crate::theme::Theme;
use ratatui::{
    layout::{Constraint, Layout, Margin, Rect},
    prelude::*,
    widgets::*,
};
use unicode_width::UnicodeWidthStr;

pub fn draw(f: &mut Frame, app: &mut App, body: Rect) {
    let t = app.theme.clone();
    let mut title = vec![Span::styled(" Recap ", t.bold())];
    if let Some(ix) = &app.recap.index {
        let mut ys = ix.years.clone();
        ys.sort_unstable();
        for y in ys {
            title.push(Span::styled(format!(" {y} "), if Some(y) == app.recap.year { t.chip() } else { t.dim() }));
        }
    }
    title.push(Span::styled(" [ ] year  o overview ", t.dim()));
    let blk = block(&t, Line::from(title));
    let inner = blk.inner(body);
    f.render_widget(blk, body);

    if !app.client.logged_in() {
        empty_state(f, &t, inner, "✦", "Log in to see your Recap", "press L");
        return;
    }
    let Some(data) = app.recap.data.clone() else {
        match &app.recap.load {
            RecapLoad::Failed(e) => empty_state(f, &t, inner, "✗", &format!("couldn't load your recap: {}", trunc(e, 60)), "press R to retry"),
            RecapLoad::Loading => empty_state(f, &t, inner, spinner(app), "loading your recap…", ""),
            RecapLoad::Idle if app.recap.index.is_some() => empty_state(f, &t, inner, "✦", "No Recaps yet", "Your first one arrives in December."),
            RecapLoad::Idle => empty_state(f, &t, inner, spinner(app), "loading your recap…", ""),
        }
        return;
    };
    match app.recap.mode {
        RecapMode::Stories => draw_stories(f, app, inner, &t),
        RecapMode::Overview => draw_overview(f, app, inner, &data, &t),
    }
}

// ------------------------------------------------------------------ stories

fn draw_stories(f: &mut Frame, app: &mut App, inner: Rect, t: &Theme) {
    let n = app.recap.slides.len();
    if n == 0 {
        return;
    }
    let idx = app.recap.idx.min(n - 1);
    let color = t.slide_color(idx);
    let area = inner.inner(Margin::new(2, 0));
    let [bar, _, content, foot] = Layout::vertical([Constraint::Length(1), Constraint::Length(1), Constraint::Min(3), Constraint::Length(1)]).areas(area);
    f.render_widget(Paragraph::new(progress_line(app, n, idx, bar.width as usize, color, t)), bar);

    let slide = app.recap.slides[idx].clone();
    let col = centered(content, content.width.min(64), content.height);
    let overflow = render_slide(f, app, col, &slide, color, t);

    let more = if overflow { "  ·  j/k scroll" } else { "" };
    let auto = if app.recap.auto { "▶ auto" } else { "p auto-play" };
    let hint = format!("{}/{}  ·  ← → move  ·  {auto}  ·  o overview{more}", idx + 1, n);
    f.render_widget(Paragraph::new(Span::styled(trunc(&hint, foot.width as usize), t.dim())).centered(), foot);
}

/// Segmented story progress: finished = solid, current = filling (auto-play) or solid, next = dim.
fn progress_line(app: &App, n: usize, idx: usize, w: usize, color: Color, t: &Theme) -> Line<'static> {
    if w < 2 * n {
        return Line::from(Span::styled(format!("{}/{n}", idx + 1), t.dim())).centered();
    }
    let room = w - (n - 1);
    let (base, extra) = (room / n, room % n);
    let mut spans = vec![];
    for i in 0..n {
        let sw = base + usize::from(i < extra);
        let lit = match i.cmp(&idx) {
            std::cmp::Ordering::Less => sw,
            std::cmp::Ordering::Equal if app.recap.auto => ((app.recap.progress() * sw as f32).round() as usize).min(sw),
            std::cmp::Ordering::Equal => sw,
            std::cmp::Ordering::Greater => 0,
        };
        spans.push(Span::styled("━".repeat(lit), Style::new().fg(color)));
        spans.push(Span::styled("━".repeat(sw - lit), t.border()));
        if i + 1 < n {
            spans.push(Span::raw(" "));
        }
    }
    Line::from(spans)
}

enum Item {
    Lines(Vec<Line<'static>>),
    Avatars { list: Vec<(Option<String>, String)>, cols: u16, rows: u16 },
    Hall { avatar: Option<String>, name: String, label: &'static str, detail: String },
}
impl Item {
    fn height(&self) -> u16 {
        match self {
            Item::Lines(l) => l.len() as u16,
            Item::Avatars { rows, .. } => *rows,
            Item::Hall { .. } => 4,
        }
    }
}

/// Lay a slide out in `col`, centred vertically (or scrolled by `pscroll` when it is taller).
/// Returns true when part of the slide is out of view.
fn render_slide(f: &mut Frame, app: &mut App, col: Rect, slide: &Slide, color: Color, t: &Theme) -> bool {
    let w = col.width as usize;
    let compact = col.height < 22;
    let mut items: Vec<Item> = vec![];
    let line = |s: String, st: Style| Line::from(Span::styled(s, st)).centered();
    for b in &slide.blocks {
        match b {
            B::Kicker(s) => items.push(Item::Lines(vec![line(s.clone(), Style::new().fg(color).bold())])),
            B::Title(s) => items.push(Item::Lines(wrap(s, w).into_iter().map(|l| line(l, t.bold())).collect())),
            B::Big(n) => items.push(Item::Lines(big_number(*n, w, color))),
            B::Text(s) => items.push(Item::Lines(wrap(s, w).into_iter().map(|l| line(l, t.base())).collect())),
            B::Sub(s) => items.push(Item::Lines(wrap(s, w).into_iter().map(|l| line(l, t.dim())).collect())),
            B::Gap => items.push(Item::Lines(vec![Line::raw("")])),
            B::Avatars(list) => {
                let (cols, rows) = match (list.len(), slide.kind) {
                    (2, _) => (10, 5),
                    (_, Kind::Intro) => (16, 8),
                    (_, Kind::Favourite) => (14, 7),
                    _ => (8, 4),
                };
                let (cols, rows) = if compact { ((cols / 2).max(4), (rows / 2).max(2)) } else { (cols, rows) };
                items.push(Item::Avatars { list: list.clone(), cols, rows });
            }
            B::Card(q) => items.push(Item::Lines(card_lines(&q.content, Some(recap::who(q)), q.date.as_deref(), w, color, t))),
            B::Pull(s) => items.push(Item::Lines(card_lines(s, None, None, w, color, t))),
            B::Bars(d) => items.push(Item::Lines(bar_chart(d, w, color, t))),
            B::Pills { up, down } => items.push(Item::Lines(vec![Line::from(vec![
                Span::styled(format!("▲ {up}"), Style::new().fg(t.up).bold()),
                Span::raw("      "),
                Span::styled(format!("▼ {down}"), Style::new().fg(t.down).bold()),
            ])
            .centered()])),
            B::Hall(rows) => {
                for r in rows {
                    items.push(Item::Hall { avatar: r.avatar.clone(), name: r.name.clone(), label: r.label, detail: r.detail.clone() });
                }
            }
            B::Stats(v) => items.push(Item::Lines(stats_grid(v, w, color, t))),
            B::Highlights(v) => {
                let lw = v.iter().map(|(l, _)| UnicodeWidthStr::width(*l)).max().unwrap_or(0);
                items.push(Item::Lines(
                    v.iter()
                        .map(|(l, val)| Line::from(vec![Span::styled(format!("{l:>lw$}  "), t.dim()), Span::styled(trunc(val, w.saturating_sub(lw + 2)), t.bold())]).centered())
                        .collect(),
                ));
            }
        }
    }
    let total: u16 = items.iter().map(Item::height).sum();
    let avail = col.height;
    let (top, scroll) = if total <= avail {
        ((avail - total) / 2, 0)
    } else {
        let s = app.pscroll.min(total - avail);
        app.pscroll = s;
        (0, s)
    };
    let mut y = top as i32 - scroll as i32;
    for it in &items {
        let h = it.height() as i32;
        match it {
            Item::Lines(lines) => {
                for (i, l) in lines.iter().enumerate() {
                    let row = y + i as i32;
                    if (0..avail as i32).contains(&row) {
                        f.render_widget(Paragraph::new(l.clone()), Rect::new(col.x, col.y + row as u16, col.width, 1));
                    }
                }
            }
            Item::Avatars { list, cols, rows } => {
                if y >= 0 && y + h <= avail as i32 {
                    let gap = 3u16;
                    let tw = list.len() as u16 * cols + (list.len() as u16 - 1) * gap;
                    let x0 = col.x + col.width.saturating_sub(tw) / 2;
                    for (i, (url, name)) in list.iter().enumerate() {
                        let r = Rect::new(x0 + i as u16 * (cols + gap), col.y + y as u16, *cols, *rows);
                        draw_avatar(f, app, r, url.as_deref(), name);
                    }
                }
            }
            Item::Hall { avatar, name, label, detail } => {
                if y >= 0 && y + h <= avail as i32 {
                    let x0 = col.x + col.width.saturating_sub(34) / 2;
                    draw_avatar(f, app, Rect::new(x0, col.y + y as u16, 8, 4), avatar.as_deref(), name);
                    let tx = x0 + 10;
                    let tw = col.right().saturating_sub(tx) as usize;
                    let ls = [
                        Line::from(Span::styled(label.to_uppercase(), Style::new().fg(color).bold())),
                        Line::from(Span::styled(trunc(name, tw), t.bold())),
                        Line::from(Span::styled(trunc(detail, tw), t.dim())),
                    ];
                    for (i, l) in ls.into_iter().enumerate() {
                        f.render_widget(Paragraph::new(l), Rect::new(tx, col.y + y as u16 + i as u16, tw as u16, 1));
                    }
                }
            }
        }
        y += h;
    }
    total > avail
}

// ------------------------------------------------------------------ slide pieces

const DIGITS: [[&str; 5]; 10] = [
    ["███", "█ █", "█ █", "█ █", "███"],
    [" █ ", "██ ", " █ ", " █ ", "███"],
    ["███", "  █", "███", "█  ", "███"],
    ["███", "  █", "███", "  █", "███"],
    ["█ █", "█ █", "███", "  █", "  █"],
    ["███", "█  ", "███", "  █", "███"],
    ["███", "█  ", "███", "█ █", "███"],
    ["███", "  █", "  █", "  █", "  █"],
    ["███", "█ █", "███", "█ █", "███"],
    ["███", "█ █", "███", "  █", "███"],
];

/// A number in a 3×5 block font, falling back to a bold one-liner when it would not fit.
fn big_number(n: i64, w: usize, color: Color) -> Vec<Line<'static>> {
    let s = n.max(0).to_string();
    if s.len() * 4 > w + 1 {
        return vec![Line::from(Span::styled(s, Style::new().fg(color).bold())).centered()];
    }
    (0..5)
        .map(|r| {
            let row: Vec<&str> = s.bytes().map(|d| DIGITS[(d - b'0') as usize][r]).collect();
            Line::from(Span::styled(row.join(" "), Style::new().fg(color))).centered()
        })
        .collect()
}

/// A quote with a coloured left bar, attribution and date underneath; block centred as a whole.
fn card_lines(content: &str, who: Option<String>, date: Option<&str>, w: usize, color: Color, t: &Theme) -> Vec<Line<'static>> {
    let inner = w.saturating_sub(4).clamp(10, 52);
    let flat = content.replace('\n', " ");
    let mut texts: Vec<(String, Style)> = wrap(&flat, inner).into_iter().map(|l| (l, t.bold())).collect();
    if let Some(first) = texts.first_mut() {
        first.0 = format!("“{}", first.0);
    }
    if let Some(last) = texts.last_mut() {
        last.0.push('”');
    }
    if let Some(who) = who {
        let mut a = format!(" - {who}");
        if let Some(d) = date {
            a.push_str(&format!(" · {}", recap::day_month(d).unwrap_or_else(|| d.to_string())));
        }
        texts.push((trunc(&a, inner), t.dim()));
    }
    let widest = texts.iter().map(|(s, _)| UnicodeWidthStr::width(s.as_str())).max().unwrap_or(0) + 2;
    let pad = " ".repeat(w.saturating_sub(widest) / 2);
    texts.into_iter().map(|(s, st)| Line::from(vec![Span::raw(pad.clone()), Span::styled("▎ ", Style::new().fg(color)), Span::styled(s, st)])).collect()
}

/// 12 monthly columns, 6 rows tall, J F M … labels; the peak month is highlighted.
fn bar_chart(data: &[i64], w: usize, color: Color, t: &Theme) -> Vec<Line<'static>> {
    const LEVELS: [&str; 9] = [" ", "▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"];
    let (bw, gap) = if w >= 35 { (2usize, 1usize) } else { (1, 1) };
    let rows = 6usize;
    let max = data.iter().copied().max().unwrap_or(0).max(1);
    let peak = data.iter().position(|v| *v == max && *v > 0);
    let level = |v: i64| -> usize { if v <= 0 { 0 } else { (((v as f64 / max as f64) * (rows * 8) as f64).ceil() as usize).max(1) } };
    let mut out = vec![];
    for r in 0..rows {
        let below = (rows - 1 - r) * 8;
        let mut spans = vec![];
        for (i, v) in data.iter().enumerate().take(12) {
            let cell = level(*v).saturating_sub(below).min(8);
            let style = if Some(i) == peak { Style::new().fg(color).bold() } else { Style::new().fg(color) };
            spans.push(Span::styled(LEVELS[cell].repeat(bw), style));
            if i < 11 {
                spans.push(Span::raw(" ".repeat(gap)));
            }
        }
        out.push(Line::from(spans).centered());
    }
    let mut labels = vec![];
    for (i, m) in "JFMAMJJASOND".chars().enumerate() {
        let st = if Some(i) == peak { Style::new().fg(color).bold() } else { t.dim() };
        labels.push(Span::styled(format!("{m:<bw$}"), st));
        if i < 11 {
            labels.push(Span::raw(" ".repeat(gap)));
        }
    }
    out.push(Line::from(labels).centered());
    out
}

/// Summary grid: value over label, as many columns as fit.
fn stats_grid(v: &[(&'static str, i64)], w: usize, color: Color, t: &Theme) -> Vec<Line<'static>> {
    let cw = 14usize;
    let cols = (w / cw).clamp(1, 4);
    let mut out = vec![];
    for chunk in v.chunks(cols) {
        let mut vals = vec![];
        let mut labs = vec![];
        for (label, n) in chunk {
            vals.push(Span::styled(format!("{:^cw$}", n.to_string()), Style::new().fg(color).bold()));
            labs.push(Span::styled(format!("{:^cw$}", trunc(label, cw)), t.dim()));
        }
        out.push(Line::from(vals).centered());
        out.push(Line::from(labs).centered());
    }
    out
}

// ------------------------------------------------------------------ overview

fn draw_overview(f: &mut Frame, app: &mut App, inner: Rect, r: &Recap, t: &Theme) {
    let area = inner.inner(Margin::new(2, 0));
    let [head, main, foot] = Layout::vertical([Constraint::Length(2), Constraint::Min(3), Constraint::Length(1)]).areas(area);
    let name = if r.user.name.is_empty() { "you".to_string() } else { r.user.name.clone() };
    f.render_widget(
        Paragraph::new(vec![Line::from(vec![Span::styled(format!("{name} · {}", r.year), t.bold()), Span::styled("   the year in numbers, nothing hidden", t.dim())]), Line::raw("")]),
        head,
    );
    let wide = main.width >= 100;
    let colw = if wide { (main.width as usize).saturating_sub(3) / 2 } else { main.width as usize };
    let you = ov_personal(r, colw, t);
    let group = ov_group(r, colw, t);
    let total = if wide { you.len().max(group.len()) } else { you.len() + 1 + group.len() };
    let max = total.saturating_sub(main.height as usize);
    app.pscroll = (app.pscroll as usize).min(max) as u16;
    if wide {
        let [l, _, rr] = Layout::horizontal([Constraint::Length(colw as u16), Constraint::Length(3), Constraint::Min(10)]).areas(main);
        f.render_widget(Paragraph::new(you).scroll((app.pscroll, 0)), l);
        f.render_widget(Paragraph::new(group).scroll((app.pscroll, 0)), rr);
    } else {
        let mut all = you;
        all.push(Line::raw(""));
        all.extend(group);
        f.render_widget(Paragraph::new(all).scroll((app.pscroll, 0)), main);
    }
    let more = if max > 0 { format!("  ·  j/k scroll ({}/{})", app.pscroll, max) } else { String::new() };
    f.render_widget(Paragraph::new(Span::styled(trunc(&format!("o stories  ·  [ ] year{more}"), foot.width as usize), t.dim())).centered(), foot);
}

fn heading(s: &str, t: &Theme) -> Line<'static> {
    Line::from(Span::styled(format!("── {s} "), Style::new().fg(t.accent).bold()))
}
fn kv(k: &str, v: String, t: &Theme) -> Line<'static> {
    Line::from(vec![Span::styled(format!("{k:<18}"), t.dim()), Span::styled(v, t.bold())])
}
fn spark(d: &[i64], t: &Theme) -> Vec<Line<'static>> {
    const L: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    let max = d.iter().copied().max().unwrap_or(0).max(1);
    let bars: String = d.iter().take(12).map(|v| if *v <= 0 { ' ' } else { L[(((*v as f64 / max as f64) * 7.0).round() as usize).min(7)] }).collect::<Vec<_>>().iter().flat_map(|c| [*c, ' ']).collect();
    let labels: String = "JFMAMJJASOND".chars().flat_map(|c| [c, ' ']).collect();
    vec![Line::from(vec![Span::raw(format!("{:<18}", "")), Span::styled(bars, Style::new().fg(t.accent))]), Line::from(vec![Span::raw(format!("{:<18}", "")), Span::styled(labels, t.dim())])]
}
fn quote_block(label: &str, q: &crate::model::Quote, w: usize, t: &Theme) -> Vec<Line<'static>> {
    let mut out = vec![Line::from(Span::styled(label.to_string(), t.dim()))];
    let flat = q.content.replace('\n', " ");
    for l in wrap(&flat, w.saturating_sub(4).max(10)) {
        out.push(Line::from(vec![Span::styled("▎ ", t.accent()), Span::styled(l, t.base())]));
    }
    let mut a = format!(" - {}", recap::who(q));
    if let Some(d) = &q.date {
        a.push_str(&format!(" · {}", recap::day_month(d).unwrap_or_else(|| d.clone())));
    }
    a.push_str(&format!("  ▲{} ▼{}", q.up, q.down));
    out.push(Line::from(Span::styled(format!("  {}", trunc(&a, w.saturating_sub(2))), t.dim())));
    out
}
fn votes_text(v: recap::Votes) -> String {
    format!("▲ {}   ▼ {}", v.up, v.down)
}

fn ov_personal(r: &Recap, w: usize, t: &Theme) -> Vec<Line<'static>> {
    let p = &r.personal;
    let mut o = vec![heading("YOU", t)];
    o.push(kv("quoted", format!("{} {}", p.quotes_said, if p.quotes_said == 1 { "time" } else { "times" }), t));
    if p.said_by_month.iter().any(|v| *v > 0) {
        o.extend(spark(&p.said_by_month, t));
    }
    if let Some(m) = p.busiest_month {
        o.push(kv("busiest month", format!("{} ({})", recap::month_name(m.month), recap::pl(m.count, "quote", None)), t));
    }
    o.push(kv("added", recap::pl(p.quotes_added, "quote", None), t));
    o.push(kv("votes received", votes_text(p.votes_received), t));
    if let Some(v) = p.votes_cast {
        o.push(kv("votes cast", votes_text(v), t));
    }
    o.push(kv("comments", format!("{} · {} · {}", recap::pl(p.comments, "comment", None), recap::pl(p.replies, "reply", Some("replies")), recap::pl(p.comment_likes, "like", None)), t));
    if let Some(d) = p.active_days {
        o.push(kv("days active", d.to_string(), t));
    }
    if let Some(d) = p.longest_streak {
        o.push(kv("longest streak", format!("{d} days"), t));
    }
    if let Some(d) = p.app_days {
        o.push(kv("days in the app", d.to_string(), t));
    }
    if let Some(s) = p.time_spent {
        let per = p.app_days.filter(|d| *d > 0).map(|d| format!("  (about {} a day)", recap::dur(s / d))).unwrap_or_default();
        o.push(kv("time in the app", format!("{}{per}", recap::dur(s)), t));
    }
    if let Some(l) = &p.longest_day {
        o.push(kv("longest day", format!("{} · {}", recap::day_month(&l.day).unwrap_or(l.day.clone()), recap::dur(l.seconds)), t));
    }
    if let Some(s) = p.quotes_scrolled {
        o.push(kv("scrolled", format!("{}{}", recap::pl(s, "quote", None), recap::metres(s).map(|m| format!("  ({m})")).unwrap_or_default()), t));
    }
    if let Some(s) = p.quotes_opened {
        o.push(kv("opened", recap::pl(s, "quote", None), t));
    }
    if let Some(s) = p.quotes_shared {
        o.push(kv("shared", recap::pl(s, "quote", None), t));
    }
    if let Some(f) = &p.favourite_author {
        o.push(kv("favourite author", format!("{} ({} upvotes)", f.name, f.count), t));
    }
    if let Some(c) = &p.co_author {
        o.push(kv("partner in crime", format!("{} ({} together)", c.name, c.count), t));
    }
    for (label, q) in [("top quote", &p.top_said), ("first quote", &p.first_said), ("top added", &p.top_added)] {
        if let Some(q) = q {
            o.push(Line::raw(""));
            o.extend(quote_block(label, q, w, t));
        }
    }
    if let Some(c) = &p.co_author {
        for q in &c.quotes {
            o.push(Line::raw(""));
            o.extend(quote_block("together", q, w, t));
        }
    }
    if let Some(c) = &p.top_comment {
        o.push(Line::raw(""));
        o.push(Line::from(Span::styled(format!("most liked comment ({})", recap::pl(c.likes, "like", None)), t.dim())));
        for l in wrap(&c.content, w.saturating_sub(4).max(10)) {
            o.push(Line::from(vec![Span::styled("▎ ", t.accent()), Span::styled(l, t.base())]));
        }
    }
    for (label, c) in [("where you hung out", &p.most_discussed), ("you kept coming back to", &p.most_read)] {
        if let Some(c) = c {
            o.push(Line::raw(""));
            o.extend(quote_block(&format!("{label} ({})", c.count), &c.quote, w, t));
        }
    }
    o
}

fn ov_group(r: &Recap, w: usize, t: &Theme) -> Vec<Line<'static>> {
    let c = &r.community;
    let mut o = vec![heading("THE GROUP", t)];
    o.push(kv("quotes", c.quotes.to_string(), t));
    if c.by_month.iter().any(|v| *v > 0) {
        o.extend(spark(&c.by_month, t));
    }
    if let Some(m) = c.busiest_month {
        o.push(kv("busiest month", format!("{} ({})", recap::month_name(m.month), recap::pl(m.count, "quote", None)), t));
    }
    o.push(kv("people", c.authors.to_string(), t));
    o.push(kv("comments", c.comments.to_string(), t));
    o.push(kv("votes", c.votes.to_string(), t));
    o.push(kv("new members", c.new_members.to_string(), t));
    if let Some(s) = c.quotes_scrolled {
        o.push(kv("scrolled", recap::pl(s, "quote", None), t));
    }
    if let Some(s) = c.time_spent {
        o.push(kv("time in the app", recap::dur(s), t));
    }
    if let Some(m) = &c.most_quoted {
        o.push(kv("most quoted", format!("{} ({})", m.name, recap::pl(m.count, "quote", None)), t));
    }
    if let Some(m) = &c.top_adder {
        o.push(kv("top collector", format!("{} ({} added)", m.name, m.count), t));
    }
    if let Some(m) = &c.top_commenter {
        o.push(kv("chattiest", format!("{} ({})", m.name, recap::pl(m.count, "comment", None)), t));
    }
    if let Some(q) = &c.quote_of_the_year {
        o.push(Line::raw(""));
        o.extend(quote_block(&format!("quote of the year ({})", recap::pl(recap::points(q), "point", None)), q, w, t));
    }
    for (label, x) in [("everyone talked about", &c.most_discussed), ("everyone read", &c.most_read), ("most shared", &c.most_shared)] {
        if let Some(x) = x {
            o.push(Line::raw(""));
            o.extend(quote_block(&format!("{label} ({})", x.count), &x.quote, w, t));
        }
    }
    o
}
