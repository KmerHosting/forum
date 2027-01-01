//! The HTML of the public pages, from the shapes of model.rs. Owned with the styles of
//! web/src/styles: the classes are the forum's own (`kf-…`) or Carbon's (`cds--…`). Every page can
//! be read and navigated without JavaScript; the islands replace or enrich small parts.

use form_urlencoded::Serializer;
use maud::{Html, html};
use serde_json::{Value, json};

use super::model::*;
use crate::app::AppState;
use crate::context::Context;
use crate::page::{island, raw, time_tag};

#[path = "icons.rs"]
pub mod icons;

const KINDS: [&str; 5] = ["question", "discussion", "tutorial", "idea", "announcement"];
const IDEA_STATUSES: [&str; 5] = ["open", "planned", "in_progress", "done", "declined"];

/// The languages by their own names, in the order of `locale::SUPPORTED`.
const LANGUAGES: [(&str, &str); 26] = [
    ("en", "English"),
    ("fr", "Français"),
    ("es", "Español"),
    ("pt", "Português"),
    ("de", "Deutsch"),
    ("zh-Hans", "简体中文"),
    ("zh-Hant", "繁體中文"),
    ("ar", "العربية"),
    ("hi", "हिन्दी"),
    ("bn", "বাংলা"),
    ("id", "Bahasa Indonesia"),
    ("ja", "日本語"),
    ("ru", "Русский"),
    ("it", "Italiano"),
    ("ko", "한국어"),
    ("tr", "Türkçe"),
    ("vi", "Tiếng Việt"),
    ("ur", "اردو"),
    ("nl", "Nederlands"),
    ("pl", "Polski"),
    ("fa", "فارسی"),
    ("ta", "தமிழ்"),
    ("te", "తెలుగు"),
    ("mr", "मराठी"),
    ("gu", "ગુજરાતી"),
    ("pa", "ਪੰਜਾਬੀ"),
];

pub fn language_name(code: &str) -> &str {
    LANGUAGES
        .iter()
        .find(|(known, _)| *known == code)
        .map_or(code, |(_, name)| name)
}

/// A Carbon icon, hidden from screen readers: the text beside it says the same. An unknown name
/// (an icon an administrator typed) shows the forum's own.
pub fn icon(name: &str, size: u8) -> Html {
    let find = |name: &str| {
        icons::ICONS
            .binary_search_by(|(known, _, _)| (*known).cmp(name))
            .ok()
            .map(|index| icons::ICONS[index])
    };
    let (_, view_box, markup) = find(name).or_else(|| find("Forum")).unwrap_or_default();
    html! {
        svg.kf-icon width=(size) height=(size) viewBox=(view_box) fill="currentColor" aria-hidden="true" focusable="false" {
            (raw(markup.to_string()))
        }
    }
}

/// Texts, links and small parts shared by the pages.
struct Ui<'a> {
    state: &'a AppState,
    context: &'a Context,
}

