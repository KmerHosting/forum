//! A member's Markdown as safe HTML. CommonMark with tables, strikethrough, bare links and task
//! lists; HTML that was typed is shown as text. The parts Markdown does not know (mentions, topic
//! numbers, quotes, images of the forum, code with colours) are written here, and everything goes
//! through ammonia at the end, with only the elements and classes this file writes.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use comrak::arena_tree::NodeEdge;
use comrak::nodes::{Node, NodeValue};
use comrak::{Arena, Options, parse_document};
use url::Url;

use super::highlight;
use super::text::escape;

/// Longest text of a post, in characters. The database refuses more.
pub const MAX_BODY: usize = 40_000;
const MAX_DEPTH: usize = 40;
const MAX_HTML: usize = 400_000;
const MAX_MENTIONS: usize = 20;
const HIGHLIGHT_TIME: Duration = Duration::from_millis(250);
const IMAGE_WIDTHS: [u32; 3] = [640, 1280, 1920];

/// What a text refers to, to be looked up before it is rendered.
#[derive(Debug, Default, PartialEq)]
pub struct References {
    /// `@name`, without the sign, at most 20.
    pub handles: Vec<String>,
    /// `#123`, at most 20.
    pub topics: Vec<i64>,
}

/// The answers to `References`.
#[derive(Default)]
pub struct Known {
    /// Lower case name to the name as its member writes it.
    pub members: HashMap<String, String>,
    pub topics: HashSet<i64>,
}

pub struct Settings<'a> {
    /// `https://forum.kmerhosting.com`: links to it are the forum's own.
    pub origin: &'a str,
    /// Where the forum's images are served, without the last slash.
    pub media: &'a str,
    /// The topic the text belongs to; none for a new one.
    pub topic: Option<i64>,
    /// Trust level 3 or staff: links without `nofollow`.
    pub trusted: bool,
}

#[derive(Debug)]
pub struct Rendered {
    pub html: String,
    /// Members named with `@` who exist, as they write their names.
    pub mentions: Vec<String>,
}

fn options() -> Options<'static> {
    let mut options = Options::default();
    options.extension.strikethrough = true;
    options.extension.table = true;
    options.extension.autolink = true;
    options.extension.tasklist = true;
    // People write a new line to start one, as in a message.
    options.render.hardbreaks = true;
    options.render.escape = true;
    options
}

/// The names and numbers to look up.
pub fn references(text: &str) -> References {
    let arena = Arena::new();
    let root = parse_document(&arena, text, &options());
    let mut found = References::default();
    let mut add_handle = |name: &str| {
        let known = found.handles.iter().any(|h| h.eq_ignore_ascii_case(name));
        if !known && found.handles.len() < MAX_MENTIONS {
            found.handles.push(name.to_string());
        }
    };
    let mut topics = Vec::new();
    for node in root.descendants() {
        let NodeValue::Text(text) = &node.data().value else {
            continue;
        };
        if let Some((name, _, _)) = quote_header(text) {
            add_handle(name);
        }
        if inside_link(node) {
            continue;
        }
        for piece in pieces(text) {
            match piece {
                Piece::Mention(name) => add_handle(name),
                Piece::Topic(id, _) if topics.len() < MAX_MENTIONS && !topics.contains(&id) => {
                    topics.push(id)
                }
                _ => {}
            }
        }
    }
    found.topics = topics;
    found
}

/// What a reader of a text sees of it, for the checks before it is published.
#[derive(Debug, Default)]
pub struct Shown {
    /// The words without the marks of Markdown, its entities read.
    pub text: String,
    /// Where its links to other sites lead.
    pub links: Vec<String>,
}

pub fn shown(text: &str, settings: &Settings<'_>) -> Shown {
    let arena = Arena::new();
    let root = parse_document(&arena, text, &options());
    let mut shown = Shown::default();
    for node in root.descendants() {
        match &node.data().value {
            NodeValue::Text(text) => shown.text.push_str(text),
            NodeValue::Code(code) => shown.text.push_str(&code.literal),
            NodeValue::HtmlInline(html) => shown.text.push_str(html),
            NodeValue::CodeBlock(block) => shown.text.extend(["\n", &block.literal]),
            NodeValue::HtmlBlock(block) => shown.text.extend(["\n", &block.literal]),
            NodeValue::SoftBreak | NodeValue::LineBreak => shown.text.push('\n'),
            NodeValue::Image(link) if own_image(&link.url, settings.media).is_some() => {}
            NodeValue::Link(link) | NodeValue::Image(link) => {
                if let Some(Target::Outside(url)) = target(&link.url, settings) {
                    shown.links.push(url.into());
                }
            }
            value if value.block() => shown.text.push('\n'),
            _ => {}
        }
    }
    shown
}

pub fn render(text: &str, known: &Known, settings: &Settings<'_>) -> Rendered {
    let deadline = Instant::now() + HIGHLIGHT_TIME;
    if let Some(rendered) = render_until(text, known, settings, deadline)
        && rendered.html.len() <= MAX_HTML
    {
        return rendered;
    }
    // Colours made it too big: the same without them.
    if let Some(rendered) = render_until(text, known, settings, Instant::now())
        && rendered.html.len() <= MAX_HTML
    {
        return rendered;
    }
    // Hundreds of quotes inside each other and the like: the text as it was typed.
    Rendered {
        html: format!("<p>{}</p>\n", escape(text).replace('\n', "<br>\n")),
        mentions: Vec::new(),
    }
}

