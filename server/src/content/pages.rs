//! The public pages. The HTML comes from `views`; here are what each page is about, its address
//! for search engines, and who may see it.

use std::fmt::Write as _;

use axum::Router;
use axum::extract::{Path, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE, HeaderValue, VARY};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use maud::{Html, html};
use serde_json::{Value, json};

use super::model::*;
use super::query::{self, Address, FullTopic, Scope};
use super::read::parameter;
use super::text::excerpt;
use super::{legacy, number, og, seo, views};
use crate::app::{AppState, Shared, answer, redirect};
use crate::context::Context;
use crate::error::ApiError;
use crate::page::{self, Page};
use crate::{safety, search};

pub fn routes() -> Router<Shared> {
    Router::new()
        .route("/", get(home))
        .route("/c/{slug}", get(category))
        .route("/tags", get(tags))
        .route("/tags/{slug}", get(tag))
        .route("/ideas", get(ideas))
        .route("/topics/{id}", get(topic_number))
        .route("/topics/{id}/{slug}", get(topic))
        .route("/u/{handle}", get(profile))
        .route("/search", get(search_page))
        .route("/rules", get(rules))
        .route("/welcome", get(welcome))
        .route("/new", get(new_topic))
        .route("/bookmarks", get(bookmarks))
        .route("/notifications", get(notifications))
        .route("/settings", get(settings))
}

/// A text of web/messages/en/content.json with its values.
fn say(state: &AppState, context: &Context, key: &str, values: &[(&str, &str)]) -> String {
    state.messages.format(context.locale, key, values)
}

fn home_crumb(state: &AppState, context: &Context) -> (String, String) {
    (state.text(context, "shell.home"), "/".into())
}

/// `<link>` to the feed of a list.
fn feed_link(state: &AppState, path: &str, title: &str) -> Html {
    html! { link rel="alternate" type="application/rss+xml" title=(title) href=(format!("{}{path}", state.config.origin)); }
}

fn numbered(state: &AppState, context: &Context, title: String, page: i64) -> String {
    if page < 2 {
        return title;
    }
    let page = page.to_string();
    say(
        state,
        context,
        "content.page",
        &[("title", &title), ("page", &page)],
    )
}

fn with_page(path: &str, page: i64) -> String {
    if page > 1 {
        format!("{path}?page={page}")
    } else {
        path.to_string()
    }
}

/// The same request with nothing in its query but what the page reads. A page that is kept for
/// others then repeats nothing else of the address someone came with, and two addresses that mean
/// the same page share it.
fn with_query(context: Context, values: &[(&str, Option<&str>)]) -> Context {
    let mut query = form_urlencoded::Serializer::new(String::new());
    for (name, value) in values {
        if let Some(value) = value {
            query.append_pair(name, value);
        }
    }
    let query = query.finish();
    Context {
        query: (!query.is_empty()).then_some(query),
        ..context
    }
}

fn with_filters(context: Context, filters: &Filters, view: &str) -> Context {
    let page = filters.page.to_string();
    let sort = filters.sort.as_str();
    with_query(
        context,
        &[
            ("sort", (sort != query::default_sort(view)).then_some(sort)),
            ("kind", filters.kind.as_deref().filter(|_| view != "ideas")),
            ("language", filters.language.as_deref()),
            ("status", filters.status.as_deref()),
            ("tag", filters.tag.as_deref().filter(|_| view != "tag")),
            ("page", (filters.page > 1).then_some(page.as_str())),
        ],
    )
}

/// What a page is kept under: its address, once the query is reduced to what the page reads.
fn key(context: &Context) -> String {
    let query = context.query.as_deref().unwrap_or_default();
    format!("{}?{query}", context.path)
}

/// The canonical address of a list: its own for the next pages of the plain list, and the first
/// page for any other order or filter.
fn list_canonical(path: &str, filters: &Filters, plain: bool) -> String {
    if plain {
        with_page(path, filters.page)
    } else {
        path.to_string()
    }
}

struct List {
    view: &'static str,
    path: String,
    title: String,
    description: String,
    scope: Scope,
    category: Option<Category>,
    crumbs: Vec<(String, String)>,
}

