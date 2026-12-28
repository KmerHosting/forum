//! Reading: every list, topic and profile of the pages and of the API, as the shapes of model.rs.
//! Row level security decides what exists for a visitor. Lists ask for one page and one bounded
//! count, whatever the size of the forum.

use serde_json::Value;
use sqlx::postgres::PgRow;
use sqlx::{AssertSqlSafe, FromRow, Postgres, QueryBuilder, Row};
use time::{Duration, OffsetDateTime};

use super::media::small_avatar;
use super::model::*;
use super::text::excerpt;
use crate::app::AppState;
use crate::context::{Context, Role};
use crate::db::Tx;
use crate::error::ApiError;

pub const TOPICS_PER_PAGE: i64 = 30;
pub const POSTS_PER_PAGE: i64 = 30;
/// Lists stop here; older topics are found by category, tag, search and the sitemap.
const MAX_PAGES: i64 = 100;

pub const KINDS: [&str; 5] = ["question", "discussion", "tutorial", "idea", "announcement"];
const IDEA_STATUSES: [&str; 5] = ["open", "planned", "in_progress", "done", "declined"];
const SORTS: [&str; 4] = ["active", "new", "top", "unanswered"];

// Filters --------------------------------------------------------------------------------------

/// Reads `?sort=&kind=&language=&status=&tag=&page=`. A value that means nothing is ignored.
pub fn filters(query: Option<&str>, view: &str) -> Filters {
    let mut filters = Filters {
        sort: default_sort(view).into(),
        kind: None,
        language: None,
        status: None,
        tag: None,
        page: 1,
    };
    let pairs = form_urlencoded::parse(query.unwrap_or_default().as_bytes());
    for (name, value) in pairs.take(20) {
        let value = value.as_ref();
        let known = |list: &[&str]| list.contains(&value).then(|| value.to_string());
        match name.as_ref() {
            "sort" => {
                if let Some(sort) = known(&SORTS) {
                    filters.sort = sort;
                }
            }
            "kind" => filters.kind = known(&KINDS),
            "language" => filters.language = known(&crate::locale::SUPPORTED),
            "status" => {
                filters.status = known(&["solved", "unsolved"]).or_else(|| known(&IDEA_STATUSES));
            }
            "tag" => filters.tag = is_tag(value).then(|| value.to_string()),
            "page" => {
                let page = value.parse().unwrap_or(1);
                filters.page = i64::clamp(page, 1, 1_000_000);
            }
            _ => {}
        }
    }
    filters
}

/// Ideas are listed by votes first.
pub fn default_sort(view: &str) -> &'static str {
    if view == "ideas" { "top" } else { "active" }
}

pub fn is_tag(tag: &str) -> bool {
    !tag.is_empty()
        && tag.len() <= 30
        && tag.split(['.', '-']).all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
}

// Authors and topics ---------------------------------------------------------------------------

/// Columns of an author, each name with a prefix.
macro_rules! author_columns {
    ($table:literal, $prefix:literal) => {
        concat!(
            $table,
            ".handle as ",
            $prefix,
            "handle, ",
            $table,
            ".avatar_path as ",
            $prefix,
            "avatar_path, ",
            $table,
            ".role as ",
            $prefix,
            "role, ",
            $table,
            ".trust_level as ",
            $prefix,
            "trust_level, ",
            $table,
            ".reputation as ",
            $prefix,
            "reputation"
        )
    };
}

/// What a row of a topic list needs, from a topic named `t`.
const SUMMARY: &str = concat!(
    "select t.id, t.slug, t.title, t.kind, t.language, t.state, t.idea_status, t.is_pinned, t.is_locked,
       t.solution_post_id is not null as solved, t.score, t.reply_count, t.view_count, t.created_at, t.last_activity_at,
       c.slug as category_slug, c.name as category_name, c.icon as category_icon, ",
    author_columns!("a", "author_"),
    ", ",
    author_columns!("l", "last_"),
    ", coalesce((select array_agg(g.slug order by g.slug) from forum.topic_tags x join forum.tags g on g.id = x.tag_id
                 where x.topic_id = t.id), '{}') as tags,
       coalesce((select left(p.body_html, 2400) from forum.posts p where p.id = t.first_post_id), '') as intro "
);
const SUMMARY_JOINS: &str = " join forum.categories c on c.id = t.category_id
    join forum.members a on a.id = t.author_id
    left join forum.members l on l.id = t.last_post_member_id ";

