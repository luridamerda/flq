//! Profile page model: the section layout the app lets you customise, and the session list.
//! Section ids, defaults and the "locked" flag come from the app's JS (`B.kb` / `B.k7`).
use crate::model::{Quote, clean, int, text};
use serde_json::Value;

/// (id, title, locked = cannot be hidden, visible by default)
pub const SECTIONS: [(&str, &str, bool, bool); 7] = [
    ("recap", "Recap", false, true),
    ("pinned", "Pinned quote", false, true),
    ("stats", "Quotes and comments", true, true),
    ("per_year", "Quotes said per year", false, true),
    ("likes", "Likes received", false, false),
    ("quotes", "Quotes", false, false),
    ("quoted_with", "Often quoted with", false, false),
];
/// Tabs inside the "Quotes" section: (id, tab label, heading).
pub const QTABS: [(&str, &str, &str); 3] = [("top", "Top", "Top quotes"), ("recent", "Recent", "Recent quotes"), ("added", "Added", "Recently added")];

pub fn section_title(id: &str) -> &'static str {
    SECTIONS.iter().find(|s| s.0 == id).map(|s| s.1).unwrap_or("")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pub order: Vec<&'static str>,
    pub hidden: Vec<&'static str>,
    pub hidden_tabs: Vec<&'static str>,
}

fn ids(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
}

impl Layout {
    pub fn default_layout() -> Layout {
        Layout { order: SECTIONS.iter().map(|s| s.0).collect(), hidden: SECTIONS.iter().filter(|s| !s.3).map(|s| s.0).collect(), hidden_tabs: vec![] }
    }
    /// Mirrors the app's `Z8`: unknown ids are dropped, sections missing from `order` are appended
    /// (and hidden unless they are visible by default), locked sections are never hidden.
    pub fn from_value(v: &Value) -> Layout {
        if !v.is_object() {
            return Layout::default_layout();
        }
        let known = |id: &str| SECTIONS.iter().find(|s| s.0 == id).map(|s| s.0);
        let mut order: Vec<&'static str> = vec![];
        for id in ids(&v["order"]) {
            if let Some(k) = known(&id)
                && !order.contains(&k) {
                    order.push(k);
                }
        }
        let mut hidden: Vec<&'static str> = ids(&v["hidden"]).iter().filter_map(|i| known(i)).collect();
        for s in SECTIONS {
            if !order.contains(&s.0) {
                order.push(s.0);
                if !s.3 && !hidden.contains(&s.0) {
                    hidden.push(s.0);
                }
            }
        }
        hidden.retain(|h| !SECTIONS.iter().any(|s| s.0 == *h && s.2));
        let hidden_tabs = ids(&v["hidden_tabs"]).iter().filter_map(|t| QTABS.iter().find(|q| q.0 == t.as_str()).map(|q| q.0)).collect();
        Layout { order, hidden, hidden_tabs }
    }
    pub fn visible(&self) -> Vec<&'static str> {
        self.order.iter().copied().filter(|s| !self.hidden.contains(s)).collect()
    }
    /// Indices into `QTABS` that are shown (never empty: the app keeps at least one).
    pub fn tabs(&self) -> Vec<usize> {
        let t: Vec<usize> = (0..QTABS.len()).filter(|i| !self.hidden_tabs.contains(&QTABS[*i].0)).collect();
        if t.is_empty() { vec![0] } else { t }
    }
}

#[derive(Clone, Debug)]
pub struct Session {
    pub id: i64,
    pub app: String,
    pub device: String,
    pub version: Option<String>,
    pub ip: Option<String>,
    pub created: Option<String>,
    pub last_used: Option<String>,
    pub current: bool,
}
impl Session {
    pub fn list(v: &Value) -> Vec<Session> {
        let arr = v["data"].as_array().or_else(|| v.as_array());
        arr.map(|a| {
            a.iter()
                .map(|s| Session {
                    id: int(&s["id"]).unwrap_or(0),
                    app: text(&s["app"]).unwrap_or_default(),
                    device: text(&s["device"]).unwrap_or_else(|| "unknown device".into()),
                    version: text(&s["app_version"]),
                    ip: text(&s["ip"]),
                    created: text(&s["created_at"]),
                    last_used: text(&s["last_used_at"]),
                    current: s["current"].as_bool().unwrap_or(false) || int(&s["current"]) == Some(1),
                })
                .collect()
        })
        .unwrap_or_default()
    }
}

/// Notification categories: `{categories:{name:bool}, push_available}`; sorted by name.
pub fn prefs(v: &Value) -> (Vec<(String, bool)>, bool) {
    let mut items: Vec<(String, bool)> = v["categories"].as_object().map(|o| o.iter().map(|(k, x)| (clean(k), x.as_bool().unwrap_or(true))).collect()).unwrap_or_default();
    items.sort();
    (items, v["push_available"].as_bool().unwrap_or(false))
}

/// Days since 1970-01-01 for a civil date (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468
}
fn parse_day(s: &str) -> Option<i64> {
    let mut it = s.get(..10)?.split('-');
    Some(days_from_civil(it.next()?.parse().ok()?, it.next()?.parse().ok()?, it.next()?.parse().ok()?))
}
pub fn today() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64 / 86400).unwrap_or(0)
}
/// "today", "yesterday", "5 days ago", "3 months ago", "2 years ago".
pub fn ago(date: &str, today: i64) -> Option<String> {
    let n = today - parse_day(date)?;
    let pl = |n: i64, u: &str| format!("{n} {u}{} ago", if n == 1 { "" } else { "s" });
    Some(match n {
        i64::MIN..=0 => "today".into(),
        1 => "yesterday".into(),
        2..=29 => pl(n, "day"),
        30..=364 => pl(n / 30, "month"),
        _ => pl(n / 365, "year"),
    })
}
/// The Quotes-said tile's subtitle: "in 2024" / "2024 - 2026", then "last quoted …".
pub fn said_range(first: Option<&str>, last: Option<&str>, today: i64) -> Option<String> {
    let (f, l) = (first?.get(..4)?, last?.get(..4)?);
    let span = if f == l { format!("in {f}") } else { format!("{f} - {l}") };
    Some(format!("{span}\nlast quoted {}", ago(last?, today)?))
}

