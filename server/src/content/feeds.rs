//! Files for search engines, feed readers and AI assistants. They show what an anonymous visitor
//! sees, whoever asks, and are kept a few minutes by browsers and proxies.

use std::fmt::Write as _;

use axum::Router;
use axum::extract::{Path, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use time::OffsetDateTime;
use time::macros::format_description;

use super::model::TopicSummary;
use super::query::{self, Scope};
use super::text::{escape_xml, excerpt};
use super::{number, seo};
use crate::app::{AppState, Shared, answer};
use crate::context::{Context, localized};
use crate::error::ApiError;

const TOPICS_PER_SITEMAP: i64 = 5_000;
const IN_A_FEED: i64 = 30;

pub fn routes() -> Router<Shared> {
    Router::new()
        .route("/feed.xml", get(feed))
        .route("/c/{slug}/feed.xml", get(category_feed))
        .route("/sitemap.xml", get(sitemap_index))
        .route("/sitemaps/{file}", get(sitemap))
        .route("/robots.txt", get(robots))
        .route("/llms.txt", get(llms))
}

/// The same question asked by nobody in particular, in English.
fn anyone(context: &Context) -> Context {
    Context {
        session: None,
        locale: crate::locale::DEFAULT,
        ..context.clone()
    }
}

fn file(kind: &'static str, body: String) -> Response {
    (
        [(CONTENT_TYPE, kind), (CACHE_CONTROL, "public, max-age=600")],
        body,
    )
        .into_response()
}

const XML: &str = "application/xml; charset=utf-8";
const TEXT: &str = "text/plain; charset=utf-8";

// Feeds ----------------------------------------------------------------------------------------

/// `Mon, 28 Dec 2026 06:35:00 GMT`
fn feed_date(at: OffsetDateTime) -> String {
    at.to_offset(time::UtcOffset::UTC)
        .format(format_description!(
            "[weekday repr:short], [day] [month repr:short] [year] [hour]:[minute]:[second] GMT"
        ))
        .unwrap_or_default()
}

fn rss(origin: &str, title: &str, path: &str, about: &str, topics: &[TopicSummary]) -> String {
    let feed = if path == "/" { "" } else { path };
    let mut out = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<rss version=\"2.0\" xmlns:atom=\"http://www.w3.org/2005/Atom\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\"><channel><title>{}</title><link>{origin}{path}</link><description>{}</description><language>en</language><atom:link href=\"{origin}{feed}/feed.xml\" rel=\"self\" type=\"application/rss+xml\"/>",
        escape_xml(title),
        escape_xml(about),
    );
    for topic in topics {
        let url = format!("{origin}{}", seo::topic_path(topic));
        let _ = write!(
            out,
            "<item><title>{}</title><link>{url}</link><guid isPermaLink=\"false\">{origin}/topics/{}</guid><pubDate>{}</pubDate><dc:creator>{}</dc:creator><category>{}</category><description>{}</description></item>",
            escape_xml(&topic.title),
            topic.id,
            feed_date(topic.created_at),
            escape_xml(&topic.author.handle),
            escape_xml(&topic.category.name),
            escape_xml(&topic.excerpt),
        );
    }
    out.push_str("</channel></rss>\n");
    out
}

async fn newest(
    state: &AppState,
    context: &Context,
    tx: &mut crate::db::Tx,
    scope: &Scope,
) -> Result<Vec<TopicSummary>, ApiError> {
    let mut filters = query::filters(None, "home");
    filters.sort = "new".into();
    let (mut topics, _) = query::topics(tx, state, context, scope, &filters).await?;
    topics.truncate(IN_A_FEED as usize);
    Ok(topics)
}

async fn feed(State(state): State<Shared>, context: Context) -> Response {
    let visitor = anyone(&context);
    let result = async {
        let mut tx = state.db.begin(&visitor).await?;
        let topics = newest(&state, &visitor, &mut tx, &Scope::All).await?;
        let body = rss(
            &state.config.origin,
            &state.text(&visitor, "site.name"),
            "/",
            &state.text(&visitor, "content.home.description"),
            &topics,
        );
        Ok(file("application/rss+xml; charset=utf-8", body))
    }
    .await;
    answer(&state, &context, result)
}

async fn category_feed(
    State(state): State<Shared>,
    context: Context,
    Path(slug): Path<String>,
) -> Response {
    let visitor = anyone(&context);
    let result = async {
        let mut tx = state.db.begin(&visitor).await?;
        let categories = query::categories(&mut tx, &state, &visitor).await?;
        let (category, ids) = categories.find(&slug).ok_or_else(ApiError::not_found)?;
        let topics = newest(&state, &visitor, &mut tx, &Scope::Categories(ids)).await?;
        let site = state.text(&visitor, "site.name");
        let body = rss(
            &state.config.origin,
            &format!("{} | {site}", category.name),
            &format!("/c/{}", category.slug),
            &category.description,
            &topics,
        );
        Ok(file("application/rss+xml; charset=utf-8", body))
    }
    .await;
    answer(&state, &context, result)
}