fn author(state: &AppState, row: &PgRow, prefix: &str) -> Result<Option<Author>, sqlx::Error> {
    let column = |name: &str| format!("{prefix}{name}");
    let Some(handle) = row.try_get::<Option<String>, _>(column("handle").as_str())? else {
        return Ok(None);
    };
    let avatar: Option<String> = row.try_get(column("avatar_path").as_str())?;
    Ok(Some(Author {
        handle,
        avatar: avatar.map(|path| state.media_url(&small_avatar(&path))),
        role: row.try_get(column("role").as_str())?,
        trust_level: row.try_get(column("trust_level").as_str())?,
        reputation: row.try_get(column("reputation").as_str())?,
    }))
}

/// `category.<slug>.name` in the visitor's language, or the name an administrator typed.
fn category_text(
    state: &AppState,
    context: &Context,
    slug: &str,
    part: &str,
    typed: String,
) -> String {
    state
        .messages
        .find(context.locale, &format!("category.{slug}.{part}"))
        .map_or(typed, str::to_string)
}

fn summary(state: &AppState, context: &Context, row: &PgRow) -> Result<TopicSummary, sqlx::Error> {
    let slug: String = row.try_get("category_slug")?;
    let name: String = row.try_get("category_name")?;
    Ok(TopicSummary {
        id: row.try_get("id")?,
        slug: row.try_get("slug")?,
        title: row.try_get("title")?,
        kind: row.try_get("kind")?,
        language: row.try_get("language")?,
        state: row.try_get("state")?,
        idea_status: row.try_get("idea_status")?,
        category: CategoryRef {
            name: category_text(state, context, &slug, "name", name),
            icon: row.try_get("category_icon")?,
            slug,
        },
        author: author(state, row, "author_")?.ok_or(sqlx::Error::RowNotFound)?,
        tags: row.try_get("tags")?,
        pinned: row.try_get("is_pinned")?,
        locked: row.try_get("is_locked")?,
        solved: row.try_get("solved")?,
        score: row.try_get("score")?,
        reply_count: row.try_get("reply_count")?,
        view_count: row.try_get("view_count")?,
        created_at: row.try_get("created_at")?,
        last_activity_at: row.try_get("last_activity_at")?,
        last_author: author(state, row, "last_")?,
        excerpt: excerpt(row.try_get("intro")?, 200),
    })
}

/// These topics, in this order. One the visitor may not see is left out.
pub async fn summaries(
    tx: &mut Tx,
    state: &AppState,
    context: &Context,
    ids: &[i64],
) -> Result<Vec<TopicSummary>, ApiError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let sql = format!(
        "{SUMMARY} from unnest($1::bigint[]) with ordinality w(id, place) join forum.topics t on t.id = w.id {SUMMARY_JOINS} order by w.place"
    );
    let rows = sqlx::query(AssertSqlSafe(sql))
        .bind(ids)
        .fetch_all(&mut **tx)
        .await?;
    Ok(rows
        .iter()
        .map(|row| summary(state, context, row))
        .collect::<Result<_, _>>()?)
}

// Categories -----------------------------------------------------------------------------------

#[derive(FromRow)]
struct CategoryRow {
    id: i64,
    parent_id: Option<i64>,
    slug: String,
    name: String,
    description: String,
    icon: String,
    topic_kinds: Vec<String>,
    post_role: String,
    docs_url: Option<String>,
    prefers_support: bool,
    is_archived: bool,
    topic_count: i32,
}

pub struct Categories {
    /// The tree, without the archived ones.
    pub tree: Vec<Category>,
    rows: Vec<CategoryRow>,
    all: Vec<Category>,
}

impl Categories {
    /// A category by its address, an archived one too, and the ids of its topics' categories: its
    /// own and those under it.
    pub fn find(&self, slug: &str) -> Option<(&Category, Vec<i64>)> {
        let row = self.rows.iter().find(|row| row.slug == slug)?;
        let ids = self
            .rows
            .iter()
            .filter(|other| other.id == row.id || other.parent_id == Some(row.id))
            .map(|row| row.id)
            .collect();
        let category = self.all.iter().find(|category| category.slug == slug)?;
        Some((category, ids))
    }
}

