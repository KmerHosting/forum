//! The queries of the search. All run as the visitor, with a time limit, on published topics.

use std::collections::HashMap;

use super::engine::Vector;
use super::highlight::{START, STOP};
use super::rank::Hit;
use crate::app::AppState;
use crate::content::model::Filters;
use crate::context::Context;
use crate::db::Tx;
use crate::error::ApiError;

/// With fewer topics than this, the search also accepts nearly the same words.
pub const ENOUGH: usize = 5;
/// Meanings further than this from the question say nothing. Texts of e5 models are all between
/// 0.7 and 1, whatever they say, so the closest one also sets how far the others may be.
const MIN_SIMILARITY: f64 = 0.80;
const MAX_DISTANCE_TO_BEST: f64 = 0.06;

/// What a result must be, besides matching the words.
#[derive(Default)]
pub struct Scope {
    category: Option<String>,
    kind: Option<String>,
    language: Option<String>,
    status: Option<String>,
    tag: Option<String>,
}

impl Scope {
    pub fn new(filters: &Filters, category: Option<String>) -> Self {
        Self {
            category,
            kind: filters.kind.clone(),
            language: filters.language.clone(),
            status: filters.status.clone(),
            tag: filters.tag.clone(),
        }
    }
}

/// The conditions of a `Scope` on a topic `t`: parameters 3 to 7.
macro_rules! scope {
    () => {
        " t.state = 'published'
          and ($3::text is null or t.category_id in (select c.id from forum.categories c left join forum.categories r on r.id = c.parent_id where $3 in (c.slug, r.slug)))
          and ($4::text is null or t.kind = $4)
          and ($5::text is null or t.language = $5)
          and ($6::text is null or case $6 when 'solved' then t.kind = 'question' and t.solution_post_id is not null
                when 'unsolved' then t.kind = 'question' and t.solution_post_id is null else t.idea_status = $6 end)
          and ($7::text is null or exists (select 1 from forum.topic_tags x join forum.tags g on g.id = x.tag_id where x.topic_id = t.id and g.slug = $7)) "
    };
}

pub async fn begin(state: &AppState, context: &Context) -> Result<Tx, ApiError> {
    let mut tx = state.db.begin(context).await?;
    sqlx::query(
        "select set_config('statement_timeout', '2000', true), set_config('pg_trgm.word_similarity_threshold', '0.5', true)",
    )
    .execute(&mut *tx)
    .await?;
    Ok(tx)
}

type Row = (i64, Option<i32>);

fn hits(rows: Vec<Row>) -> Vec<Hit> {
    rows.into_iter()
        .map(|(topic, position)| Hit { topic, position })
        .collect()
}

/// Every word, in the title and tags or in one post. A word of the title counts more. A frequent
/// word is ranked among the first few thousand matches only.
pub async fn strict(
    tx: &mut Tx,
    language: &str,
    text: &str,
    scope: &Scope,
) -> Result<Vec<Hit>, ApiError> {
    let rows: Vec<Row> = sqlx::query_as(concat!(
        "with q as materialized (select forum.search_query($1, $2) as query),
         found as (
           (select t.id as topic_id, null::integer as position, ts_rank(t.search, q.query) * 3 as points
            from q, forum.topics t where t.search @@ q.query and", scope!(), "limit 2000)
           union all
           (select p.topic_id, p.position, ts_rank(p.search, q.query)
            from q, forum.posts p join forum.topics t on t.id = p.topic_id
            where p.search @@ q.query and p.state = 'published' and", scope!(), "limit 3000))
         select f.topic_id, (array_agg(f.position order by f.points desc, f.position nulls first))[1]
         from found f group by f.topic_id order by max(f.points) + 0.1 * least(sum(f.points), 1) desc, f.topic_id desc limit 200"
    ))
    .bind(language)
    .bind(text)
    .bind(&scope.category)
    .bind(&scope.kind)
    .bind(&scope.language)
    .bind(&scope.status)
    .bind(&scope.tag)
    .fetch_all(&mut **tx)
    .await?;
    Ok(hits(rows))
}

/// Half of the words at least, a title written nearly the same way, or, for languages without
/// spaces, the same characters in a title or in one of the last 20,000 posts.
pub async fn loose(
    tx: &mut Tx,
    language: &str,
    text: &str,
    scope: &Scope,
) -> Result<Vec<Hit>, ApiError> {
    let pattern = has_no_spaces(text).then(|| {
        let escaped = text
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        format!("%{}%", escaped.replace(' ', "%"))
    });
    let rows: Vec<Row> = sqlx::query_as(concat!(
        "with words as materialized (
           select array_agg(forum.search_query($1, w.word)) as queries, count(*)::integer as n
           from (select u.word from unnest(string_to_array($2, ' ')) with ordinality u(word, place)
                 where u.word !~ '^-' and numnode(plainto_tsquery(forum.text_config($1), u.word)) > 0 order by u.place limit 12) w),
         any_word as materialized (
           select (select string_agg('(' || x::text || ')', ' | ') from unnest(w.queries) x where numnode(x) > 0)::tsquery as query, w.queries, w.n from words w),
         found as (
           (select t.id as topic_id, null::integer as position, 1.5 * (select count(*) from unnest(a.queries) x where t.search @@ x) / a.n + ts_rank(t.search, a.query) as points
            from any_word a, forum.topics t where t.search @@ a.query and", scope!(), "limit 2000)
           union all
           (select p.topic_id, p.position, 1.0 * (select count(*) from unnest(a.queries) x where p.search @@ x) / a.n + ts_rank(p.search, a.query)
            from any_word a, forum.posts p join forum.topics t on t.id = p.topic_id
            where p.search @@ a.query and p.state = 'published' and", scope!(), "limit 3000)
           union all
           (select t.id, null, 1.2 * extensions.word_similarity($2, t.title) from forum.topics t
            where $2 operator(extensions.<%) t.title and", scope!(), "limit 500)
           union all
           (select t.id, null, 2 from forum.topics t where $8::text is not null and t.title ilike $8 and", scope!(), "limit 200)
           union all
           (select p.topic_id, p.position, 1 from (select r.* from forum.posts r where $8::text is not null order by r.id desc limit 20000) p
            join forum.topics t on t.id = p.topic_id where p.body_md ilike $8 and p.state = 'published' and", scope!(), "limit 200))
         select f.topic_id, (array_agg(f.position order by f.points desc, f.position nulls first))[1]
         from found f where f.points >= 0.5 group by f.topic_id order by max(f.points) desc, f.topic_id desc limit 100"
    ))
    .bind(language)
    .bind(text)
    .bind(&scope.category)
    .bind(&scope.kind)
    .bind(&scope.language)
    .bind(&scope.status)
    .bind(&scope.tag)
    .bind(pattern)
    .fetch_all(&mut **tx)
    .await?;
    Ok(hits(rows))
}