/// The parts the lists have in common.
async fn list_page(
    state: &AppState,
    context: &Context,
    tx: &mut crate::db::Tx,
    list: List,
    categories: Vec<Category>,
    filters: Filters,
) -> Result<Page, ApiError> {
    let (topics, paging) = query::topics(tx, state, context, &list.scope, &filters).await?;
    if paging.page > paging.pages {
        return Err(ApiError::not_found());
    }
    let popular_tags = query::tags(tx, 12).await?;
    let plain = filters.sort == query::default_sort(list.view)
        && filters.language.is_none()
        && filters.status.is_none()
        && (filters.kind.is_none() || list.view == "ideas")
        && (filters.tag.is_none() || list.view == "tag");
    let canonical = list_canonical(&list.path, &filters, plain);
    let number = filters.page;
    let view = ListPage {
        view: list.view,
        title: list.title,
        description: list.description,
        category: list.category,
        categories,
        topics,
        filters,
        page: paging,
        popular_tags,
    };
    let title = numbered(state, context, view.title.clone(), number);
    let mut page = Page::new(
        title,
        view.description.clone(),
        views::list(state, context, &view),
    )
    .indexed(canonical);
    page.breadcrumbs = list.crumbs;
    page.head = Some(feed_link(state, "/feed.xml", &view.title));
    Ok(page)
}

async fn home(State(state): State<Shared>, context: Context) -> Response {
    if let Some(moved) = legacy::home(&context) {
        return moved;
    }
    let result = async {
        let filters = query::filters(context.query.as_deref(), "home");
        let context = with_filters(context.clone(), &filters, "home");
        let build = async {
            let mut tx = state.db.begin(&context).await?;
            let categories = query::categories(&mut tx, &state, &context).await?;
            let list = List {
                view: "home",
                path: "/".into(),
                title: state.text(&context, "content.home.title"),
                description: state.text(&context, "content.home.description"),
                scope: Scope::All,
                category: None,
                crumbs: Vec::new(),
            };
            let mut page =
                list_page(&state, &context, &mut tx, list, categories.tree, filters).await?;
            page.json_ld
                .push(seo::website(&state, &state.text(&context, "site.name")));
            Ok(page)
        };
        let page = state
            .content
            .pages
            .get(&context, &key(&context), build)
            .await?;
        Ok(page::render(&state, &context, page))
    }
    .await;
    answer(&state, &context, result)
}

async fn following(
    tx: &mut crate::db::Tx,
    context: &Context,
    category: &str,
) -> Result<bool, ApiError> {
    let Some(member) = context.member_id() else {
        return Ok(false);
    };
    Ok(sqlx::query_scalar(
        "select exists (select 1 from forum.follows f join forum.categories c on c.id = f.target_id
         where f.member_id = $1 and f.target_type = 'category' and c.slug = $2)",
    )
    .bind(member)
    .bind(category)
    .fetch_one(&mut **tx)
    .await?)
}

async fn category(
    State(state): State<Shared>,
    context: Context,
    Path(slug): Path<String>,
) -> Response {
    // The board of ideas has its own page.
    if slug == "ideas" {
        return redirect(StatusCode::MOVED_PERMANENTLY, &context.href("/ideas"));
    }
    let result = async {
        let filters = query::filters(context.query.as_deref(), "category");
        let path = format!("/c/{slug}");
        let context = with_filters(context.clone(), &filters, "category");
        let build = async {
            let mut tx = state.db.begin(&context).await?;
            let categories = query::categories(&mut tx, &state, &context).await?;
            let (found, ids) = categories.find(&slug).ok_or_else(ApiError::not_found)?;
            let mut category = found.clone();
            category.following = following(&mut tx, &context, &slug).await?;
            let mut crumbs = vec![home_crumb(&state, &context)];
            if let Some((parent, _)) = category
                .parent
                .as_deref()
                .and_then(|parent| categories.find(parent))
            {
                crumbs.push((parent.name.clone(), format!("/c/{}", parent.slug)));
            }
            crumbs.push((category.name.clone(), path.clone()));
            let list = List {
                view: "category",
                path: path.clone(),
                title: category.name.clone(),
                description: category.description.clone(),
                scope: Scope::Categories(ids),
                category: Some(category),
                crumbs,
            };
            let mut page =
                list_page(&state, &context, &mut tx, list, categories.tree, filters).await?;
            let feed = format!("{path}/feed.xml");
            page.head = Some(feed_link(&state, &feed, &page.title));
            Ok(page)
        };
        let page = state
            .content
            .pages
            .get(&context, &key(&context), build)
            .await?;
        Ok(page::render(&state, &context, page))
    }
    .await;
    answer(&state, &context, result)
}