impl Ui<'_> {
    fn t(&self, key: &'static str) -> String {
        self.state.text(self.context, key)
    }

    fn with(&self, key: &'static str, values: &[(&str, &str)]) -> String {
        self.state.messages.format(self.context.locale, key, values)
    }

    fn href(&self, path: &str) -> String {
        self.context.href(path)
    }

    fn sign_in(&self) -> String {
        let mut here = self.href(&self.context.path);
        if let Some(query) = &self.context.query {
            here = format!("{here}?{query}");
        }
        address("/auth/start", &[("return_to", Some(&here))])
    }

    fn topic_href(&self, topic: &TopicSummary) -> String {
        self.href(&format!("/topics/{}/{}", topic.id, topic.slug))
    }

    fn member_href(&self, handle: &str) -> String {
        self.href(&format!("/u/{handle}"))
    }

    fn kind(&self, kind: &str) -> String {
        self.t(match kind {
            "discussion" => "ui.kind.discussion",
            "tutorial" => "ui.kind.tutorial",
            "idea" => "ui.kind.idea",
            "announcement" => "ui.kind.announcement",
            _ => "ui.kind.question",
        })
    }

    fn idea_status(&self, status: &str) -> String {
        self.t(match status {
            "planned" => "ui.idea.planned",
            "in_progress" => "ui.idea.in_progress",
            "done" => "ui.idea.done",
            "declined" => "ui.idea.declined",
            _ => "ui.idea.open",
        })
    }

    fn sort(&self, sort: &str) -> String {
        self.t(match sort {
            "new" => "ui.sort.new",
            "top" => "ui.sort.top",
            "unanswered" => "ui.sort.unanswered",
            "relevance" => "ui.sort.relevance",
            _ => "ui.sort.active",
        })
    }

    fn trust(&self, level: i16) -> String {
        self.t(match level {
            0 => "ui.trust.new",
            1 => "ui.trust.member",
            2 => "ui.trust.regular",
            3 => "ui.trust.trusted",
            _ => "ui.trust.staff",
        })
    }

    /// The label of a team member. Members have none.
    fn staff_badge(&self, role: &str) -> Html {
        let label = match role {
            "admin" => self.t("ui.staff"),
            "moderator" => self.t("ui.moderator"),
            _ => return html! {},
        };
        html! { span.kf-team { (icon("CheckmarkFilled", 14)) (label) } }
    }

    /// A state is a dot and a text.
    fn dot(&self, tone: &str, text: &str) -> Html {
        html! { span class=(format!("kf-dot kf-dot--{tone}")) { (text) } }
    }

    /// Where a topic stands: waiting for a review, solved, or the status of an idea.
    fn topic_state(&self, topic: &TopicSummary) -> Html {
        html! {
            @if topic.state == "held" {
                (self.dot("warning", &self.t("ui.state.held")))
            } @else if topic.state == "deleted" {
                (self.dot("error", &self.t("ui.state.deleted")))
            } @else if topic.solved {
                (self.dot("success", &self.t("ui.state.solved")))
            } @else if let Some(status) = &topic.idea_status {
                (self.dot(idea_tone(status), &self.idea_status(status)))
            }
        }
    }

    fn pinned_and_locked(&self, topic: &TopicSummary) -> Html {
        html! {
            @if topic.pinned {
                span.kf-flag title=(self.t("ui.state.pinned")) {
                    (icon("Pin", 16)) span.cds--visually-hidden { (self.t("ui.state.pinned")) }
                }
            }
            @if topic.locked {
                span.kf-flag title=(self.t("ui.state.locked")) {
                    (icon("Locked", 16)) span.cds--visually-hidden { (self.t("ui.state.locked")) }
                }
            }
        }
    }

    fn stat(&self, name: &str, label: &str, value: i64) -> Html {
        html! {
            span.kf-stat title=(format!("{label}: {value}")) {
                (icon(name, 16))
                span.cds--visually-hidden { (label) ": " }
                (compact(value))
            }
        }
    }

    fn tag_links(&self, tags: &[String]) -> Html {
        html! {
            @if !tags.is_empty() {
                ul.kf-tags aria-label=(self.t("ui.tags.title")) {
                    @for tag in tags {
                        li { a.kf-tag data-kh-track="topic_row.tag" href=(self.href(&format!("/tags/{tag}"))) { (tag) } }
                    }
                }
            }
        }
    }

    /// One line of a topic list. The title's link covers the whole line.
    fn topic_row(&self, topic: &TopicSummary) -> Html {
        html! {
            li.kf-row {
                (avatar(&topic.author, ""))
                div.kf-row__body {
                    h3.kf-row__title lang=(topic.language) dir="auto" {
                        a data-kh-track="topic_row.title" href=(self.topic_href(topic)) { (topic.title) }
                        (self.pinned_and_locked(topic))
                    }
                    @if !topic.excerpt.is_empty() {
                        p.kf-row__excerpt lang=(topic.language) dir="auto" { (topic.excerpt) }
                    }
                    div.kf-row__meta {
                        (self.topic_state(topic))
                        a.kf-row__category data-kh-track="topic_row.category" href=(self.href(&format!("/c/{}", topic.category.slug))) { (topic.category.name) }
                        a data-kh-track="topic_row.author" href=(self.member_href(&topic.author.handle)) { (topic.author.handle) }
                        span title=(self.t("ui.topic.last_activity")) { (time_tag(topic.last_activity_at)) }
                        (self.tag_links(&topic.tags))
                    }
                }
                div.kf-row__stats {
                    (self.stat("Chat", &self.t("ui.stat.replies"), topic.reply_count.into()))
                    (self.stat("ThumbsUp", &self.t("ui.stat.votes"), topic.score.into()))
                    (self.stat("View", &self.t("ui.stat.views"), topic.view_count.into()))
                }
            }
        }
    }

    fn topic_rows(&self, topics: &[TopicSummary]) -> Html {
        html! { ul.kf-rows { @for topic in topics { (self.topic_row(topic)) } } }
    }

    fn pagination(&self, page: &Paging, link: impl Fn(i64) -> String) -> Html {
        if page.pages <= 1 {
            return html! {};
        }
        let near =
            |number: &i64| *number == 1 || *number == page.pages || (number - page.page).abs() <= 1;
        let first = (page.page - 1).max(1);
        let last = (page.page + 1).min(page.pages);
        let numbers: Vec<i64> = std::iter::once(1)
            .chain(first..=last)
            .chain(std::iter::once(page.pages))
            .filter(near)
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        html! {
            nav.kf-pages aria-label=(self.t("ui.pages.label")) {
                @if page.page > 1 {
                    a.kf-pages__step data-kh-track="pages.previous" rel="prev" href=(link(page.page - 1)) {
                        (icon("ChevronLeft", 16)) (self.t("ui.pages.previous"))
                    }
                }
                ol {
                    @for (index, number) in numbers.iter().enumerate() {
                        @if index > 0 && number - numbers[index - 1] > 1 { li.kf-pages__gap aria-hidden="true" { "…" } }
                        li {
                            a data-kh-track="pages.number" href=(link(*number)) aria-current=[(*number == page.page).then_some("page")]
                                aria-label=(self.with("ui.pages.number", &[("page", &number.to_string())])) { (number) }
                        }
                    }
                }
                @if page.page < page.pages {
                    a.kf-pages__step data-kh-track="pages.next" rel="next" href=(link(page.page + 1)) {
                        (self.t("ui.pages.next")) (icon("ChevronRight", 16))
                    }
                }
            }
        }
    }

    fn empty(&self, name: &str, title: &str, text: &str, action: Html) -> Html {
        html! {
            div.kf-empty {
                span.kf-notice__icon { (icon(name, 24)) }
                h2 { (title) }
                p { (text) }
                (action)
            }
        }
    }

    fn support_href(&self, subject: &str) -> String {
        address(
            &format!("{}/", self.state.config.dash_origin),
            &[
                ("view", Some("support-requests")),
                ("new", Some("1")),
                ("subject", (!subject.is_empty()).then_some(subject)),
            ],
        )
    }

    /// The way to a private request, for anything about an account or a payment.
    fn support_note(&self, subject: &str) -> Html {
        html! {
            div.kf-note {
                (icon("Password", 20))
                div {
                    p.kf-note__title { (self.t("ui.support.title")) }
                    p { (self.t("ui.support.text")) }
                    a.kf-link data-kh-track="support_note.open" href=(self.support_href(subject)) { (self.t("ui.support.action")) }
                }
            }
        }
    }

    fn new_topic_button(&self, category: Option<&Category>) -> Html {
        let path = self.href("/new");
        let link = address(&path, &[("category", category.map(|c| c.slug.as_str()))]);
        html! {
            a.kf-button data-kh-track="page.new_topic" href=(link) { (icon("Add", 16)) (self.t("ui.new_topic")) }
        }
    }

    fn follow(&self, kind: &str, id: &str, on: bool) -> Html {
        html! {
            @if self.context.member().is_some() {
                (island("FollowButton", &json!({ "type": kind, "id": id, "on": on }), html! {}))
            }
        }
    }

    fn select(
        &self,
        name: &str,
        label: &str,
        all: &str,
        options: &[(String, String)],
        value: Option<&str>,
    ) -> Html {
        let id = format!("kf-filter-{name}");
        html! {
            div.kf-filter {
                label for=(id) { (label) }
                select.kf-select data-kh-track="filters.choose" id=(id) name=(name) {
                    option value="" selected[value.is_none()] { (all) }
                    @for (code, text) in options {
                        option value=(code) selected[value == Some(code.as_str())] { (text) }
                    }
                }
            }
        }
    }

    fn kind_select(&self, value: Option<&str>) -> Html {
        let kinds: Vec<_> = KINDS
            .iter()
            .map(|kind| (kind.to_string(), self.kind(kind)))
            .collect();
        self.select(
            "kind",
            &self.t("ui.filter.kind"),
            &self.t("ui.filter.all_kinds"),
            &kinds,
            value,
        )
    }

    fn language_select(&self, value: Option<&str>) -> Html {
        let languages: Vec<_> = LANGUAGES
            .iter()
            .map(|(code, name)| (code.to_string(), name.to_string()))
            .collect();
        self.select(
            "language",
            &self.t("ui.filter.language"),
            &self.t("ui.filter.all_languages"),
            &languages,
            value,
        )
    }

    fn solved_select(&self, value: Option<&str>) -> Html {
        let options = [
            ("solved".to_string(), self.t("ui.state.solved")),
            ("unsolved".to_string(), self.t("ui.state.unsolved")),
        ];
        self.select(
            "status",
            &self.t("ui.filter.status"),
            &self.t("ui.filter.all_statuses"),
            &options,
            value,
        )
    }

    fn aside(
        &self,
        categories: &[Category],
        current: Option<&str>,
        tags: &[(String, i32)],
    ) -> Html {
        html! {
            aside.kf-aside {
                @if !categories.is_empty() {
                    nav aria-label=(self.t("ui.categories.title")) {
                        p.kf-aside__title { (self.t("ui.categories.title")) }
                        ul.kf-side-list {
                            li { a data-kh-track="sidebar.all_topics" href=(self.href("/")) aria-current=[(self.context.path == "/").then_some("page")] {
                                (icon("Forum", 16)) span { (self.t("ui.categories.all")) }
                            } }
                            @for category in categories { (self.side_category(category, current)) }
                        }
                    }
                }
                @if !tags.is_empty() {
                    nav aria-label=(self.t("ui.tags.popular")) {
                        p.kf-aside__title { (self.t("ui.tags.popular")) }
                        ul.kf-tags {
                            @for (tag, count) in tags {
                                li { a.kf-tag data-kh-track="sidebar.tag" href=(self.href(&format!("/tags/{tag}"))) title=(format!("{}: {count}", self.t("ui.stat.topics"))) { (tag) } }
                            }
                        }
                    }
                }
            }
        }
    }

    fn side_category(&self, category: &Category, current: Option<&str>) -> Html {
        let here = current == Some(category.slug.as_str());
        let open = here
            || category
                .children
                .iter()
                .any(|child| current == Some(child.slug.as_str()));
        html! {
            li {
                a data-kh-track="sidebar.category" href=(self.href(&format!("/c/{}", category.slug))) aria-current=[here.then_some("page")] {
                    (icon(&category.icon, 16)) span { (category.name) }
                    span.kf-side-list__count { (compact(category.topic_count.into())) }
                }
                @if open && !category.children.is_empty() {
                    ul { @for child in &category.children { (self.side_category(child, current)) } }
                }
            }
        }
    }

    fn category_cards(&self, categories: &[Category]) -> Html {
        html! {
            ul.kf-cards {
                @for category in categories {
                    li.kf-card {
                        (icon(&category.icon, 20))
                        div {
                            h3.kf-card__title { a data-kh-track="home.category" href=(self.href(&format!("/c/{}", category.slug))) { (category.name) } }
                            p { (category.description) }
                            p.kf-card__meta { (self.with("ui.categories.topics", &[("count", &compact(category.topic_count.into()))])) }
                        }
                    }
                }
            }
        }
    }
}