// Sitemaps -------------------------------------------------------------------------------------

/// /sitemap.xml: `/sitemaps/0.xml` for the lists, then 5,000 topics in each of the next ones.
async fn sitemap_index(State(state): State<Shared>, context: Context) -> Response {
    let visitor = anyone(&context);
    let result = async {
        let mut tx = state.db.begin(&visitor).await?;
        let files: Vec<(i64, OffsetDateTime)> = sqlx::query_as(
            "select (row_number - 1) / $1 + 1, max(updated_at)
             from (select row_number() over (order by id), updated_at from forum.topics where state = 'published') t
             group by 1 order by 1 limit 50000",
        )
        .bind(TOPICS_PER_SITEMAP)
        .fetch_all(&mut *tx)
        .await?;
        let origin = &state.config.origin;
        let mut out = String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<sitemapindex xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">",
        );
        let newest = files.iter().map(|(_, at)| *at).max();
        let mut add = |number: i64, at: Option<OffsetDateTime>| {
            let at = at.map_or(String::new(), |at| format!("<lastmod>{}</lastmod>", seo::date(at)));
            let _ = write!(out, "<sitemap><loc>{origin}/sitemaps/{number}.xml</loc>{at}</sitemap>");
        };
        add(0, newest);
        for (number, at) in files {
            add(number, Some(at));
        }
        out.push_str("</sitemapindex>\n");
        Ok(file(XML, out))
    }
    .await;
    answer(&state, &context, result)
}

async fn sitemap(
    State(state): State<Shared>,
    context: Context,
    Path(name): Path<String>,
) -> Response {
    let visitor = anyone(&context);
    let result = async {
        let name = name.strip_suffix(".xml").ok_or_else(ApiError::not_found)?;
        let mut tx = state.db.begin(&visitor).await?;
        let origin = &state.config.origin;
        let mut out = String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">",
        );
        let mut add = |path: &str, at: Option<OffsetDateTime>| {
            let at = at.map_or(String::new(), |at| {
                format!("<lastmod>{}</lastmod>", seo::date(at))
            });
            let _ = write!(out, "<url><loc>{origin}{}</loc>{at}</url>", escape_xml(path));
        };
        if name == "0" {
            for (path, at) in lists(&mut tx).await? {
                // Lists exist in every language of the interface.
                for locale in crate::locale::SUPPORTED {
                    add(&localized(locale, &path), at);
                }
            }
        } else {
            let number = number(name)?;
            let topics: Vec<(i64, String, OffsetDateTime)> = sqlx::query_as(
                "select id, slug, updated_at from forum.topics where state = 'published' order by id limit $1 offset $2",
            )
            .bind(TOPICS_PER_SITEMAP)
            .bind(number.saturating_sub(1).saturating_mul(TOPICS_PER_SITEMAP))
            .fetch_all(&mut *tx)
            .await?;
            if topics.is_empty() {
                return Err(ApiError::not_found());
            }
            for (id, slug, at) in topics {
                add(&format!("/topics/{id}/{slug}"), Some(at));
            }
        }
        out.push_str("</urlset>\n");
        Ok(file(XML, out))
    }
    .await;
    answer(&state, &context, result)
}

/// Home, ideas, tags, rules, then each category and tag that has topics, with the date of its last
/// change. At most 190 addresses, each in 26 languages.
async fn lists(tx: &mut crate::db::Tx) -> Result<Vec<(String, Option<OffsetDateTime>)>, ApiError> {
    let (all, ideas): (Option<OffsetDateTime>, Option<OffsetDateTime>) = sqlx::query_as(
        "select max(updated_at), max(updated_at) filter (where kind = 'idea') from forum.topics where state = 'published'",
    )
    .fetch_one(&mut **tx)
    .await?;
    let mut lists = vec![
        ("/".to_string(), all),
        ("/ideas".into(), ideas),
        ("/tags".into(), all),
        ("/rules".into(), None),
    ];
    let categories: Vec<(String, OffsetDateTime)> = sqlx::query_as(
        "select c.slug, max(t.updated_at) from forum.categories c join forum.categories d on d.id = c.id or d.parent_id = c.id
           join forum.topics t on t.category_id = d.id and t.state = 'published'
         where c.slug <> 'ideas' group by c.id order by c.position, c.id limit 86",
    )
    .fetch_all(&mut **tx)
    .await?;
    let tags: Vec<(String, OffsetDateTime)> = sqlx::query_as(
        "select g.slug, max(t.updated_at) from (select id, slug, topic_count from forum.tags
           where topic_count > 1 and not is_blocked order by topic_count desc, slug limit 100) g
         join forum.topic_tags x on x.tag_id = g.id join forum.topics t on t.id = x.topic_id and t.state = 'published'
         group by g.slug, g.topic_count order by g.topic_count desc, g.slug",
    )
    .fetch_all(&mut **tx)
    .await?;
    lists.extend(
        categories
            .into_iter()
            .map(|(slug, at)| (format!("/c/{slug}"), Some(at))),
    );
    lists.extend(
        tags.into_iter()
            .map(|(slug, at)| (format!("/tags/{slug}"), Some(at))),
    );
    Ok(lists)
}