pub async fn categories(
    tx: &mut Tx,
    state: &AppState,
    context: &Context,
) -> Result<Categories, ApiError> {
    let rows: Vec<CategoryRow> = sqlx::query_as(
        "select id, parent_id, slug, name, description, icon, topic_kinds, post_role, docs_url, prefers_support, is_archived, topic_count
         from forum.categories order by position, id limit 500",
    )
    .fetch_all(&mut **tx)
    .await?;
    let staff = context.require_staff(Role::Moderator).is_ok();
    let admin = context.require_staff(Role::Admin).is_ok();
    let writer = context.require_writer().is_ok();
    let build = |row: &CategoryRow, children: Vec<Category>| Category {
        name: category_text(state, context, &row.slug, "name", row.name.clone()),
        description: category_text(
            state,
            context,
            &row.slug,
            "description",
            row.description.clone(),
        ),
        slug: row.slug.clone(),
        icon: row.icon.clone(),
        parent: row
            .parent_id
            .and_then(|id| rows.iter().find(|parent| parent.id == id))
            .map(|parent| parent.slug.clone()),
        topic_kinds: row
            .topic_kinds
            .iter()
            .filter(|kind| staff || *kind != "announcement")
            .cloned()
            .collect(),
        can_post: writer
            && !row.is_archived
            && match row.post_role.as_str() {
                "member" => true,
                "moderator" => staff,
                _ => admin,
            },
        prefers_support: row.prefers_support,
        docs_url: row.docs_url.clone(),
        topic_count: row.topic_count + children.iter().map(|child| child.topic_count).sum::<i32>(),
        following: false,
        children,
    };
    let with_children = |row: &CategoryRow| {
        let children = rows
            .iter()
            .filter(|child| child.parent_id == Some(row.id) && !child.is_archived)
            .map(|child| build(child, Vec::new()))
            .collect();
        build(row, children)
    };
    let all: Vec<Category> = rows.iter().map(with_children).collect();
    let tree = rows
        .iter()
        .filter(|row| row.parent_id.is_none() && !row.is_archived)
        .map(with_children)
        .collect();
    Ok(Categories { tree, rows, all })
}

/// The most used tags, for the lists and `/tags`.
pub async fn tags(tx: &mut Tx, limit: i64) -> Result<Vec<(String, i32)>, ApiError> {
    Ok(sqlx::query_as(
        "select slug, topic_count from forum.tags where topic_count > 0 and not is_blocked order by topic_count desc, slug limit $1",
    )
    .bind(limit)
    .fetch_all(&mut **tx)
    .await?)
}

// Lists ----------------------------------------------------------------------------------------

/// Which topics a list is about.
pub enum Scope {
    All,
    Categories(Vec<i64>),
    Tag(String),
    /// The member's own bookmarks.
    Bookmarks(i64),
    /// The topics someone started. The author sees the ones that wait for a review too.
    Author {
        id: i64,
        own: bool,
    },
}

fn conditions(
    sql: &mut QueryBuilder<Postgres>,
    scope: &Scope,
    filters: &Filters,
    languages: &[String],
) {
    match scope {
        Scope::Author { id, own: true } => {
            sql.push(" where t.author_id = ").push_bind(*id);
            sql.push(" and t.state in ('published', 'held')");
        }
        Scope::Author { id, own: false } => {
            sql.push(" where t.state = 'published' and t.author_id = ")
                .push_bind(*id);
        }
        Scope::All => {
            sql.push(" where t.state = 'published'");
        }
        Scope::Categories(ids) => {
            sql.push(" where t.state = 'published' and t.category_id = any (")
                .push_bind(ids.clone())
                .push(")");
        }
        Scope::Tag(tag) => {
            sql.push(" where t.state = 'published' and t.id in (select x.topic_id from forum.topic_tags x join forum.tags g on g.id = x.tag_id where g.slug = ")
                .push_bind(tag.clone())
                .push(")");
        }
        Scope::Bookmarks(member) => {
            sql.push(" where t.state = 'published' and t.id in (select b.topic_id from forum.bookmarks b where b.member_id = ")
                .push_bind(*member)
                .push(")");
        }
    }
    if let Some(kind) = &filters.kind {
        sql.push(" and t.kind = ").push_bind(kind.clone());
    }
    if let Some(language) = &filters.language {
        sql.push(" and t.language = ").push_bind(language.clone());
    } else if !languages.is_empty() {
        sql.push(" and t.language = any (")
            .push_bind(languages.to_vec())
            .push(")");
    }
    match filters.status.as_deref() {
        Some("solved") => {
            sql.push(" and t.kind = 'question' and t.solution_post_id is not null");
        }
        Some("unsolved") => {
            sql.push(" and t.kind = 'question' and t.solution_post_id is null");
        }
        Some(status) => {
            sql.push(" and t.kind = 'idea' and t.idea_status = ")
                .push_bind(status.to_string());
        }
        None => {}
    }
    if let (Some(tag), false) = (&filters.tag, matches!(scope, Scope::Tag(_))) {
        sql.push(" and t.id in (select x.topic_id from forum.topic_tags x join forum.tags g on g.id = x.tag_id where g.slug = ")
            .push_bind(tag.clone())
            .push(")");
    }
    if filters.sort == "unanswered" {
        sql.push(" and t.kind = 'question' and t.solution_post_id is null and t.reply_count = 0");
    }
}