/// `/path?a=1&b=2` with the values that exist, encoded.
fn address(path: &str, values: &[(&str, Option<&str>)]) -> String {
    let mut query = Serializer::new(String::new());
    let mut any = false;
    for (name, value) in values {
        if let Some(value) = value.filter(|value| !value.is_empty()) {
            query.append_pair(name, value);
            any = true;
        }
    }
    if any {
        format!("{path}?{}", query.finish())
    } else {
        path.to_string()
    }
}

/// 950, 1.2K, 34K, 1.5M.
fn compact(value: i64) -> String {
    let short = |value: i64, unit: i64, letter: &str| {
        let tenths = value * 10 / unit;
        if tenths % 10 == 0 || tenths >= 100 {
            format!("{}{letter}", tenths / 10)
        } else {
            format!("{}.{}{letter}", tenths / 10, tenths % 10)
        }
    };
    match value {
        1_000_000.. => short(value, 1_000_000, "M"),
        1_000.. => short(value, 1_000, "K"),
        _ => value.to_string(),
    }
}

fn idea_tone(status: &str) -> &'static str {
    match status {
        "planned" => "info",
        "in_progress" => "warning",
        "done" => "success",
        _ => "neutral",
    }
}

/// The picture of a member, or the first letters of the name. Decorative: the name is beside it.
pub fn avatar(author: &Author, size: &str) -> Html {
    let class = format!("kf-avatar {size}");
    let class = class.trim_end();
    html! {
        @if let Some(url) = &author.avatar {
            img class=(class) src=(url) alt="" width="40" height="40" loading="lazy" decoding="async";
        } @else {
            @let tone = author.handle.bytes().map(u32::from).sum::<u32>() % 6;
            span class=(format!("{class} kf-avatar--{tone}")) aria-hidden="true" {
                (author.handle.chars().take(2).collect::<String>().to_uppercase())
            }
        }
    }
}