// Robots and assistants ------------------------------------------------------------------------

async fn robots(State(state): State<Shared>) -> Response {
    let text = include_str!("robots.txt").replace("%ORIGIN%", &state.config.origin);
    file(TEXT, text)
}

/// /llms.txt: what the forum is and where to find things, for AI assistants. In English.
async fn llms(State(state): State<Shared>, context: Context) -> Response {
    let visitor = anyone(&context);
    let result = async {
        let mut tx = state.db.begin(&visitor).await?;
        let categories = query::categories(&mut tx, &state, &visitor).await?;
        let mut solved = query::filters(None, "home");
        solved.sort = "top".into();
        solved.status = Some("solved".into());
        let (solved, _) =
            query::topics(&mut tx, &state, &visitor, &Scope::All, &solved).await?;
        let latest = newest(&state, &visitor, &mut tx, &Scope::All).await?;
        drop(tx);
        let origin = &state.config.origin;
        let mut out = format!(
            "# {}\n\n> {}\n\nKmerHosting is a cloud computing and web hosting company. Its customers and team answer questions here about VPS Hosting, Free VPS, Shared Hosting, domains, email and databases. Topics are written by members in many languages; staff posts are marked. Ask for any topic with the header `Accept: text/markdown` to get it as Markdown.\n\n## Official information\n\n- [Website](https://kmerhosting.com/llms.txt): services and prices\n- [Documentation](https://kmerhosting.com/docs): guides checked by the team\n\n## Categories\n\n",
            state.text(&visitor, "site.name"),
            state.text(&visitor, "content.home.description"),
        );
        for category in &categories.tree {
            let _ = writeln!(
                out,
                "- [{}]({origin}/c/{}): {}",
                category.name, category.slug, category.description
            );
            for child in &category.children {
                let _ = writeln!(
                    out,
                    "  - [{}]({origin}/c/{}): {}",
                    child.name, child.slug, child.description
                );
            }
        }
        for (title, topics) in [("Solved questions", solved), ("Latest topics", latest)] {
            if topics.is_empty() {
                continue;
            }
            let _ = write!(out, "\n## {title}\n\n");
            for topic in &topics {
                let name = topic.title.replace(['[', ']', '\\', '`'], " ");
                let _ = writeln!(
                    out,
                    "- [{}]({origin}{}): {}",
                    name.split_whitespace().collect::<Vec<_>>().join(" "),
                    seo::topic_path(topic),
                    excerpt(&super::text::escape(&topic.excerpt), 120),
                );
            }
        }
        let _ = write!(
            out,
            "\n## More\n\n- [Sitemap]({origin}/sitemap.xml)\n- [Feed of new topics]({origin}/feed.xml)\n- [Ideas]({origin}/ideas): what members suggest and its status\n- [Community rules]({origin}/rules)\n"
        );
        Ok(file(TEXT, out))
    }
    .await;
    answer(&state, &context, result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_of_feeds() {
        let at = OffsetDateTime::from_unix_timestamp(1_798_439_700).unwrap();
        assert_eq!(feed_date(at), "Mon, 28 Dec 2026 06:35:00 GMT");
    }

    #[test]
    fn robots_welcome_everyone_but_not_everywhere() {
        let text = include_str!("robots.txt");
        for line in [
            "User-agent: *",
            "User-agent: Googlebot",
            "User-agent: ClaudeBot",
            "Disallow: /api/",
            "Disallow: /auth/",
            "Disallow: /staff",
            "Disallow: /*/search",
        ] {
            assert!(text.lines().any(|known| known == line), "{line}");
        }
        assert!(!text.contains("Disallow: /\n") && !text.contains("Disallow: /topics"));
    }
}
