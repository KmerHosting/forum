//! `kmerhosting-forum import-sqlite <export.json> [--dry-run] [--language fr] [--map old=new:kind]`:
//! brings the topics of the previous forum, with their numbers, dates and authors. The file comes
//! from scripts/export-sqlite.sh. The database accepts an import only while the setting
//! `import_open` is true, and closes it at the end. Running it again adds nothing twice.

use std::collections::{BTreeMap, HashMap};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use serde::Deserialize;
use time::macros::format_description;
use time::{OffsetDateTime, PrimitiveDateTime};

use crate::config::Config;
use crate::content;
use crate::db::{Db, Tx};
use crate::error::{ApiError, Error};

#[derive(Deserialize)]
struct Export {
    version: u32,
    categories: Vec<OldCategory>,
    authors: Vec<OldAuthor>,
    topics: Vec<OldTopic>,
    replies: Vec<OldReply>,
}

#[derive(Deserialize)]
struct OldCategory {
    id: i64,
    slug: String,
}

#[derive(Deserialize)]
struct OldAuthor {
    id: i64,
    name: String,
    email: String,
    created_at: String,
}

#[derive(Deserialize)]
struct OldTopic {
    id: i64,
    category_id: i64,
    title: String,
    body: String,
    author_id: Option<i64>,
    author_name: String,
    status: String,
    is_pinned: i64,
    is_locked: i64,
    views: i64,
    created_at: String,
    updated_at: String,
}

#[derive(Deserialize)]
struct OldReply {
    topic_id: i64,
    body: String,
    author_id: Option<i64>,
    author_name: String,
    is_deleted: i64,
    edited_at: Option<String>,
    created_at: String,
}

/// Old category: (new category, kind of its topics).
type Places = BTreeMap<String, (String, String)>;

struct Options {
    file: String,
    dry_run: bool,
    language: String,
    places: Places,
}

fn wrong(message: impl Into<String>) -> Error {
    Error::Config(message.into())
}

impl Options {
    fn read(arguments: &[String]) -> Result<Self, Error> {
        let place = |category: &str, kind: &str| (category.to_string(), kind.to_string());
        let mut options = Self {
            file: String::new(),
            dry_run: false,
            language: "fr".into(),
            places: Places::from([
                ("annonces".into(), place("announcements", "announcement")),
                ("entraide".into(), place("off-topic", "discussion")),
                ("hebergement".into(), place("shared-hosting", "question")),
            ]),
        };
        let mut rest = arguments.iter();
        while let Some(argument) = rest.next() {
            let mut value = || {
                rest.next()
                    .cloned()
                    .ok_or_else(|| wrong(format!("{argument} needs a value")))
            };
            match argument.as_str() {
                "--dry-run" => options.dry_run = true,
                "--language" => {
                    options.language = crate::locale::normalize(&value()?)
                        .ok_or_else(|| wrong("--language: unknown language"))?
                        .into();
                }
                "--map" => {
                    let text = value()?;
                    let (old, new, kind) = text
                        .split_once('=')
                        .and_then(|(old, new)| {
                            new.split_once(':').map(|(new, kind)| (old, new, kind))
                        })
                        .ok_or_else(|| wrong("--map: write old=new:kind"))?;
                    options.places.insert(old.into(), place(new, kind));
                }
                flag if flag.starts_with('-') => {
                    return Err(wrong(format!("unknown option {flag}")));
                }
                file if options.file.is_empty() => options.file = file.into(),
                _ => return Err(wrong("one file only")),
            }
        }
        if options.file.is_empty() {
            return Err(wrong(
                "usage: import-sqlite <export.json> [--dry-run] [--language fr] [--map old=new:kind]",
            ));
        }
        Ok(options)
    }
}

/// `2026-10-01 12:30:00`, always UTC in the previous forum.
fn date(text: &str) -> Result<OffsetDateTime, Error> {
    let plain = text.trim().replace('T', " ");
    let plain = plain.get(..19).unwrap_or(&plain);
    PrimitiveDateTime::parse(
        plain,
        format_description!("[year]-[month]-[day] [hour]:[minute]:[second]"),
    )
    .map(PrimitiveDateTime::assume_utc)
    .map_err(|_| wrong(format!("not a date: {text}")))
}