/// `Filters` as query values. A value that the page's own address already says is left out.
fn filter_values<'a>(page: &'a ListPage, sort: &'a str) -> Vec<(&'static str, Option<&'a str>)> {
    let filters = &page.filters;
    vec![
        ("sort", (sort != default_sort(page.view)).then_some(sort)),
        (
            "kind",
            filters.kind.as_deref().filter(|_| page.view != "ideas"),
        ),
        ("language", filters.language.as_deref()),
        ("status", filters.status.as_deref()),
        ("tag", filters.tag.as_deref().filter(|_| page.view != "tag")),
    ]
}

/// Ideas are listed by votes first.
fn default_sort(view: &str) -> &'static str {
    if view == "ideas" { "top" } else { "active" }
}

/// Home, a category, a tag, the ideas.
pub fn list(state: &AppState, context: &Context, page: &ListPage) -> Html {
    let ui = Ui { state, context };
    let path = context.href(&context.path);
    let filters = &page.filters;
    let ideas = page.view == "ideas";
    let filtered = filters.kind.is_some() && !ideas
        || filters.language.is_some()
        || filters.status.is_some()
        || filters.tag.is_some() && page.view != "tag";
    let sorts: &[&str] = if ideas {
        &["top", "new", "active"]
    } else {
        &["active", "new", "top", "unanswered"]
    };
    let current = page
        .category
        .as_ref()
        .map(|category| category.slug.as_str());
    let may_start = page
        .category
        .as_ref()
        .is_none_or(|category| category.can_post)
        || context.session.is_none();
    let page_link = |number: i64| {
        let number = number.to_string();
        let mut values = filter_values(page, &filters.sort);
        values.push(("page", (number != "1").then_some(number.as_str())));
        address(&path, &values)
    };
    html! {
        div.kf-layout {
            (ui.aside(&page.categories, current, &page.popular_tags))
            div.kf-content {
                header.kf-heading {
                    div {
                        h1 { (page.title) }
                        @if !page.description.is_empty() { p { (page.description) } }
                    }
                    div.kf-heading__actions {
                        @if let Some(category) = &page.category {
                            (ui.follow("category", &category.slug, category.following))
                        }
                        @if may_start { (ui.new_topic_button(page.category.as_ref())) }
                    }
                }
                @if let Some(category) = &page.category {
                    @if category.prefers_support { (ui.support_note("")) }
                    @if let Some(docs) = &category.docs_url {
                        p.kf-docs { (icon("Document", 16)) a.kf-link data-kh-track="topic_list.docs" href=(docs) { (ui.t("ui.docs.category")) } }
                    }
                    @if !category.children.is_empty() {
                        section aria-label=(ui.t("ui.categories.children")) { (ui.category_cards(&category.children)) }
                    }
                }
                section.kf-list aria-labelledby="kf-topics" {
                    h2.cds--visually-hidden #kf-topics { (ui.t("ui.list.topics")) }
                    @if ideas {
                        nav.kf-pills aria-label=(ui.t("ui.filter.status")) {
                            @for status in std::iter::once(None).chain(IDEA_STATUSES.iter().map(|status| Some(*status))) {
                                @let values = [
                                    ("sort", (filters.sort != "top").then_some(filters.sort.as_str())),
                                    ("language", filters.language.as_deref()),
                                    ("status", status),
                                    ("tag", filters.tag.as_deref()),
                                ];
                                a data-kh-track="filters.status" href=(address(&path, &values)) aria-current=[(filters.status.as_deref() == status).then_some("true")] {
                                    @match status {
                                        Some(status) => { (ui.dot(idea_tone(status), &ui.idea_status(status))) }
                                        None => { (ui.t("ui.idea.all")) }
                                    }
                                }
                            }
                        }
                    }
                    div.kf-toolbar {
                        nav.kf-tabs aria-label=(ui.t("ui.sort.label")) {
                            @for sort in sorts {
                                a data-kh-track="filters.sort" href=(address(&path, &filter_values(page, sort))) aria-current=[(filters.sort == *sort).then_some("true")] { (ui.sort(sort)) }
                            }
                        }
                        (island("ListFilters", &json!({ "filters": filters, "view": page.view }), html! {
                            form.kf-filters method="get" action=(path) {
                                @if filters.sort != default_sort(page.view) { input type="hidden" name="sort" value=(filters.sort); }
                                @if page.view != "tag" {
                                    @if let Some(tag) = &filters.tag { input type="hidden" name="tag" value=(tag); }
                                }
                                @if ideas {
                                    @if let Some(status) = &filters.status { input type="hidden" name="status" value=(status); }
                                } @else {
                                    (ui.kind_select(filters.kind.as_deref()))
                                    (ui.solved_select(filters.status.as_deref()))
                                }
                                (ui.language_select(filters.language.as_deref()))
                                button.kf-button.kf-button--quiet data-kh-track="filters.apply" type="submit" { (ui.t("ui.filter.apply")) }
                            }
                        }))
                    }
                    @if filtered {
                        p.kf-filtered {
                            (ui.with("ui.list.found", &[("count", &page.page.total.to_string())]))
                            " " a.kf-link data-kh-track="filters.clear" href=(path) { (ui.t("ui.filter.clear")) }
                        }
                    }
                    @if page.topics.is_empty() {
                        @if filtered {
                            (ui.empty("Search", &ui.t("ui.list.none_title"), &ui.t("ui.list.none_text"), html! {}))
                        } @else {
                            (ui.empty("Chat", &ui.t("ui.list.empty_title"), &ui.t("ui.list.empty_text"), html! {}))
                        }
                    } @else {
                        (ui.topic_rows(&page.topics))
                        (ui.pagination(&page.page, page_link))
                    }
                }
                @if page.view == "home" && !page.categories.is_empty() {
                    section.kf-section #categories aria-labelledby="kf-categories" {
                        h2 #kf-categories { (ui.t("ui.categories.title")) }
                        (ui.category_cards(&page.categories))
                    }
                }
            }
        }
    }
}