/// Topics whose meaning is closest. Compares with every embedding: 384 numbers per topic take
/// about a millisecond per thousand topics, so an index (hnsw, vector_cosine_ops) becomes useful
/// around 50,000 topics.
pub async fn nearest(tx: &mut Tx, vector: Vector, scope: &Scope) -> Result<Vec<Hit>, ApiError> {
    let rows: Vec<(i64, f64)> = sqlx::query_as(concat!(
        "select t.id, 1 - (e.embedding operator(extensions.<=>) $1::text::extensions.vector) as similarity
         from forum.embeddings e join forum.topics t on t.id = e.topic_id
         where e.model = $2 and", scope!(), "
         order by e.embedding operator(extensions.<=>) $1::text::extensions.vector limit 40"
    ))
    .bind(vector.literal())
    .bind(&vector.model)
    .bind(&scope.category)
    .bind(&scope.kind)
    .bind(&scope.language)
    .bind(&scope.status)
    .bind(&scope.tag)
    .fetch_all(&mut **tx)
    .await?;
    let best = rows.first().map_or(0.0, |(_, similarity)| *similarity);
    let least = MIN_SIMILARITY.max(best - MAX_DISTANCE_TO_BEST);
    Ok(rows
        .into_iter()
        .take_while(|(_, similarity)| *similarity >= least)
        .map(|(topic, _)| Hit {
            topic,
            position: None,
        })
        .collect())
}

/// The part of each post that shows the words found, as plain text with START and STOP around
/// them, or its beginning.
pub async fn snippets(
    tx: &mut Tx,
    language: &str,
    text: &str,
    hits: &[Hit],
) -> Result<HashMap<i64, String>, ApiError> {
    if hits.is_empty() {
        return Ok(HashMap::new());
    }
    let topics: Vec<i64> = hits.iter().map(|hit| hit.topic).collect();
    let positions: Vec<i32> = hits.iter().map(|hit| hit.position.unwrap_or(1)).collect();
    let options = format!(
        "StartSel={START}, StopSel={STOP}, MaxFragments=2, MaxWords=28, MinWords=10, FragmentDelimiter=\" … \""
    );
    let rows: Vec<(i64, String, String)> = sqlx::query_as(
        "select w.topic_id, b.body, ts_headline(forum.text_config(t.language), b.body, forum.search_query($1, $2), $5)
         from unnest($3::bigint[], $4::integer[]) w(topic_id, position)
         join forum.topics t on t.id = w.topic_id join forum.posts p on p.topic_id = w.topic_id and p.position = w.position
         cross join lateral (select left(regexp_replace(regexp_replace(regexp_replace(left(p.body_md, 12000), '!?\\[([^\\]]*)\\]\\([^)]*\\)', '\\1', 'g'),
           '(^|\\n)[ \\t]*[>#]+', '\\1', 'g'), '[*`|~\\\\\\ue000\\ue001]+', '', 'g'), 8000) as body) b",
    )
    .bind(language)
    .bind(text)
    .bind(topics)
    .bind(positions)
    .bind(options)
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(topic, body, headline)| {
            // Without spaces, ts_headline would mark pieces of words.
            let raw = if headline.contains(START) && !has_no_spaces(text) {
                headline
            } else {
                body
            };
            (topic, raw)
        })
        .collect())
}

/// Chinese, Japanese, Korean, Thai, Lao, Khmer or Burmese: words do not stand between spaces, or
/// carry endings no dictionary here removes.
pub fn has_no_spaces(text: &str) -> bool {
    text.chars().any(|c| {
        matches!(c,
            '\u{0e00}'..='\u{0eff}' | '\u{1000}'..='\u{109f}' | '\u{1100}'..='\u{11ff}' | '\u{1780}'..='\u{17ff}'
            | '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}' | '\u{f900}'..='\u{faff}'
            | '\u{20000}'..='\u{3ffff}')
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_without_spaces() {
        for text in ["域名", "ドメイン", "도메인", "โดเมน"] {
            assert!(has_no_spaces(text), "{text}");
        }
        for text in ["domain name", "où", "домен", "نطاق"] {
            assert!(!has_no_spaces(text), "{text}");
        }
    }
}
