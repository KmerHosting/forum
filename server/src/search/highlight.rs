//! The extract shown under a result: escaped text, with the words found in `<mark>`.

use crate::content::text::escape;

/// What ts_headline puts around a word found. Private use characters: no text contains them, and
/// `words::snippets` removes them from the texts first.
pub const START: char = '\u{e000}';
pub const STOP: char = '\u{e001}';

const LENGTH: usize = 260;

/// `raw` comes from the database: plain text, perhaps with START and STOP. Without them (languages
/// without spaces, typing mistakes, results by meaning) the query itself is looked for.
pub fn html(raw: &str, query: &str) -> String {
    let text = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.contains(START) {
        return mark(&text);
    }
    let words: Vec<String> = query
        .split_whitespace()
        .map(|word| {
            // Not "everything but letters": vowel signs at the end of a word belong to it.
            word.trim_matches(|c: char| {
                c.is_ascii_punctuation() || "«»“”‘’¿¡…、。？！，".contains(c)
            })
            .to_lowercase()
        })
        .filter(|word| word.chars().count() >= 2)
        .collect();
    let characters: Vec<char> = text.chars().collect();
    let lowered: Vec<char> = characters.iter().map(|c| lower(*c)).collect();
    let mut found: Vec<(usize, usize)> = Vec::new();
    for word in &words {
        let word: Vec<char> = word.chars().map(lower).collect();
        let mut from = 0;
        while let Some(at) = lowered[from..]
            .windows(word.len())
            .position(|window| window == word)
        {
            found.push((from + at, from + at + word.len()));
            from += at + word.len();
            if found.len() > 200 {
                break;
            }
        }
    }
    found.sort_unstable();
    // Begins a little before the first word found.
    let start = found
        .first()
        .map_or(0, |(first, _)| first.saturating_sub(60));
    let start = if start == 0 {
        0
    } else {
        characters[start..]
            .iter()
            .take(20)
            .position(|c| *c == ' ')
            .map_or(start, |space| start + space + 1)
    };
    let end = (start + LENGTH).min(characters.len());
    let mut out = String::new();
    if start > 0 {
        out.push('…');
    }
    let mut at = start;
    for (from, to) in found {
        if from < at || to > end {
            continue;
        }
        out.extend(&characters[at..from]);
        out.push(START);
        out.extend(&characters[from..to]);
        out.push(STOP);
        at = to;
    }
    out.extend(&characters[at..end]);
    if end < characters.len() {
        out.push('…');
    }
    mark(&out)
}

/// One character for one, so that places in the text stay the same.
fn lower(c: char) -> char {
    let mut all = c.to_lowercase();
    match (all.next(), all.next()) {
        (Some(one), None) => one,
        _ => c,
    }
}

/// Escapes everything, then puts balanced `<mark>` in place of the two signs.
fn mark(text: &str) -> String {
    let mut out = String::new();
    let mut open = false;
    let mut from = 0;
    for (at, c) in text.char_indices() {
        if c != START && c != STOP {
            continue;
        }
        out.push_str(&escape(&text[from..at]));
        from = at + c.len_utf8();
        if c == START && !open {
            out.push_str("<mark>");
            open = true;
        } else if c == STOP && open {
            out.push_str("</mark>");
            open = false;
        }
    }
    out.push_str(&escape(&text[from..]));
    if open {
        out.push_str("</mark>");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_marks_are_html() {
        let raw = format!("<script>{START}ssh{STOP}</script> & \"key\"");
        assert_eq!(
            html(&raw, "ssh"),
            "&lt;script&gt;<mark>ssh</mark>&lt;/script&gt; &amp; &quot;key&quot;"
        );
        assert_eq!(html(&format!("{STOP}a{START}b"), "x"), "a<mark>b</mark>");
    }

    #[test]
    fn finds_the_query_itself() {
        assert_eq!(
            html("Use <b>SSH</b> keys", "ssh"),
            "Use &lt;b&gt;<mark>SSH</mark>&lt;/b&gt; keys"
        );
        assert_eq!(
            html("如何设置域名解析", "域名"),
            "如何设置<mark>域名</mark>解析"
        );
        assert_eq!(
            html("ตั้งค่าโดเมนของฉัน", "โดเมน"),
            "ตั้งค่า<mark>โดเมน</mark>ของฉัน"
        );
        assert_eq!(html("Nothing here", "ssh"), "Nothing here");
    }

    #[test]
    fn long_texts_begin_near_the_word() {
        let text = format!("{}needle {}", "before ".repeat(100), "after ".repeat(100));
        let out = html(&text, "needle");
        assert!(out.starts_with('…') && out.ends_with('…'), "{out}");
        assert!(out.contains("<mark>needle</mark>"));
        assert!(out.chars().count() < 300);
    }
}