async fn tag(State(state): State<Shared>, context: Context, Path(slug): Path<String>) -> Response {
    let result = async {
        if !query::is_tag(&slug) {
            return Err(ApiError::not_found());
        }
        let mut filters = query::filters(context.query.as_deref(), "tag");
        filters.tag = Some(slug.clone());
        let path = format!("/tags/{slug}");
        let context = with_filters(context.clone(), &filters, "tag");
        let build = async {
            let mut tx = state.db.begin(&context).await?;
            // Nobody learns that a tag exists only on topics that wait for a review.
            let used: bool = sqlx::query_scalar(
                "select exists (select 1 from forum.tags where slug = $1 and topic_count > 0 and not is_blocked)",
            )
            .bind(&slug)
            .fetch_one(&mut *tx)
            .await?;
            if !used {
                return Err(ApiError::not_found());
            }
            let categories = query::categories(&mut tx, &state, &context).await?;
            let values = [("tag", slug.as_str())];
            let list = List {
                view: "tag",
                path: path.clone(),
                title: say(&state, &context, "content.tag.title", &values),
                description: say(&state, &context, "content.tag.description", &values),
                scope: Scope::Tag(slug.clone()),
                category: None,
                crumbs: vec![
                    home_crumb(&state, &context),
                    (state.text(&context, "content.tags.title"), "/tags".into()),
                    (slug.clone(), path.clone()),
                ],
            };
            list_page(&state, &context, &mut tx, list, categories.tree, filters).await
        };
        let page = state.content.pages.get(&context, &key(&context), build).await?;
        Ok(page::render(&state, &context, page))
    }
    .await;
    answer(&state, &context, result)
}

async fn ideas(State(state): State<Shared>, context: Context) -> Response {
    let result = async {
        let mut filters = query::filters(context.query.as_deref(), "ideas");
        filters.kind = Some("idea".into());
        let context = with_filters(context.clone(), &filters, "ideas");
        let build = async {
            let mut tx = state.db.begin(&context).await?;
            let categories = query::categories(&mut tx, &state, &context).await?;
            // The category new ideas go to, for the buttons to follow it and to write one.
            let mut category = categories.find("ideas").map(|(found, _)| found.clone());
            if let Some(category) = &mut category {
                category.following = following(&mut tx, &context, "ideas").await?;
            }
            let title = state.text(&context, "content.ideas.title");
            let list = List {
                view: "ideas",
                path: "/ideas".into(),
                title: title.clone(),
                description: state.text(&context, "content.ideas.description"),
                scope: Scope::All,
                category,
                crumbs: vec![home_crumb(&state, &context), (title, "/ideas".into())],
            };
            list_page(&state, &context, &mut tx, list, categories.tree, filters).await
        };
        let page = state
            .content
            .pages
            .get(&context, &key(&context), build)
            .await?;
        Ok(page::render(&state, &context, page))
    }
    .await;
    answer(&state, &context, result)
}

async fn tags(State(state): State<Shared>, context: Context) -> Response {
    let context = with_query(context, &[]);
    let result = async {
        let build = async {
            let mut tx = state.db.begin(&context).await?;
            let tags = query::tags(&mut tx, 300).await?;
            let title = state.text(&context, "content.tags.title");
            let mut page = Page::new(
                title.clone(),
                state.text(&context, "content.tags.description"),
                views::tags(&state, &context, &tags),
            )
            .indexed("/tags");
            page.breadcrumbs = vec![home_crumb(&state, &context), (title, "/tags".into())];
            Ok(page)
        };
        let page = state
            .content
            .pages
            .get(&context, &key(&context), build)
            .await?;
        Ok(page::render(&state, &context, page))
    }
    .await;
    answer(&state, &context, result)
}

