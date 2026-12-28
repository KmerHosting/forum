//! Small text tools: escaping, addresses made from titles, first words of a text.

/// Text for HTML, inside an element or a quoted attribute.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + text.len() / 8);
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// Text for XML: escaped, without the characters XML does not allow.
pub fn escape_xml(text: &str) -> String {
    let allowed: String = text
        .chars()
        .filter(|c| {
            matches!(c, '\t' | '\n' | '\r')
                || (*c >= ' ' && !matches!(c, '\u{7f}'..='\u{9f}' | '\u{fffe}' | '\u{ffff}'))
        })
        .collect();
    escape(&allowed)
}

/// What a member typed, before anything else: one kind of line end, no control characters, none of
/// the marks that make a text read in another order than it is written.
pub fn clean(text: &str) -> String {
    text.replace("\r\n", "\n")
        .chars()
        .filter(|c| match c {
            '\n' | '\t' => true,
            '\u{202d}' | '\u{202e}' | '\u{feff}' => false,
            c => !c.is_control(),
        })
        .collect()
}

/// `clean` on one line, with single spaces.
pub fn clean_line(text: &str) -> String {
    clean(text).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The part of an address made from a title: `Où est mon VPS ?` gives `ou-est-mon-vps`.
/// Other scripts are written in Latin letters.
pub fn slugify(title: &str) -> String {
    let mut slug = String::new();
    for c in deunicode::deunicode_with_tofu(title, " ").chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c.to_ascii_lowercase());
        } else if c != '\'' && !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    if slug.len() > 80 {
        let cut = slug[..80].rfind('-').filter(|at| *at > 40).unwrap_or(80);
        slug.truncate(cut);
    }
    let slug = slug.trim_matches('-');
    if slug.is_empty() {
        "topic".into()
    } else {
        slug.into()
    }
}

/// The first `max` characters of the text of HTML written by `markdown::render`, on one line and
/// cut between two words. Also works on the beginning of a longer HTML text.
pub fn excerpt(html: &str, max: usize) -> String {
    // A cut in the middle of a tag or of an entity: leave the incomplete end out.
    let html = match (html.rfind('<'), html.rfind('>')) {
        (Some(open), close) if close.is_none_or(|close| close < open) => &html[..open],
        _ => html,
    };
    let html = match html.rfind('&') {
        Some(at) if html.len() - at < 10 && !html[at..].contains(';') => &html[..at],
        _ => html,
    };
    let mut text = String::new();
    let mut rest = html;
    while let Some(open) = rest.find('<') {
        text.push_str(&rest[..open]);
        let tag = &rest[open..];
        let end = tag.find('>').map_or(tag.len(), |at| at + 1);
        // The words of two blocks do not touch.
        if ["</p", "</h", "</li", "</t", "</pre", "<br", "</div"]
            .iter()
            .any(|block| tag.starts_with(block))
        {
            text.push(' ');
        }
        rest = &tag[end..];
        // The language name above a code block is not part of the text.
        if tag.starts_with("<div class=\"kf-code-head\"") {
            rest = rest.find("</div>").map_or("", |at| &rest[at..]);
        }
        if text.len() > max * 8 {
            rest = "";
        }
    }
    text.push_str(rest);
    let text = text
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&");
    shorten(&text.split_whitespace().collect::<Vec<_>>().join(" "), max)
}

/// At most `max` characters, cut between two words, with an ellipsis when something is missing.
pub fn shorten(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let cut: String = text.chars().take(max.saturating_sub(1)).collect();
    let at = cut
        .rfind(' ')
        .filter(|at| *at > cut.len() / 2)
        .unwrap_or(cut.len());
    format!("{}…", cut[..at].trim_end_matches([' ', ',', ';', ':', '.']))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs() {
        assert_eq!(slugify("Où est mon VPS ?"), "ou-est-mon-vps");
        assert_eq!(slugify("  --Hello,   World!-- "), "hello-world");
        assert_eq!(slugify("Don't panic"), "dont-panic");
        assert_eq!(slugify("???"), "topic");
        assert_eq!(slugify("😀"), slugify("😀").to_ascii_lowercase());
        let chinese = slugify("如何设置域名");
        assert!(chinese.len() > 5 && chinese != "topic", "{chinese}");
        let long = slugify(&"word ".repeat(60));
        assert!(long.len() <= 80 && long.ends_with("word"), "{long}");
        for title in [
            "é😀 日本 ' \" <b>",
            "a/b?c#d",
            "ــ",
            "x".repeat(300).as_str(),
        ] {
            let slug = slugify(title);
            assert!(!slug.is_empty() && slug.len() <= 80);
            assert!(
                slug.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
                "{slug}"
            );
        }
    }

    #[test]
    fn excerpts() {
        assert_eq!(
            excerpt("<p>One &amp; two</p>\n<p>three</p>", 100),
            "One & two three"
        );
        assert_eq!(excerpt("<p>One two three</p>", 9), "One two…");
        assert_eq!(excerpt("<p>One</p><p class=\"k", 100), "One");
        assert_eq!(excerpt("<p>One &am", 100), "One");
        assert_eq!(
            excerpt(
                "<div class=\"kf-code\" data-lang=\"bash\"><div class=\"kf-code-head\"><span>Bash</span></div><pre><code>ls</code></pre></div>",
                100
            ),
            "ls"
        );
        assert_eq!(excerpt("<p>&amp;lt;b&amp;gt;</p>", 100), "&lt;b&gt;");
    }

    #[test]
    fn typed_text_is_cleaned() {
        assert_eq!(clean("a\r\nb\0\u{202e}c\t"), "a\nbc\t");
        assert_eq!(clean_line(" a \n\n b\t c "), "a b c");
        assert_eq!(escape_xml("a\u{1}<b>\u{ffff}"), "a&lt;b&gt;");
    }
}
