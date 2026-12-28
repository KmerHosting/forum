//! The HTML of the public pages, from the shapes of model.rs. Owned with the styles of
//! web/src/styles: the classes are the forum's own (`kf-…`).

use maud::{Html, html};

use super::model::*;
use crate::app::AppState;
use crate::context::Context;

pub fn list(_state: &AppState, _context: &Context, page: &ListPage) -> Html {
    html! { h1 { (page.title) } @for topic in &page.topics { p { (topic.title) } } }
}

pub fn topic(state: &AppState, context: &Context, topic: &Topic) -> Html {
    html! { h1 { (topic.summary.title) } @for item in &topic.posts { (post(state, context, &topic.summary, item)) } }
}

pub fn post(_state: &AppState, _context: &Context, _topic: &TopicSummary, post: &Post) -> Html {
    html! { article id=(format!("post-{}", post.position)) { (crate::page::raw(post.body_html.clone())) } }
}

pub fn profile(_state: &AppState, _context: &Context, page: &ProfilePage) -> Html {
    html! {
        h1 { (page.profile.author.handle) }
        @for topic in &page.topics { p { (topic.title) } }
        @for reply in &page.replies { p { (reply.2) } }
    }
}

pub fn search(_state: &AppState, _context: &Context, page: &SearchPage) -> Html {
    html! { h1 { (page.query) } }
}

pub fn tags(_state: &AppState, _context: &Context, tags: &[(String, i32)]) -> Html {
    html! { h1 { "Tags" } @for (tag, count) in tags { p { (tag) " " (count) } } }
}

pub fn rules(_state: &AppState, _context: &Context) -> Html {
    html! { h1 { "Rules" } }
}

/// Pages whose content is one island: `name` of web/src/islands/registry.ts under an h1.
pub fn application(title: &str, name: &str, props: &serde_json::Value) -> Html {
    html! { h1 { (title) } (crate::page::island(name, props, html! {})) }
}
