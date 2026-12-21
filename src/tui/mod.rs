mod app;
mod help;
mod keys;
mod profile_ui;
mod recap_ui;
mod ui;

use crate::api::Client;
use anyhow::Result;
use app::*;
use futures::StreamExt;
use ratatui::{
    DefaultTerminal,
    crossterm::{
        event::{DisableMouseCapture, EnableMouseCapture, Event, EventStream, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind},
        execute,
    },
};
use ratatui_image::{FontSize, picker::{Picker, ProtocolType, cap_parser::QueryStdioOptions}};
use std::time::Duration;
use tokio::sync::mpsc::unbounded_channel;

pub async fn run(client: Client, force_tour: bool) -> Result<()> {
    let mut term = ratatui::init();
    let _ = execute!(std::io::stdout(), EnableMouseCapture);
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |i| {
        let _ = execute!(std::io::stdout(), DisableMouseCapture);
        prev(i);
    }));
    let res = event_loop(&mut term, client, force_tour).await;
    let _ = execute!(std::io::stdout(), DisableMouseCapture);
    ratatui::restore();
    res
}

/// Decide how to draw pictures. Probing the terminal costs a round trip (and a timeout on terminals
/// that never answer), so only ask when the environment suggests a graphics-capable terminal.
fn detect_images(mode: &str) -> (Option<ProtoSource>, ImgKind) {
    match mode {
        "off" => return (None, ImgKind::Off),
        "glyph" => return (None, ImgKind::Glyph),
        _ => {}
    }
    let term = std::env::var("TERM").unwrap_or_default().to_lowercase();
    let alacritty = term == "alacritty" || std::env::vars_os().any(|(k, _)| k.to_string_lossy().starts_with("ALACRITTY_"));
    let dumb = matches!(term.as_str(), "" | "dumb" | "linux") || std::env::var_os("TMUX").is_some() || term.starts_with("screen");
    // Everything except terminals known to have no graphics answers the probe within milliseconds
    // (Konsole, foot, kitty, WezTerm, Ghostty, iTerm2, …), so ask instead of keeping an allow-list.
    if (alacritty || dumb) && mode != "protocol" {
        return (None, ImgKind::Glyph);
    }
    let opts = QueryStdioOptions { timeout_ms: 300, ..Default::default() };
    let probed = Picker::from_query_stdio_with_options(opts)
        .ok()
        .map(|(p, _)| {
            let font = p.font_size();
            (p, font)
        });
    choose_source(crate::img::detect_proto(), probed)
}

/// Turn the environment hint and the terminal's stdio reply into an image backend.
fn choose_source(env_proto: crate::img::Proto, probed: Option<(Picker, FontSize)>) -> (Option<ProtoSource>, ImgKind) {
    // The Picker deliberately blacklists sixel on Konsole because of two KDE bugs
    // (#529857, #529742), reporting Halfblocks even where sixel works (confirmed with lsix).
    // The environment probe is authoritative there, so force sixel rather than silently
    // dropping every profile picture back to the braille fallback.
    if env_proto == crate::img::Proto::Sixel {
        let font = probed.map(|(_, f)| f).unwrap_or_else(|| {
            let (w, h) = crate::img::cell_px();
            FontSize::new(w as u16, h as u16)
        });
        return (Some(ProtoSource::ForcedSixel { font }), ImgKind::Protocol);
    }
    match probed {
        Some((p, _)) if p.protocol_type() != ProtocolType::Halfblocks => (Some(ProtoSource::Picker(p)), ImgKind::Protocol),
        _ => (None, ImgKind::Glyph),
    }
}