fn pages(total: i64, per_page: i64) -> i64 {
    ((total + per_page - 1) / per_page).max(1)
}

fn paging(page: i64, total: i64, per_page: i64) -> Paging {
    Paging {
        page,
        pages: pages(total, per_page),
        total,
    }
}

/// One page of topics and how many there are, counted up to the last page that can be asked for.
pub async fn topics(
    tx: &mut Tx,
    state: &AppState,
    context: &Context,
    scope: &Scope,
    filters: &Filters,
) -> Result<(Vec<TopicSummary>, Paging), ApiError> {
    // The languages a member chose apply to the lists of everyone's topics, unless they ask for
    // one or for a page that is about something else.
    let everyone = matches!(scope, Scope::All | Scope::Categories(_) | Scope::Tag(_));
    let languages: Vec<String> = match context.member_id() {
        Some(member) if everyone && filters.language.is_none() => sqlx::query_scalar(
            "select topic_languages from forum.member_preferences where member_id = $1",
        )
        .bind(member)
        .fetch_optional(&mut **tx)
        .await?
        .unwrap_or_default(),
        _ => Vec::new(),
    };
    let mut count = QueryBuilder::new("select count(*) from (select 1 from forum.topics t");
    conditions(&mut count, scope, filters, &languages);
    count
        .push(" limit ")
        .push_bind(MAX_PAGES * TOPICS_PER_PAGE)
        .push(") counted");
    let total: i64 = count.build_query_scalar().fetch_one(&mut **tx).await?;
    let paging = paging(filters.page, total, TOPICS_PER_PAGE);
    if paging.page > paging.pages || total == 0 {
        return Ok((Vec::new(), paging));
    }
    // Pinned topics stay on top of the lists sorted by activity, except in a profile.
    let order = match (filters.sort.as_str(), scope) {
        ("new" | "unanswered", _) | (_, Scope::Author { .. }) => "t.created_at desc, t.id desc",
        ("top", _) => "t.score desc, t.id desc",
        (_, Scope::Bookmarks(_)) => "t.last_activity_at desc, t.id desc",
        _ => "t.is_pinned desc, t.last_activity_at desc, t.id desc",
    };
    let mut sql = QueryBuilder::new(SUMMARY);
    sql.push(" from (select t.* from forum.topics t");
    conditions(&mut sql, scope, filters, &languages);
    sql.push(" order by ").push(order);
    sql.push(" limit ").push_bind(TOPICS_PER_PAGE);
    sql.push(" offset ")
        .push_bind((filters.page - 1) * TOPICS_PER_PAGE);
    sql.push(") t")
        .push(SUMMARY_JOINS)
        .push(" order by ")
        .push(order);
    let rows = sql.build().fetch_all(&mut **tx).await?;
    let topics = rows
        .iter()
        .map(|row| summary(state, context, row))
        .collect::<Result<_, _>>()?;
    Ok((topics, paging))
}

// One topic ------------------------------------------------------------------------------------

/// Where a topic number leads.
pub enum Address {
    /// The visitor sees it: go on with `topic`.
    Here {
        slug: String,
    },
    /// Merged into another topic.
    Moved {
        id: i64,
        slug: String,
    },
    /// It was public and has been removed.
    Gone,
    Unknown,
}