/// `None`: nested too deep.
fn render_until(
    text: &str,
    known: &Known,
    settings: &Settings<'_>,
    deadline: Instant,
) -> Option<Rendered> {
    let arena = Arena::new();
    let options = options();
    let root = parse_document(&arena, text, &options);
    let mut depth = 0usize;
    for edge in root.traverse() {
        match edge {
            NodeEdge::Start(_) => depth += 1,
            NodeEdge::End(_) => depth -= 1,
        }
        if depth > MAX_DEPTH {
            return None;
        }
    }
    let raw = |html: String| &*arena.alloc(NodeValue::Raw(html).into());
    let mut mentions: Vec<String> = Vec::new();

    // Quotes first: their header is text that must not be read as anything else.
    let nodes: Vec<Node<'_>> = root.descendants().collect();
    for node in &nodes {
        if matches!(node.data().value, NodeValue::BlockQuote)
            && let Some((name, position)) = take_quote_header(node)
        {
            let header = raw(quote_link(&name, position, known, settings));
            node.insert_before(raw("<blockquote class=\"kf-quote\">\n".into()));
            node.insert_before(header);
            for child in node.children().collect::<Vec<_>>() {
                node.insert_before(child);
            }
            node.insert_before(raw("</blockquote>\n".into()));
            node.detach();
        }
    }

    // Then the words and the images, while links are still there to know what is inside one.
    let nodes: Vec<Node<'_>> = root.descendants().collect();
    for node in &nodes {
        let replacement = match &node.data().value {
            NodeValue::Text(text) if !inside_link(node) => {
                text_html(text, known, &mut mentions).map(|html| (html, false))
            }
            NodeValue::Image(link) => Some((image_html(node, &link.url, settings), true)),
            NodeValue::CodeBlock(block) => {
                Some((code_html(&block.info, &block.literal, deadline), false))
            }
            _ => None,
        };
        if let Some((html, children)) = replacement {
            if children {
                node.children()
                    .collect::<Vec<_>>()
                    .iter()
                    .for_each(|c| c.detach());
            }
            node.data_mut().value = NodeValue::Raw(html);
        }
    }

    let nodes: Vec<Node<'_>> = root.descendants().collect();
    for node in &nodes {
        let mut heading = None;
        let mut around: Option<(String, String)> = None;
        let mut keep = true;
        match &node.data().value {
            NodeValue::Heading(value) => heading = Some((value.level + 2).min(6)),
            NodeValue::Table(_) => {
                around = Some(("<div class=\"kf-table\">\n".into(), "</div>\n".into()));
            }
            NodeValue::Link(link) => {
                keep = false;
                around = Some(match open_link(&link.url, settings) {
                    Some(open) if !inside_link(node) => (open, "</a>".into()),
                    _ => (String::new(), String::new()),
                });
            }
            _ => {}
        }
        if let (Some(level), NodeValue::Heading(value)) = (heading, &mut node.data_mut().value) {
            value.level = level;
        }
        if let Some((open, close)) = around {
            node.insert_before(raw(open));
            if keep {
                node.insert_after(raw(close));
            } else {
                for child in node.children().collect::<Vec<_>>() {
                    node.insert_before(child);
                }
                node.insert_before(raw(close));
                node.detach();
            }
        }
    }

    let mut html = String::with_capacity(text.len() * 2);
    comrak::format_html(root, &options, &mut html).ok()?;
    // A box needs a name for screen readers. Typed text never holds a real `<`.
    let html = html
        .replace(
            "<input type=\"checkbox\" checked=\"\"",
            "<input type=\"checkbox\" aria-label=\"Done\" checked=\"\"",
        )
        .replace(
            "<input type=\"checkbox\" disabled",
            "<input type=\"checkbox\" aria-label=\"To do\" disabled",
        );
    Some(Rendered {
        html: SANITIZER.clean(&html).to_string(),
        mentions,
    })
}

fn inside_link(node: Node<'_>) -> bool {
    node.ancestors()
        .skip(1)
        .any(|parent| matches!(parent.data().value, NodeValue::Link(_)))
}

// Words ----------------------------------------------------------------------------------------