async fn event_loop(term: &mut DefaultTerminal, client: Client, force_tour: bool) -> Result<()> {
    let (source, kind) = detect_images(&client.config().image);
    let (tx, mut rx) = unbounded_channel();
    let mut app = App::new(client, tx, source, kind);
    if force_tour || !app.cfg.tour_done {
        app.modal = Some(Modal::Tour(0));
    }
    app.load_all();
    let mut events = EventStream::new();
    let mut tick = tokio::time::interval(Duration::from_millis(100));
    term.draw(|f| ui::draw(f, &mut app))?;
    while !app.quit {
        let mut dirty = false;
        tokio::select! {
            ev = events.next() => match ev {
                Some(Ok(Event::Key(k))) if k.kind == KeyEventKind::Press => { on_key(&mut app, k); dirty = true; }
                Some(Ok(Event::Mouse(m))) => dirty = on_mouse(&mut app, m),
                Some(Ok(Event::Resize(..))) => dirty = true,
                Some(Err(e)) => return Err(e.into()),
                None => break,
                _ => {}
            },
            m = rx.recv() => {
                if let Some(m) = m { app.on_msg(m); dirty = true; }
                while let Ok(m) = rx.try_recv() { app.on_msg(m); }
            }
            _ = tick.tick() => { dirty = app.tick(); }
        }
        if dirty || app.redraw_all {
            term.draw(|f| ui::draw(f, &mut app))?;
        }
    }
    if let Some(h) = app.flush_usage() {
        let _ = tokio::time::timeout(Duration::from_millis(1500), h).await;
    }
    Ok(())
}

fn on_key(app: &mut App, k: KeyEvent) {
    if k.modifiers.contains(KeyModifiers::CONTROL) && k.code == KeyCode::Char('c') {
        app.quit = true;
        return;
    }
    // The sign-out confirmation is a prompt raised from inside the Sessions modal.
    if app.prompt.is_some() && matches!(app.modal, Some(Modal::Sessions(_))) {
        return app.on_prompt_key(k);
    }
    match &app.modal {
        Some(Modal::Help(_)) => return help::help_key(app, k),
        Some(Modal::Palette { .. }) => return help::palette_key(app, k),
        Some(Modal::Tour(_)) => return help::tour_key(app, k),
        Some(Modal::Layout(_) | Modal::Prefs(_) | Modal::Sessions(_) | Modal::Pin(_)) => return profile_ui::modal_key(app, k),
        Some(Modal::Avatar(_)) => {
            match k.code {
                KeyCode::Enter => {
                    if let Some(Modal::Avatar(p)) = app.modal.take() {
                        app.confirm_avatar(*p);
                    }
                }
                KeyCode::Esc | KeyCode::Char('q') => app.modal = None,
                _ => {}
            }
            return;
        }
        None => {}
    }
    if app.prompt.is_some() {
        return app.on_prompt_key(k);
    }
    if app.leader {
        app.leader = false;
        if let Some(a) = keys::leader_lookup(&k) {
            app.act(a);
        }
        return;
    }
    if let Some(a) = keys::lookup(app.ctx(), &k) {
        app.act(a);
    }
}