/// The new forum asks for 5 characters.
fn title(topic: &OldTopic) -> String {
    let title = content::text::clean_line(&topic.title);
    let title: String = title.chars().take(160).collect();
    if title.chars().count() < 5 {
        format!("{title} (#{})", topic.id)
    } else {
        title
    }
}

struct Author {
    name: String,
    email: Option<String>,
    created: OffsetDateTime,
}

/// The author of a text: an account of the previous forum, or only a name.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Key {
    Account(i64),
    Name(String),
}

struct Plan {
    export: Export,
    authors: BTreeMap<Key, Author>,
    /// Old category number: its place.
    places: HashMap<i64, (String, String)>,
}

impl Plan {
    fn key(&self, id: Option<i64>, name: &str) -> Key {
        match id.map(Key::Account) {
            Some(key) if self.authors.contains_key(&key) => key,
            _ => Key::Name(name.trim().to_lowercase()),
        }
    }

    fn make(export: Export, places: &Places) -> Result<Self, Error> {
        if export.version != 1 {
            return Err(wrong("this file is not an export of the previous forum"));
        }
        let mut plan = Self {
            authors: BTreeMap::new(),
            places: HashMap::new(),
            export,
        };
        for category in &plan.export.categories {
            if let Some(place) = places.get(&category.slug) {
                plan.places.insert(category.id, place.clone());
            } else if plan
                .export
                .topics
                .iter()
                .any(|t| t.category_id == category.id)
            {
                return Err(wrong(format!(
                    "no place for the category {0}: add --map {0}=new:kind",
                    category.slug
                )));
            }
        }
        for author in &plan.export.authors {
            plan.authors.insert(
                Key::Account(author.id),
                Author {
                    name: author.name.clone(),
                    email: Some(author.email.clone()),
                    created: date(&author.created_at)?,
                },
            );
        }
        // Names without an account: known since their first text.
        let texts: Vec<(Option<i64>, String, OffsetDateTime)> = plan
            .export
            .topics
            .iter()
            .map(|t| (t.author_id, &t.author_name, &t.created_at))
            .chain(
                plan.export
                    .replies
                    .iter()
                    .map(|r| (r.author_id, &r.author_name, &r.created_at)),
            )
            .map(|(id, name, created)| Ok((id, name.clone(), date(created)?)))
            .collect::<Result<_, Error>>()?;
        for (id, name, created) in texts {
            let key = plan.key(id, &name);
            plan.authors
                .entry(key)
                .and_modify(|author| {
                    if author.email.is_none() {
                        author.created = author.created.min(created);
                    }
                })
                .or_insert(Author {
                    name,
                    email: None,
                    created,
                });
        }
        // Everything that can be wrong is found before anything is written.
        for topic in &plan.export.topics {
            date(&topic.updated_at)?;
            if !plan.places.contains_key(&topic.category_id) {
                return Err(wrong(format!("topic {}: unknown category", topic.id)));
            }
        }
        for reply in &plan.export.replies {
            reply.edited_at.as_deref().map(date).transpose()?;
        }
        Ok(plan)
    }
}

/// What an import wrote.
#[derive(Debug, Default, PartialEq)]
pub struct Done {
    pub authors: usize,
    pub topics: usize,
    pub replies: usize,
}

fn refused(error: ApiError) -> Error {
    match error.code {
        "not_allowed" => {
            wrong("the import is closed: set forum.settings import_open to true first")
        }
        "conflict" => {
            wrong("another topic already has one of these numbers: import before the forum opens")
        }
        "not_found" => wrong("a category of the new forum is missing: see --map"),
        code => wrong(format!("the database refused the import ({code})")),
    }
}