/// Sorts of the pin picker, as in the app: (label, description).
pub const PIN_SORTS: [(&str, &str); 3] = [("Top", "Best score first"), ("Newest", "Newest first"), ("Oldest", "Oldest first")];

/// Indices into `all` for the picker: the pinned quote is excluded, the query's words must all
/// appear in the text/context/authors, then sorted (Top = score, ties newest first).
pub fn pick_list(all: &[Quote], pinned: Option<i64>, query: &str, sort: usize) -> Vec<usize> {
    let terms: Vec<String> = query.to_lowercase().split_whitespace().map(String::from).collect();
    let mut v: Vec<usize> = (0..all.len())
        .filter(|&i| {
            let q = &all[i];
            if Some(q.id) == pinned {
                return false;
            }
            let hay = format!("{}\n{}\n{}", q.content, q.context.as_deref().unwrap_or(""), q.author_names()).to_lowercase();
            terms.iter().all(|t| hay.contains(t.as_str()))
        })
        .collect();
    let newest = |a: &usize, b: &usize| (all[*b].date.as_deref(), all[*b].id).cmp(&(all[*a].date.as_deref(), all[*a].id));
    match sort {
        0 => v.sort_by(|a, b| all[*b].score().cmp(&all[*a].score()).then_with(|| newest(a, b))),
        1 => v.sort_by(newest),
        _ => v.sort_by(|a, b| newest(b, a)),
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn layout_defaults_and_roundtrip() {
        let d = Layout::from_value(&Value::Null);
        assert_eq!(d.visible(), vec!["recap", "pinned", "stats", "per_year"]);
        assert_eq!(d.tabs(), vec![0, 1, 2]);
        let l = Layout::from_value(&json!({"order":["stats","quotes","bogus","pinned"],"hidden":["pinned","stats"],"hidden_tabs":["recent","nope"]}));
        // unknown dropped, missing appended (non-default ones hidden), locked `stats` stays visible
        assert_eq!(l.order, vec!["stats", "quotes", "pinned", "recap", "per_year", "likes", "quoted_with"]);
        assert_eq!(l.visible(), vec!["stats", "quotes", "recap", "per_year"].into_iter().filter(|x| l.order.contains(x)).collect::<Vec<_>>());
        assert!(l.hidden.contains(&"pinned") && !l.hidden.contains(&"stats"));
        assert_eq!(l.tabs(), vec![0, 2]);
        let all = Layout::from_value(&json!({"order":[],"hidden":[],"hidden_tabs":["top","recent","added"]}));
        assert_eq!(all.tabs(), vec![0], "at least one tab stays");
    }

    #[test]
    fn relative_dates_and_ranges() {
        let t = parse_day("2026-12-19").unwrap();
        assert_eq!(ago("2026-12-19", t).unwrap(), "today");
        assert_eq!(ago("2026-12-18", t).unwrap(), "yesterday");
        assert_eq!(ago("2026-12-09", t).unwrap(), "10 days ago");
        assert_eq!(ago("2026-09-01", t).unwrap(), "3 months ago");
        assert_eq!(ago("2024-01-13", t).unwrap(), "2 years ago");
        assert_eq!(said_range(Some("2024-01-13"), Some("2026-12-18"), t).unwrap(), "2024 - 2026\nlast quoted yesterday");
        assert_eq!(said_range(Some("2026-01-13"), Some("2026-12-18"), t).unwrap(), "in 2026\nlast quoted yesterday");
        assert!(said_range(None, Some("2026-12-18"), t).is_none());
    }

    #[test]
    fn pin_picker_filters_and_sorts() {
        let q = |id: i64, c: &str, up: i64, date: &str| Quote::from_value(&json!({"id":id,"content":c,"authors":[{"id":1,"name":"Ada"}],"date":date,"upvotes":up,"downvotes":0}));
        let all = vec![q(1, "red fox", 1, "2026-01-01"), q(2, "blue fox", 5, "2026-02-01"), q(3, "green frog", 5, "2026-03-01")];
        assert_eq!(pick_list(&all, None, "", 0), vec![2, 1, 0], "top: score, ties newest first");
        assert_eq!(pick_list(&all, None, "", 1), vec![2, 1, 0]);
        assert_eq!(pick_list(&all, None, "", 2), vec![0, 1, 2]);
        assert_eq!(pick_list(&all, Some(3), "", 0), vec![1, 0], "pinned one is not offered again");
        assert_eq!(pick_list(&all, None, "FOX ada", 0), vec![1, 0]);
        assert!(pick_list(&all, None, "zebra", 0).is_empty());
    }

    #[test]
    fn sessions_and_prefs_parse() {
        let s = Session::list(&json!({"data":[{"id":"7","app":"phrases","device":"Firefox","current":true,"ip":"1.2.3.4"},{"id":8}]}));
        assert_eq!(s.len(), 2);
        assert!(s[0].current && s[0].id == 7);
        assert_eq!(s[1].device, "unknown device");
        let (p, push) = prefs(&json!({"categories":{"recap":true,"comments":false},"push_available":true}));
        assert_eq!(p, vec![("comments".into(), false), ("recap".into(), true)]);
        assert!(push);
    }
}
