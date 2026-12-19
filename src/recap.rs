//! Yearly "Recap": response model + the story slides, mirroring the web/Android app one to one.
//!
//! `GET /recap` is only an index (`{featured_year, years}`); the data lives at `GET /recap/{year}`.
//! Slide order and conditions below are a transcription of the app's slide builder, kept as plain
//! data (no drawing) so they can be unit-tested; `tui/ui.rs` only paints them.
use crate::model::{Quote, abs_url, clean, int, text};
use serde_json::Value;

// ------------------------------------------------------------------ model

#[derive(Clone, Debug, Default)]
pub struct Index {
    pub featured: Option<i32>,
    pub years: Vec<i32>,
}
impl Index {
    pub fn from_value(v: &Value) -> Index {
        let mut years: Vec<i32> = v["years"].as_array().map(|a| a.iter().filter_map(int).map(|y| y as i32).collect()).unwrap_or_default();
        years.sort_unstable_by(|a, b| b.cmp(a));
        years.dedup();
        Index { featured: int(&v["featured_year"]).map(|y| y as i32), years }
    }
    /// The year to open by default: the featured one, else the newest available.
    pub fn default_year(&self) -> Option<i32> {
        self.featured.or_else(|| self.years.first().copied())
    }
}

/// An author or a user, with an optional counter and (for co-authors) the shared quotes.
#[derive(Clone, Debug, Default)]
pub struct Person {
    pub name: String,
    pub avatar: Option<String>,
    pub count: i64,
    pub quotes: Vec<Quote>,
}
#[derive(Clone, Debug)]
pub struct Counted {
    pub quote: Quote,
    pub count: i64,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Votes {
    pub up: i64,
    pub down: i64,
}
impl Votes {
    pub fn total(&self) -> i64 {
        self.up + self.down
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Busiest {
    pub month: u32,
    pub count: i64,
}
#[derive(Clone, Debug)]
pub struct TopComment {
    pub content: String,
    pub likes: i64,
}
#[derive(Clone, Debug)]
pub struct LongestDay {
    pub day: String,
    pub seconds: i64,
}

#[derive(Clone, Debug, Default)]
pub struct Personal {
    pub author: Option<Person>,
    pub quotes_said: i64,
    pub said_by_month: [i64; 12],
    pub busiest_month: Option<Busiest>,
    pub top_said: Option<Quote>,
    pub first_said: Option<Quote>,
    pub co_author: Option<Person>,
    pub votes_received: Votes,
    pub quotes_added: i64,
    pub top_added: Option<Quote>,
    pub comments: i64,
    pub replies: i64,
    pub comment_likes: i64,
    pub top_comment: Option<TopComment>,
    pub most_discussed: Option<Counted>,
    pub votes_cast: Option<Votes>,
    pub favourite_author: Option<Person>,
    pub active_days: Option<i64>,
    pub quotes_scrolled: Option<i64>,
    pub quotes_opened: Option<i64>,
    pub quotes_shared: Option<i64>,
    pub app_days: Option<i64>,
    pub longest_streak: Option<i64>,
    pub time_spent: Option<i64>,
    pub longest_day: Option<LongestDay>,
    pub most_read: Option<Counted>,
}

#[derive(Clone, Debug, Default)]
pub struct Community {
    pub quotes: i64,
    pub by_month: [i64; 12],
    pub busiest_month: Option<Busiest>,
    pub quote_of_the_year: Option<Quote>,
    pub most_quoted: Option<Person>,
    pub top_adder: Option<Person>,
    pub top_commenter: Option<Person>,
    pub most_discussed: Option<Counted>,
    pub authors: i64,
    pub comments: i64,
    pub votes: i64,
    pub new_members: i64,
    pub quotes_scrolled: Option<i64>,
    pub time_spent: Option<i64>,
    pub most_read: Option<Counted>,
    pub most_shared: Option<Counted>,
}

#[derive(Clone, Debug, Default)]
pub struct Recap {
    pub year: i32,
    pub user: Person,
    pub personal: Personal,
    pub community: Community,
}

fn n(v: &Value) -> i64 {
    int(v).unwrap_or(0)
}
/// `Some` only when the key exists and is not null (the app's `containsKey` checks).
fn opt(o: &Value, k: &str) -> Option<i64> {
    o.get(k).filter(|x| !x.is_null()).and_then(int)
}
fn quote(v: &Value) -> Option<Quote> {
    v.is_object().then(|| Quote::from_value(v))
}
fn counted(v: &Value) -> Option<Counted> {
    Some(Counted { quote: quote(&v["phrase"])?, count: n(&v["count"]) })
}
fn months(v: &Value) -> [i64; 12] {
    let mut out = [0; 12];
    if let Some(a) = v.as_array().filter(|a| a.len() == 12) {
        for (i, x) in a.iter().enumerate() {
            out[i] = n(x);
        }
    }
    out
}
fn votes(v: &Value) -> Votes {
    Votes { up: n(&v["up"]), down: n(&v["down"]) }
}
fn busiest(v: &Value) -> Option<Busiest> {
    v.is_object().then(|| Busiest { month: n(&v["month"]).clamp(0, 12) as u32, count: n(&v["count"]) })
}
/// Author (`name`) or user (`username`) with its counter and optional shared quotes.
fn person(v: &Value) -> Option<Person> {
    if let Some(s) = v.as_str() {
        return Some(Person { name: clean(s), ..Default::default() });
    }
    if !v.is_object() {
        return None;
    }
    Some(Person {
        name: text(&v["name"]).or_else(|| text(&v["username"])).unwrap_or_default(),
        avatar: abs_url(&v["avatar_url"]),
        count: n(&v["count"]),
        quotes: v["quotes"].as_array().map(|a| a.iter().filter_map(quote).collect()).unwrap_or_default(),
    })
}

impl Recap {
    pub fn from_value(v: &Value) -> Recap {
        let p = &v["personal"];
        let c = &v["community"];
        Recap {
            year: n(&v["year"]) as i32,
            user: person(&v["user"]).unwrap_or_default(),
            personal: Personal {
                author: person(&p["author"]),
                quotes_said: n(&p["quotes_said"]),
                said_by_month: months(&p["said_by_month"]),
                busiest_month: busiest(&p["busiest_month"]),
                top_said: quote(&p["top_said"]),
                first_said: quote(&p["first_said"]),
                co_author: person(&p["co_author"]),
                votes_received: votes(&p["votes_received"]),
                quotes_added: n(&p["quotes_added"]),
                top_added: quote(&p["top_added"]),
                comments: n(&p["comments"]),
                replies: n(&p["replies"]),
                comment_likes: n(&p["comment_likes"]),
                top_comment: p["top_comment"].is_object().then(|| TopComment { content: text(&p["top_comment"]["content"]).unwrap_or_default(), likes: n(&p["top_comment"]["likes"]) }),
                most_discussed: counted(&p["most_discussed"]),
                votes_cast: p.get("votes_cast").filter(|x| x.is_object()).map(votes),
                favourite_author: person(&p["favourite_author"]),
                active_days: opt(p, "active_days"),
                quotes_scrolled: opt(p, "quotes_scrolled"),
                quotes_opened: opt(p, "quotes_opened"),
                quotes_shared: opt(p, "quotes_shared"),
                app_days: opt(p, "app_days"),
                longest_streak: opt(p, "longest_streak"),
                time_spent: opt(p, "time_spent"),
                longest_day: p["longest_day"].is_object().then(|| LongestDay { day: text(&p["longest_day"]["day"]).unwrap_or_default(), seconds: n(&p["longest_day"]["seconds"]) }),
                most_read: counted(&p["most_read"]),
            },
            community: Community {
                quotes: n(&c["quotes"]),
                by_month: months(&c["by_month"]),
                busiest_month: busiest(&c["busiest_month"]),
                quote_of_the_year: quote(&c["quote_of_the_year"]),
                most_quoted: person(&c["most_quoted"]),
                top_adder: person(&c["top_adder"]),
                top_commenter: person(&c["top_commenter"]),
                most_discussed: counted(&c["most_discussed"]),
                authors: n(&c["authors"]),
                comments: n(&c["comments"]),
                votes: n(&c["votes"]),
                new_members: n(&c["new_members"]),
                quotes_scrolled: opt(c, "quotes_scrolled"),
                time_spent: opt(c, "time_spent"),
                most_read: counted(&c["most_read"]),
                most_shared: counted(&c["most_shared"]),
            },
        }
    }
}

// ------------------------------------------------------------------ formatting helpers

pub const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

pub fn month_name(m: u32) -> &'static str {
    MONTHS.get((m as usize).wrapping_sub(1)).copied().unwrap_or("?")
}
/// `5 quotes`, `1 quote`; pass `many` for irregular plurals (`reply` → `replies`).
pub fn pl(n: i64, one: &str, many: Option<&str>) -> String {
    if n == 1 { format!("{n} {one}") } else { format!("{n} {}", many.map(String::from).unwrap_or_else(|| format!("{one}s"))) }
}
/// Seconds → `7 min` / `2h` / `2h 5m` (the app's formatter).
pub fn dur(secs: i64) -> String {
    let m = (secs as f64 / 60.0).round() as i64;
    if m < 60 {
        return format!("{} min", m.max(1));
    }
    let (h, r) = (m / 60, m % 60);
    if r > 0 { format!("{h}h {r}m") } else { format!("{h}h") }
}
/// "How long would the scrolled quotes be if printed": 0.15 m each.
pub fn metres(quotes: i64) -> Option<String> {
    let m = quotes as f64 * 0.15;
    if m < 10.0 {
        None
    } else if m < 1000.0 {
        Some(format!("≈ {} metres of quotes", m.round() as i64))
    } else {
        Some(format!("≈ {:.1} km of quotes", m / 1000.0))
    }
}
/// `2026-03-07` (or a full timestamp) → `7 March`.
pub fn day_month(date: &str) -> Option<String> {
    let p: Vec<&str> = date.get(..10)?.split('-').collect();
    let (m, d) = (p.get(1)?.parse::<u32>().ok()?, p.get(2)?.parse::<u32>().ok()?);
    (1..=12).contains(&m).then(|| format!("{d} {}", month_name(m)))
}
pub fn points(q: &Quote) -> i64 {
    q.up - q.down
}
/// Quote attribution as the app prints it: authors joined with `&`.
pub fn who(q: &Quote) -> String {
    if q.authors.is_empty() { "Unknown".into() } else { q.author_names() }
}

// ------------------------------------------------------------------ slides

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Intro,
    Quoted,
    First,
    TopSaid,
    Partner,
    Added,
    Votes,
    Favourite,
    Wrote,
    Scrolled,
    Revisited,
    Days,
    Time,
    Group,
    QuoteOfYear,
    HallOfFame,
    Talked,
    Read,
    Shared,
    Summary,
}

#[derive(Clone, Debug)]
pub struct HallRow {
    pub label: &'static str,
    pub avatar: Option<String>,
    pub name: String,
    pub detail: String,
}

#[derive(Clone, Debug)]
pub enum Block {
    /// Small heading ("You got quoted").
    Kicker(String),
    /// Large headline ("Your year\nin quotes").
    Title(String),
    /// Big number.
    Big(i64),
    Text(String),
    /// Dim caption / secondary line.
    Sub(String),
    Gap,
    /// One avatar, or two side by side (partner in crime): `(url, name)`.
    Avatars(Vec<(Option<String>, String)>),
    /// A quote card with its attribution.
    Card(Quote),
    /// A bare pulled quote (top comment).
    Pull(String),
    /// 12 monthly bars.
    Bars(Vec<i64>),
    Pills { up: i64, down: i64 },
    Hall(Vec<HallRow>),
    /// Summary grid: `(label, value)`.
    Stats(Vec<(&'static str, i64)>),
    /// Summary highlights: `(label, value)`.
    Highlights(Vec<(&'static str, String)>),
}

#[derive(Clone, Debug)]
pub struct Slide {
    pub kind: Kind,
    pub blocks: Vec<Block>,
}

/// Build the stories for `r`. `is_self` switches "You/Your" wording (viewing your own recap).
pub fn build_slides(r: &Recap, is_self: bool) -> Vec<Slide> {
    use Block::*;
    let (p, c) = (&r.personal, &r.community);
    let name = r.user.name.clone();
    let you = if is_self { "You".to_string() } else { name.clone() };
    let your = if is_self { "Your".to_string() } else { format!("{name}'s") };
    let mut out: Vec<Slide> = vec![];
    let mut push = |kind: Kind, blocks: Vec<Block>| out.push(Slide { kind, blocks });

    // 1. intro
    push(
        Kind::Intro,
        vec![
            Avatars(vec![(r.user.avatar.clone(), name.clone())]),
            Gap,
            Kicker(format!("Recap {}", r.year)),
            Title(if is_self { "Your year\nin quotes".into() } else { format!("{name}'s year\nin quotes") }),
            Gap,
            Text(format!("What {} said, added and talked about in {}.", if is_self { "you" } else { &name }, r.year)),
            Sub("Press → to go on.".into()),
        ],
    );

    // 2. times quoted
    if p.quotes_said > 0 {
        let mut b = vec![Kicker(format!("{you} got quoted")), Big(p.quotes_said), Text(if p.quotes_said == 1 { "time" } else { "times" }.into()), Gap, Bars(p.said_by_month.to_vec())];
        if let Some(m) = p.busiest_month.filter(|_| p.quotes_said > 1) {
            b.extend([Gap, Text(format!("{} was the chattiest: {}.", month_name(m.month), pl(m.count, "quote", None)))]);
        }
        push(Kind::Quoted, b);
    }

    // 3. first quote of the year (only if it differs from the top one)
    if let Some(f) = p.first_said.as_ref().filter(|_| p.quotes_said >= 3)
        && p.top_said.as_ref().map(|t| t.id) != Some(f.id)
    {
        push(Kind::First, vec![Kicker("It all started with".into()), Card(f.clone()), Sub(f.date.as_deref().and_then(day_month).unwrap_or_default())]);
    }

    // 4. top quote
    if let Some(t) = &p.top_said {
        let pts = points(t);
        let mut b = vec![Kicker(format!("{your} top quote")), Card(t.clone())];
        if pts > 0 {
            b.push(Sub(pl(pts, "point", None)));
        }
        push(Kind::TopSaid, b);
    }

    // 5. partner in crime
    if let Some(co) = &p.co_author {
        let mut b = vec![
            Kicker("Partner in crime".into()),
            Gap,
            Avatars(vec![(r.user.avatar.clone(), name.clone()), (co.avatar.clone(), co.name.clone())]),
            Gap,
            Title(co.name.clone()),
            Sub(format!("{} said together", pl(co.count, "quote", None))),
        ];
        for q in &co.quotes {
            b.extend([Gap, Card(q.clone())]);
        }
        push(Kind::Partner, b);
    }

    // 6. quotes added (+ best of them)
    if p.quotes_added > 0 {
        let mut b = vec![Kicker(format!("{you} added")), Big(p.quotes_added), Text(format!("{} to the collection", if p.quotes_added == 1 { "quote" } else { "quotes" }))];
        if let Some(t) = p.top_added.as_ref().filter(|t| points(t) > 0 && p.top_said.as_ref().map(|s| s.id) != Some(t.id)) {
            b.extend([Gap, Kicker("The best of them".into()), Card(t.clone())]);
        }
        push(Kind::Added, b);
    }

    // 7. votes
    let cast = p.votes_cast.filter(|v| v.total() > 0);
    if p.votes_received.total() > 0 || cast.is_some() {
        let mut b = vec![];
        if p.votes_received.total() > 0 {
            b.extend([Kicker(format!("{your} quotes got")), Pills { up: p.votes_received.up, down: p.votes_received.down }, Gap]);
        }
        if let Some(v) = cast {
            b.extend([Kicker("You voted".into()), Pills { up: v.up, down: v.down }]);
        }
        push(Kind::Votes, b);
    }

    // 8. favourite author
    if let Some(f) = &p.favourite_author {
        push(Kind::Favourite, vec![Kicker("Your favourite".into()), Gap, Avatars(vec![(f.avatar.clone(), f.name.clone())]), Gap, Title(f.name.clone()), Gap, Text(format!("You upvoted their quotes {}.", pl(f.count, "time", None)))]);
    }

    // 9. comments
    let wrote = p.comments + p.replies;
    if wrote > 0 {
        let mut parts = vec![];
        if p.comments > 0 {
            parts.push(pl(p.comments, "comment", None));
        }
        if p.replies > 0 {
            parts.push(pl(p.replies, "reply", Some("replies")));
        }
        if p.comment_likes > 0 {
            parts.push(pl(p.comment_likes, "like", None));
        }
        let mut b = vec![Kicker(format!("{you} wrote")), Big(wrote), Text(parts.join(" · "))];
        if let Some(t) = &p.top_comment {
            b.extend([Gap, Kicker("Most liked".into()), Pull(t.content.clone()), Sub(pl(t.likes, "like", None))]);
        } else if let Some(d) = p.most_discussed.as_ref().filter(|d| d.count > 1) {
            b.extend([Gap, Kicker(format!("Where {} hung out", if is_self { "you" } else { &name })), Card(d.quote.clone()), Sub(pl(d.count, "comment", None))]);
        }
        push(Kind::Wrote, b);
    }

    // 10. scrolled
    let scrolled = p.quotes_scrolled.unwrap_or(0);
    if scrolled > 0 {
        let mut b = vec![Kicker("You scrolled through".into()), Big(scrolled), Text(if scrolled == 1 { "quote" } else { "quotes" }.into())];
        if let Some(m) = metres(scrolled) {
            b.push(Sub(m));
        }
        let mut parts = vec![];
        if p.quotes_opened.unwrap_or(0) > 0 {
            parts.push(format!("{} opened", pl(p.quotes_opened.unwrap_or(0), "quote", None)));
        }
        if p.quotes_shared.unwrap_or(0) > 0 {
            parts.push(format!("{} shared", pl(p.quotes_shared.unwrap_or(0), "quote", None)));
        }
        if !parts.is_empty() {
            b.extend([Gap, Text(parts.join(" · "))]);
        }
        push(Kind::Scrolled, b);
    }

    // 11. the quote kept coming back to
    if let Some(m) = p.most_read.as_ref().filter(|m| m.count > 1) {
        push(Kind::Revisited, vec![Kicker("The quote you kept coming back to".into()), Card(m.quote.clone()), Sub(format!("opened {} times", m.count))]);
    }

    // 12. active days
    if let Some(d) = p.active_days.filter(|d| *d > 0) {
        let mut b = vec![Kicker("You showed up on".into()), Big(d), Text(if d == 1 { "day" } else { "different days" }.into())];
        if let Some(s) = p.longest_streak.filter(|s| *s > 1) {
            b.extend([Gap, Text(format!("Longest streak: {s} days in a row"))]);
        }
        push(Kind::Days, b);
    }

    // 13. time in the app
    if let Some(t) = p.time_spent.filter(|t| *t >= 60) {
        let hours = t / 3600;
        let mut b = vec![Kicker("You spent".into())];
        if hours > 0 {
            b.extend([Big(hours), Text(if hours == 1 { "hour in the app" } else { "hours in the app" }.into())]);
        } else {
            b.extend([Big(t / 60), Text(if t < 120 { "minute in the app" } else { "minutes in the app" }.into())]);
        }
        let per_day = p.app_days.filter(|d| *d > 0).map(|d| t / d).unwrap_or(0);
        if per_day >= 60 {
            b.push(Sub(format!("About {} a day", dur(per_day))));
        }
        if let Some(l) = p.longest_day.as_ref().filter(|l| l.seconds >= 60) {
            b.extend([Gap, Text(format!("Longest day: {} · {}", day_month(&l.day).unwrap_or(l.day.clone()), dur(l.seconds)))]);
        }
        push(Kind::Time, b);
    }

    // 14. the group
    let mut parts = vec![];
    if c.authors > 0 {
        parts.push(format!("from {}", pl(c.authors, "person", Some("people"))));
    }
    if c.comments > 0 {
        parts.push(pl(c.comments, "comment", None));
    }
    if c.votes > 0 {
        parts.push(pl(c.votes, "vote", None));
    }
    if c.new_members > 0 {
        parts.push(pl(c.new_members, "new member", None));
    }
    if c.quotes_scrolled.unwrap_or(0) > 0 {
        parts.push(format!("{} scrolled", pl(c.quotes_scrolled.unwrap_or(0), "quote", None)));
    }
    if c.time_spent.unwrap_or(0) >= 3600 {
        parts.push(format!("{} in the app", pl(c.time_spent.unwrap_or(0) / 3600, "hour", None)));
    }
    if c.quotes > 0 || !parts.is_empty() {
        let mut b = vec![Kicker("Meanwhile, the group".into()), Gap];
        if c.quotes > 0 {
            b.extend([Big(c.quotes), Text(if c.quotes == 1 { "quote" } else { "quotes" }.into()), Gap]);
        }
        if !parts.is_empty() {
            b.push(Text(parts.join(" · ")));
        }
        if c.quotes > 1 {
            b.extend([Gap, Bars(c.by_month.to_vec())]);
        }
        push(Kind::Group, b);
    }

    // 15. quote of the year
    if let Some(q) = &c.quote_of_the_year {
        push(Kind::QuoteOfYear, vec![Kicker("Quote of the year".into()), Card(q.clone()), Sub(pl(points(q), "point", None))]);
    }

    // 16. hall of fame
    let mut hall = vec![];
    if let Some(m) = &c.most_quoted {
        hall.push(HallRow { label: "Most quoted", avatar: m.avatar.clone(), name: m.name.clone(), detail: pl(m.count, "quote", None) });
    }
    if let Some(a) = &c.top_adder {
        hall.push(HallRow { label: "Top collector", avatar: a.avatar.clone(), name: a.name.clone(), detail: format!("{} added", pl(a.count, "quote", None)) });
    }
    if let Some(m) = &c.top_commenter {
        hall.push(HallRow { label: "Chattiest", avatar: m.avatar.clone(), name: m.name.clone(), detail: pl(m.count, "comment", None) });
    }
    if !hall.is_empty() {
        push(Kind::HallOfFame, vec![Kicker("Hall of fame".into()), Gap, Hall(hall)]);
    }

    // 17-19. what everyone talked about / read / shared
    if let Some(d) = c.most_discussed.as_ref().filter(|d| d.count > 1) {
        push(Kind::Talked, vec![Kicker("Everyone talked about".into()), Card(d.quote.clone()), Sub(pl(d.count, "comment", None))]);
    }
    if let Some(m) = c.most_read.as_ref().filter(|m| m.count > 1) {
        push(Kind::Read, vec![Kicker("Everyone read".into()), Card(m.quote.clone()), Sub(format!("opened by {}", pl(m.count, "person", Some("people"))))]);
    }
    if let Some(s) = c.most_shared.as_ref().filter(|s| c.most_read.as_ref().map(|m| m.quote.id) != Some(s.quote.id)) {
        let times = if s.count == 1 { "once".to_string() } else { format!("{} times", s.count) };
        push(Kind::Shared, vec![Kicker("Most shared".into()), Card(s.quote.clone()), Sub(format!("shared {times}"))]);
    }

    // 20. summary
    let mut stats: Vec<(&'static str, i64)> = vec![];
    if p.author.is_some() {
        stats.push(("quoted", p.quotes_said));
    }
    stats.push(("added", p.quotes_added));
    stats.push(("comments", wrote));
    stats.push(("upvotes", p.votes_received.up));
    if let Some(d) = p.active_days {
        stats.push(("days active", d));
    }
    stats.push(("scrolled", scrolled));
    stats.push(("hours in app", p.time_spent.unwrap_or(0) / 3600));
    if let Some(s) = p.longest_streak.filter(|s| *s > 1) {
        stats.push(("day streak", s));
    }
    let mut b = vec![Avatars(vec![(r.user.avatar.clone(), name.clone())]), Kicker(format!("RECAP {}", r.year)), Title(name.clone()), Gap, Stats(stats), Gap];
    if let Some(t) = &p.top_said {
        b.extend([Kicker("Top quote".into()), Card(t.clone()), Gap]);
    } else if let Some(t) = &p.top_added {
        b.extend([Kicker("Top quote added".into()), Card(t.clone()), Gap]);
    }
    let mut hl: Vec<(&'static str, String)> = vec![];
    if let Some(x) = &p.co_author {
        hl.push(("Partner in crime", x.name.clone()));
    }
    if let Some(m) = &p.busiest_month {
        hl.push(("Busiest month", month_name(m.month).to_string()));
    }
    if let Some(x) = &p.favourite_author {
        hl.push(("Favourite author", x.name.clone()));
    }
    if let Some(x) = &c.most_quoted {
        hl.push(("The group quoted most", x.name.clone()));
    }
    if !hl.is_empty() {
        b.push(Highlights(hl));
        b.push(Gap);
    }
    b.push(Sub(format!("See you in {}", r.year + 1)));
    push(Kind::Summary, b);

    out
}

// ------------------------------------------------------------------ tests

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn q(id: i64, content: &str, up: i64, down: i64) -> Value {
        json!({"id":id,"content":content,"authors":[{"id":1,"name":"Alfa","user_id":5}],"date":"2026-03-07","upvotes":up,"downvotes":down,"comment_count":2})
    }
    fn full() -> Value {
        json!({
            "year": 2026,
            "user": {"id": 5, "username": "tester", "avatar_url": "/avatars/5.png"},
            "personal": {
                "author": {"id": 1, "name": "Alfa"},
                "quotes_said": 12, "said_by_month": [0,1,2,3,4,5,6,7,8,9,10,11],
                "busiest_month": {"month": 12, "count": 11},
                "top_said": q(1, "top", 9, 1), "first_said": q(2, "first", 1, 0),
                "co_author": {"id": 2, "name": "Beta", "count": 3, "avatar_url": "/a/2.png", "quotes": [q(3, "shared", 2, 0)]},
                "votes_received": {"up": 30, "down": 4}, "quotes_added": 8, "top_added": q(4, "added", 5, 0),
                "comments": 7, "replies": 3, "comment_likes": 2,
                "top_comment": {"content": "nice", "likes": 4},
                "votes_cast": {"up": 10, "down": 1},
                "favourite_author": {"id": 3, "name": "Gamma", "count": 6},
                "active_days": 40, "longest_streak": 9, "quotes_scrolled": 5000, "quotes_opened": 20, "quotes_shared": 2,
                "app_days": 10, "time_spent": 36000,
                "longest_day": {"day": "2026-05-02", "seconds": 5400},
                "most_read": {"phrase": q(5, "reread", 1, 0), "count": 6}
            },
            "community": {
                "quotes": 300, "by_month": [1,2,3,4,5,6,7,8,9,10,11,12], "quote_of_the_year": q(6, "qoty", 12, 2),
                "most_quoted": {"id": 1, "name": "Alfa", "count": 40}, "top_adder": {"id": 5, "username": "tester", "count": 50},
                "top_commenter": {"id": 6, "username": "chatty", "count": 99},
                "most_discussed": {"phrase": q(7, "talk", 1, 0), "count": 12},
                "authors": 20, "comments": 800, "votes": 4000, "new_members": 2,
                "quotes_scrolled": 90000, "time_spent": 720000,
                "most_read": {"phrase": q(8, "read", 1, 0), "count": 15},
                "most_shared": {"phrase": q(9, "shared!", 1, 0), "count": 1}
            }
        })
    }
    fn kinds(v: &Value, me: bool) -> Vec<Kind> {
        build_slides(&Recap::from_value(v), me).iter().map(|s| s.kind).collect()
    }

    #[test]
    fn index_picks_featured_then_newest() {
        let i = Index::from_value(&json!({"featured_year": 2025, "years": [2024, "2026", 2025, 2025]}));
        assert_eq!(i.years, vec![2026, 2025, 2024]);
        assert_eq!(i.default_year(), Some(2025));
        assert_eq!(Index::from_value(&json!({"years": [2023, 2024]})).default_year(), Some(2024));
        assert_eq!(Index::from_value(&json!({})).default_year(), None);
    }

    #[test]
    fn full_recap_builds_every_slide_in_the_apps_order() {
        use Kind::*;
        assert_eq!(
            kinds(&full(), true),
            vec![Intro, Quoted, First, TopSaid, Partner, Added, Votes, Favourite, Wrote, Scrolled, Revisited, Days, Time, Group, QuoteOfYear, HallOfFame, Talked, Read, Shared, Summary]
        );
    }

    #[test]
    fn empty_or_garbage_recap_still_has_intro_and_summary() {
        for v in [json!({}), json!(null), json!({"year": "2026", "personal": 5, "community": "x"})] {
            assert_eq!(kinds(&v, true), vec![Kind::Intro, Kind::Summary], "{v}");
        }
    }

    #[test]
    fn conditions_hide_slides() {
        // first == top → no "It all started with"; <3 quotes said → also none
        let mut v = full();
        v["personal"]["first_said"] = q(1, "top", 9, 1);
        assert!(!kinds(&v, true).contains(&Kind::First));
        let mut v = full();
        v["personal"]["quotes_said"] = json!(2);
        assert!(!kinds(&v, true).contains(&Kind::First));
        // no co-author, no top comment → falls back to most_discussed (absent here) → still "Wrote"
        let mut v = full();
        v["personal"]["co_author"] = json!(null);
        v["personal"]["top_comment"] = json!(null);
        let k = kinds(&v, true);
        assert!(!k.contains(&Kind::Partner) && k.contains(&Kind::Wrote));
        // best-of-them only when its points are positive and it is not the top quote
        let mut v = full();
        v["personal"]["top_added"] = q(1, "top", 9, 1); // same id as top_said
        let s = build_slides(&Recap::from_value(&v), true);
        let added = s.iter().find(|s| s.kind == Kind::Added).unwrap();
        assert!(!added.blocks.iter().any(|b| matches!(b, Block::Card(_))));
        // counts of 1 are not "kept coming back / everyone read"
        let mut v = full();
        v["personal"]["most_read"]["count"] = json!(1);
        v["community"]["most_read"]["count"] = json!(1);
        v["community"]["most_discussed"]["count"] = json!(1);
        let k = kinds(&v, true);
        assert!(!k.contains(&Kind::Revisited) && !k.contains(&Kind::Read) && !k.contains(&Kind::Talked));
        // most shared equal to most read is skipped
        let mut v = full();
        v["community"]["most_shared"]["phrase"] = q(8, "read", 1, 0);
        assert!(!kinds(&v, true).contains(&Kind::Shared));
        // the app only shows time when ≥ 1 minute
        let mut v = full();
        v["personal"]["time_spent"] = json!(59);
        assert!(!kinds(&v, true).contains(&Kind::Time));
    }

    #[test]
    fn wording_follows_whose_recap_it_is() {
        let r = Recap::from_value(&full());
        let text = |me| {
            build_slides(&r, me).iter().flat_map(|s| s.blocks.iter()).filter_map(|b| if let Block::Kicker(k) = b { Some(k.clone()) } else { None }).collect::<Vec<_>>().join("|")
        };
        assert!(text(true).contains("You got quoted") && text(true).contains("Your top quote"));
        assert!(text(false).contains("tester got quoted") && text(false).contains("tester's top quote"));
    }

    #[test]
    fn summary_grid_matches_the_app() {
        let s = build_slides(&Recap::from_value(&full()), true);
        let Some(Block::Stats(g)) = s.last().unwrap().blocks.iter().find(|b| matches!(b, Block::Stats(_))) else { panic!("no stats") };
        let labels: Vec<_> = g.iter().map(|(l, _)| *l).collect();
        assert_eq!(labels, ["quoted", "added", "comments", "upvotes", "days active", "scrolled", "hours in app", "day streak"]);
        assert_eq!(g[2].1, 10, "comments = comments + replies");
        assert_eq!(g[6].1, 10, "hours = 36000 s / 3600");
    }

    #[test]
    fn helpers_match_the_apps_formatting() {
        assert_eq!(pl(1, "quote", None), "1 quote");
        assert_eq!(pl(2, "reply", Some("replies")), "2 replies");
        assert_eq!(dur(30), "1 min");
        assert_eq!(dur(7 * 60), "7 min");
        assert_eq!(dur(2 * 3600), "2h");
        assert_eq!(dur(2 * 3600 + 5 * 60), "2h 5m");
        assert_eq!(metres(10), None);
        assert_eq!(metres(100).as_deref(), Some("≈ 15 metres of quotes"));
        assert_eq!(metres(20_000).as_deref(), Some("≈ 3.0 km of quotes"));
        assert_eq!(day_month("2026-03-07 10:00:00").as_deref(), Some("7 March"));
        assert_eq!(day_month("nonsense"), None);
        assert_eq!(month_name(12), "December");
        assert_eq!(month_name(0), "?");
    }

    #[test]
    fn parsing_is_lenient_and_sanitises_text() {
        let v = json!({"year": "2026", "user": {"username": "ev\u{1b}[31mil"}, "personal": {"quotes_said": "5", "said_by_month": [1,2,3], "time_spent": null}});
        let r = Recap::from_value(&v);
        assert_eq!((r.year, r.personal.quotes_said), (2026, 5));
        assert_eq!(r.personal.said_by_month, [0; 12], "wrong length → zeros, like the app");
        assert_eq!(r.personal.time_spent, None);
        assert!(!r.user.name.contains('\u{1b}'));
    }
}
