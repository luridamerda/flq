use crate::api::Client;
use crate::model::*;
use anyhow::{Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
use serde::Serialize;
use serde_json::Value;
use std::io::{IsTerminal, Read, Write};

#[derive(Parser)]
#[command(name = "flq", version, about = "Fast TUI/CLI client for quotes.fiatlinux.it")]
pub struct Cli {
    /// Output JSON instead of text (for scripting)
    #[arg(long, global = true)]
    pub json: bool,
    /// Replay the welcome tour when the TUI starts
    #[arg(long)]
    pub tour: bool,
    #[command(subcommand)]
    pub cmd: Option<Cmd>,
}

#[derive(Clone, ValueEnum)]
pub enum VoteDir {
    Up,
    Down,
    Clear,
}
impl VoteDir {
    fn value(&self) -> i64 {
        match self {
            VoteDir::Up => 1,
            VoteDir::Down => -1,
            VoteDir::Clear => 0,
        }
    }
}

#[derive(Subcommand)]
pub enum Cmd {
    /// Launch the TUI (default)
    Tui,
    /// Print a quote like fastfetch (instant: uses a local queue, refilled in the background)
    Card(crate::card::CardArgs),
    /// Profile picture: set / rm / show
    #[command(subcommand)]
    Avatar(AvatarCmd),
    /// Sign in (app mode) — username + password through the Flutter app's /auth/login, same
    /// `X-Client-*` headers the APK sends. Password read from a prompt, or stdin with
    /// --password-stdin. Unlocks recap, notifications, mutes, sessions, and destructive ops.
    Login {
        user: String,
        #[arg(long)]
        password_stdin: bool,
    },
    /// Save a developer API key (dev mode) — app: Settings → Developer. The key is read from a
    /// prompt, or stdin with `--stdin`. Dev mode only exposes /api/v1 (no recap or notifications).
    Key {
        #[arg(long)]
        stdin: bool,
    },
    /// Create an account with an invite code
    Register { username: String, email: String, invite_code: String },
    Logout,
    Whoami,
    ChangePassword,
    Health,
    /// Random quote
    Random,
    /// Quote of the day (same for everyone)
    Daily {
        /// YYYY-MM-DD; default today (UTC)
        #[arg(long)]
        date: Option<String>,
    },
    /// Show one quote
    Get { id: i64 },
    /// List quotes (newest first)
    List {
        #[arg(short, long, default_value_t = 20)]
        limit: usize,
        #[arg(long, default_value_t = 0)]
        offset: usize,
        /// Only quotes by this author (name)
        #[arg(short, long)]
        author: Option<String>,
    },
    /// Search all quotes (content, author, context, date)
    Search {
        query: Vec<String>,
        #[arg(short, long, default_value_t = 20)]
        limit: usize,
    },
    /// Add a quote
    Add {
        content: String,
        #[arg(short, long, required = true)]
        author: Vec<String>,
        #[arg(short, long)]
        date: Option<String>,
        #[arg(short, long)]
        context: Option<String>,
    },
    /// Edit a quote (fields not given are kept)
    Edit {
        id: i64,
        #[arg(long)]
        content: Option<String>,
        #[arg(short, long)]
        author: Vec<String>,
        #[arg(short, long)]
        date: Option<String>,
        #[arg(short, long)]
        context: Option<String>,
    },
    Rm { id: i64 },
    Hide {
        id: i64,
        #[arg(long)]
        unhide: bool,
    },
    Vote { id: i64, dir: VoteDir },
    /// Show comments of a quote
    Comments { id: i64 },
    #[command(subcommand)]
    Comment(CommentCmd),
    Authors,
    /// Rename an author (by id)
    AuthorRename { id: i64, name: String },
    /// Delete an author (by id)
    AuthorRm { id: i64 },
    /// List users
    Users,
    /// Pin a quote to your profile
    Pin {
        quote_id: Option<i64>,
        /// Remove the pinned quote instead
        #[arg(long, conflicts_with = "quote_id")]
        unpin: bool,
    },
    /// Your active sessions
    Sessions,
    /// Profile of a user id (default: you)
    Profile { id: Option<i64> },
    Notifications {
        #[arg(short, long, default_value_t = 20)]
        limit: usize,
        /// Mark all as read
        #[arg(long)]
        read: bool,
    },
    Recap { year: Option<i32> },
    /// List muted authors, or mute/unmute one by author id
    Mutes {
        author_id: Option<i64>,
        #[arg(long)]
        unmute: bool,
    },
    /// Send raw usage numbers (scrolled, seconds)
    Usage {
        #[arg(long, default_value_t = 0)]
        scrolled: u32,
        #[arg(long, default_value_t = 0)]
        seconds: u64,
    },
}

#[derive(Subcommand)]
pub enum AvatarCmd {
    /// Upload a picture (png/jpeg/webp/gif; resized to ≤512px unless --raw)
    Set {
        file: String,
        /// Upload png/jpeg bytes untouched
        #[arg(long)]
        raw: bool,
    },
    /// Remove your picture
    Rm,
    /// Show your current picture in the terminal
    Show {
        /// Width in cells (height = width/2)
        #[arg(short, long, default_value_t = 32)]
        width: u32,
    },
}

#[derive(Subcommand)]
pub enum CommentCmd {
    Add {
        quote_id: i64,
        text: String,
        #[arg(long)]
        reply_to: Option<i64>,
    },
    Edit { id: i64, text: String },
    Rm { id: i64 },
    Vote { id: i64, dir: VoteDir },
}

fn out<T: Serialize>(json: bool, v: &T, text: impl FnOnce() -> String) {
    if json {
        println!("{}", serde_json::to_string_pretty(v).unwrap());
    } else {
        println!("{}", text());
    }
}

pub fn fmt_quote(q: &Quote) -> String {
    let mut s = format!("#{}  {}\n  “{}”", q.id, q.date.as_deref().unwrap_or("?"), q.content);
    s.push_str(&format!("\n  — {}", q.author_names()));
    if let Some(c) = &q.context {
        s.push_str(&format!("  ({c})"));
    }
    s.push_str(&format!(
        "\n  ▲{} ▼{}  💬{}{}{}",
        q.up,
        q.down,
        q.comments,
        match q.my_vote {
            1 => "  [you: up]",
            -1 => "  [you: down]",
            _ => "",
        },
        if q.hidden { "  [hidden]" } else { "" }
    ));
    s
}
fn fmt_quotes(qs: &[Quote]) -> String {
    qs.iter().map(fmt_quote).collect::<Vec<_>>().join("\n\n")
}
fn fmt_comment(c: &Comment) -> String {
    format!(
        "{}[{}] {} ({}): {}  ▲{} ▼{}",
        if c.parent_id.is_some() { "    ↳ " } else { "" },
        c.id,
        c.username,
        c.created_at.as_deref().unwrap_or(""),
        c.content,
        c.up,
        c.down
    )
}

fn warn_locked(total_all: Option<usize>) {
    if let Some(t) = total_all {
        eprintln!("note: not logged in — only a preview is visible ({t} quotes total). Run `flq login <user>`.");
    }
}

fn read_password(prompt: &str, stdin: bool) -> Result<String> {
    if stdin || !std::io::stdin().is_terminal() {
        let mut s = String::new();
        std::io::stdin().read_to_string(&mut s)?;
        return Ok(s.trim_end_matches(['\n', '\r']).to_string());
    }
    Ok(rpassword::prompt_password(prompt)?)
}

fn pretty(v: &Value) -> String {
    serde_json::to_string_pretty(v).unwrap_or_default()
}

pub async fn run(c: Client, cmd: Cmd, json: bool) -> Result<()> {
    match cmd {
        Cmd::Tui | Cmd::Card(_) => unreachable!(),
        Cmd::Avatar(sub) => match sub {
            AvatarCmd::Set { file, raw } => {
                let path = crate::util::expand_tilde(&file);
                let bytes = std::fs::read(&path).map_err(|e| anyhow::anyhow!("cannot read {}: {e}", path.display()))?;
                let p = crate::img::prepare_avatar(&bytes, raw)?;
                eprintln!("uploading {}×{} {} ({} KB → {} KB)…", p.width, p.height, p.mime, p.orig_len / 1024, p.bytes.len() / 1024);
                let v = c.upload_avatar(p.bytes, &p.filename, p.mime).await?;
                let url = abs_url(&v["avatar_url"]);
                out(json, &v, || format!("avatar updated{}", url.map(|u| format!(": {u}")).unwrap_or_default()));
            }
            AvatarCmd::Rm => {
                c.delete_avatar().await?;
                println!("avatar removed");
            }
            AvatarCmd::Show { width } => {
                let me = c.me().await?;
                let Some(url) = abs_url(&me["avatar_url"]) else { bail!("you have no avatar — `flq avatar set <file>`") };
                let b = c.fetch_bytes(&url, 10 << 20).await?;
                let im = image::load_from_memory(&b)?;
                crate::card::print_image(&im, width, (width / 2).max(1), c.config());
            }
        },
        Cmd::Login { user, password_stdin } => {
            let pw = read_password("Password: ", password_stdin)?;
            c.login(&user, &pw).await?;
            println!("signed in as {user} (app mode) — recap, notifications, mutes and sessions are available");
        }
        Cmd::Key { stdin } => {
            // Dev mode: paste the developer key. Validated via GET /api/v1/me.
            let key = read_password("Developer API key: ", stdin)?;
            let v = c.login_with_key(&key).await?;
            let who = v["user"]["username"].as_str().or(v["username"].as_str()).unwrap_or("?");
            println!("key saved — using the developer API as {who} (dev mode)");
        }
        Cmd::Register { username, email, invite_code } => {
            let pw = read_password("New password: ", false)?;
            c.register(&username, &email, &pw, &invite_code).await?;
            println!("account created, logged in");
        }
        Cmd::Logout => {
            c.logout();
            println!("logged out");
        }
        Cmd::Whoami => {
            let v = c.me().await?;
            let mode = c.mode();
            out(json, &v, || {
                let who = v["user"]["username"].as_str().or(v["username"].as_str()).unwrap_or("?");
                let id = v["user"]["id"].as_i64().or_else(|| v["id"].as_i64()).unwrap_or(0);
                let extra = if mode == crate::config::Mode::Dev {
                    let scopes: Vec<&str> = v["key"]["scopes"].as_array().map(|a| a.iter().filter_map(|s| s.as_str()).collect()).unwrap_or_default();
                    let name = v["key"]["name"].as_str().unwrap_or("?");
                    let exp = v["key"]["expires_at"].as_str().unwrap_or("never");
                    format!("\nkey: {name} · scopes: {} · expires: {exp}", if scopes.is_empty() { "-".to_string() } else { scopes.join(", ") })
                } else {
                    String::new()
                };
                format!("{who} (id {id}) — mode = {mode:?}{extra}")
            });
        }
        Cmd::ChangePassword => {
            let old = read_password("Current password: ", false)?;
            let new = read_password("New password: ", false)?;
            c.change_password(&old, &new).await?;
            println!("password changed");
        }
        Cmd::Health => {
            let v = c.health().await?;
            out(json, &v, || pretty(&v));
        }
        Cmd::Random => {
            let q = c.random(&[]).await?;
            out(json, &q, || fmt_quote(&q));
        }
        Cmd::Daily { date } => {
            let q = c.daily(date.as_deref()).await?;
            out(json, &q, || fmt_quote(&q));
        }
        Cmd::Get { id } => {
            let q = c.quote(id).await?;
            out(json, &q, || fmt_quote(&q));
        }
        Cmd::List { limit, offset, author } => {
            let aid = match author {
                Some(name) => {
                    let n = name.to_lowercase();
                    let a = c.authors().await?;
                    match a.iter().find(|a| a.name.to_lowercase() == n || a.aliases.iter().any(|x| x.to_lowercase() == n)) {
                        Some(a) => Some(a.id),
                        None => bail!("no such author: {name}"),
                    }
                }
                None => None,
            };
            let (mut qs, _, locked) = c.page(limit.min(500), offset, aid).await?;
            qs.truncate(limit);
            warn_locked(locked);
            out(json, &qs, || fmt_quotes(&qs));
        }
        Cmd::Search { query, limit } => {
            let terms: Vec<String> = query.iter().flat_map(|q| q.split_whitespace()).map(|t| t.to_lowercase()).collect();
            let mut hits = vec![];
            let (_, locked) = c.all_quotes(None, |p| {
                for q in p {
                    let h = q.haystack();
                    if terms.iter().all(|t| h.contains(t.as_str())) {
                        hits.push(q);
                    }
                }
            })
            .await?;
            warn_locked(locked);
            hits.sort_by(|a, b| b.date.cmp(&a.date).then(b.id.cmp(&a.id)));
            let n = hits.len();
            hits.truncate(limit);
            out(json, &hits, || format!("{}\n\n{} match(es), showing {}", fmt_quotes(&hits), n, hits.len()));
        }
        Cmd::Add { content, author, date, context } => {
            let d = date.unwrap_or_else(today);
            let v = c.add_quote(&content, &author, &d, context.as_deref()).await?;
            out(json, &v, || format!("added: {}", pretty(&v)));
        }
        Cmd::Edit { id, content, author, date, context } => {
            let cur = c.quote(id).await?;
            let authors: Vec<String> = if author.is_empty() {
                cur.authors.iter().map(|a| a.name.clone()).collect()
            } else {
                author
            };
            let body = serde_json::json!({
                "content": content.unwrap_or(cur.content),
                "authors": authors,
                "date": date.or(cur.date).unwrap_or_else(today),
                "context": context.or(cur.context),
            });
            let v = c.update_quote(id, body).await?;
            out(json, &v, || format!("updated #{id}"));
        }
        Cmd::Rm { id } => {
            c.delete_quote(id).await?;
            println!("deleted #{id}");
        }
        Cmd::Hide { id, unhide } => {
            c.hide_quote(id, !unhide).await?;
            println!("{} #{id}", if unhide { "unhidden" } else { "hidden" });
        }
        Cmd::Vote { id, dir } => {
            let (u, d, m) = c.vote_quote(id, dir.value()).await?;
            out(json, &serde_json::json!({"upvotes":u,"downvotes":d,"my_vote":m}), || {
                format!("#{id}: ▲{u} ▼{d} (you: {m})")
            });
        }
        Cmd::Comments { id } => {
            let cs = c.comments(id).await?;
            out(json, &cs, || cs.iter().map(fmt_comment).collect::<Vec<_>>().join("\n"));
        }
        Cmd::Comment(sub) => match sub {
            CommentCmd::Add { quote_id, text, reply_to } => {
                let cm = c.add_comment(quote_id, &text, reply_to).await?;
                out(json, &cm, || fmt_comment(&cm));
            }
            CommentCmd::Edit { id, text } => {
                let cm = c.edit_comment(id, &text).await?;
                out(json, &cm, || fmt_comment(&cm));
            }
            CommentCmd::Rm { id } => {
                c.delete_comment(id).await?;
                println!("deleted comment {id}");
            }
            CommentCmd::Vote { id, dir } => {
                let (u, d, m) = c.vote_comment(id, dir.value()).await?;
                println!("comment {id}: ▲{u} ▼{d} (you: {m})");
            }
        },
        Cmd::Authors => {
            let a = c.authors().await?;
            out(json, &a, || {
                a.iter().map(|a| format!("{:>5}  {:<28} {:>4} quotes{}", a.id, a.name, a.phrase_count,
                    a.username.as_ref().map(|u| format!("  @{u}")).unwrap_or_default())).collect::<Vec<_>>().join("\n")
            });
        }
        Cmd::AuthorRename { id, name } => {
            c.rename_author(id, &name).await?;
            println!("renamed author {id}");
        }
        Cmd::AuthorRm { id } => {
            c.delete_author(id).await?;
            println!("deleted author {id}");
        }
        Cmd::Users => println!("{}", pretty(&Value::Array(c.users().await?))),
        Cmd::Pin { quote_id, unpin } => match (quote_id, unpin) {
            (Some(id), _) => {
                c.pin(Some(id)).await?;
                println!("pinned #{id}");
            }
            (None, true) => {
                c.pin(None).await?;
                println!("unpinned");
            }
            _ => anyhow::bail!("give a quote id to pin, or --unpin"),
        },
        Cmd::Sessions => println!("{}", pretty(&c.sessions().await?)),
        Cmd::Profile { id } => {
            let id = match id {
                Some(i) => i,
                None => int(&c.me().await?["id"]).unwrap_or(0),
            };
            let v = c.profile(id).await?;
            println!("{}", pretty(&v));
        }
        Cmd::Notifications { limit, read } => {
            let (ns, unread) = c.notifications(limit, None).await?;
            if read {
                c.mark_read(None).await?;
            }
            out(json, &ns, || {
                let mut s = format!("{unread} unread\n");
                for n in &ns {
                    s.push_str(&format!("{} {} — {}\n", if n.read { " " } else { "●" }, n.title, n.body));
                }
                s
            });
        }
        Cmd::Recap { year } => {
            let v = c.recap(year, None).await?;
            println!("{}", pretty(&v));
        }
        Cmd::Mutes { author_id, unmute } => match author_id {
            Some(a) => {
                c.set_mute(a, !unmute).await?;
                println!("author {a} {}", if unmute { "unmuted" } else { "muted" });
            }
            None => {
                let m = c.mutes().await?;
                println!("{}", pretty(&Value::Array(m)));
            }
        },
        Cmd::Usage { scrolled, seconds } => {
            c.usage(scrolled, &[], &[], seconds).await?;
            println!("ok");
        }
    }
    std::io::stdout().flush().ok();
    Ok(())
}