enum Piece<'a> {
    Text(&'a str),
    Mention(&'a str),
    Topic(i64, &'a str),
}

/// Splits a text at its `@name` and `#123`. Neither starts in the middle of a word or an address.
fn pieces(text: &str) -> Vec<Piece<'_>> {
    let mut pieces = Vec::new();
    let mut done = 0;
    let mut previous: Option<char> = None;
    let bytes = text.as_bytes();
    let mut skip_to = 0;
    for (at, c) in text.char_indices() {
        if at < skip_to {
            continue;
        }
        let starts = previous.is_none_or(|p| !p.is_alphanumeric() && !"_/.@#&-".contains(p));
        previous = Some(c);
        if !starts || !matches!(c, '@' | '#') {
            continue;
        }
        let allowed = |b: &&u8| match c {
            '@' => b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'),
            _ => b.is_ascii_digit(),
        };
        let length = bytes[at + 1..].iter().take_while(allowed).count();
        let word = text[at + 1..at + 1 + length].trim_end_matches(['-', '_']);
        let end = at + 1 + word.len();
        let mut after = text[end..].chars();
        let ends = match (after.next(), after.next()) {
            // The end of a sentence, but not "@example.com".
            (Some('.'), Some(next)) => !next.is_alphanumeric(),
            (Some(next), _) => !next.is_alphanumeric() && !"@/".contains(next),
            _ => true,
        };
        let piece = match c {
            '@' if ends && is_handle(word) => Piece::Mention(word),
            '#' if ends && word.len() <= 12 => match word.parse() {
                Ok(id) if id > 0 => Piece::Topic(id, word),
                _ => continue,
            },
            _ => continue,
        };
        if done < at {
            pieces.push(Piece::Text(&text[done..at]));
        }
        pieces.push(piece);
        done = end;
        skip_to = end;
        previous = word.chars().last();
    }
    if done < text.len() {
        pieces.push(Piece::Text(&text[done..]));
    }
    pieces
}

pub fn is_handle(word: &str) -> bool {
    (3..=30).contains(&word.len())
        && word
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        && word.starts_with(|c: char| c.is_ascii_alphanumeric())
        && word.ends_with(|c: char| c.is_ascii_alphanumeric())
}

/// `None`: nothing to link, the text stays as it is.
fn text_html(text: &str, known: &Known, mentions: &mut Vec<String>) -> Option<String> {
    let mut html = String::new();
    let mut linked = false;
    for piece in pieces(text) {
        match piece {
            Piece::Mention(name) => match known.members.get(&name.to_ascii_lowercase()) {
                Some(member) => {
                    linked = true;
                    if !mentions.contains(member) {
                        mentions.push(member.clone());
                    }
                    let member = escape(member);
                    html.push_str(&format!(
                        "<a class=\"kf-mention\" href=\"/u/{member}\">@{member}</a>"
                    ));
                }
                None => html.push_str(&format!("@{}", escape(name))),
            },
            Piece::Topic(id, _) if known.topics.contains(&id) => {
                linked = true;
                html.push_str(&format!(
                    "<a class=\"kf-ref\" href=\"/topics/{id}\">#{id}</a>"
                ));
            }
            Piece::Topic(_, digits) => html.push_str(&format!("#{digits}")),
            Piece::Text(text) => html.push_str(&escape(text)),
        }
    }
    linked.then_some(html)
}

// Quotes ---------------------------------------------------------------------------------------

/// `[quote=name:12]` at the start of a text: the name, the position and what follows.
pub fn quote_header(text: &str) -> Option<(&str, i32, &str)> {
    let (header, rest) = text.strip_prefix("[quote=")?.split_once(']')?;
    let (name, position) = header.split_once(':')?;
    let position: i32 = position.parse().ok()?;
    (is_handle(name) && position > 0).then_some((name, position, rest))
}

/// Finds the header on the first line of the quote, or alone on the line above it, and removes it.
fn take_quote_header(quote: Node<'_>) -> Option<(String, i32)> {
    let read = |paragraph: Node<'_>, alone: bool| -> Option<(String, i32)> {
        if !matches!(paragraph.data().value, NodeValue::Paragraph) {
            return None;
        }
        let first = paragraph.first_child()?;
        let (name, position, rest) = match &first.data().value {
            NodeValue::Text(text) => {
                let (name, position, rest) = quote_header(text)?;
                (name.to_string(), position, rest.trim_start().to_string())
            }
            _ => return None,
        };
        if alone && (!rest.is_empty() || first.next_sibling().is_some()) {
            return None;
        }
        if rest.is_empty() {
            if let Some(next) = first.next_sibling()
                && matches!(
                    next.data().value,
                    NodeValue::SoftBreak | NodeValue::LineBreak
                )
            {
                next.detach();
            }
            first.detach();
            if paragraph.first_child().is_none() {
                paragraph.detach();
            }
        } else {
            first.data_mut().value = NodeValue::Text(Cow::Owned(rest));
        }
        Some((name, position))
    };
    if let Some(found) = quote.first_child().and_then(|first| read(first, false)) {
        return Some(found);
    }
    quote
        .previous_sibling()
        .and_then(|before| read(before, true))
}

fn quote_link(name: &str, position: i32, known: &Known, settings: &Settings<'_>) -> String {
    let link = match (
        known.members.get(&name.to_ascii_lowercase()),
        settings.topic,
    ) {
        (Some(member), Some(topic)) => format!(
            "<a class=\"kf-ref\" href=\"/topics/{topic}?post={position}\">@{}</a>",
            escape(member)
        ),
        (Some(member), None) => {
            let member = escape(member);
            format!("<a class=\"kf-mention\" href=\"/u/{member}\">@{member}</a>")
        }
        (None, _) => format!("@{}", escape(name)),
    };
    format!("<p class=\"kf-quote-from\">{link}</p>\n")
}

// Links and images -----------------------------------------------------------------------------

enum Target {
    /// A page of the forum: its path, without a language.
    Own(String),
    Outside(Url),
}

/// Where a link leads, or `None` when it is not an address we link to.
fn target(address: &str, settings: &Settings<'_>) -> Option<Target> {
    let address = address.trim();
    let origin = Url::parse(settings.origin).ok()?;
    let local = address.starts_with('/') && !address.starts_with("//") && !address.contains('\\');
    let url = if local {
        origin.join(address).ok()?
    } else {
        Url::parse(address).ok()?
    };
    if url.origin() == origin.origin() {
        // One address in every language; `localize` adds the reader's.
        let path = url.path();
        let path = crate::locale::strip_prefix(path).unwrap_or(path);
        // Not an address of the interface. "/fr//host" without its language is another site.
        if path.starts_with("/api/") || path.starts_with("/auth/") || path.starts_with("//") {
            return None;
        }
        let mut link = path.to_string();
        if let Some(query) = url.query() {
            link.push('?');
            link.push_str(query);
        }
        if let Some(fragment) = url.fragment() {
            link.push('#');
            link.push_str(fragment);
        }
        return Some(Target::Own(link));
    }
    let web = matches!(url.scheme(), "http" | "https") && url.has_host();
    // "https://kmerhosting.com@example.com" shows one name and goes to another.
    let misleading = !url.username().is_empty() || url.password().is_some();
    if misleading || !(web || url.scheme() == "mailto") {
        return None;
    }
    Some(Target::Outside(url))
}

/// The opening tag of a link, or `None` when its address is not one we link to.
fn open_link(address: &str, settings: &Settings<'_>) -> Option<String> {
    let url = match target(address, settings)? {
        Target::Own(link) => {
            return Some(format!("<a class=\"kf-ref\" href=\"{}\">", escape(&link)));
        }
        Target::Outside(url) => url,
    };
    let rel = if settings.trusted {
        "ugc noopener"
    } else {
        "ugc nofollow noopener"
    };
    Some(format!(
        "<a rel=\"{rel}\" href=\"{}\">",
        escape(url.as_str())
    ))
}

/// Links of the forum in the language of the reader. The HTML is ours: `<a ` is only ever a tag.
pub fn localize<'a>(html: &'a str, locale: &str) -> Cow<'a, str> {
    if locale == crate::locale::DEFAULT {
        return Cow::Borrowed(html);
    }
    Cow::Owned(
        html.replace(
            "<a class=\"kf-ref\" href=\"/",
            &format!("<a class=\"kf-ref\" href=\"/{locale}/"),
        )
        .replace(
            "<a class=\"kf-mention\" href=\"/",
            &format!("<a class=\"kf-mention\" href=\"/{locale}/"),
        ),
    )
}