async fn write(tx: &mut Tx, plan: &Plan, language: &str) -> Result<Done, ApiError> {
    let bad = |_| ApiError::bad_request("invalid");
    let mut done = Done::default();
    let mut members: HashMap<Key, i64> = HashMap::new();
    for (key, author) in &plan.authors {
        let member: i64 = sqlx::query_scalar("select forum.server_import_author($1, $2, $3)")
            .bind(&author.name)
            .bind(&author.email)
            .bind(author.created)
            .fetch_one(&mut **tx)
            .await?;
        members.insert(key.clone(), member);
    }
    done.authors = members.len();
    let member = |id: Option<i64>, name: &str| members[&plan.key(id, name)];
    for topic in &plan.export.topics {
        let (category, kind) = &plan.places[&topic.category_id];
        let (markdown, html) = content::render_plain(&topic.body);
        let title = title(topic);
        let new: bool = sqlx::query_scalar(
            "select forum.server_import_topic($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14)",
        )
        .bind(topic.id)
        .bind(category)
        .bind(kind)
        .bind(member(topic.author_id, &topic.author_name))
        .bind(&title)
        .bind(content::text::slugify(&title))
        .bind(language)
        .bind(markdown)
        .bind(html)
        .bind(topic.is_pinned != 0)
        // The new forum has one way to close a topic.
        .bind(topic.is_locked != 0 || topic.status != "open")
        .bind(i32::try_from(topic.views).unwrap_or(0).max(0))
        .bind(date(&topic.created_at).map_err(bad)?)
        .bind(date(&topic.updated_at).map_err(bad)?)
        .fetch_one(&mut **tx)
        .await?;
        done.topics += usize::from(new);
        let replies = plan
            .export
            .replies
            .iter()
            .filter(|reply| reply.topic_id == topic.id);
        for (index, reply) in replies.enumerate() {
            let (markdown, html) = content::render_plain(&reply.body);
            let new: bool = sqlx::query_scalar(
                "select forum.server_import_reply($1, $2, $3, $4, $5, $6, $7, $8)",
            )
            .bind(topic.id)
            .bind(i32::try_from(index + 2).map_err(|_| ApiError::bad_request("invalid"))?)
            .bind(member(reply.author_id, &reply.author_name))
            .bind(markdown)
            .bind(html)
            .bind(date(&reply.created_at).map_err(bad)?)
            .bind(
                reply
                    .edited_at
                    .as_deref()
                    .map(date)
                    .transpose()
                    .map_err(bad)?,
            )
            .bind(reply.is_deleted != 0)
            .fetch_one(&mut **tx)
            .await?;
            done.replies += usize::from(new);
        }
    }
    sqlx::query("select forum.server_import_finish()")
        .execute(&mut **tx)
        .await?;
    Ok(done)
}

fn load(file: &Path) -> Result<Export, Error> {
    // It holds e-mail addresses.
    if std::fs::metadata(file)?.permissions().mode() & 0o077 != 0 {
        return Err(wrong("others can read this file: chmod 600 first"));
    }
    serde_json::from_slice(&std::fs::read(file)?).map_err(|e| wrong(format!("the export: {e}")))
}

pub async fn run(arguments: &[String]) -> Result<(), Error> {
    let options = Options::read(arguments)?;
    let plan = Plan::make(load(Path::new(&options.file))?, &options.places)?;
    println!(
        "found: {} authors, {} topics, {} replies",
        plan.authors.len(),
        plan.export.topics.len(),
        plan.export.replies.len()
    );
    for (category, count) in
        plan.export
            .topics
            .iter()
            .fold(BTreeMap::<String, usize>::new(), |mut counts, topic| {
                let (category, kind) = &plan.places[&topic.category_id];
                *counts.entry(format!("{category} ({kind})")).or_default() += 1;
                counts
            })
    {
        println!("  {category}: {count} topics");
    }
    if options.dry_run {
        println!("nothing was written (--dry-run)");
        return Ok(());
    }
    let db = Db::connect(&Config::from_env()?)?;
    // One transaction: everything, or nothing.
    let mut tx = db.begin_server().await.map_err(refused)?;
    let done = write(&mut tx, &plan, &options.language)
        .await
        .map_err(refused)?;
    tx.commit().await?;
    println!(
        "written: {} topics, {} replies, for {} authors",
        done.topics, done.replies, done.authors
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arguments(text: &str) -> Vec<String> {
        text.split_whitespace().map(str::to_string).collect()
    }

    #[test]
    fn options() {
        let read =
            Options::read(&arguments("a.json --dry-run --map entraide=vps:question")).unwrap();
        assert!(read.dry_run && read.file == "a.json" && read.language == "fr");
        assert_eq!(read.places["entraide"], ("vps".into(), "question".into()));
        for bad in [
            "",
            "a b",
            "a --map x",
            "a --map x=y",
            "a --language xx",
            "a --other",
        ] {
            assert!(Options::read(&arguments(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn dates() {
        let expected = time::macros::datetime!(2026-10-01 12:30:05 UTC);
        for text in ["2026-10-01 12:30:05", "2026-10-01T12:30:05.123Z"] {
            assert_eq!(date(text).unwrap(), expected);
        }
        assert!(date("yesterday").is_err());
    }
}