fn on_mouse(app: &mut App, m: MouseEvent) -> bool {
    if app.modal.is_some() || app.prompt.is_some() {
        return false;
    }
    let pos = ratatui::layout::Position::new(m.column, m.row);
    match m.kind {
        MouseEventKind::Down(MouseButton::Left) => {
            if let Some((_, i)) = app.rects.tabs.iter().find(|(r, _)| r.contains(pos)).cloned() {
                app.set_tab(i);
                return true;
            }
            // Recap stories: tap the left third = back, the right third = next (like the app).
            if app.tab == 4 && app.recap.mode == app::RecapMode::Stories && !app.recap.slides.is_empty() && m.row >= 2 {
                let cols = crossterm::terminal::size().map(|(c, _)| c).unwrap_or(0);
                if cols > 0 {
                    if m.column < cols / 3 {
                        app.act(keys::Act::PrevSlide);
                        return true;
                    } else if m.column >= cols * 2 / 3 {
                        app.act(keys::Act::NextSlide);
                        return true;
                    }
                }
            }
            let list = app.rects.list;
            if list.contains(pos) {
                let (rowh, offset, len) = match app.tab {
                    0 => (2, app.qs.offset(), app.view.len()),
                    1 => (1, app.asel.offset(), app.authors.len()),
                    2 => (2, app.nsel.offset(), app.notifs.len()),
                    _ => return false,
                };
                let idx = offset + ((m.row - list.y) / rowh) as usize;
                if idx < len {
                    let state = match app.tab {
                        0 => &mut app.qs,
                        1 => &mut app.asel,
                        _ => &mut app.nsel,
                    };
                    let again = state.selected() == Some(idx);
                    state.select(Some(idx));
                    if app.tab == 0 {
                        app.user_moved = true;
                        app.dscroll = 0;
                        app.csel = None;
                        if again {
                            app.act(keys::Act::Open);
                        }
                    }
                    return true;
                }
            }
            false
        }
        MouseEventKind::ScrollDown | MouseEventKind::ScrollUp => {
            let down = m.kind == MouseEventKind::ScrollDown;
            if app.tab == 0 && app.rects.detail.contains(pos) {
                app.act(if down { keys::Act::ScrollDown } else { keys::Act::ScrollUp });
            } else {
                app.step(if down { 3 } else { -3 });
            }
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::model::*;
    use ratatui::{Terminal, backend::TestBackend};
    use serde_json::json;

    fn app(theme: &str) -> App {
        let (tx, _rx) = unbounded_channel();
        let cfg = Config { theme: theme.into(), ..Default::default() };
        let mut a = App::new(Client::new(cfg).unwrap(), tx, None, ImgKind::Glyph);
        let qs: Vec<Quote> = (1..=8)
            .map(|i| {
                Quote::from_value(&json!({"id":i,"content":format!("Quote number {i} with some pesci and a rather long body that has to be wrapped over several lines in the card"),
                "authors":[{"id":1,"name":"Cavo"},{"id":2,"name":"Max"}],"date":format!("2026-01-0{i}"),"upvotes":i,"downvotes":1,"my_vote":if i==3 {1} else {0},
                "comment_count":2,"creator_username":"matoprato","category":"Safe","context":"in cucina"}))
            })
            .collect();
        a.add_items(qs);
        a.loading = false;
        a.comments.insert(8, vec![
            Comment::from_value(&json!({"id":9,"username":"bob","content":"first comment that is long enough to wrap around the pane width for sure","upvotes":2,"downvotes":0,"created_at":"2026-01-02 10:00:00"})),
            Comment::from_value(&json!({"id":10,"parent_id":9,"username":"alice","content":"a reply","upvotes":0,"downvotes":0})),
        ]);
        a.authors = vec![Author::from_value(&json!({"id":1,"name":"Cavo","phrase_count":40,"bio":"bio text"})), Author::from_value(&json!({"id":2,"name":"Max","phrase_count":10}))];
        a.asel.select(Some(0));
        a
    }
    fn render(a: &mut App, w: u16, h: u16) -> String {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| ui::draw(f, a)).unwrap();
        let b = t.backend().buffer();
        (0..b.area.height).map(|y| (0..b.area.width).map(|x| b[(x, y)].symbol().to_string()).collect::<String>().trim_end().to_string()).collect::<Vec<_>>().join("\n")
    }
    fn key(a: &mut App, c: char) {
        on_key(a, KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    }

    #[test]
    fn sixel_env_hint_overrides_konsole_probe_blacklist() {
        // Konsole answers the probe but ratatui-image reports Halfblocks because it
        // blacklists sixel there. A sixel env hint must still select the protocol.
        let (source, kind) = choose_source(crate::img::Proto::Sixel, Some((Picker::halfblocks(), FontSize::new(9, 18))));
        assert_eq!(kind, ImgKind::Protocol);
        assert!(matches!(source, Some(ProtoSource::ForcedSixel { .. })));
        assert_eq!(source.unwrap().label(), "sixel");

        // Without the hint, the probe stays in charge (and a timeout means glyphs).
        let (source, kind) = choose_source(crate::img::Proto::None, Some((Picker::halfblocks(), FontSize::new(9, 18))));
        assert_eq!(kind, ImgKind::Glyph);
        assert!(source.is_none());
        let (source, kind) = choose_source(crate::img::Proto::None, None);
        assert_eq!(kind, ImgKind::Glyph);
        assert!(source.is_none());
    }

    #[test]
    fn forced_sixel_protocol_encodes_dcs_data() {
        use image::{DynamicImage, Rgba, RgbaImage};
        use ratatui::layout::Size;
        use ratatui_image::{Resize, ResizeEncodeRender, protocol::StatefulProtocolType};

        let im = DynamicImage::ImageRgba8(RgbaImage::from_pixel(16, 16, Rgba([200, 30, 40, 255])));
        let source = ProtoSource::ForcedSixel { font: FontSize::new(9, 18) };
        let mut proto = source.new_protocol(im);
        proto.resize_encode(&Resize::Fit(None), Size::new(8, 4));
        let StatefulProtocolType::Sixel(s) = proto.protocol_type() else { panic!("expected sixel") };
        // Opaque pixels still carry an alpha channel, so the erase sequences may
        // precede the DCS; what matters is that the sixel payload is DCS-wrapped.
        assert!(s.data.contains("\x1bP"), "sixel must be DCS-wrapped: {:?}", &s.data[..s.data.len().min(16)]);
        assert_eq!(s.size, Size::new(8, 4));
    }

    #[tokio::test]
    async fn all_themes_all_sizes_render_every_tab() {
        for th in crate::theme::NAMES {
            for (w, h) in [(80u16, 24u16), (120, 40), (200, 50), (50, 14)] {
                let mut a = app(th);
                for tab in 0..5 {
                    a.set_tab(tab);
                    let out = render(&mut a, w, h);
                    assert!(out.contains("flq") || w < 60, "{th} {w}x{h} tab {tab}\n{out}");
                }
            }
        }
    }
    #[tokio::test]
    async fn card_shows_quote_comments_and_pill() {
        let mut a = app("terminal");
        key(&mut a, 'G'); // oldest (id 1) … then go to id 8 (top)
        key(&mut a, 'g');
        a.open_current();
        let out = render(&mut a, 120, 36);
        println!("{out}");
        assert!(out.contains("Quote number 8"));
        assert!(out.contains("Cavo & Max"));
        assert!(out.contains("2 comments") && out.contains("bob"));
        assert!(out.contains("▲ 8"));
    }
    #[tokio::test]
    async fn help_palette_leader_tour_open_and_close() {
        let mut a = app("purple");
        key(&mut a, '?');
        let out = render(&mut a, 120, 36);
        println!("{out}");
        assert!(out.contains("Help") && out.contains("Help & shortcuts"), "{out}");
        for _ in 0..2 {
            on_key(&mut a, KeyEvent::new(KeyCode::Right, KeyModifiers::NONE)); // General → Navigate → Quotes
        }
        assert!(render(&mut a, 120, 36).contains("Upvote (again = clear)"));
        key(&mut a, '/');
        for c in "avatar".chars() {
            key(&mut a, c);
        }
        let out = render(&mut a, 120, 36);
        assert!(out.contains("Upload profile picture") && out.contains("flq avatar set"), "{out}");
        on_key(&mut a, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)); // clears filter
        on_key(&mut a, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)); // closes
        a.modal = Some(Modal::Help(help::HelpState::default()));
        on_key(&mut a, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(a.modal.is_none());
        key(&mut a, ':');
        for c in "theme".chars() {
            key(&mut a, c);
        }
        let out = render(&mut a, 120, 36);
        assert!(out.contains("Command palette") && out.contains("Cycle theme"), "{out}");
        on_key(&mut a, KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(a.theme.name, "light"); // purple → light
        key(&mut a, ' ');
        assert!(a.leader);
        assert!(render(&mut a, 120, 36).contains("leader"));
        key(&mut a, 's'); // leader → sort
        assert!(!a.leader && a.sort == Sort::Oldest);
        a.modal = Some(Modal::Tour(1));
        assert!(render(&mut a, 100, 30).contains("Moving around"));
    }
    #[tokio::test]
    async fn search_sort_filter() {
        let mut a = app("terminal");
        key(&mut a, '/');
        for c in "number 3".chars() {
            key(&mut a, c);
        }
        assert_eq!(a.view.len(), 1);
        on_key(&mut a, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(a.view.len(), 8, "Esc restores the previous (empty) query");
        key(&mut a, 'F'); // mine → (not logged in) none
        key(&mut a, 'F'); // not voted → 7
        assert_eq!(a.view.len(), 7);
        key(&mut a, 'f');
        key(&mut a, 'n');
    }
    #[tokio::test]
    async fn streaming_pages_keep_list_on_newest_until_user_moves() {
        let mut a = app("terminal"); // ids 1..=8, dates 2026-01-01..08
        a.user_moved = false;
        let old = |i: i64| Quote::from_value(&json!({"id":100+i,"content":"old","date":format!("2020-01-0{i}")}));
        let new = Quote::from_value(&json!({"id":999,"content":"newest","date":"2027-01-01"}));
        a.add_items(vec![old(1), old(2)]); // first (oldest) page arrives
        a.add_items(vec![new]); // newer page arrives later
        assert_eq!(a.cur().unwrap().id, 999, "list must open on the newest quote");
        assert_eq!(a.qs.offset(), 0);
        key(&mut a, 'j');
        let id = a.cur().unwrap().id;
        a.add_items(vec![Quote::from_value(&json!({"id":1000,"content":"x","date":"2028-01-01"}))]);
        assert_eq!(a.cur().unwrap().id, id, "once the user moved, selection stays on their quote");
    }
    #[tokio::test]
    async fn tiny_terminal_is_handled() {
        let mut a = app("terminal");
        assert!(render(&mut a, 30, 8).contains("too small"));
    }
    #[tokio::test]
    async fn edit_is_only_offered_for_your_own_quotes() {
        let mut a = app("terminal");
        key(&mut a, 'E');
        assert!(a.prompt.is_none() && a.toast.as_ref().is_some_and(|t| t.err), "not mine → refused");
        let id = a.cur().unwrap().id;
        a.items.iter_mut().find(|i| i.q.id == id).unwrap().q.can_edit = true;
        key(&mut a, 'E');
        let Some((Prompt::EditQuote(pid), buf)) = &a.prompt else { panic!("expected the edit prompt") };
        assert_eq!(*pid, id);
        assert!(buf.contains("Quote number"), "prompt starts with the current text");
        assert!(render(&mut a, 100, 30).contains("edit quote"));
    }

    fn recap_app(theme: &str) -> App {
        let mut a = app(theme);
        let q = |id: i64, who: &str| json!({"id":id,"content":format!("Invented quote {id} that is long enough to wrap around the card for sure"),"authors":[{"id":1,"name":who,"avatar_url":null}],"date":"2026-03-07","upvotes":9,"downvotes":2});
        let r = crate::recap::Recap::from_value(&json!({"year":2026,"user":{"id":1,"username":"tester"},
            "personal":{"quotes_said":7,"said_by_month":[0,1,2,3,4,5,6,7,0,0,0,1],"busiest_month":{"month":8,"count":7},"top_said":q(1,"Ada"),"first_said":q(2,"Ada"),
            "co_author":{"name":"Bob","count":3,"quotes":[q(3,"Bob")]},"votes_received":{"up":10,"down":2},"quotes_added":4,"top_added":q(4,"Cy"),"comments":5,"replies":2,"comment_likes":3,
            "top_comment":{"content":"nice one","likes":4,"phrase":q(5,"Ada")},"votes_cast":{"up":20,"down":3},"favourite_author":{"name":"Dee","count":12,"quotes":[]},
            "active_days":40,"quotes_scrolled":5000,"quotes_opened":10,"quotes_shared":2,"app_days":30,"longest_streak":6,"time_spent":7200,"longest_day":{"day":"2026-03-07","seconds":900},"most_read":{"phrase":q(6,"Ed"),"count":4}},
            "community":{"quotes":100,"by_month":[1,2,3,4,5,6,7,8,9,10,11,12],"quote_of_the_year":q(7,"Fay"),"most_quoted":{"name":"Fay","count":9,"quotes":[]},
            "top_adder":{"id":2,"username":"gus","count":8},"top_commenter":{"id":3,"username":"hal","count":6},"most_discussed":{"phrase":q(8,"Ivy"),"count":3},"authors":12,"comments":50,"votes":300,"new_members":2,
            "most_read":{"phrase":q(9,"Jo"),"count":5},"most_shared":{"phrase":q(10,"Kai"),"count":2}}}));
        a.recap.slides = crate::recap::build_slides(&r, true);
        a.recap.year = Some(2026);
        a.recap.index = Some(crate::recap::Index::from_value(&json!({"featured_year":2026,"years":[2026,2025]})));
        a.recap.data = Some(r);
        a.tab = 4;
        a
    }

    #[tokio::test]
    async fn recap_renders_every_slide_and_overview_in_all_themes_and_sizes() {
        for th in crate::theme::NAMES {
            for (w, h) in [(40, 10), (60, 20), (100, 30), (160, 50)] {
                let mut a = recap_app(th);
                let n = a.recap.slides.len();
                assert!(n >= 18, "full fixture should give most slides, got {n}");
                for i in 0..n {
                    a.recap.goto(i);
                    render(&mut a, w, h);
                }
                a.recap.mode = app::RecapMode::Overview;
                render(&mut a, w, h);
                a.pscroll = 999;
                render(&mut a, w, h);
            }
        }
    }

    #[tokio::test]
    async fn recap_keys_navigate_toggle_and_clamp() {
        let mut a = recap_app("mono");
        let n = a.recap.slides.len();
        let press = |a: &mut App, c: KeyCode| on_key(a, KeyEvent::new(c, KeyModifiers::NONE));
        press(&mut a, KeyCode::Right);
        press(&mut a, KeyCode::Char('l'));
        assert_eq!(a.recap.idx, 2);
        press(&mut a, KeyCode::Left);
        assert_eq!(a.recap.idx, 1);
        press(&mut a, KeyCode::End);
        assert_eq!(a.recap.idx, n - 1);
        press(&mut a, KeyCode::Right); // stays on the last slide
        assert_eq!(a.recap.idx, n - 1);
        press(&mut a, KeyCode::Home);
        assert_eq!(a.recap.idx, 0);
        press(&mut a, KeyCode::Left);
        assert_eq!(a.recap.idx, 0);
        key(&mut a, 'p');
        assert!(a.recap.auto);
        key(&mut a, 'p');
        assert!(!a.recap.auto);
        key(&mut a, 'o');
        assert!(a.recap.mode == app::RecapMode::Overview);
        let s = render(&mut a, 120, 40);
        assert!(s.contains("THE GROUP") && s.contains("YOU"));
        key(&mut a, 'o');
        let s = render(&mut a, 100, 30);
        assert!(s.contains("Recap 2026"), "{s}");
    }

    #[tokio::test]
    async fn recap_empty_states() {
        let mut a = app("mono");
        a.tab = 4;
        // Depends on whether this machine has tokens, so accept the matching empty state.
        a.recap.index = Some(crate::recap::Index::from_value(&json!({"years":[]})));
        let s = render(&mut a, 80, 20);
        let want = if a.client.logged_in() { "No Recaps yet" } else { "Log in to see your Recap" };
        assert!(s.contains(want), "{s}");
    }

    fn profile_fixture() -> serde_json::Value {
        let q = |id: i64| json!({"id":id,"content":format!("Invented profile quote {id} long enough to wrap around the pane width"),"authors":[{"id":1,"name":"Ada","user_id":5}],"date":"2026-02-03","upvotes":3,"downvotes":1,"comment_count":2});
        json!({"id":5,"username":"tester","bio":"an invented bio","created_at":"2024-01-10 10:00:00","is_admin":0,"original_fiatlinux":1,"author":{"id":1,"name":"Ada"},
            "pinned":q(1),"most_commented":q(2),"top_quotes":[q(3),q(4)],"recent_quotes":[q(5)],"recently_added":[],
            "quoted_with":[{"id":2,"name":"Bob","count":9},{"id":3,"name":"Cy","count":2}],
            "stats":{"quotes_said":12,"quotes_added":5,"comments":4,"commented_quotes":3,"first_quote_date":"2024-01-13","latest_quote_date":"2026-12-01","quotes_per_year":[{"year":2024,"count":3},{"year":2025,"count":9}],"upvotes_received":7,"score_received":6},
            "layout":{"order":["pinned","stats","quotes","per_year","likes","quoted_with","recap"],"hidden":["recap"],"hidden_tabs":["added"]}})
    }

    #[tokio::test]
    async fn profile_renders_sections_in_layout_order_for_all_themes_and_sizes() {
        for th in crate::theme::NAMES {
            for (w, h) in [(40, 10), (60, 24), (120, 40)] {
                let mut a = app(th);
                a.me = Some(profile_fixture());
                a.tab = 3;
                render(&mut a, w, h);
                a.viewing = Some(profile_fixture());
                a.ptab = 1;
                render(&mut a, w, h);
            }
        }
        let mut a = app("mono");
        a.me = Some(profile_fixture());
        a.tab = 3;
        let s = render(&mut a, 120, 120);
        let at = |x: &str| s.find(x).unwrap_or_else(|| panic!("missing {x}\n{s}"));
        assert!(at("Pinned quote") < at("Quotes and comments") && at("Quotes and comments") < at(" Top ") && at(" Top ") < at("Quotes said per year"));
        assert!(s.contains("Invented profile quote 3") && !s.contains("Recap\n"));
        key(&mut a, 't');
        assert_eq!(a.ptab, 1);
        key(&mut a, 't'); // "added" is hidden, so it wraps back to top
        assert_eq!(a.ptab, 0);
    }

    #[tokio::test]
    async fn layout_editor_moves_toggles_and_locks_stats() {
        let mut a = app("mono");
        a.me = Some(profile_fixture());
        a.tab = 3;
        key(&mut a, 'l');
        assert!(matches!(a.modal, Some(Modal::Layout(_))));
        key(&mut a, 'J');
        key(&mut a, ' ');
        key(&mut a, 'j');
        key(&mut a, ' '); // stats is locked: toggling does nothing
        if let Some(Modal::Layout(e)) = &a.modal {
            assert_eq!(e.rows[0].0, "stats");
            assert_eq!(e.rows[1].0, "pinned");
            assert!(e.rows[0].1, "locked section stays visible");
        } else {
            panic!("modal closed");
        }
        render(&mut a, 80, 30);
        on_key(&mut a, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(a.modal.is_none());
    }

    #[tokio::test]
    async fn sessions_modal_and_prefs_modal_render() {
        let mut a = app("mono");
        a.tab = 3;
        a.on_msg(Msg::Sessions(json!({"data":[{"id":1,"app":"phrases","device":"flq","current":true,"ip":"1.1.1.1","last_used_at":"2026-12-19 10:00:00"},{"id":2,"app":"recipes","device":"Firefox\u{1b}[31m"}]})));
        let s = render(&mut a, 100, 30);
        assert!(s.contains("this device") && s.contains("Firefox") && !s.contains('\u{1b}'));
        key(&mut a, 'D');
        assert!(a.prompt.is_some());
        a.prompt = None;
        a.modal = None;
        a.on_msg(Msg::Prefs(json!({"categories":{"comments":true,"recap":false},"push_available":false})));
        let s = render(&mut a, 100, 30);
        assert!(s.contains("comments") && s.contains("[ ] recap"), "{s}");
    }

    #[tokio::test]
    async fn pin_picker_lists_searches_sorts_and_pins() {
        let mut a = app("mono");
        let mut me = profile_fixture();
        me["pinned"] = serde_json::Value::Null;
        a.me = Some(me);
        a.tab = 3;
        a.modal = Some(Modal::Pin(Box::new(PinPicker { all: None, pinned: None, query: String::new(), searching: false, sort: 0, sel: 0 })));
        assert!(render(&mut a, 100, 30).contains("loading your quotes"));
        let qs: Vec<Quote> = (1..=8).map(|i| Quote::from_value(&json!({"id":i,"content":format!("pickable quote {i} {}", if i % 2 == 0 { "even" } else { "odd" }),"authors":[{"id":1,"name":"Ada"}],"date":format!("2026-01-0{i}"),"upvotes":i,"downvotes":0,"comment_count":i % 3}))).collect();
        a.on_msg(Msg::PinList(qs));
        let s = render(&mut a, 100, 30);
        assert!(s.contains("Search your quotes") && s.contains("Press ⏎ on a quote to pin it") && s.contains("pickable quote 8"), "{s}");
        key(&mut a, 's'); // Newest
        key(&mut a, '/');
        for c in "even".chars() {
            key(&mut a, c);
        }
        let s = render(&mut a, 100, 30);
        assert!(s.contains("4 matches") && !s.contains("pickable quote 7"), "{s}");
        on_key(&mut a, KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)); // stop searching
        // a nonsense query shows the empty state
        if let Some(Modal::Pin(p)) = &mut a.modal {
            p.query = "zebra".into();
        }
        assert!(render(&mut a, 100, 30).contains("No matching quotes"));
        for (w, h) in [(40, 10), (60, 20), (140, 50)] {
            render(&mut a, w, h);
        }
        if let Some(Modal::Pin(p)) = &mut a.modal {
            p.query.clear();
            p.pinned = Some(Quote::from_value(&json!({"id":99,"content":"the pinned one"})));
        }
        let s = render(&mut a, 100, 30);
        assert!(s.contains("Pinned now") && s.contains("the pinned one") && s.contains("to pin it instead"), "{s}");
        on_key(&mut a, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(a.modal.is_none());
    }

    #[tokio::test]
    async fn profile_follows_the_apps_visibility_rules() {
        let mut a = app("mono");
        let mut me = profile_fixture();
        me["author"] = serde_json::Value::Null;
        me["pending_author_links"] = json!([{"id":4,"name":"Ada"}]);
        a.me = Some(me);
        a.tab = 3;
        let s = render(&mut a, 120, 90);
        assert!(s.contains("Are you “Ada” in the quotes?"), "{s}");
        assert!(!s.contains("Pinned quote"), "unlinked + pending suggestion hides the pinned card");
        // someone else's profile with nothing pinned hides the card; recap card is own-only
        let mut other = profile_fixture();
        other["pinned"] = serde_json::Value::Null;
        a.viewing = Some(other);
        let s = render(&mut a, 120, 90);
        assert!(!s.contains("Pinned quote") && !s.contains("Customize profile") && s.contains("Quotes and comments"), "{s}");
    }
}