struct OwnImage<'a> {
    folder: &'a str,
    width: u32,
    extension: &'a str,
    size: Option<(u32, u32)>,
}

/// `<media>/<key>/<width>.<extension>#<width>x<height>`: the address an upload answered.
fn own_image<'a>(address: &'a str, media: &str) -> Option<OwnImage<'a>> {
    let path = address.strip_prefix(media)?.strip_prefix('/')?;
    let (path, size) = match path.split_once('#') {
        Some((path, size)) => (path, Some(size)),
        None => (path, None),
    };
    let (key, file) = path.split_once('/')?;
    let hyphenated = key.len() == 36 && key.bytes().all(|b| !b.is_ascii_uppercase());
    if !hyphenated || uuid::Uuid::try_parse(key).is_err() {
        return None;
    }
    let (width, extension) = file.split_once('.')?;
    let number = |text: &str| -> Option<u32> {
        let digits = text.len() <= 5 && text.bytes().all(|b| b.is_ascii_digit());
        digits.then(|| text.parse().ok())?.filter(|n| *n > 0)
    };
    let width = number(width).filter(|width| *width <= 1920)?;
    if !matches!(extension, "jpg" | "png" | "webp") {
        return None;
    }
    let folder = &address[..media.len() + 1 + key.len()];
    let size = size
        .and_then(|size| size.split_once('x'))
        .and_then(|(w, h)| Some((number(w)?, number(h)?)));
    Some(OwnImage {
        folder,
        width,
        extension,
        size,
    })
}

/// An image of the forum. One from another site becomes a link: it could be changed later, and it
/// would tell that site who reads the topic.
fn image_html(node: Node<'_>, address: &str, settings: &Settings<'_>) -> String {
    let mut alt = String::new();
    for child in node.descendants() {
        match &child.data().value {
            NodeValue::Text(text) => alt.push_str(text),
            NodeValue::Code(code) => alt.push_str(&code.literal),
            NodeValue::SoftBreak | NodeValue::LineBreak => alt.push(' '),
            _ => {}
        }
    }
    let alt = super::text::shorten(alt.trim(), 300);
    let in_link = inside_link(node);
    let Some(image) = own_image(address, settings.media) else {
        let text = if alt.is_empty() { address } else { &alt };
        return match open_link(address, settings) {
            Some(open) if !in_link => format!("{open}{}</a>", escape(text)),
            _ => escape(&alt),
        };
    };
    let OwnImage {
        folder,
        width,
        extension,
        size,
    } = image;
    let folder = escape(folder);
    let sources: Vec<String> = IMAGE_WIDTHS
        .into_iter()
        .filter(|w| *w < width)
        .chain([width])
        .map(|w| format!("{folder}/{w}.{extension} {w}w"))
        .collect();
    let size = size.map_or(String::new(), |(w, h)| {
        format!(" width=\"{w}\" height=\"{h}\"")
    });
    let alt = if alt.is_empty() { "Image" } else { &alt };
    let image = format!(
        "<img src=\"{folder}/{width}.{extension}\" srcset=\"{}\" sizes=\"(max-width: 48rem) 100vw, 45rem\"{size} alt=\"{}\" loading=\"lazy\" decoding=\"async\">",
        sources.join(", "),
        escape(alt)
    );
    if in_link {
        image
    } else {
        format!("<a class=\"kf-image\" href=\"{folder}/{width}.{extension}\">{image}</a>")
    }
}

// Code -----------------------------------------------------------------------------------------

/// The copy button goes in `kf-code-head`, added by the interface.
fn code_html(info: &str, code: &str, deadline: Instant) -> String {
    let token = highlight::token(info);
    let (language, label) = match &token {
        Some(token) => (
            format!(" data-lang=\"{}\"", escape(token)),
            format!(
                "<span class=\"kf-code-lang\">{}</span>",
                escape(&highlight::label(token))
            ),
        ),
        None => (String::new(), String::new()),
    };
    format!(
        "<div class=\"kf-code\"{language}><div class=\"kf-code-head\">{label}</div><pre tabindex=\"0\"><code>{}</code></pre></div>\n",
        highlight::html(token.as_deref(), code, deadline)
    )
}

// The last word --------------------------------------------------------------------------------

const KF_CLASSES: [&str; 9] = [
    "kf-code",
    "kf-code-head",
    "kf-code-lang",
    "kf-image",
    "kf-mention",
    "kf-quote",
    "kf-quote-from",
    "kf-ref",
    "kf-table",
];

/// The end of an address `own_image` accepts.
fn is_media_file(address: &str) -> bool {
    let mut parts = address.rsplit('/');
    let (Some(file), Some(key)) = (parts.next(), parts.next()) else {
        return false;
    };
    uuid::Uuid::try_parse(key).is_ok()
        && file.split_once('.').is_some_and(|(width, extension)| {
            width.bytes().all(|b| b.is_ascii_digit()) && matches!(extension, "jpg" | "png" | "webp")
        })
}