// Topics ---------------------------------------------------------------------------------------

/// Where the visitor goes instead, or the slug of the topic they asked for.
async fn find_topic(
    state: &AppState,
    context: &Context,
    id: i64,
) -> Result<Result<String, Response>, ApiError> {
    let mut tx = state.db.begin(context).await?;
    match query::address(&mut tx, id).await? {
        Address::Here { slug } => Ok(Ok(slug)),
        Address::Moved { id, slug } => Ok(Err(redirect(
            StatusCode::MOVED_PERMANENTLY,
            &context.href(&format!("/topics/{id}/{slug}")),
        ))),
        Address::Gone => Err(ApiError::new(StatusCode::GONE, "not_found")),
        Address::Unknown => Err(ApiError::not_found()),
    }
}

/// `?post=` leads to the page that shows this position now, whatever was removed before it.
async fn to_post(
    state: &AppState,
    context: &Context,
    id: i64,
    slug: &str,
) -> Result<Option<Response>, ApiError> {
    let position = parameter(context, "post").and_then(|value| value.parse::<i32>().ok());
    let Some(position) = position.filter(|position| *position > 0) else {
        return Ok(None);
    };
    let mut tx = state.db.begin(context).await?;
    let page = query::page_of(&mut tx, id, position).await?;
    let path = with_page(&format!("/topics/{id}/{slug}"), page);
    Ok(Some(redirect(
        StatusCode::FOUND,
        &format!("{}#post-{position}", context.href(&path)),
    )))
}

/// /topics/{id}: the address of the previous forum, and of `#123` in a text.
async fn topic_number(
    State(state): State<Shared>,
    context: Context,
    Path(id): Path<String>,
) -> Response {
    let result = async {
        let id = number(&id)?;
        let slug = match find_topic(&state, &context, id).await? {
            Ok(slug) => slug,
            Err(moved) => return Ok(moved),
        };
        if let Some(moved) = to_post(&state, &context, id, &slug).await? {
            return Ok(moved);
        }
        let page = query::filters(context.query.as_deref(), "topic").page;
        let path = with_page(&format!("/topics/{id}/{slug}"), page);
        Ok(redirect(
            StatusCode::MOVED_PERMANENTLY,
            &context.href(&path),
        ))
    }
    .await;
    answer(&state, &context, result)
}

