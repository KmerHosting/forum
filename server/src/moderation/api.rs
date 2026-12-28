//! `/api/staff/...` and `POST /api/reports`. Every staff handler starts with `require_staff`; the
//! SQL functions check the same thing again and write the audit log.

use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Postgres;
use sqlx::postgres::PgArguments;
use sqlx::query::{Query as SqlQuery, QueryScalar};
use time::OffsetDateTime;

use super::jobs;
use crate::app::{AppState, Shared, answer};
use crate::context::{Context, Role};
use crate::error::ApiError;
use crate::{community, content, safety, search};

type Reading<'q, T> = QueryScalar<'q, Postgres, T, PgArguments>;
type Body<T> = Result<Json<T>, JsonRejection>;
type Params<T> = Result<Query<T>, QueryRejection>;
type Id<T> = Result<Path<T>, PathRejection>;

fn invalid() -> ApiError {
    ApiError::bad_request("invalid")
}

fn body<T>(body: Body<T>) -> Result<T, ApiError> {
    body.map(|Json(value)| value).map_err(|_| invalid())
}

fn params<T>(query: Params<T>) -> Result<T, ApiError> {
    query.map(|Query(value)| value).map_err(|_| invalid())
}

/// An address that names nothing.
fn id<T>(path: Id<T>) -> Result<T, ApiError> {
    path.map(|Path(value)| value)
        .map_err(|_| ApiError::not_found())
}

/// The rows as SQL writes them, with the address of each picture.
fn dress(state: &AppState, value: &mut Value) {
    match value {
        Value::Object(object) => {
            if let Some(path) = object.remove("avatarPath") {
                let url = path.as_str().map(|path| state.media_url(path));
                object.insert("avatar".into(), url.into());
            }
            object.values_mut().for_each(|value| dress(state, value));
        }
        Value::Array(list) => list.iter_mut().for_each(|value| dress(state, value)),
        _ => {}
    }
}

async fn read(
    state: &AppState,
    context: &Context,
    query: Reading<'_, Value>,
) -> Result<Json<Value>, ApiError> {
    let mut tx = state.db.begin(context).await?;
    let mut value = query.fetch_one(&mut *tx).await?;
    dress(state, &mut value);
    Ok(Json(value))
}

async fn act(
    state: &AppState,
    context: &Context,
    query: SqlQuery<'_, Postgres, PgArguments>,
) -> Result<StatusCode, ApiError> {
    let mut tx = state.db.begin(context).await?;
    query.execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// A function that returns the members it told: their open tabs show it at once.
async fn act_and_wake(
    state: &Shared,
    context: &Context,
    query: Reading<'_, Vec<i64>>,
) -> Result<StatusCode, ApiError> {
    let mut tx = state.db.begin(context).await?;
    let members = query.fetch_one(&mut *tx).await?;
    tx.commit().await?;
    community::wake(state, &members);
    Ok(StatusCode::NO_CONTENT)
}

fn topic_url(context: &Context, id: i64, slug: &str) -> String {
    context.href(&format!("/topics/{id}/{slug}"))
}

// Reports ---------------------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReportBody {
    post_id: i64,
    reason: String,
    #[serde(default)]
    note: String,
}

pub async fn report(
    State(state): State<Shared>,
    context: Context,
    input: Body<ReportBody>,
) -> Response {
    let result = async {
        context.require_member()?;
        let input = body(input)?;
        safety::limit(&state, &context, "report").await?;
        let query = sqlx::query("select forum.report_post($1, $2, $3)")
            .bind(input.post_id)
            .bind(input.reason)
            .bind(input.note);
        act(&state, &context, query).await
    };
    answer(&state, &context, result.await)
}

#[derive(Deserialize)]
pub struct ReportsQuery {
    state: Option<String>,
    cursor: Option<i64>,
}