static SANITIZER: LazyLock<ammonia::Builder<'static>> = LazyLock::new(|| {
    let mut builder = ammonia::Builder::empty();
    builder
        .tags(HashSet::from([
            "a",
            "blockquote",
            "br",
            "code",
            "del",
            "div",
            "em",
            "h3",
            "h4",
            "h5",
            "h6",
            "hr",
            "img",
            "input",
            "li",
            "ol",
            "p",
            "pre",
            "span",
            "strong",
            "table",
            "tbody",
            "td",
            "th",
            "thead",
            "tr",
            "ul",
        ]))
        .clean_content_tags(HashSet::from(["script", "style"]))
        .generic_attributes(HashSet::new())
        .tag_attributes(HashMap::from([
            ("a", HashSet::from(["class", "href", "rel"])),
            ("blockquote", HashSet::from(["class"])),
            ("div", HashSet::from(["class", "data-lang"])),
            (
                "img",
                HashSet::from([
                    "src", "srcset", "sizes", "width", "height", "alt", "loading", "decoding",
                ]),
            ),
            (
                "input",
                HashSet::from(["aria-label", "checked", "disabled", "type"]),
            ),
            ("ol", HashSet::from(["start"])),
            ("p", HashSet::from(["class"])),
            ("pre", HashSet::from(["tabindex"])),
            ("span", HashSet::from(["class"])),
            ("td", HashSet::from(["align"])),
            ("th", HashSet::from(["align"])),
        ]))
        .link_rel(None)
        .url_schemes(HashSet::from(["http", "https", "mailto"]))
        .url_relative(ammonia::UrlRelative::PassThrough)
        .attribute_filter(|element, attribute, value| match (element, attribute) {
            (_, "class") => {
                let known = KF_CLASSES.contains(&value)
                    || value
                        .strip_prefix("hl-")
                        .is_some_and(|class| highlight::CLASSES.contains(&class));
                known.then_some(Cow::Borrowed(value))
            }
            ("img", "src") => is_media_file(value).then_some(Cow::Borrowed(value)),
            ("img", "srcset") => value
                .split(", ")
                .all(|source| {
                    source
                        .split_once(' ')
                        .is_some_and(|(url, _)| is_media_file(url))
                })
                .then_some(Cow::Borrowed(value)),
            ("input", "type") => (value == "checkbox").then_some(Cow::Borrowed(value)),
            _ => Some(Cow::Borrowed(value)),
        });
    builder
});

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "0b0e7a52-6a0e-4a57-9a0e-2f6f6f0a1b2c";

    fn known() -> Known {
        Known {
            members: HashMap::from([
                ("alice".into(), "Alice".into()),
                ("bob_2".into(), "bob_2".into()),
            ]),
            topics: HashSet::from([12]),
        }
    }

    fn settings(trusted: bool) -> Settings<'static> {
        Settings {
            origin: "https://forum.kmerhosting.com",
            media: "https://media.example/forum-media",
            topic: Some(7),
            trusted,
        }
    }

    fn html(text: &str) -> String {
        render(text, &known(), &settings(false)).html
    }

    /// Every element and attribute of some HTML. A `<` in a text is always written `&lt;`.
    fn elements(html: &str) -> Vec<(String, Vec<(String, String)>)> {
        let mut found = Vec::new();
        let mut rest = html;
        while let Some(at) = rest.find('<') {
            rest = &rest[at + 1..];
            let mut attributes = Vec::new();
            let end = rest.find([' ', '>']).expect("a tag ends");
            let name = rest[..end].to_string();
            rest = &rest[end..];
            while let Some(more) = rest.strip_prefix(' ') {
                let equal = more.find('=').expect("an attribute has a value");
                let value = more[equal + 1..].strip_prefix('"').expect("quotes");
                let close = value.find('"').expect("closing quote");
                attributes.push((more[..equal].to_string(), value[..close].to_string()));
                rest = &value[close + 1..];
            }
            rest = rest.strip_prefix('>').expect("a tag closes");
            found.push((name, attributes));
        }
        found
    }

    /// What must be true of the HTML of any text.
    fn assert_safe(source: &str, html: &str) {
        let mut open: Vec<String> = Vec::new();
        for (name, attributes) in elements(html) {
            if let Some(name) = name.strip_prefix('/') {
                assert_eq!(open.pop().as_deref(), Some(name), "{source:?} -> {html}");
                continue;
            }
            assert!(
                SANITIZER.clone_tags().contains(name.as_str()),
                "{name}: {source:?}"
            );
            if !matches!(name.as_str(), "br" | "hr" | "img" | "input") {
                open.push(name.clone());
            }
            for (attribute, value) in attributes {
                assert!(
                    SANITIZER.clone_tag_attributes()[name.as_str()].contains(attribute.as_str()),
                    "{name} {attribute}: {source:?}"
                );
                match attribute.as_str() {
                    "href" => {
                        let own = value.starts_with('/') && !value.starts_with("//");
                        let web = ["https://", "http://", "mailto:"]
                            .iter()
                            .any(|scheme| value.starts_with(scheme));
                        assert!(own || web, "{value}: {source:?}");
                    }
                    "src" => assert!(
                        value.starts_with("https://media.example/forum-media/"),
                        "{value}: {source:?}"
                    ),
                    _ => {}
                }
            }
        }
        assert!(open.is_empty(), "left open {open:?}: {source:?}");
    }

    #[test]
    fn common_markdown() {
        assert_eq!(
            html("Hello **you**\nnew line"),
            "<p>Hello <strong>you</strong><br>\nnew line</p>\n"
        );
        assert!(html("~~old~~").contains("<del>old</del>"));
        assert!(html("# Title").contains("<h3>Title</h3>"));
        assert!(html("## Title").contains("<h4>Title</h4>"));
        assert!(html("###### Title").contains("<h6>Title</h6>"));
        assert!(!html("# Title").contains("<h1"));
        let table = html("| a | b |\n|:-:|---|\n| 1 | 2 |");
        assert!(table.starts_with("<div class=\"kf-table\">"), "{table}");
        assert!(table.contains("<th align=\"center\">a</th>"), "{table}");
        let tasks = html("- [x] done\n- [ ] not yet");
        assert!(tasks.contains("aria-label=\"Done\" checked"), "{tasks}");
        assert!(tasks.contains("aria-label=\"To do\" disabled"), "{tasks}");
        assert!(html("3. a\n4. b").contains("<ol start=\"3\">"));
    }

    #[test]
    fn typed_html_is_shown_as_text() {
        let html = html("Edit <VirtualHost *:80> and <b>this</b>\n\n<div>block</div>");
        assert!(html.contains("&lt;VirtualHost *:80&gt;"), "{html}");
        assert!(html.contains("&lt;b&gt;this&lt;/b&gt;"), "{html}");
        assert!(html.contains("&lt;div&gt;block&lt;/div&gt;"), "{html}");
    }

    #[test]
    fn the_checks_read_what_a_reader_sees() {
        let links = |text: &str| shown(text, &settings(false)).links;
        // Not code for a reader, whatever it looks like.
        for text in [
            "\\`https://evil.example/\\`",
            "- a\n  ```\nhttps://evil.example/",
            "<pre>\n```\n</pre>\n\nhttps://evil.example/",
            "[a](/&Tab;/evil.example)",
            "![a](https://evil.example/)",
            "[a][1]\n\n[1]: https://evil.example/",
        ] {
            let found = links(text);
            assert_eq!(found.len(), 1, "{text:?} {found:?}");
            assert!(found[0].contains("://evil.example/"), "{found:?}");
        }
        let own = format!("![a](https://media.example/forum-media/{KEY}/640.webp#640x480)");
        for text in [
            "`https://evil.example`",
            "```\nhttps://evil.example\n```",
            "[a](/topics/1/x) https://forum.kmerhosting.com/tags",
            &own,
        ] {
            assert!(links(text).is_empty(), "{text:?}");
        }
        for (text, expected) in [
            ("cas**i**no", "casino"),
            ("cas&shy;ino", "cas\u{ad}ino"),
            ("4111 **1111** 1111", "4111 1111 1111"),
            ("a\n\n`b`\n- c", "a\nb\n"),
        ] {
            let found = shown(text, &settings(false)).text;
            assert!(found.contains(expected), "{text:?} {found:?}");
        }
    }

    #[test]
    fn links_say_who_wrote_them() {
        let link = html("[a](https://example.com/x?a=1&b=2)");
        assert!(
            link.contains(
                "<a rel=\"ugc nofollow noopener\" href=\"https://example.com/x?a=1&amp;b=2\">a</a>"
            ),
            "{link}"
        );
        let trusted = render("https://example.com", &known(), &settings(true)).html;
        assert!(trusted.contains("rel=\"ugc noopener\""), "{trusted}");
        assert!(!trusted.contains("nofollow"));
        assert!(html("www.example.com").contains("href=\"http://www.example.com/\""));
        assert!(html("<https://example.com>").contains("href=\"https://example.com/\""));
        // Its own pages, whatever the language they were copied in.
        for own in [
            "https://forum.kmerhosting.com/fr/topics/12/x?page=2#post-40",
            "/topics/12/x?page=2#post-40",
        ] {
            let link = html(&format!("[a]({own})"));
            assert!(
                link.contains("<a class=\"kf-ref\" href=\"/topics/12/x?page=2#post-40\">a</a>"),
                "{link}"
            );
        }
        // Text only.
        for bad in [
            "//evil.example/x",
            "/\\evil.example",
            "javascript:alert(1)",
            "https://kmerhosting.com@evil.example/",
            "/fr//evil.example/x",
            "/FR//evil.example/x",
            "https://forum.kmerhosting.com/fr//evil.example/x",
            "/fr/api/me/settings",
            "/api/me/settings",
            "https://forum.kmerhosting.com/auth/start?return_to=x",
            "data:text/html,x",
            "file:///etc/passwd",
        ] {
            let link = html(&format!("[text]({bad})"));
            assert_eq!(link, "<p>text</p>\n", "{bad}");
        }
    }

    #[test]
    fn mentions_need_a_member() {
        let done = render(
            "@alice, @BOB_2. @nobody a@alice @alice.com `@alice` [@alice](https://example.com) @alice",
            &known(),
            &settings(false),
        );
        assert_eq!(done.mentions, ["Alice", "bob_2"]);
        assert_eq!(done.html.matches("kf-mention").count(), 3, "{}", done.html);
        assert!(
            done.html
                .contains("<a class=\"kf-mention\" href=\"/u/Alice\">@Alice</a>,")
        );
        assert!(done.html.contains("@nobody") && done.html.contains("<code>@alice</code>"));
        let found = references("@alice @Alice (@bob_2) `@code` #12 a#13 #14, #0 &#15; @ab");
        assert_eq!(found.handles, ["alice", "bob_2"]);
        assert_eq!(found.topics, [12, 14]);
        let many: String = (0..60).map(|n| format!("@member{n} #{n} ")).collect();
        assert_eq!(references(&many).handles.len(), MAX_MENTIONS);
        assert_eq!(references(&many).topics.len(), MAX_MENTIONS);
    }

    #[test]
    fn topic_numbers() {
        let html = html("See #12 and #13, not #12a");
        assert!(
            html.contains("<a class=\"kf-ref\" href=\"/topics/12\">#12</a> and #13, not #12a"),
            "{html}"
        );
    }

    #[test]
    fn quotes_name_their_author() {
        let expected = "<blockquote class=\"kf-quote\">\n<p class=\"kf-quote-from\"><a class=\"kf-ref\" href=\"/topics/7?post=3\">@Alice</a></p>";
        for text in [
            "> [quote=alice:3]\n> Some *text*\n\nAnswer",
            "[quote=alice:3]\n> Some *text*\n\nAnswer",
            "> [quote=alice:3]\n>\n> Some *text*\n\nAnswer",
        ] {
            let html = html(text);
            assert!(html.contains(expected), "{html}");
            assert!(
                html.contains("Some <em>text</em></p>\n</blockquote>\n<p>Answer</p>"),
                "{html}"
            );
            assert!(!html.contains("[quote"), "{html}");
            assert_eq!(references(text).handles, ["alice"]);
        }
        // A quote notifies its author by itself; it is not a mention.
        assert!(
            render("> [quote=alice:3]\n> x", &known(), &settings(false))
                .mentions
                .is_empty()
        );
        assert!(html("> [quote=nobody:3]\n> x").contains("<p class=\"kf-quote-from\">@nobody</p>"));
        assert!(html("> plain").starts_with("<blockquote>"));
        assert!(html("> [quote=a\"b:3]\n> x").contains("<blockquote>\n<p>[quote=a\"b:3]"));
        assert_eq!(quote_header("[quote=alice:0]x"), None);
        assert_eq!(quote_header("[quote=alice:-1]x"), None);
    }

    #[test]
    fn only_the_forums_images_are_shown() {
        let base = format!("https://media.example/forum-media/{KEY}");
        let own = html(&format!("![A \"cat\"]({base}/1600.jpg#1600x900)"));
        assert!(
            own.contains(&format!(
                "<a class=\"kf-image\" href=\"{base}/1600.jpg\"><img src=\"{base}/1600.jpg\""
            )),
            "{own}"
        );
        assert!(
            own.contains(&format!(
                "{base}/640.jpg 640w, {base}/1280.jpg 1280w, {base}/1600.jpg 1600w"
            )),
            "{own}"
        );
        assert!(
            own.contains("width=\"1600\" height=\"900\" alt=\"A &quot;cat&quot;\""),
            "{own}"
        );
        assert_eq!(
            html(&format!("[![x]({base}/640.png)](https://example.com)"))
                .matches("<a ")
                .count(),
            1
        );
        for other in [
            "https://example.com/cat.png".to_string(),
            format!("https://media.example/forum-media/{KEY}/../x.png"),
            format!("https://media.example/forum-media/{KEY}/640.svg"),
            format!("https://media.example/forum-media.evil/{KEY}/640.png"),
            format!("https://media.example/forum-media/{KEY}/99999.png"),
        ] {
            let html = html(&format!("![cat]({other})"));
            assert!(!html.contains("<img"), "{html}");
            assert!(
                html.contains("nofollow") && html.contains(">cat</a>"),
                "{html}"
            );
        }
    }

    #[test]
    fn code_has_a_label_and_colours() {
        let html = html("```js\nconst a = \"</script>\"\n```");
        assert!(html.starts_with("<div class=\"kf-code\" data-lang=\"js\"><div class=\"kf-code-head\"><span class=\"kf-code-lang\">JavaScript"), "{html}");
        assert!(
            html.contains("<pre tabindex=\"0\"><code><span class=\"hl-keyword\">const</span>"),
            "{html}"
        );
        assert!(!html.contains("style="));
        assert!(
            super::tests::html("    indented")
                .contains("<div class=\"kf-code\"><div class=\"kf-code-head\"></div><pre")
        );
    }

    #[test]
    fn links_follow_the_readers_language() {
        let text = html("@alice `<a class=\"kf-ref\" href=\"/x\">` [a](/topics/1)");
        let french = localize(&text, "fr");
        assert!(
            french.contains("href=\"/fr/u/Alice\"") && french.contains("href=\"/fr/topics/1\"")
        );
        assert!(!french.contains("/fr/x"), "{french}");
        assert_eq!(localize(&text, "en"), text);
    }

    /// Known ways to run a script, as they are published in the usual cheat sheets.
    const ATTACKS: &[&str] = &[
        "<script>alert(1)</script>",
        "<ScRiPt src=//evil.example/x.js></sCrIpT>",
        "<<script>alert(1)//<</script>",
        "<img src=x onerror=alert(1)>",
        "<img src=\"x\" onerror=\"alert(1)\">",
        "<IMG SRC=javascript:alert('XSS')>",
        "<IMG SRC=&#106;&#97;&#118;&#97;&#115;&#99;&#114;&#105;&#112;&#116;&#58;alert(1)>",
        "<IMG \"\"\"><SCRIPT>alert(1)</SCRIPT>\"\\>",
        "<svg onload=alert(1)>",
        "<svg/onload=alert(1)>",
        "<svg><script>alert&#40;1&#41;</script>",
        "<svg><animate onbegin=alert(1) attributeName=x dur=1s>",
        "<math><mi//xlink:href=\"data:x,<script>alert(1)</script>\">",
        "<math><mtext><table><mglyph><style><!--</style><img title=\"--&gt;&lt;img src=1 onerror=alert(1)&gt;\">",
        "<iframe src=javascript:alert(1)></iframe>",
        "<iframe srcdoc=\"<script>alert(1)</script>\">",
        "<object data=\"javascript:alert(1)\">",
        "<embed src=\"data:text/html;base64,PHNjcmlwdD5hbGVydCgxKTwvc2NyaXB0Pg==\">",
        "<body onload=alert(1)>",
        "<details open ontoggle=alert(1)>",
        "<input autofocus onfocus=alert(1)>",
        "<form action=javascript:alert(1)><input type=submit>",
        "<button formaction=javascript:alert(1)>x",
        "<a href=\"javascript:alert(1)\">x</a>",
        "<a href=\"jav&#x09;ascript:alert(1)\">x</a>",
        "<a href=\" &#14; javascript:alert(1)\">x</a>",
        "<style>@import 'javascript:alert(1)';</style>",
        "<div style=\"background:url(javascript:alert(1))\">",
        "<base href=\"javascript:alert(1);//\">",
        "<meta http-equiv=refresh content=\"0;url=javascript:alert(1)\">",
        "<link rel=stylesheet href=//evil.example/x.css>",
        "<template><script>alert(1)</script></template>",
        "<noscript><p title=\"</noscript><img src=x onerror=alert(1)>\">",
        "<textarea></textarea><script>alert(1)</script>",
        "<title><img src=x onerror=alert(1)></title>",
        "<!--><script>alert(1)</script>-->",
        "<!-- --!><img src=x onerror=alert(1)>",
        "<![CDATA[<script>alert(1)</script>]]>",
        "<?xml version=\"1.0\"?><script>alert(1)</script>",
        "[x](javascript:alert(1))",
        "[x](JaVaScRiPt:alert(1))",
        "[x](java\nscript:alert(1))",
        "[x](&#106;avascript:alert(1))",
        "[x](&#x6A&#x61;vascript:alert(1))",
        "[x](javascript&colon;alert(1))",
        "[x](\u{1}javascript:alert(1))",
        "[x](<javascript:alert(1)>)",
        "[x](vbscript:msgbox(1))",
        "[x](data:text/html;base64,PHNjcmlwdD4=)",
        "[x](https://a\" onmouseover=\"alert(1))",
        "[x](https://a.example \"x\\\" onmouseover=\\\"alert(1)\")",
        "[x](https://a.example/'onmouseover='alert(1))",
        "[x]: javascript:alert(1)\n\n[x]",
        "<javascript:alert(1)>",
        "<https://a.example/\"onmouseover=\"alert(1)>",
        "![x](javascript:alert(1))",
        "![x\" onerror=\"alert(1)](https://a.example/x.png)",
        "![x](x\"onerror=\"alert(1))",
        "![\"><script>alert(1)</script>](https://media.example/forum-media/0b0e7a52-6a0e-4a57-9a0e-2f6f6f0a1b2c/640.png)",
        "![x](https://media.example/forum-media/0b0e7a52-6a0e-4a57-9a0e-2f6f6f0a1b2c/640.png#1x1\"onload=\"alert(1))",
        "```\"><script>alert(1)</script>\nx\n```",
        "```js\"onmouseover=\"alert(1)\n</code></pre><script>alert(1)</script>\n```",
        "`</code><script>alert(1)</script>`",
        "| <img src=x onerror=alert(1)> |\n|---|\n| <script>alert(1)</script> |",
        "> [quote=alice:1]<script>alert(1)</script>",
        "> [quote=<script>:1]\n> x",
        "@alice<script>alert(1)</script>",
        "@\"><img src=x onerror=alert(1)>",
        "#12\"><script>alert(1)</script>",
        "- [x\"><script>] a",
        "&lt;script&gt;alert(1)&lt;/script&gt;",
        "\\<script>alert(1)</script>",
        "https://a.example/<script>alert(1)</script>",
        "https://a.example/\"onclick=alert(1)",
        "www.a.example\"onclick=alert(1)//",
        "x@a.example\"onclick=alert(1)//",
        "+ADw-script+AD4-alert(1)+ADw-/script+AD4-",
        "\u{ff1c}script\u{ff1e}alert(1)\u{ff1c}/script\u{ff1e}",
        "<a class=\"kf-ref\" href=\"/x\">x</a>",
        "<kh-island data-name=\"StaffArea\"></kh-island>",
        "<kh-slot data-slot=\"viewer\"></kh-slot>",
    ];

    #[test]
    fn attacks_stay_text() {
        for attack in ATTACKS {
            for text in [
                attack.to_string(),
                format!("> {attack}"),
                format!("- a\n- {attack}"),
                format!("**{attack}**"),
                format!("[{attack}](https://a.example)"),
                format!("```html\n{attack}\n```"),
                format!("# {attack}"),
            ] {
                assert_safe(&text, &html(&text));
            }
        }
    }

    /// Texts made of the pieces that matter, in any order, always give safe HTML of a bounded size.
    #[test]
    fn any_text_is_safe() {
        use rand::prelude::*;
        let mut random = rand::rngs::StdRng::seed_from_u64(20_261_228);
        let parts = [
            "<",
            ">",
            "\"",
            "'",
            "`",
            "```",
            "```js\n",
            "\n",
            "\n\n",
            "> ",
            "- ",
            "- [x] ",
            "* ",
            "_",
            "**",
            "~~",
            "[",
            "]",
            "(",
            ")",
            "](",
            "![",
            "!",
            "|",
            "|---|\n",
            "# ",
            "\\",
            "&",
            "&#",
            "&lt;",
            ";",
            "@alice",
            "@",
            "#12",
            "[quote=alice:3]",
            "https://a.example/",
            "javascript:",
            "mailto:",
            "//",
            "www.a.example",
            "    ",
            "\t",
            "<script>",
            "</script>",
            "<img src=x onerror=x>",
            "<!--",
            "-->",
            "</a>",
            "</blockquote>",
            "</code></pre>",
            "text",
            "é",
            "你好",
            "\u{200d}",
            "1. ",
            "---\n",
            "===\n",
            "a@b.example",
        ];
        for _ in 0..1500 {
            let length = random.random_range(1..60);
            let text: String = (0..length)
                .map(|_| *parts.choose(&mut random).unwrap())
                .collect();
            let html = html(&text);
            assert_safe(&text, &html);
            assert!(html.len() <= MAX_HTML);
        }
    }

    #[test]
    fn hostile_sizes_stay_bounded() {
        let started = Instant::now();
        for text in [
            ">".repeat(MAX_BODY),
            "> ".repeat(MAX_BODY / 2),
            "- ".repeat(MAX_BODY / 2),
            "*a _b ".repeat(MAX_BODY / 6),
            "[".repeat(MAX_BODY),
            "![".repeat(MAX_BODY / 2),
            "[a](".repeat(MAX_BODY / 4),
            "<a ".repeat(MAX_BODY / 3),
            "`".repeat(MAX_BODY),
            "|a".repeat(MAX_BODY / 2),
            format!("{}\n{}\n", "|a".repeat(200), "|-".repeat(200)) + &"|\n".repeat(15_000),
            "@alice ".repeat(MAX_BODY / 7),
            "https://a.example/ ".repeat(MAX_BODY / 19),
            format!("```js\n{}\n```", "a+b;(\"".repeat(MAX_BODY / 7)),
            format!("```js\n{}\n```", "a+b;(1)\n".repeat(MAX_BODY / 9)),
            format!("```php\n{}\n```", "<?php $a->b['c'] /*".repeat(1000)),
        ] {
            let html = html(&text);
            assert_safe(&text[..20], &html);
            assert!(html.len() <= MAX_HTML, "{}", &text[..20]);
        }
        assert!(
            started.elapsed() < Duration::from_secs(60),
            "{:?}",
            started.elapsed()
        );
    }
}