pub async fn address(tx: &mut Tx, id: i64) -> Result<Address, ApiError> {
    let seen: Option<(String, String)> =
        sqlx::query_as("select slug, state from forum.topics where id = $1")
            .bind(id)
            .fetch_optional(&mut **tx)
            .await?;
    if let Some((slug, state)) = seen
        && state != "merged"
    {
        return Ok(Address::Here { slug });
    }
    let found: Option<(String, Option<i64>, Option<String>)> =
        sqlx::query_as("select outcome, topic_id, slug from forum.topic_address($1)")
            .bind(id)
            .fetch_optional(&mut **tx)
            .await?;
    Ok(match found {
        Some((outcome, Some(id), Some(slug))) if outcome == "merged" => Address::Moved { id, slug },
        Some((outcome, _, _)) if outcome == "gone" => Address::Gone,
        _ => Address::Unknown,
    })
}

/// The page of a topic that shows this position, for `?post=`.
pub async fn page_of(tx: &mut Tx, topic: i64, position: i32) -> Result<i64, ApiError> {
    let before: i64 = sqlx::query_scalar(
        "select count(*) from forum.posts where topic_id = $1 and position <= $2",
    )
    .bind(topic)
    .bind(position)
    .fetch_one(&mut **tx)
    .await?;
    Ok(pages(before, POSTS_PER_PAGE))
}

/// How long authors may change their post: the same as `forum.edit_window`.
fn may_edit(trust: i16, created_at: OffsetDateTime) -> bool {
    let age = OffsetDateTime::now_utc() - created_at;
    match trust {
        i16::MIN..=0 => age < Duration::days(1),
        1 => age < Duration::days(30),
        _ => true,
    }
}

/// What a post's buttons depend on, besides the visitor.
struct Subject<'a> {
    topic: &'a TopicSummary,
    topic_author: i64,
}

const POST: &str = concat!(
    "select p.id, p.position, p.author_id, p.deleted_by, p.body_html, p.state, p.score, p.edit_count, p.edited_at, p.created_at,
       q.position as reply_to, ",
    author_columns!("a", "author_"),
    ", coalesce((select v.value from forum.votes v where v.post_id = p.id and v.member_id = $1), 0)::smallint as my_vote,
       case when p.reaction_count = 0 then '[]'::json else coalesce((select json_agg(json_build_object('kind', r.kind, 'count', r.n, 'mine', r.mine) order by r.kind)
         from (select x.kind, count(*) as n, coalesce(bool_or(x.member_id = $1), false) as mine
               from forum.reactions x where x.post_id = p.id group by x.kind) r), '[]'::json) end as reactions
     from forum.posts p join forum.members a on a.id = p.author_id left join forum.posts q on q.id = p.reply_to_post_id "
);

fn post(
    state: &AppState,
    context: &Context,
    subject: &Subject<'_>,
    solution: Option<i64>,
    row: &PgRow,
) -> Result<Post, sqlx::Error> {
    let id: i64 = row.try_get("id")?;
    let position: i32 = row.try_get("position")?;
    let author_id: i64 = row.try_get("author_id")?;
    let created_at: OffsetDateTime = row.try_get("created_at")?;
    let post_state: String = row.try_get("state")?;
    let edit_count: i32 = row.try_get("edit_count")?;
    let deleted_by: Option<i64> = row.try_get("deleted_by")?;
    let html: &str = row.try_get("body_html")?;
    let reactions: Value = row.try_get("reactions")?;

    let member = context.member();
    let writer = context.require_writer().ok();
    let staff = writer.is_some() && context.require_staff(Role::Moderator).is_ok();
    let own = member.is_some_and(|member| member.id == author_id);
    let published = post_state == "published" && subject.topic.state == "published";
    let deleted = post_state == "deleted";
    let author = author(state, row, "author_")?.ok_or(sqlx::Error::RowNotFound)?;
    // The text of an administrator is for administrators, as in forum.edit_post.
    let may_correct =
        staff && (own || author.role != "admin" || context.require_staff(Role::Admin).is_ok());
    let open = !subject.topic.locked;
    let can = PostRights {
        edit: !deleted
            && writer.is_some_and(|writer| {
                may_correct || (own && open && may_edit(writer.trust_level, created_at))
            }),
        delete: !deleted && writer.is_some() && (staff || (own && open)),
        restore: deleted
            && writer.is_some_and(|writer| staff || (own && open && deleted_by == Some(writer.id))),
        vote: published && writer.is_some() && !own,
        react: published && writer.is_some() && !own,
        report: published && writer.is_some() && !own,
        accept: published
            && position > 1
            && subject.topic.kind == "question"
            && writer.is_some_and(|writer| staff || writer.id == subject.topic_author),
        history: edit_count > 0 && (own || staff),
    };
    Ok(Post {
        id,
        position,
        author,
        body_html: if deleted && !staff {
            String::new()
        } else {
            super::markdown::localize(html, context.locale).into_owned()
        },
        state: post_state,
        reply_to: row.try_get("reply_to")?,
        score: row.try_get("score")?,
        my_vote: row.try_get("my_vote")?,
        reactions: serde_json::from_value(reactions).unwrap_or_default(),
        is_solution: solution == Some(id),
        edit_count,
        edited_at: row.try_get("edited_at")?,
        created_at,
        can,
    })
}