async fn topic(
    State(state): State<Shared>,
    context: Context,
    Path((id, slug)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let result = async {
        let id = number(&id)?;
        let real = match find_topic(&state, &context, id).await? {
            Ok(real) => real,
            Err(moved) => return Ok(moved),
        };
        if let Some(moved) = to_post(&state, &context, id, &real).await? {
            return Ok(moved);
        }
        let number = query::filters(context.query.as_deref(), "topic").page;
        let path = with_page(&format!("/topics/{id}/{real}"), number);
        if slug != real {
            return Ok(redirect(
                StatusCode::MOVED_PERMANENTLY,
                &context.href(&path),
            ));
        }
        state.content.views.add(&context, &headers, id);
        let accept = headers.get("accept").and_then(|value| value.to_str().ok());
        let mut response = if markdown_wanted(accept) {
            topic_markdown(&state, &context, id).await?
        } else {
            let page = number.to_string();
            let page = (number > 1).then_some(page.as_str());
            let context = with_query(context.clone(), &[("page", page)]);
            let build = topic_page(&state, &context, id, number, &path);
            let page = state
                .content
                .pages
                .get(&context, &key(&context), build)
                .await?;
            page::render(&state, &context, page)
        };
        response
            .headers_mut()
            .insert(VARY, HeaderValue::from_static("Accept, Cookie"));
        Ok(response)
    }
    .await;
    answer(&state, &context, result)
}

async fn topic_page(
    state: &AppState,
    context: &Context,
    id: i64,
    number: i64,
    path: &str,
) -> Result<Page, ApiError> {
    let mut tx = state.db.begin(context).await?;
    let full = query::topic(&mut tx, state, context, id, number)
        .await?
        .ok_or_else(ApiError::not_found)?;
    drop(tx);
    if number > full.topic.page.pages {
        return Err(ApiError::not_found());
    }
    let FullTopic {
        topic,
        category_path,
        ..
    } = &full;
    let summary = &topic.summary;
    let title = numbered(state, context, summary.title.clone(), number);
    // A page of replies is described by its first one.
    let description = match topic.posts.first() {
        Some(post) if number > 1 => excerpt(&post.body_html, 160),
        _ => excerpt(&summary.excerpt, 160),
    };
    let mut page = Page::new(title, description, views::topic(state, context, topic));
    // One address whatever the language of the interface; only what everyone can read is listed.
    if summary.state == "published" {
        page.canonical = Some(path.to_string());
    }
    page.og_type = "article";
    page.og_image = Some(og::address(
        &state.config.origin,
        summary.id,
        &summary.title,
    ));
    page.json_ld.extend(seo::topic(state, &full));
    page.breadcrumbs.push(home_crumb(state, context));
    for category in category_path {
        page.breadcrumbs
            .push((category.name.clone(), format!("/c/{}", category.slug)));
    }
    page.breadcrumbs
        .push((summary.title.clone(), seo::topic_path(summary)));
    let feed = format!("/c/{}/feed.xml", summary.category.slug);
    page.head = Some(feed_link(state, &feed, &summary.category.name));
    Ok(page)
}

/// Asked for and not refused with `q=0`. Browsers never ask for it.
fn markdown_wanted(accept: Option<&str>) -> bool {
    accept.is_some_and(|accept| {
        accept.split(',').any(|entry| {
            let mut parts = entry.split(';').map(str::trim);
            let named = parts
                .next()
                .is_some_and(|kind| kind.eq_ignore_ascii_case("text/markdown"));
            let refused = parts.any(|part| {
                part.strip_prefix("q=")
                    .and_then(|q| q.parse::<f32>().ok())
                    .is_some_and(|q| q <= 0.0)
            });
            named && !refused
        })
    })
}

/// The whole topic as Markdown for AI assistants, up to 200 posts. In English, like the forum's
/// other files for programs; the posts keep their own language.
async fn topic_markdown(
    state: &AppState,
    context: &Context,
    id: i64,
) -> Result<Response, ApiError> {
    let mut tx = state.db.begin(context).await?;
    let topic = query::summaries(&mut tx, state, context, &[id])
        .await?
        .pop()
        .ok_or_else(ApiError::not_found)?;
    let posts: Vec<(i32, String, String, String, time::OffsetDateTime, bool)> = sqlx::query_as(
        "select p.position, a.handle, a.role, p.body_md, p.created_at, p.id = t.solution_post_id is true
         from forum.posts p join forum.members a on a.id = p.author_id join forum.topics t on t.id = p.topic_id
         where p.topic_id = $1 and p.state = 'published' order by p.position limit 200",
    )
    .bind(id)
    .fetch_all(&mut *tx)
    .await?;
    drop(tx);
    let url = format!("{}{}", state.config.origin, seo::topic_path(&topic));
    let mut text = format!("# {}\n\n", topic.title);
    let solved = match (topic.kind.as_str(), topic.solved) {
        ("question", true) => ", solved",
        ("question", false) => ", not solved yet",
        _ => "",
    };
    let _ = writeln!(
        text,
        "A {}{solved} in {}. Language: {}. Replies: {}. Address: {url}",
        topic.kind, topic.category.name, topic.language, topic.reply_count
    );
    for (position, handle, role, body, at, solution) in posts {
        let staff = if role == "member" {
            ""
        } else {
            ", KmerHosting staff"
        };
        let accepted = if solution { ", accepted solution" } else { "" };
        let _ = write!(
            text,
            "\n---\n\n**{handle}** (#{position}{staff}{accepted}, {})\n\n{}\n",
            seo::date(at),
            body.trim_end()
        );
    }
    let _ = write!(
        text,
        "\n---\n\nWritten by members of the community; check important advice in the documentation: https://kmerhosting.com/docs\n\nAll pages for AI assistants: {}/llms.txt\n",
        state.config.origin
    );
    Ok((
        [
            (CONTENT_TYPE, "text/markdown; charset=utf-8"),
            (CACHE_CONTROL, "private, no-store, max-age=0"),
        ],
        text,
    )
        .into_response())
}

// Members --------------------------------------------------------------------------------------

async fn profile(
    State(state): State<Shared>,
    context: Context,
    Path(handle): Path<String>,
) -> Response {
    let result = async {
        let replies = parameter(&context, "tab").as_deref() == Some("replies");
        let number = query::filters(context.query.as_deref(), "profile").page;
        let page = number.to_string();
        let context = with_query(
            context.clone(),
            &[
                ("tab", replies.then_some("replies")),
                ("page", (number > 1).then_some(page.as_str())),
            ],
        );
        // One address per member: with the letters they chose.
        let mut moved = None;
        let build = async {
            let mut tx = state.db.begin(&context).await?;
            let found = query::profile(&mut tx, &state, &context, &handle, replies, number)
                .await?
                .ok_or_else(ApiError::not_found)?;
            if number > found.page.pages {
                return Err(ApiError::not_found());
            }
            let name = found.profile.author.handle.clone();
            if name != handle {
                moved = Some(name);
                return Err(ApiError::not_found());
            }
            let values = [("name", name.as_str())];
            let description = if found.profile.bio.is_empty() {
                say(&state, &context, "content.profile.description", &values)
            } else {
                excerpt(&crate::content::text::escape(&found.profile.bio), 160)
            };
            let title = say(&state, &context, "content.profile.title", &values);
            let mut page = Page::new(
                numbered(&state, &context, title, number),
                description,
                views::profile(&state, &context, &found),
            );
            // A name alone, or someone new, is nothing to find; neither is the list of replies,
            // which are in their topics.
            let profile = &found.profile;
            if profile.topic_count + profile.post_count > 0 && profile.author.trust_level > 0 {
                let path = format!("/u/{name}");
                page = page.indexed(if replies {
                    path
                } else {
                    with_page(&path, number)
                });
            }
            page.og_type = "profile";
            page.json_ld.push(seo::profile(&state, profile));
            page.breadcrumbs = vec![
                home_crumb(&state, &context),
                (name.clone(), format!("/u/{name}")),
            ];
            Ok(page)
        };
        let page = state
            .content
            .pages
            .get(&context, &key(&context), build)
            .await;
        if let Some(name) = moved {
            return Ok(redirect(
                StatusCode::MOVED_PERMANENTLY,
                &context.href(&format!("/u/{name}")),
            ));
        }
        Ok(page::render(&state, &context, page?))
    }
    .await;
    answer(&state, &context, result)
}

// The rest -------------------------------------------------------------------------------------

async fn search_page(State(state): State<Shared>, context: Context) -> Response {
    let result = async {
        let query = parameter(&context, "q")
            .unwrap_or_default()
            .trim()
            .to_string();
        let filters = query::filters(context.query.as_deref(), "search");
        let (results, paging) = if query.is_empty() {
            let page = Paging {
                page: 1,
                pages: 1,
                total: 0,
            };
            (Vec::new(), page)
        } else {
            safety::limit(&state, &context, "search").await?;
            search::find(&state, &context, &query, &filters).await?
        };
        let mut tx = state.db.begin(&context).await?;
        let categories = query::categories(&mut tx, &state, &context).await?;
        let title = if query.is_empty() {
            state.text(&context, "content.search.title")
        } else {
            say(
                &state,
                &context,
                "content.search.results",
                &[("query", &query)],
            )
        };
        let view = SearchPage {
            query,
            filters,
            results,
            page: paging,
            categories: categories.tree,
        };
        let page = Page::new(
            title,
            state.text(&context, "content.search.description"),
            views::search(&state, &context, &view),
        );
        Ok(page::render(&state, &context, page))
    }
    .await;
    answer(&state, &context, result)
}

async fn rules(State(state): State<Shared>, context: Context) -> Response {
    let title = state.text(&context, "content.rules.title");
    let mut page = Page::new(
        title.clone(),
        state.text(&context, "content.rules.description"),
        views::rules(&state, &context),
    )
    .indexed("/rules");
    page.breadcrumbs = vec![home_crumb(&state, &context), (title, "/rules".into())];
    page::render(&state, &context, page)
}

/// Someone who is not signed in goes to sign in and comes back; someone without a forum name
/// chooses one first.
fn members_only(context: &Context) -> Option<Response> {
    let encode =
        |text: String| -> String { form_urlencoded::byte_serialize(text.as_bytes()).collect() };
    let mut here = context.href(&context.path);
    if let Some(query) = &context.query {
        here = format!("{here}?{query}");
    }
    let here = encode(here);
    match &context.session {
        None => Some(redirect(
            StatusCode::FOUND,
            &format!("/auth/start?return_to={here}"),
        )),
        Some(session) if session.member.is_none() && context.path != "/welcome" => Some(redirect(
            StatusCode::FOUND,
            &context.href(&format!("/welcome?return_to={here}")),
        )),
        _ => None,
    }
}

/// A page whose content is one island. Never listed.
fn application(
    state: &AppState,
    context: &Context,
    title: &'static str,
    name: &str,
    props: &Value,
) -> Response {
    let title = state.text(context, title);
    let main = views::application(&title, name, props);
    let mut page = Page::new(title.clone(), "", main);
    page.breadcrumbs = vec![home_crumb(state, context), (title, context.path.clone())];
    page::render(state, context, page)
}

async fn welcome(State(state): State<Shared>, context: Context) -> Response {
    if let Some(elsewhere) = members_only(&context) {
        return elsewhere;
    }
    // Nothing left to do here: back to where they came from, on this site only.
    if context.member().is_some_and(|member| member.rules_accepted) {
        let back = parameter(&context, "return_to")
            .filter(|path| {
                path.starts_with('/')
                    && !path.starts_with("//")
                    && path.bytes().all(|b| b.is_ascii_graphic() && b != b'\\')
            })
            .unwrap_or_else(|| context.href("/"));
        return redirect(StatusCode::FOUND, &back);
    }
    application(
        &state,
        &context,
        "content.welcome.title",
        "Welcome",
        &json!({}),
    )
}

async fn new_topic(State(state): State<Shared>, context: Context) -> Response {
    if let Some(elsewhere) = members_only(&context) {
        return elsewhere;
    }
    let result = async {
        let mut tx = state.db.begin(&context).await?;
        let categories = query::categories(&mut tx, &state, &context).await?.tree;
        let props = json!({ "categories": categories });
        Ok(application(
            &state,
            &context,
            "content.new.title",
            "NewTopic",
            &props,
        ))
    }
    .await;
    answer(&state, &context, result)
}

async fn bookmarks(State(state): State<Shared>, context: Context) -> Response {
    if let Some(elsewhere) = members_only(&context) {
        return elsewhere;
    }
    let result = async {
        let scope = Scope::Bookmarks(context.require_member()?.id);
        let filters = query::filters(context.query.as_deref(), "bookmarks");
        let mut tx = state.db.begin(&context).await?;
        let (topics, page) = query::topics(&mut tx, &state, &context, &scope, &filters).await?;
        let props = json!({ "topics": topics, "page": page });
        Ok(application(
            &state,
            &context,
            "content.bookmarks.title",
            "Bookmarks",
            &props,
        ))
    }
    .await;
    answer(&state, &context, result)
}

async fn notifications(State(state): State<Shared>, context: Context) -> Response {
    members_only(&context).unwrap_or_else(|| {
        application(
            &state,
            &context,
            "content.notifications.title",
            "NotificationsPanel",
            &json!({}),
        )
    })
}

async fn settings(State(state): State<Shared>, context: Context) -> Response {
    members_only(&context).unwrap_or_else(|| {
        application(
            &state,
            &context,
            "content.settings.title",
            "SettingsPanel",
            &json!({}),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_agents_that_ask_get_markdown() {
        assert!(markdown_wanted(Some("text/markdown")));
        assert!(markdown_wanted(Some(
            "text/markdown;q=0.9, text/html;q=0.8"
        )));
        assert!(!markdown_wanted(Some("text/markdown;q=0, text/html")));
        assert!(!markdown_wanted(Some("text/html,*/*;q=0.8")));
        assert!(!markdown_wanted(None));
    }
}
