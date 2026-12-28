//! Links of a Markdown text and the domains it names.

use std::sync::LazyLock;

use regex::Regex;

use super::text::{fold, plain};

/// The text without its code: an address in a configuration file is not a link.
fn without_code(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut fence: Option<(char, usize)> = None;
    for line in text.lines() {
        let start = line.trim_start_matches(' ');
        let mark = start.chars().next().filter(|c| matches!(c, '`' | '~'));
        let length = mark.map_or(0, |mark| start.chars().take_while(|c| *c == mark).count());
        let indent = line.len() - start.len();
        match (fence, mark) {
            (Some((open, least)), Some(mark))
                if mark == open && length >= least && start[length..].trim().is_empty() =>
            {
                fence = None;
            }
            (Some(_), _) => {}
            (None, Some(mark))
                if length >= 3 && indent < 4 && !(mark == '`' && start[length..].contains('`')) =>
            {
                fence = Some((mark, length));
            }
            _ => {
                // `code` on one line; an unclosed mark is ordinary text.
                let mut rest = line;
                while let Some(open) = rest.find('`') {
                    let ticks = rest[open..].chars().take_while(|c| *c == '`').count();
                    let after = &rest[open + ticks..];
                    let Some(close) = after.find(&"`".repeat(ticks)) else {
                        break;
                    };
                    out.push_str(&rest[..open]);
                    out.push(' ');
                    rest = &after[close + ticks..];
                }
                out.push_str(rest);
                out.push('\n');
            }
        }
    }
    // An unclosed fence hides the rest of the page from readers too.
    out
}

/// The host a browser would open, in lower case. `None`: nothing that looks like one.
fn host(address: &str) -> Option<String> {
    let authority = address.split(['/', '?', '#', '\\']).next()?;
    // "https://kmerhosting.com@other.example" opens other.example.
    let host = authority.rsplit('@').next()?;
    let host = match host.strip_prefix('[') {
        Some(ip) => ip.split(']').next()?,
        None => host.split(':').next()?,
    };
    let host = percent_encoding::percent_decode_str(host)
        .decode_utf8()
        .ok()?;
    let host = fold(&host).trim_matches('.').to_string();
    (!host.is_empty()).then_some(host)
}

fn within(host: &str, domain: &str) -> bool {
    host.strip_suffix(domain)
        .is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
}

/// Links to other sites that readers could follow.
pub fn count(text: &str) -> usize {
    static LINK: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?i)(?:\b[a-z][a-z0-9+.-]{1,20}://|\bwww\.|\]\(\s*<?\s*//|\]:\s*<?//|\]\(\s*<?\s*https?:/*)([^\s<>"')\]]*)"#).expect("valid")
    });
    let text = plain(&without_code(text));
    LINK.captures_iter(&text)
        .filter_map(|found| host(&found[1]))
        .filter(|host| !within(host, "kmerhosting.com"))
        .count()
}

/// Every domain written in the text, as a link, in code, or in full: "bad.example", "bad[.]example".
pub fn domains(text: &str) -> Vec<String> {
    static DOT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"\s?(?:\[\s?(?:\.|dot)\s?\]|\(\s?(?:\.|dot)\s?\)|\{\s?(?:\.|dot)\s?\})\s?|\sdot\s",
        )
        .expect("valid")
    });
    static DOMAIN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"[\p{L}\p{N}][\p{L}\p{N}\p{M}_-]*(?:\.[\p{L}\p{N}_-][\p{L}\p{N}\p{M}_-]*)+")
            .expect("valid")
    });
    let text = plain(text);
    let text = percent_encoding::percent_decode_str(&text).decode_utf8_lossy();
    let text = fold(&text);
    let text = DOT.replace_all(&text, ".");
    DOMAIN
        .find_iter(&text)
        .map(|found| found.as_str().to_string())
        .collect()
}

/// Whether one of the domains is `rule` or below it.
pub fn names(domains: &[String], rule: &str) -> bool {
    let rule = fold(rule.trim());
    let rule = rule.strip_prefix("*.").unwrap_or(&rule).trim_matches('.');
    !rule.is_empty() && domains.iter().any(|domain| within(domain, rule))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_links_to_other_sites() {
        for (text, expected) in [
            ("nothing", 0),
            ("https://a.example and http://b.example/x?y=1", 2),
            (
                "[a](https://a.example) www.b.example <https://c.example>",
                3,
            ),
            ("https://kmerhosting.com/x https://docs.kmerhosting.com", 0),
            ("https://kmerhosting.com@evil.example", 1),
            (
                "https://kmerhosting.com.evil.example https://notkmerhosting.com",
                2,
            ),
            ("[a](//evil.example)", 1),
            (
                "[a](&#104;ttps://evil.example) [b](https\\://evil.example)",
                2,
            ),
            ("[a](https:evil.example)", 1),
            ("`https://a.example` and ``https://b.example``", 0),
            ("```\nhttps://a.example\n```\nhttps://b.example", 1),
            ("~~~nginx\nproxy_pass http://127.0.0.1;\n~~~", 0),
            ("```not closed` https://a.example", 1),
            ("[1]: //evil.example", 1),
            ("ftp://files.example/a", 1),
            ("ＨＴＴＰ no", 0),
        ] {
            assert_eq!(count(text), expected, "{text}");
        }
    }

    #[test]
    fn domain_rules() {
        let named = |text: &str| names(&domains(text), "bad.example");
        for text in [
            "bad.example",
            "https://shop.BAD.example/x",
            "bad[.]example",
            "bad (dot) example",
            "bad dot example",
            "`bad.example`",
            "https://a@bad.example:8080/",
            "https://bad%2Eexample",
            "b\u{200b}ad.example",
            "bаd.example", // Cyrillic a
        ] {
            assert!(named(text), "{text}");
        }
        for text in ["notbad.example", "bad.example.org", "bad example", ""] {
            assert!(!named(text), "{text}");
        }
        assert!(names(&domains("x.bad.example"), "*.bad.example"));
        assert!(!names(&domains("a.b"), "."));
    }

    #[test]
    fn long_hostile_texts_are_quick() {
        let started = std::time::Instant::now();
        for text in [
            "`".repeat(40_000),
            "[".repeat(40_000),
            "a.".repeat(20_000),
            "](<".repeat(13_000),
            "` ``".repeat(10_000),
        ] {
            count(&text);
            domains(&text);
        }
        assert!(started.elapsed().as_secs() < 5);
    }
}