fn topic_rights(context: &Context, topic: &TopicSummary, first: Option<&Post>) -> TopicRights {
    let staff = context.require_staff(Role::Moderator).is_ok();
    let refusal = match context.require_writer() {
        Err(error) => Some(error.code),
        Ok(_) if topic.state != "published" || (topic.locked && !staff) => Some("topic_locked"),
        Ok(_) => None,
    };
    TopicRights {
        reply: refusal.is_none(),
        reply_refusal: refusal,
        edit: first.is_some_and(|first| first.can.edit),
        moderate: staff,
    }
}

/// The topic, and what search engines and feeds need besides.
pub struct FullTopic {
    pub topic: Topic,
    pub updated_at: OffsetDateTime,
    pub category_path: Vec<CategoryRef>,
}

/// `None`: the visitor may not see it, or it does not exist.
pub async fn topic(
    tx: &mut Tx,
    state: &AppState,
    context: &Context,
    id: i64,
    page: i64,
) -> Result<Option<FullTopic>, ApiError> {
    let Some(summary) = summaries(tx, state, context, &[id]).await?.pop() else {
        return Ok(None);
    };
    let member = context.member_id();
    let more = sqlx::query(
        "select t.author_id, t.category_id, t.solution_post_id, t.updated_at, c.docs_url, s.position as solution_position,
           d.slug as parent_slug, d.name as parent_name, d.icon as parent_icon,
           (select count(*) from forum.posts p where p.topic_id = t.id) as posts,
           exists (select 1 from forum.bookmarks b where b.member_id = $2 and b.topic_id = t.id) as bookmarked,
           exists (select 1 from forum.follows f where f.member_id = $2 and f.target_type = 'topic' and f.target_id = t.id) as following
         from forum.topics t join forum.categories c on c.id = t.category_id left join forum.categories d on d.id = c.parent_id
         left join forum.posts s on s.id = t.solution_post_id where t.id = $1",
    )
    .bind(id)
    .bind(member)
    .fetch_one(&mut **tx)
    .await?;
    let paging = paging(page, more.try_get("posts")?, POSTS_PER_PAGE);
    let sql = format!("{POST} where p.topic_id = $2 order by p.position limit $3 offset $4");
    let rows = sqlx::query(AssertSqlSafe(sql))
        .bind(member)
        .bind(id)
        .bind(POSTS_PER_PAGE)
        .bind((page - 1) * POSTS_PER_PAGE)
        .fetch_all(&mut **tx)
        .await?;
    let subject = Subject {
        topic: &summary,
        topic_author: more.try_get("author_id")?,
    };
    let solution: Option<i64> = more.try_get("solution_post_id")?;
    let posts: Vec<Post> = rows
        .iter()
        .map(|row| post(state, context, &subject, solution, row))
        .collect::<Result<_, _>>()?;
    let related = related(
        tx,
        state,
        context,
        id,
        more.try_get("category_id")?,
        &summary,
    )
    .await?;
    let first = posts.first().filter(|post| post.position == 1);
    let can = topic_rights(context, &summary, first);
    let mut category_path = Vec::new();
    if let Some(slug) = more.try_get::<Option<String>, _>("parent_slug")? {
        category_path.push(CategoryRef {
            name: category_text(state, context, &slug, "name", more.try_get("parent_name")?),
            icon: more.try_get("parent_icon")?,
            slug,
        });
    }
    category_path.push(summary.category.clone());
    Ok(Some(FullTopic {
        updated_at: more.try_get("updated_at")?,
        category_path,
        topic: Topic {
            posts,
            page: paging,
            solution_position: more.try_get("solution_position")?,
            bookmarked: more.try_get("bookmarked")?,
            following: more.try_get("following")?,
            can,
            related,
            docs_url: more.try_get("docs_url")?,
            summary,
        },
    }))
}

