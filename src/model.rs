//! Lenient models: ids/counters may arrive as numbers or strings, fields may be null.
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub fn int(v: &Value) -> Option<i64> {
    match v {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Value::String(s) => s.trim().parse().ok(),
        Value::Bool(b) => Some(*b as i64),
        _ => None,
    }
}
pub const SITE: &str = "https://quotes.fiatlinux.it";

/// Strip control characters (terminal escape injection from user-generated text).
pub fn clean(s: &str) -> String {
    s.chars().filter(|c| !c.is_control() || *c == '\n' || *c == '\t').collect()
}
/// Relative avatar paths from the API become absolute URLs.
pub fn abs_url(v: &Value) -> Option<String> {
    let s = v.as_str().filter(|s| !s.is_empty())?;
    Some(if s.starts_with("http") { s.to_string() } else { format!("{SITE}{s}") })
}
pub fn text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) if !s.is_empty() => Some(clean(s)),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}
fn flag(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_i64().unwrap_or(0) != 0,
        Value::String(s) => matches!(s.as_str(), "1" | "true" | "yes"),
        _ => false,
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AuthorRef {
    pub id: i64,
    pub name: String,
    pub user_id: Option<i64>,
    pub avatar_url: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Quote {
    pub id: i64,
    pub content: String,
    pub authors: Vec<AuthorRef>,
    pub date: Option<String>,
    pub category: Option<String>,
    pub context: Option<String>,
    pub creator: Option<String>,
    pub up: i64,
    pub down: i64,
    pub my_vote: i64,
    pub comments: i64,
    pub can_edit: bool,
    pub hidden: bool,
}

impl Quote {
    pub fn from_value(v: &Value) -> Quote {
        let mut authors: Vec<AuthorRef> = v["authors"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|x| AuthorRef {
                        id: int(&x["id"]).unwrap_or(0),
                        name: text(&x["name"]).unwrap_or_default(),
                        user_id: int(&x["user_id"]),
                        avatar_url: abs_url(&x["avatar_url"]),
                    })
                    .collect()
            })
            .unwrap_or_default();
        if authors.is_empty()
            && let Some(n) = v["author"].as_str() {
                authors.push(AuthorRef { id: 0, name: clean(n), user_id: None, avatar_url: None });
            }
        // Both APIs: app returns `creator_username`, v1 wraps it in `added_by: {username}`.
        let creator = text(&v["creator_username"])
            .or_else(|| text(&v["creatorUsername"]))
            .or_else(|| text(&v["added_by"]["username"]));
        Quote {
            id: int(&v["id"]).unwrap_or(0),
            content: clean(v["content"].as_str().unwrap_or("")),
            authors,
            date: text(&v["date"]),
            category: text(&v["category"]),
            context: text(&v["context"]),
            creator,
            up: int(&v["upvotes"]).unwrap_or(0),
            down: int(&v["downvotes"]).unwrap_or(0),
            my_vote: int(&v["my_vote"]).unwrap_or(0),
            comments: int(&v["comment_count"]).unwrap_or(0),
            // v1 has a single `mine` bit instead of the app's `can_edit` + `hidden_at`.
            can_edit: flag(&v["can_edit"]) || flag(&v["mine"]),
            hidden: !v["hidden_at"].is_null(),
        }
    }
    pub fn author_names(&self) -> String {
        self.authors.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(" & ")
    }
    pub fn haystack(&self) -> String {
        let mut s = String::with_capacity(self.content.len() + 64);
        s.push_str(&self.content);
        s.push('\n');
        s.push_str(&self.author_names());
        if let Some(c) = &self.context {
            s.push('\n');
            s.push_str(c);
        }
        if let Some(d) = &self.date {
            s.push('\n');
            s.push_str(d);
        }
        s.to_lowercase()
    }
    pub fn score(&self) -> i64 {
        self.up - self.down
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Author {
    pub id: i64,
    pub name: String,
    pub bio: Option<String>,
    pub phrase_count: i64,
    pub aliases: Vec<String>,
    pub username: Option<String>,
}
impl Author {
    pub fn from_value(v: &Value) -> Author {
        Author {
            id: int(&v["id"]).unwrap_or(0),
            name: text(&v["name"]).unwrap_or_default(),
            bio: text(&v["bio"]),
            // v1 names it `quote_count`; the app returns `phrase_count`.
            phrase_count: int(&v["phrase_count"]).or_else(|| int(&v["quote_count"])).unwrap_or(0),
            aliases: v["aliases"]
                .as_array()
                .map(|a| a.iter().filter_map(text).collect())
                .unwrap_or_default(),
            username: text(&v["username"]),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Comment {
    pub id: i64,
    pub parent_id: Option<i64>,
    pub username: String,
    pub avatar_url: Option<String>,
    pub content: String,
    pub created_at: Option<String>,
    pub can_edit: bool,
    pub can_delete: bool,
    pub up: i64,
    pub down: i64,
    pub my_vote: i64,
}
impl Comment {
    pub fn from_value(v: &Value) -> Comment {
        Comment {
            id: int(&v["id"]).unwrap_or(0),
            parent_id: int(&v["parent_id"]),
            username: text(&v["username"]).unwrap_or_default(),
            avatar_url: abs_url(&v["avatar_url"]),
            content: clean(v["content"].as_str().unwrap_or("")),
            created_at: text(&v["created_at"]),
            // v1 collapses the two into `mine`; the app keeps them separate.
            can_edit: flag(&v["can_edit"]) || flag(&v["mine"]),
            can_delete: flag(&v["can_delete"]) || flag(&v["mine"]),
            up: int(&v["upvotes"]).unwrap_or(0),
            down: int(&v["downvotes"]).unwrap_or(0),
            my_vote: int(&v["my_vote"]).unwrap_or(0),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Notif {
    pub id: i64,
    pub kind: String,
    pub title: String,
    pub body: String,
    pub read: bool,
    pub created_at: Option<String>,
    pub actor: Option<String>,
    pub actor_avatar: Option<String>,
    pub phrase_id: Option<i64>,
}
impl Notif {
    pub fn from_value(v: &Value) -> Notif {
        Notif {
            id: int(&v["id"]).unwrap_or(0),
            kind: text(&v["kind"]).unwrap_or_default(),
            title: text(&v["title"]).unwrap_or_default(),
            body: text(&v["body"]).unwrap_or_default(),
            read: v["read"].as_bool().unwrap_or(false),
            created_at: text(&v["created_at"]),
            actor: text(&v["actor"]["username"]),
            actor_avatar: abs_url(&v["actor"]["avatar_url"]),
            phrase_id: int(&v["data"]["phrase_id"]),
        }
    }
}

/// Unwrap `{data: [...]}` or a bare array.
pub fn list_of(v: &Value) -> Vec<Value> {
    match v {
        Value::Array(a) => a.clone(),
        Value::Object(_) => v["data"]
            .as_array()
            .or_else(|| v["items"].as_array())
            .cloned()
            .unwrap_or_default(),
        _ => vec![],
    }
}

/// Today's date (UTC) as YYYY-MM-DD, without a date crate.
pub fn today() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let z = secs.div_euclid(86400) + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn lenient_quote() {
        let q = Quote::from_value(&json!({"id":"7","content":"x","author":"A","upvotes":"3","can_edit":1,"hidden_at":null,"comment_count":2}));
        assert_eq!((q.id, q.up, q.comments, q.can_edit, q.hidden), (7, 3, 2, true, false));
        assert_eq!(q.author_names(), "A");
    }
    #[test]
    fn v1_shape_quote_maps_mine_and_added_by() {
        let q = Quote::from_value(&json!({
            "id":3,"content":"hi\u{1b}[31m","context":null,"date":"2026-01-02",
            "upvotes":4,"downvotes":1,"my_vote":-1,"comment_count":2,"mine":true,
            "added_by":{"id":9,"username":"ada"},
            "authors":[{"id":1,"name":"Bob","avatar_url":"/a/1.png"}]
        }));
        assert_eq!((q.id, q.up, q.down, q.my_vote, q.comments, q.can_edit), (3, 4, 1, -1, 2, true));
        assert_eq!(q.creator.as_deref(), Some("ada"));
        assert!(!q.content.contains('\u{1b}'));
        assert_eq!(q.authors[0].avatar_url.as_deref(), Some("https://quotes.fiatlinux.it/a/1.png"));
    }
    #[test]
    fn v1_shape_comment_maps_mine_to_both_can_edit_and_can_delete() {
        let c = Comment::from_value(&json!({"id":1,"username":"a","content":"x","mine":true}));
        assert!(c.can_edit && c.can_delete);
    }
    #[test]
    fn v1_shape_author_maps_quote_count() {
        let a = Author::from_value(&json!({"id":1,"name":"Bob","quote_count":42}));
        assert_eq!(a.phrase_count, 42);
    }
    #[test]
    fn list_shapes() {
        assert_eq!(list_of(&json!([1, 2])).len(), 2);
        assert_eq!(list_of(&json!({"data":[1]})).len(), 1);
        assert_eq!(list_of(&json!({"items":[1,2,3]})).len(), 3);
    }
    #[test]
    fn date_is_sane() {
        let t = today();
        assert_eq!(t.len(), 10);
        assert!(t.starts_with("20"));
    }
}