pub async fn reports(
    State(state): State<Shared>,
    context: Context,
    query: Params<ReportsQuery>,
) -> Response {
    let result = async {
        context.require_staff(Role::Moderator)?;
        let query = params(query)?;
        let sql = sqlx::query_scalar("select forum.staff_reports($1, $2)")
            .bind(query.state.unwrap_or_else(|| "open".into()))
            .bind(query.cursor);
        read(&state, &context, sql).await
    };
    answer(&state, &context, result.await)
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum ReportDecision {
    Resolve,
    Dismiss,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HandleReports {
    decision: ReportDecision,
    #[serde(default)]
    remove: bool,
    #[serde(default)]
    reason: String,
}

pub async fn handle_reports(
    State(state): State<Shared>,
    context: Context,
    post: Id<i64>,
    input: Body<HandleReports>,
) -> Response {
    let result = async {
        context.require_staff(Role::Moderator)?;
        let input = body(input)?;
        let query = sqlx::query_scalar("select forum.staff_handle_reports($1, $2, $3, $4)")
            .bind(id(post)?)
            .bind(match input.decision {
                ReportDecision::Resolve => "resolved",
                ReportDecision::Dismiss => "dismissed",
            })
            .bind(input.remove)
            .bind(input.reason);
        act_and_wake(&state, &context, query).await
    };
    answer(&state, &context, result.await)
}

// Review queue ----------------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct After {
    after: Option<i64>,
}

pub async fn reviews(
    State(state): State<Shared>,
    context: Context,
    query: Params<After>,
) -> Response {
    let result = async {
        context.require_staff(Role::Moderator)?;
        let sql = sqlx::query_scalar("select forum.staff_reviews($1)").bind(params(query)?.after);
        read(&state, &context, sql).await
    };
    answer(&state, &context, result.await)
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum ReviewDecision {
    Approve,
    Reject,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Review {
    decision: ReviewDecision,
    #[serde(default)]
    reason: String,
}

pub async fn review(
    State(state): State<Shared>,
    context: Context,
    post: Id<i64>,
    input: Body<Review>,
) -> Response {
    let result = async {
        context.require_staff(Role::Moderator)?;
        let (post, input) = (id(post)?, body(input)?);
        if matches!(input.decision, ReviewDecision::Reject) {
            let query = sqlx::query_scalar("select forum.staff_reject_post($1, $2)")
                .bind(post)
                .bind(input.reason);
            return act_and_wake(&state, &context, query).await;
        }
        let mut tx = state.db.begin(&context).await?;
        let mut members: Vec<i64> = sqlx::query_scalar("select forum.staff_approve_post($1)")
            .bind(post)
            .fetch_one(&mut *tx)
            .await?;
        // Now that it is public: the people who follow, are quoted or are mentioned.
        let told: Option<Vec<i64>> = sqlx::query_scalar("select forum.notify_post($1)")
            .bind(post)
            .fetch_one(&mut *tx)
            .await?;
        let topic: i64 = sqlx::query_scalar("select topic_id from forum.posts where id = $1")
            .bind(post)
            .fetch_one(&mut *tx)
            .await?;
        tx.commit().await?;
        members.extend(told.unwrap_or_default());
        community::wake(&state, &members);
        search::changed(&state, topic);
        Ok(StatusCode::NO_CONTENT)
    };
    answer(&state, &context, result.await)
}

// Members ---------------------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct MembersQuery {
    #[serde(default)]
    q: String,
    filter: Option<String>,
    page: Option<i32>,
}

pub async fn members(
    State(state): State<Shared>,
    context: Context,
    query: Params<MembersQuery>,
) -> Response {
    let result = async {
        context.require_staff(Role::Moderator)?;
        let query = params(query)?;
        let sql = sqlx::query_scalar("select forum.staff_members($1, $2, $3)")
            .bind(query.q)
            .bind(query.filter)
            .bind(query.page);
        read(&state, &context, sql).await
    };
    answer(&state, &context, result.await)
}

pub async fn member(State(state): State<Shared>, context: Context, handle: Id<String>) -> Response {
    let result = async {
        context.require_staff(Role::Moderator)?;
        let sql = sqlx::query_scalar("select forum.staff_member($1)").bind(id(handle)?);
        read(&state, &context, sql).await
    };
    answer(&state, &context, result.await)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sanction {
    kind: String,
    /// None: no end.
    days: Option<i64>,
    reason: String,
}

pub async fn sanction(
    State(state): State<Shared>,
    context: Context,
    handle: Id<String>,
    input: Body<Sanction>,
) -> Response {
    let result = async {
        context.require_staff(Role::Moderator)?;
        let input = body(input)?;
        let until = match input.days {
            Some(days) if (1..=730).contains(&days) => {
                Some(OffsetDateTime::now_utc() + time::Duration::days(days))
            }
            Some(_) => return Err(invalid()),
            None => None,
        };
        let query = sqlx::query_scalar("select forum.staff_sanction($1, $2, $3, $4)")
            .bind(id(handle)?)
            .bind(input.kind)
            .bind(until)
            .bind(input.reason);
        let done = act_and_wake(&state, &context, query).await?;
        if let Some(until) = until {
            jobs::sanction_until(until);
        }
        Ok(done)
    };
    answer(&state, &context, result.await)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reason {
    #[serde(default)]
    reason: String,
}

pub async fn lift_sanction(
    State(state): State<Shared>,
    context: Context,
    sanction: Id<i64>,
    input: Body<Reason>,
) -> Response {
    let result = async {
        context.require_staff(Role::Moderator)?;
        let query = sqlx::query_scalar("select forum.staff_lift_sanction($1, $2)")
            .bind(id(sanction)?)
            .bind(body(input)?.reason);
        act_and_wake(&state, &context, query).await
    };
    answer(&state, &context, result.await)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewRole {
    role: String,
}

pub async fn set_role(
    State(state): State<Shared>,
    context: Context,
    handle: Id<String>,
    input: Body<NewRole>,
) -> Response {
    let result = async {
        context.require_staff(Role::Admin)?;
        let query = sqlx::query_scalar("select forum.staff_set_role($1, $2)")
            .bind(id(handle)?)
            .bind(body(input)?.role);
        act_and_wake(&state, &context, query).await
    };
    answer(&state, &context, result.await)
}

// Topics ----------------------------------------------------------------------------------------

pub async fn topic(State(state): State<Shared>, context: Context, topic: Id<i64>) -> Response {
    let result = async {
        context.require_staff(Role::Moderator)?;
        let sql = sqlx::query_scalar("select forum.staff_topic($1)").bind(id(topic)?);
        read(&state, &context, sql).await
    };
    answer(&state, &context, result.await)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TopicFlags {
    pinned: Option<bool>,
    locked: Option<bool>,
    #[serde(default)]
    reason: String,
}

pub async fn set_topic(
    State(state): State<Shared>,
    context: Context,
    topic: Id<i64>,
    input: Body<TopicFlags>,
) -> Response {
    let result = async {
        context.require_staff(Role::Moderator)?;
        let input = body(input)?;
        let query = sqlx::query("select forum.staff_set_topic($1, $2, $3, $4)")
            .bind(id(topic)?)
            .bind(input.pinned)
            .bind(input.locked)
            .bind(input.reason);
        act(&state, &context, query).await
    };
    answer(&state, &context, result.await)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MoveTopic {
    category: String,
    kind: Option<String>,
    #[serde(default)]
    reason: String,
}

pub async fn move_topic(
    State(state): State<Shared>,
    context: Context,
    topic: Id<i64>,
    input: Body<MoveTopic>,
) -> Response {
    let result = async {
        context.require_staff(Role::Moderator)?;
        let input = body(input)?;
        let query = sqlx::query("select forum.staff_move_topic($1, $2, $3, $4)")
            .bind(id(topic)?)
            .bind(input.category)
            .bind(input.kind)
            .bind(input.reason);
        act(&state, &context, query).await
    };
    answer(&state, &context, result.await)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MergeTopic {
    into: i64,
    #[serde(default)]
    reason: String,
}

pub async fn merge_topic(
    State(state): State<Shared>,
    context: Context,
    topic: Id<i64>,
    input: Body<MergeTopic>,
) -> Response {
    let result = async {
        context.require_staff(Role::Moderator)?;
        let input = body(input)?;
        let mut tx = state.db.begin(&context).await?;
        sqlx::query("select forum.staff_merge_topics($1, $2, $3)")
            .bind(id(topic)?)
            .bind(input.into)
            .bind(input.reason)
            .execute(&mut *tx)
            .await?;
        let slug: String = sqlx::query_scalar("select slug from forum.topics where id = $1")
            .bind(input.into)
            .fetch_one(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(Json(
            json!({ "id": input.into, "url": topic_url(&context, input.into, &slug) }),
        ))
    };
    answer(&state, &context, result.await)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SplitTopic {
    positions: Vec<i32>,
    title: String,
    category: String,
    kind: String,
    #[serde(default)]
    reason: String,
}

pub async fn split_topic(
    State(state): State<Shared>,
    context: Context,
    topic: Id<i64>,
    input: Body<SplitTopic>,
) -> Response {
    let result = async {
        context.require_staff(Role::Moderator)?;
        let input = body(input)?;
        let title = input.title.split_whitespace().collect::<Vec<_>>().join(" ");
        let slug = content::text::slugify(&title);
        let mut tx = state.db.begin(&context).await?;
        let new: i64 =
            sqlx::query_scalar("select forum.staff_split_topic($1, $2, $3, $4, $5, $6, $7)")
                .bind(id(topic)?)
                .bind(input.positions)
                .bind(title)
                .bind(&slug)
                .bind(input.category)
                .bind(input.kind)
                .bind(input.reason)
                .fetch_one(&mut *tx)
                .await?;
        tx.commit().await?;
        search::changed(&state, new);
        Ok(Json(
            json!({ "id": new, "url": topic_url(&context, new, &slug) }),
        ))
    };
    answer(&state, &context, result.await)
}

// Administration --------------------------------------------------------------------------------

pub async fn overview(State(state): State<Shared>, context: Context) -> Response {
    let result = async {
        context.require_staff(Role::Moderator)?;
        read(
            &state,
            &context,
            sqlx::query_scalar("select forum.staff_overview()"),
        )
        .await
    };
    answer(&state, &context, result.await)
}

pub async fn categories(State(state): State<Shared>, context: Context) -> Response {
    let result = async {
        context.require_staff(Role::Moderator)?;
        read(
            &state,
            &context,
            sqlx::query_scalar("select forum.staff_categories()"),
        )
        .await
    };
    answer(&state, &context, result.await)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CategoryBody {
    /// Only for a new one: the address of a category does not change.
    slug: Option<String>,
    name: String,
    #[serde(default)]
    description: String,
    icon: String,
    parent: Option<String>,
    topic_kinds: Vec<String>,
    post_role: String,
    docs_url: Option<String>,
    #[serde(default)]
    prefers_support: bool,
}

async fn save_category(
    state: &AppState,
    context: &Context,
    category: Option<i64>,
    input: CategoryBody,
) -> Result<Json<Value>, ApiError> {
    let mut tx = state.db.begin(context).await?;
    let value: Value = sqlx::query_scalar(
        "select forum.staff_save_category($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
    )
    .bind(category)
    .bind(input.slug)
    .bind(input.name)
    .bind(input.description)
    .bind(input.icon)
    .bind(input.parent)
    .bind(input.topic_kinds)
    .bind(input.post_role)
    .bind(input.docs_url)
    .bind(input.prefers_support)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(value))
}

pub async fn create_category(
    State(state): State<Shared>,
    context: Context,
    input: Body<CategoryBody>,
) -> Response {
    let result = async {
        context.require_staff(Role::Admin)?;
        let saved = save_category(&state, &context, None, body(input)?).await?;
        Ok((StatusCode::CREATED, saved))
    };
    answer(&state, &context, result.await)
}

pub async fn update_category(
    State(state): State<Shared>,
    context: Context,
    category: Id<i64>,
    input: Body<CategoryBody>,
) -> Response {
    let result = async {
        context.require_staff(Role::Admin)?;
        save_category(&state, &context, Some(id(category)?), body(input)?).await
    };
    answer(&state, &context, result.await)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Order {
    slugs: Vec<String>,
}

pub async fn order_categories(
    State(state): State<Shared>,
    context: Context,
    input: Body<Order>,
) -> Response {
    let result = async {
        context.require_staff(Role::Admin)?;
        let query = sqlx::query("select forum.staff_order_categories($1)").bind(body(input)?.slugs);
        act(&state, &context, query).await
    };
    answer(&state, &context, result.await)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Archived {
    archived: bool,
}

pub async fn archive_category(
    State(state): State<Shared>,
    context: Context,
    category: Id<i64>,
    input: Body<Archived>,
) -> Response {
    let result = async {
        context.require_staff(Role::Admin)?;
        let query = sqlx::query("select forum.staff_archive_category($1, $2)")
            .bind(id(category)?)
            .bind(body(input)?.archived);
        act(&state, &context, query).await
    };
    answer(&state, &context, result.await)
}

#[derive(Deserialize)]
pub struct TagsQuery {
    #[serde(default)]
    q: String,
    page: Option<i32>,
}

pub async fn tags(
    State(state): State<Shared>,
    context: Context,
    query: Params<TagsQuery>,
) -> Response {
    let result = async {
        context.require_staff(Role::Moderator)?;
        let query = params(query)?;
        let sql = sqlx::query_scalar("select forum.staff_tags($1, $2)")
            .bind(query.q)
            .bind(query.page);
        read(&state, &context, sql).await
    };
    answer(&state, &context, result.await)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TagName {
    slug: String,
}

pub async fn rename_tag(
    State(state): State<Shared>,
    context: Context,
    tag: Id<String>,
    input: Body<TagName>,
) -> Response {
    let result = async {
        context.require_staff(Role::Moderator)?;
        let query = sqlx::query("select forum.staff_rename_tag($1, $2)")
            .bind(id(tag)?)
            .bind(body(input)?.slug);
        act(&state, &context, query).await
    };
    answer(&state, &context, result.await)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Blocked {
    blocked: bool,
}

pub async fn block_tag(
    State(state): State<Shared>,
    context: Context,
    tag: Id<String>,
    input: Body<Blocked>,
) -> Response {
    let result = async {
        context.require_staff(Role::Moderator)?;
        let query = sqlx::query("select forum.staff_block_tag($1, $2)")
            .bind(id(tag)?)
            .bind(body(input)?.blocked);
        act(&state, &context, query).await
    };
    answer(&state, &context, result.await)
}

#[derive(Deserialize)]
pub struct Before {
    before: Option<i64>,
}

pub async fn words(
    State(state): State<Shared>,
    context: Context,
    query: Params<Before>,
) -> Response {
    let result = async {
        context.require_staff(Role::Moderator)?;
        let sql =
            sqlx::query_scalar("select forum.staff_word_rules($1)").bind(params(query)?.before);
        read(&state, &context, sql).await
    };
    answer(&state, &context, result.await)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Word {
    pattern: String,
    #[serde(rename = "match")]
    kind: String,
    action: String,
}

pub async fn add_word(
    State(state): State<Shared>,
    context: Context,
    input: Body<Word>,
) -> Response {
    let result = async {
        context.require_staff(Role::Moderator)?;
        let input = body(input)?;
        let mut tx = state.db.begin(&context).await?;
        let new: i64 = sqlx::query_scalar("select forum.staff_add_word_rule($1, $2, $3)")
            .bind(input.pattern)
            .bind(input.kind)
            .bind(input.action)
            .fetch_one(&mut *tx)
            .await?;
        tx.commit().await?;
        state.limits.refresh();
        Ok((StatusCode::CREATED, Json(json!({ "id": new }))))
    };
    answer(&state, &context, result.await)
}

pub async fn remove_word(State(state): State<Shared>, context: Context, word: Id<i64>) -> Response {
    let result = async {
        context.require_staff(Role::Moderator)?;
        let query = sqlx::query("select forum.staff_remove_word_rule($1)").bind(id(word)?);
        let done = act(&state, &context, query).await?;
        state.limits.refresh();
        Ok(done)
    };
    answer(&state, &context, result.await)
}

pub async fn settings(State(state): State<Shared>, context: Context) -> Response {
    let result = async {
        context.require_staff(Role::Admin)?;
        read(
            &state,
            &context,
            sqlx::query_scalar("select forum.staff_settings()"),
        )
        .await
    };
    answer(&state, &context, result.await)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Setting {
    value: Value,
}

pub async fn save_setting(
    State(state): State<Shared>,
    context: Context,
    key: Id<String>,
    input: Body<Setting>,
) -> Response {
    let result = async {
        context.require_staff(Role::Admin)?;
        let (key, value) = (id(key)?, body(input)?.value);
        let query = sqlx::query("select forum.staff_save_setting($1, $2)")
            .bind(&key)
            .bind(&value);
        let done = act(&state, &context, query).await?;
        state.limits.refresh();
        if key == "embeddings_enabled" {
            state.search.set_enabled(value == Value::Bool(true));
        }
        Ok(done)
    };
    answer(&state, &context, result.await)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditQuery {
    before: Option<i64>,
    actor: Option<String>,
    target_type: Option<String>,
    target_id: Option<String>,
}

pub async fn audit(
    State(state): State<Shared>,
    context: Context,
    query: Params<AuditQuery>,
) -> Response {
    let result = async {
        context.require_staff(Role::Moderator)?;
        let query = params(query)?;
        let sql = sqlx::query_scalar("select forum.staff_audit($1, $2, $3, $4)")
            .bind(query.before)
            .bind(query.actor)
            .bind(query.target_type)
            .bind(query.target_id);
        read(&state, &context, sql).await
    };
    answer(&state, &context, result.await)
}

// Addresses -------------------------------------------------------------------------------------

pub async fn addresses(State(state): State<Shared>, context: Context) -> Response {
    let result = async {
        context.require_staff(Role::Moderator)?;
        read(
            &state,
            &context,
            sqlx::query_scalar("select forum.staff_addresses()"),
        )
        .await
    };
    answer(&state, &context, result.await)
}

pub async fn lift_address(
    State(state): State<Shared>,
    context: Context,
    name: Id<String>,
    input: Body<Reason>,
) -> Response {
    let result = async {
        context.require_staff(Role::Moderator)?;
        let query = sqlx::query("select forum.staff_lift_address($1, $2)")
            .bind(id(name)?)
            .bind(body(input)?.reason);
        act(&state, &context, query).await
    };
    answer(&state, &context, result.await)
}

pub async fn post_address(
    State(state): State<Shared>,
    context: Context,
    post: Id<i64>,
) -> Response {
    let result = async {
        context.require_staff(Role::Moderator)?;
        let sql = sqlx::query_scalar("select forum.staff_post_address($1)").bind(id(post)?);
        read(&state, &context, sql).await
    };
    answer(&state, &context, result.await)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BanAddress {
    days: i32,
    reason: String,
}

pub async fn ban_address(
    State(state): State<Shared>,
    context: Context,
    post: Id<i64>,
    input: Body<BanAddress>,
) -> Response {
    let result = async {
        context.require_staff(Role::Moderator)?;
        let input = body(input)?;
        let query = sqlx::query("select forum.staff_ban_address($1, $2, $3)")
            .bind(id(post)?)
            .bind(input.days)
            .bind(input.reason);
        act(&state, &context, query).await
    };
    answer(&state, &context, result.await)
}