/// Recent topics of the same category and language, those with the same tags first.
async fn related(
    tx: &mut Tx,
    state: &AppState,
    context: &Context,
    id: i64,
    category: i64,
    topic: &TopicSummary,
) -> Result<Vec<TopicSummary>, ApiError> {
    let ids: Vec<i64> = sqlx::query_scalar(
        "select t.id from (
           select o.id, o.last_activity_at from forum.topics o
           where o.category_id = $2 and o.state = 'published' and o.language = $3 and o.id <> $1
           order by o.last_activity_at desc limit 100) t
         cross join lateral (select count(*) as shared from forum.topic_tags x join forum.tags g on g.id = x.tag_id
           where x.topic_id = t.id and g.slug = any ($4)) s
         order by s.shared desc, t.last_activity_at desc limit 5",
    )
    .bind(id)
    .bind(category)
    .bind(&topic.language)
    .bind(&topic.tags)
    .fetch_all(&mut **tx)
    .await?;
    summaries(tx, state, context, &ids).await
}

/// One post as the visitor sees it, with its topic.
pub async fn one_post(
    tx: &mut Tx,
    state: &AppState,
    context: &Context,
    id: i64,
) -> Result<(TopicSummary, Post), ApiError> {
    let sql = format!("{POST} where p.id = $2");
    let row = sqlx::query(AssertSqlSafe(sql))
        .bind(context.member_id())
        .bind(id)
        .fetch_one(&mut **tx)
        .await?;
    let (topic_id, topic_author, solution): (i64, i64, Option<i64>) = sqlx::query_as(
        "select t.id, t.author_id, t.solution_post_id from forum.posts p join forum.topics t on t.id = p.topic_id where p.id = $1",
    )
    .bind(id)
    .fetch_one(&mut **tx)
    .await?;
    let topic = summaries(tx, state, context, &[topic_id])
        .await?
        .pop()
        .ok_or_else(ApiError::not_found)?;
    let subject = Subject {
        topic: &topic,
        topic_author,
    };
    let post = post(state, context, &subject, solution, &row)?;
    Ok((topic, post))
}

// Profiles -------------------------------------------------------------------------------------