/// One post of a topic, as the page shows it and as `POST /api/topics/{id}/posts` answers it.
pub fn post(state: &AppState, context: &Context, topic: &TopicSummary, post: &Post) -> Html {
    let ui = Ui { state, context };
    let anchor = format!("post-{}", post.position);
    let mut class = String::from("kf-post");
    if post.is_solution {
        class.push_str(" kf-post--solution");
    }
    if post.state != "published" {
        class.push_str(" kf-post--off");
    }
    // The text is already in the page: the island gets everything else.
    let mut props = json!(post);
    props["bodyHtml"] = "".into();
    let position = post.position.to_string();
    html! {
        article class=(class) id=(anchor) data-post=(post.id) data-position=(post.position) data-author=(post.author.handle) aria-labelledby=(format!("{anchor}-author")) {
            header.kf-post__head {
                (avatar(&post.author, ""))
                div.kf-post__who {
                    a.kf-post__name data-kh-track="post.author" id=(format!("{anchor}-author")) href=(ui.member_href(&post.author.handle)) { (post.author.handle) }
                    @if post.author.role == "member" {
                        span.kf-post__trust { (ui.trust(post.author.trust_level)) }
                    } @else {
                        (ui.staff_badge(&post.author.role))
                    }
                    div.kf-post__when {
                        (time_tag(post.created_at))
                        @if let Some(edited) = post.edited_at {
                            span { (ui.t("ui.post.edited")) " " (time_tag(edited)) }
                        }
                        @if let Some(reply_to) = post.reply_to {
                            a data-kh-track="post.reply_to" href=(format!("#post-{reply_to}")) { (ui.with("ui.post.reply_to", &[("position", &reply_to.to_string())])) }
                        }
                    }
                }
                a.kf-post__number data-kh-track="post.link" href=(format!("#{anchor}")) aria-label=(ui.with("ui.post.link", &[("position", &position)])) { "#" (position) }
            }
            @if post.is_solution { p.kf-post__state { (ui.dot("success", &ui.t("ui.post.solution"))) } }
            @if post.state == "held" { p.kf-post__state { (ui.dot("warning", &ui.t("ui.post.held"))) } }
            @if post.state == "deleted" { p.kf-post__state { (ui.dot("error", &ui.t("ui.post.deleted"))) } }
            @if !post.body_html.is_empty() {
                div.kf-prose data-body lang=(topic.language) dir="auto" { (raw(post.body_html.clone())) }
            }
            div.kf-post__foot {
                (island("PostActions", &json!({ "post": props, "topicId": topic.id, "canSignIn": context.session.is_none() }), html! {
                    (ui.stat("ThumbsUp", &ui.t("ui.stat.votes"), post.score.into()))
                    @let reactions: i64 = post.reactions.iter().map(|reaction| reaction.count).sum();
                    @if reactions > 0 { (ui.stat("Favorite", &ui.t("ui.stat.reactions"), reactions)) }
                }))
            }
        }
    }
}