/// Someone's profile, with one page of their topics or replies. `None`: no such member.
pub async fn profile(
    tx: &mut Tx,
    state: &AppState,
    context: &Context,
    handle: &str,
    replies_tab: bool,
    page: i64,
) -> Result<Option<ProfilePage>, ApiError> {
    if !super::markdown::is_handle(handle) {
        return Ok(None);
    }
    let me = context.member_id();
    let sql = concat!(
        // What a banned member wrote about themselves goes with them.
        "select a.id, case when (a.state = 'banned' or a.id = any (forum.hidden_authors()))
           and a.id is distinct from forum.me() and not forum.is_staff() then '' else a.bio end as bio, a.topic_count, a.post_count, a.solution_count, a.created_at, ",
        author_columns!("a", "author_"),
        ", exists (select 1 from forum.follows f where f.member_id = $2 and f.target_type = 'member' and f.target_id = a.id) as following
         from forum.members a where lower(a.handle) = lower($1)"
    );
    let Some(row) = sqlx::query(sql)
        .bind(handle)
        .bind(me)
        .fetch_optional(&mut **tx)
        .await?
    else {
        return Ok(None);
    };
    let id: i64 = row.try_get("id")?;
    let badges: Vec<(String, String, String, OffsetDateTime)> = sqlx::query_as(
        "select b.slug, b.icon, b.tier, x.awarded_at from forum.member_badges x join forum.badges b on b.slug = x.badge_slug
         where x.member_id = $1 order by b.position, b.slug limit 100",
    )
    .bind(id)
    .fetch_all(&mut **tx)
    .await?;
    let mut author = author(state, &row, "author_")?.ok_or(sqlx::Error::RowNotFound)?;
    author.avatar = row
        .try_get::<Option<String>, _>("author_avatar_path")?
        .map(|path| state.media_url(&path));
    let profile = Profile {
        author,
        bio: row.try_get("bio")?,
        topic_count: row.try_get("topic_count")?,
        post_count: row.try_get("post_count")?,
        solution_count: row.try_get("solution_count")?,
        badges: badges
            .into_iter()
            .map(|(slug, icon, tier, awarded_at)| Badge {
                slug,
                icon,
                tier,
                awarded_at,
            })
            .collect(),
        following: row.try_get("following")?,
        is_me: me == Some(id),
        joined_at: row.try_get("created_at")?,
    };
    if !replies_tab {
        let mut filters = filters(None, "profile");
        filters.page = page;
        let scope = Scope::Author {
            id,
            own: profile.is_me,
        };
        let (topics, page) = topics(tx, state, context, &scope, &filters).await?;
        return Ok(Some(ProfilePage {
            profile,
            tab: "topics",
            topics,
            replies: Vec::new(),
            page,
        }));
    }
    let total: i64 = sqlx::query_scalar(
        "select count(*) from (select 1 from forum.posts p join forum.topics t on t.id = p.topic_id
           where p.author_id = $1 and p.position > 1 and p.state = 'published' and t.state = 'published' limit $2) counted",
    )
    .bind(id)
    .bind(MAX_PAGES * TOPICS_PER_PAGE)
    .fetch_one(&mut **tx)
    .await?;
    let paging = paging(page, total, TOPICS_PER_PAGE);
    let rows: Vec<(i64, i32, String, OffsetDateTime)> = if page > paging.pages {
        Vec::new()
    } else {
        sqlx::query_as(
            "select p.topic_id, p.position, left(p.body_html, 2400), p.created_at
             from forum.posts p join forum.topics t on t.id = p.topic_id
             where p.author_id = $1 and p.position > 1 and p.state = 'published' and t.state = 'published'
             order by p.created_at desc, p.id desc limit $2 offset $3",
        )
        .bind(id)
        .bind(TOPICS_PER_PAGE)
        .bind((page - 1) * TOPICS_PER_PAGE)
        .fetch_all(&mut **tx)
        .await?
    };
    let mut ids: Vec<i64> = rows.iter().map(|row| row.0).collect();
    ids.sort_unstable();
    ids.dedup();
    let topics = summaries(tx, state, context, &ids).await?;
    let replies = rows
        .into_iter()
        .filter_map(|(topic, position, html, at)| {
            let topic = topics.iter().find(|summary| summary.id == topic)?;
            Some((topic.clone(), position, excerpt(&html, 200), at))
        })
        .collect();
    Ok(Some(ProfilePage {
        profile,
        tab: "replies",
        topics: Vec::new(),
        replies,
        page: paging,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_keep_only_what_is_known() {
        let read = filters(
            Some("sort=top&kind=idea&language=fr&status=planned&tag=node.js&page=3"),
            "home",
        );
        assert_eq!(read.sort, "top");
        assert_eq!(read.kind.as_deref(), Some("idea"));
        assert_eq!(read.language.as_deref(), Some("fr"));
        assert_eq!(read.status.as_deref(), Some("planned"));
        assert_eq!(read.tag.as_deref(), Some("node.js"));
        assert_eq!(read.page, 3);
        let read = filters(
            Some("sort=x&kind='&language=xx&status=1%20or%201&tag=A%27&page=-4"),
            "ideas",
        );
        assert_eq!(read.sort, "top");
        assert_eq!(
            (read.kind, read.language, read.status, read.tag, read.page),
            (None, None, None, None, 1)
        );
        assert_eq!(filters(Some("page=99999999999999999999"), "home").page, 1);
    }

    #[test]
    fn tags_have_one_form() {
        for good in ["vps", "node.js", "php-8.3", "a"] {
            assert!(is_tag(good), "{good}");
        }
        for bad in ["", "A", "a b", "-a", "a-", "a..b", "é", &"a".repeat(31)] {
            assert!(!is_tag(bad), "{bad}");
        }
    }

    #[test]
    fn editing_ends_after_a_while() {
        let ago = |days| OffsetDateTime::now_utc() - Duration::days(days);
        assert!(may_edit(0, ago(0)) && !may_edit(0, ago(2)));
        assert!(may_edit(1, ago(29)) && !may_edit(1, ago(31)));
        assert!(may_edit(2, ago(4000)));
    }
}