pub fn topic(state: &AppState, context: &Context, topic: &Topic) -> Html {
    let ui = Ui { state, context };
    let summary = &topic.summary;
    let path = ui.topic_href(summary);
    let page_link = |number: i64| {
        let number = number.to_string();
        address(
            &path,
            &[("page", (number != "1").then_some(number.as_str()))],
        )
    };
    let solution = topic.solution_position.map(|position| {
        let here = topic.posts.iter().any(|post| post.position == position);
        let anchor = format!("#post-{position}");
        if here {
            anchor
        } else {
            reply_href(&path, position)
        }
    });
    // For the islands: the topic without what the page already shows.
    let mut props = json!(topic);
    props["related"] = json!([]);
    if let Some(posts) = props["posts"].as_array_mut() {
        for post in posts {
            post["bodyHtml"] = "".into();
        }
    }
    let mut actions = props.clone();
    actions["posts"] = json!([]);
    let first_page = topic.page.page <= 1;
    let (first, replies) = match topic.posts.split_first() {
        Some((first, rest)) if first.position == 1 => (Some(first), rest),
        _ => (None, topic.posts.as_slice()),
    };
    html! {
        div.kf-layout.kf-layout--topic {
            div.kf-content {
                header.kf-topic-head {
                    h1 lang=(summary.language) dir="auto" { (summary.title) (ui.pinned_and_locked(summary)) }
                    div.kf-topic-head__meta {
                        // A solved topic says it just under, with the link to the answer.
                        @if !summary.solved { (ui.topic_state(summary)) }
                        span { (ui.kind(&summary.kind)) }
                        a data-kh-track="topic.category" href=(ui.href(&format!("/c/{}", summary.category.slug))) { (summary.category.name) }
                        @if summary.language != context.locale { span lang=(summary.language) { (language_name(&summary.language)) } }
                        (ui.stat("Chat", &ui.t("ui.stat.replies"), summary.reply_count.into()))
                        (ui.stat("View", &ui.t("ui.stat.views"), summary.view_count.into()))
                    }
                    (ui.tag_links(&summary.tags))
                    div.kf-topic-head__actions {
                        (island("TopicActions", &json!({ "topic": actions }), html! {}))
                        @if topic.can.moderate { (island("TopicModeration", &json!({ "topic": props }), html! {})) }
                    }
                }
                @if let Some(link) = &solution {
                    p.kf-solved { (ui.dot("success", &ui.t("ui.topic.solved"))) " " a.kf-link data-kh-track="topic.solution" href=(link) { (ui.t("ui.topic.solution_link")) } }
                }
                @if let Some(first) = first { (post(state, context, summary, first)) }
                section.kf-replies aria-labelledby="kf-replies" {
                    h2 #kf-replies data-count=(summary.reply_count) { (ui.with("ui.topic.replies", &[("count", &summary.reply_count.to_string())])) }
                    div data-replies { @for reply in replies { (post(state, context, summary, reply)) } }
                    @if replies.is_empty() && first_page { p.kf-quiet data-no-replies { (ui.t("ui.topic.no_replies")) } }
                    (ui.pagination(&topic.page, page_link))
                }
                (reply_area(&ui, topic))
            }
            aside.kf-aside.kf-aside--topic {
                @if let Some(docs) = &topic.docs_url {
                    section {
                        h2.kf-aside__title { (ui.t("ui.docs.title")) }
                        p { a.kf-link data-kh-track="topic.docs" href=(docs) { (ui.t("ui.docs.topic")) } }
                    }
                }
                section {
                    h2.kf-aside__title { (ui.t("ui.support.title")) }
                    p { (ui.t("ui.support.short")) }
                    p { a.kf-link data-kh-track="topic.support" href=(ui.support_href(&summary.title)) { (ui.t("ui.support.action")) } }
                }
                @if !topic.related.is_empty() {
                    section {
                        h2.kf-aside__title { (ui.t("ui.topic.related")) }
                        ul.kf-related {
                            @for related in &topic.related {
                                li {
                                    a data-kh-track="topic.related" href=(ui.topic_href(related)) lang=(related.language) dir="auto" { (related.title) }
                                    span.kf-row__meta {
                                        (ui.topic_state(related))
                                        (ui.stat("Chat", &ui.t("ui.stat.replies"), related.reply_count.into()))
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn reply_area(ui: &Ui<'_>, topic: &Topic) -> Html {
    let refusal = topic.can.reply_refusal.unwrap_or("not_allowed");
    let text = ui
        .state
        .messages
        .find(ui.context.locale, &format!("error.{refusal}"))
        .unwrap_or_else(|| {
            ui.state
                .messages
                .get(ui.context.locale, "error.not_allowed")
        })
        .to_string();
    html! {
        section.kf-reply #reply aria-labelledby="kf-reply" {
            h2 #kf-reply { (ui.t("ui.reply.title")) }
            @if topic.can.reply {
                (island("ReplyComposer", &json!({ "topicId": topic.summary.id, "can": topic.can }), html! {}))
            } @else if ui.context.session.is_none() {
                div.kf-result {
                    p { (ui.t("ui.reply.sign_in")) }
                    a.kf-button data-kh-track="topic.sign_in" href=(ui.sign_in()) { (ui.t("shell.sign_in")) }
                }
            } @else {
                div.kf-result {
                    p { (text) }
                    @if matches!(refusal, "handle_required" | "rules_not_accepted") {
                        a.kf-button data-kh-track="topic.accept_rules" href=(address(&ui.href("/welcome"), &[("return_to", Some(&ui.topic_href(&topic.summary)))])) { (ui.t("ui.reply.finish_profile")) }
                    }
                }
            }
        }
    }
}

pub fn profile(state: &AppState, context: &Context, page: &ProfilePage) -> Html {
    let ui = Ui { state, context };
    let profile = &page.profile;
    let author = &profile.author;
    let path = ui.member_href(&author.handle);
    let page_link = |number: i64| {
        let number = number.to_string();
        address(
            &path,
            &[
                ("tab", (page.tab != "topics").then_some(page.tab)),
                ("page", (number != "1").then_some(number.as_str())),
            ],
        )
    };
    let figures = [
        (ui.t("ui.stat.topics"), profile.topic_count),
        (ui.t("ui.stat.replies"), profile.post_count),
        (ui.t("ui.stat.solutions"), profile.solution_count),
        (ui.t("ui.stat.reputation"), author.reputation),
    ];
    html! {
        div.kf-profile {
            header.kf-profile__head {
                (avatar(author, "kf-avatar--large"))
                div.kf-profile__who {
                    h1 { (author.handle) }
                    div.kf-profile__meta {
                        (ui.staff_badge(&author.role))
                        span { (ui.trust(author.trust_level)) }
                        span { (ui.t("ui.profile.joined")) " " (time_tag(profile.joined_at)) }
                    }
                }
                div.kf-profile__actions {
                    @if profile.is_me {
                        a.kf-button.kf-button--quiet data-kh-track="profile.edit" href=(ui.href("/settings")) { (ui.t("ui.profile.edit")) }
                    } @else {
                        (ui.follow("member", &author.handle, profile.following))
                    }
                }
            }
            @if !profile.bio.is_empty() { p.kf-profile__bio dir="auto" { (profile.bio) } }
            dl.kf-figures {
                @for (label, value) in &figures { div { dt { (label) } dd { (compact(i64::from(*value))) } } }
            }
            @if !profile.badges.is_empty() {
                section.kf-section aria-labelledby="kf-badges" {
                    h2 #kf-badges { (ui.t("ui.profile.badges")) }
                    ul.kf-badges {
                        @for badge in &profile.badges {
                            li class=(format!("kf-badge kf-badge--{}", badge_tier(&badge.tier))) {
                                (icon(&badge.icon, 20))
                                div { span.kf-badge__name { (badge_name(&ui, &badge.slug)) } (time_tag(badge.awarded_at)) }
                            }
                        }
                    }
                }
            }
            section.kf-section aria-labelledby="kf-activity" {
                h2.cds--visually-hidden #kf-activity { (ui.t("ui.profile.activity")) }
                nav.kf-tabs aria-label=(ui.t("ui.profile.activity")) {
                    a data-kh-track="profile.topics" href=(path) aria-current=[(page.tab != "replies").then_some("true")] { (ui.t("ui.stat.topics")) }
                    a data-kh-track="profile.replies" href=(address(&path, &[("tab", Some("replies"))])) aria-current=[(page.tab == "replies").then_some("true")] { (ui.t("ui.stat.replies")) }
                }
                @if page.tab == "replies" {
                    @if page.replies.is_empty() { p.kf-quiet { (ui.t("ui.profile.no_replies")) } }
                    ul.kf-rows {
                        @for (topic, position, excerpt, at) in &page.replies {
                            li.kf-row.kf-row--plain {
                                div.kf-row__body {
                                    h3.kf-row__title lang=(topic.language) dir="auto" {
                                        a data-kh-track="profile.reply" href=(reply_href(&ui.topic_href(topic), *position)) { (topic.title) }
                                    }
                                    p.kf-row__excerpt dir="auto" { (excerpt) }
                                    div.kf-row__meta { (time_tag(*at)) }
                                }
                            }
                        }
                    }
                } @else {
                    @if page.topics.is_empty() { p.kf-quiet { (ui.t("ui.profile.no_topics")) } }
                    (ui.topic_rows(&page.topics))
                }
                (ui.pagination(&page.page, page_link))
            }
        }
    }
}

/// A post of a topic: the server finds the page that holds it.
fn reply_href(topic: &str, position: i32) -> String {
    format!("{topic}?post={position}#post-{position}")
}

fn badge_tier(tier: &str) -> &'static str {
    match tier {
        "gold" => "gold",
        "silver" => "silver",
        _ => "bronze",
    }
}

/// `badge.<slug>.name`, or the slug in words for a badge an administrator added.
fn badge_name(ui: &Ui<'_>, slug: &str) -> String {
    let find = |key: String| {
        ui.state
            .messages
            .find(ui.context.locale, &key)
            .map(str::to_string)
    };
    find(format!("badge.{slug}.name")).unwrap_or_else(|| {
        let words = slug.replace('-', " ");
        let mut letters = words.chars();
        letters
            .next()
            .map(|first| first.to_uppercase().collect::<String>() + letters.as_str())
            .unwrap_or_default()
    })
}

pub fn search(state: &AppState, context: &Context, page: &SearchPage) -> Html {
    let ui = Ui { state, context };
    let path = ui.href("/search");
    let filters = &page.filters;
    let category = context.query.as_deref().and_then(|query| {
        form_urlencoded::parse(query.as_bytes())
            .find(|(name, _)| name == "category")
            .map(|(_, value)| value.into_owned())
            .filter(|value| !value.is_empty())
    });
    let sort = (filters.sort == "new").then_some("new");
    let page_link = |number: i64| {
        let number = number.to_string();
        address(
            &path,
            &[
                ("q", Some(&page.query)),
                ("category", category.as_deref()),
                ("kind", filters.kind.as_deref()),
                ("language", filters.language.as_deref()),
                ("status", filters.status.as_deref()),
                ("sort", sort),
                ("page", (number != "1").then_some(number.as_str())),
            ],
        )
    };
    let categories: Vec<_> = page
        .categories
        .iter()
        .flat_map(|category| std::iter::once(category).chain(&category.children))
        .map(|category| (category.slug.clone(), category.name.clone()))
        .collect();
    let sorts = [("new".to_string(), ui.sort("new"))];
    html! {
        div.kf-search-page {
            header.kf-heading { div { h1 {
                @if page.query.is_empty() { (ui.t("ui.search.title")) } @else { (ui.with("ui.search.title_for", &[("query", &page.query)])) }
            } } }
            form.kf-search-form method="get" action=(path) role="search" {
                div.kf-search {
                    label.cds--visually-hidden for="kf-search-page" { (ui.t("shell.search")) }
                    (icon("Search", 16))
                    input.kf-search__input #kf-search-page type="search" name="q" value=(page.query) maxlength="200" placeholder=(ui.t("shell.search")) autocomplete="off";
                }
                div.kf-filters {
                    (ui.select("category", &ui.t("ui.filter.category"), &ui.t("ui.filter.all_categories"), &categories, category.as_deref()))
                    (ui.kind_select(filters.kind.as_deref()))
                    (ui.solved_select(filters.status.as_deref()))
                    (ui.language_select(filters.language.as_deref()))
                    (ui.select("sort", &ui.t("ui.sort.label"), &ui.sort("relevance"), &sorts, sort))
                    button.kf-button data-kh-track="search.submit" type="submit" { (ui.t("ui.search.action")) }
                }
            }
            @if page.query.is_empty() {
                (ui.empty("Search", &ui.t("ui.search.start_title"), &ui.t("ui.search.start_text"), html! {}))
            } @else if page.results.is_empty() {
                (ui.empty("Search", &ui.t("ui.search.none_title"), &ui.t("ui.search.none_text"), ui.new_topic_button(None)))
            } @else {
                section aria-labelledby="kf-results" {
                    h2.kf-filtered #kf-results { (ui.with("ui.search.found", &[("count", &page.page.total.to_string())])) }
                    ul.kf-rows {
                        @for hit in &page.results {
                            @let link = match hit.position {
                                Some(position) if position > 1 => reply_href(&ui.topic_href(&hit.topic), position),
                                _ => ui.topic_href(&hit.topic),
                            };
                            li.kf-row.kf-row--plain {
                                div.kf-row__body {
                                    h3.kf-row__title lang=(hit.topic.language) dir="auto" { a data-kh-track="search.result" href=(link) { (hit.topic.title) } }
                                    p.kf-row__excerpt.kf-row__excerpt--long lang=(hit.topic.language) dir="auto" { (raw(hit.snippet_html.clone())) }
                                    div.kf-row__meta {
                                        (ui.topic_state(&hit.topic))
                                        a.kf-row__category data-kh-track="search.category" href=(ui.href(&format!("/c/{}", hit.topic.category.slug))) { (hit.topic.category.name) }
                                        @if let Some(position) = hit.position.filter(|position| *position > 1) {
                                            span { (ui.with("ui.search.in_reply", &[("position", &position.to_string())])) }
                                        }
                                        (time_tag(hit.topic.last_activity_at))
                                        (ui.stat("Chat", &ui.t("ui.stat.replies"), hit.topic.reply_count.into()))
                                    }
                                }
                            }
                        }
                    }
                    (ui.pagination(&page.page, page_link))
                }
            }
        }
    }
}

pub fn tags(state: &AppState, context: &Context, tags: &[(String, i32)]) -> Html {
    let ui = Ui { state, context };
    html! {
        header.kf-heading { div { h1 { (ui.t("ui.tags.title")) } p { (ui.t("ui.tags.text")) } } }
        @if tags.is_empty() {
            (ui.empty("Tag", &ui.t("ui.tags.empty_title"), &ui.t("ui.tags.empty_text"), html! {}))
        } @else {
            ul.kf-tag-list {
                @for (tag, count) in tags {
                    li { a data-kh-track="tags.open" href=(ui.href(&format!("/tags/{tag}"))) {
                        span { (tag) }
                        span.kf-side-list__count { span.cds--visually-hidden { (ui.t("ui.stat.topics")) ": " } (compact(i64::from(*count))) }
                    } }
                }
            }
        }
    }
}

pub fn rules(state: &AppState, context: &Context) -> Html {
    let ui = Ui { state, context };
    let expected = [
        ("ui.rules.respect.title", "ui.rules.respect.text"),
        ("ui.rules.topic.title", "ui.rules.topic.text"),
        ("ui.rules.facts.title", "ui.rules.facts.text"),
        ("ui.rules.secrets.title", "ui.rules.secrets.text"),
        ("ui.rules.private.title", "ui.rules.private.text"),
        ("ui.rules.links.title", "ui.rules.links.text"),
        ("ui.rules.sources.title", "ui.rules.sources.text"),
    ];
    let prohibited = [
        "ui.rules.no.fraud",
        "ui.rules.no.phishing",
        "ui.rules.no.illegal",
        "ui.rules.no.cheating",
        "ui.rules.no.accounts",
        "ui.rules.no.attacks",
        "ui.rules.no.spam",
    ];
    html! {
        div.kf-rules {
            header.kf-heading { div { h1 { (ui.t("ui.rules.title")) } p { (ui.t("ui.rules.lead")) } } }
            section.kf-section aria-labelledby="kf-rules-expected" {
                h2 #kf-rules-expected { (ui.t("ui.rules.expected")) }
                ol {
                    @for (title, text) in expected { li { h3 { (ui.t(title)) } p { (ui.t(text)) } } }
                }
            }
            section.kf-section aria-labelledby="kf-rules-prohibited" {
                h2 #kf-rules-prohibited { (ui.t("ui.rules.prohibited")) }
                p { (ui.t("ui.rules.prohibited_text")) }
                ul { @for text in prohibited { li { (ui.t(text)) } } }
            }
            section.kf-section aria-labelledby="kf-rules-support" {
                h2 #kf-rules-support { (ui.t("ui.support.title")) }
                p { (ui.t("ui.rules.support")) }
                p { a.kf-link data-kh-track="rules.support" href=(ui.support_href("")) { (ui.t("ui.support.action")) } }
            }
            section.kf-section aria-labelledby="kf-rules-moderation" {
                h2 #kf-rules-moderation { (ui.t("ui.rules.moderation")) }
                p { (ui.t("ui.rules.moderation_text")) }
                p { (ui.t("ui.rules.appeal")) " " a.kf-link data-kh-track="rules.appeal" href="mailto:support@kmerhosting.com" { "support@kmerhosting.com" } }
            }
        }
    }
}

/// Pages whose content is one island: `name` of web/src/islands/registry.ts under an h1.
pub fn application(title: &str, name: &str, props: &Value) -> Html {
    html! {
        div.kf-application {
            header.kf-heading { div { h1 { (title) } } }
            (island(name, props, html! { div.kf-loading aria-hidden="true" { span {} span {} span {} } }))
        }
    }
}

#[cfg(test)]
#[path = "views_tests.rs"]
mod tests;
