//! Colours of code blocks: `<span class="hl-…">` around the words of a known language. The colours
//! are in the styles of web/. Time and size are bounded: past them the code stays plain.

use std::sync::LazyLock;
use std::time::Instant;

use syntect::parsing::{ParseState, Scope, ScopeStack, SyntaxReference, SyntaxSet};

use super::text::escape;

static SYNTAXES: LazyLock<SyntaxSet> = LazyLock::new(two_face::syntax::extra_newlines);

/// Every class written, for the styles and the sanitizer.
pub const CLASSES: [&str; 15] = [
    "comment",
    "string",
    "escape",
    "number",
    "constant",
    "keyword",
    "operator",
    "function",
    "type",
    "tag",
    "attribute",
    "variable",
    "inserted",
    "deleted",
    "meta",
];

/// The first scope found, from the innermost one, gives the class.
static SCOPES: LazyLock<Vec<(Scope, &'static str)>> = LazyLock::new(|| {
    [
        ("comment", "comment"),
        ("constant.character.escape", "escape"),
        ("string", "string"),
        ("constant.numeric", "number"),
        ("constant", "constant"),
        ("keyword.operator", "operator"),
        ("keyword", "keyword"),
        ("storage", "keyword"),
        ("entity.name.function", "function"),
        ("support.function", "function"),
        ("variable.function", "function"),
        ("entity.name.tag", "tag"),
        ("entity.other.attribute-name", "attribute"),
        ("entity.name", "type"),
        ("support.type", "type"),
        ("support.class", "type"),
        ("variable", "variable"),
        ("markup.inserted", "inserted"),
        ("markup.deleted", "deleted"),
        ("meta.diff", "meta"),
    ]
    .into_iter()
    .filter_map(|(name, class)| Some((Scope::new(name).ok()?, class)))
    .collect()
});

const MAX_LINE: usize = 2_000;
const MAX_CODE: usize = 24_000;

/// Common names the syntaxes do not know by themselves.
fn alias(token: &str) -> &str {
    match token {
        "shell" | "console" | "terminal" | "zsh" | "sh" | "ssh" => "bash",
        "jsonc" | "json5" => "json",
        "conf" | "cfg" | "cnf" => "ini",
        "htaccess" | "apache" | "apacheconf" => "htaccess",
        "docker" | "containerfile" => "dockerfile",
        "ps" | "pwsh" => "powershell",
        "postgres" | "postgresql" | "mysql" | "psql" => "sql",
        "golang" => "go",
        other => other,
    }
}

/// The language named after the opening fence: letters, digits and `+#.-_` only.
pub fn token(info: &str) -> Option<String> {
    let token: String = info
        .split([' ', ',', '{', '\t'])
        .next()?
        .trim_start_matches('.')
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || "+#.-_".contains(*c))
        .take(24)
        .collect::<String>()
        .to_ascii_lowercase();
    (!token.is_empty()).then_some(token)
}

fn syntax(token: &str) -> Option<&'static SyntaxReference> {
    match alias(token) {
        "text" | "txt" | "plain" | "plaintext" => None,
        name => SYNTAXES.find_syntax_by_token(name),
    }
}

/// The name of a language as shown above its code.
pub fn label(token: &str) -> String {
    match token {
        "text" | "txt" | "plain" | "plaintext" => "Text".into(),
        _ => syntax(token).map_or_else(
            || token.to_string(),
            |syntax| match syntax.name.as_str() {
                "Bourne Again Shell (bash)" => "Bash".into(),
                "Apache Conf" => "Apache".into(),
                name => name.to_string(),
            },
        ),
    }
}

fn class_of(stack: &ScopeStack) -> Option<&'static str> {
    stack.as_slice().iter().rev().find_map(|scope| {
        SCOPES
            .iter()
            .find(|(prefix, _)| prefix.is_prefix_of(*scope))
            .map(|(_, class)| *class)
    })
}

/// The code as escaped HTML. Plain when the language is unknown, a line is too long or `deadline`
/// has passed.
pub fn html(token: Option<&str>, code: &str, deadline: Instant) -> String {
    token
        .and_then(syntax)
        .filter(|_| code.len() <= MAX_CODE && code.lines().all(|line| line.len() <= MAX_LINE))
        .and_then(|syntax| highlighted(syntax, code, deadline))
        .unwrap_or_else(|| escape(code))
}

fn highlighted(syntax: &SyntaxReference, code: &str, deadline: Instant) -> Option<String> {
    let mut state = ParseState::new(syntax);
    let mut stack = ScopeStack::new();
    let mut out = String::with_capacity(code.len() * 2);
    // Words of the same class next to each other share one element; the spaces after them stay out.
    let mut open: Option<&'static str> = None;
    let mut spaces = String::new();
    let mut write = |text: &str, class: Option<&'static str>, out: &mut String| {
        if text.trim().is_empty() {
            spaces.push_str(text);
            return;
        }
        if class != open && open.is_some() {
            out.push_str("</span>");
        }
        out.push_str(&spaces);
        spaces.clear();
        if class != open
            && let Some(class) = class
        {
            out.push_str("<span class=\"hl-");
            out.push_str(class);
            out.push_str("\">");
        }
        open = class;
        out.push_str(&escape(text));
    };
    for line in code.split_inclusive('\n') {
        if Instant::now() >= deadline {
            return None;
        }
        let operations = state.parse_line(line, &SYNTAXES).ok()?;
        let mut at = 0;
        for (index, operation) in operations {
            write(line.get(at..index)?, class_of(&stack), &mut out);
            at = index;
            stack.apply(&operation).ok()?;
        }
        write(line.get(at..)?, class_of(&stack), &mut out);
    }
    if open.is_some() {
        out.push_str("</span>");
    }
    out.push_str(&spaces);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn soon() -> Instant {
        Instant::now() + Duration::from_secs(20)
    }

    #[test]
    fn known_languages_get_classes() {
        for (language, code, expected) in [
            ("js", "const a = 'x' // note\n", "hl-keyword"),
            ("rust", "fn main() { let a = 1; }\n", "hl-number"),
            ("bash", "echo \"hi\" # note\n", "hl-comment"),
            ("nginx", "server { listen 80; }\n", "hl-"),
            ("toml", "a = \"b\"\n", "hl-string"),
            ("typescript", "type A = string\n", "hl-"),
            ("dockerfile", "FROM alpine:3\n", "hl-keyword"),
            ("diff", "+a\n-b\n", "hl-inserted"),
            ("php", "<?php echo 'a'; ?>\n", "hl-string"),
            ("sql", "select 1;\n", "hl-keyword"),
            ("yaml", "a: \"b\"\n", "hl-string"),
        ] {
            let html = html(Some(language), code, soon());
            assert!(html.contains(expected), "{language}: {html}");
            for class in html.split("class=\"hl-").skip(1) {
                let class = class.split('"').next().unwrap();
                assert!(CLASSES.contains(&class), "{class}");
            }
        }
    }

    #[test]
    fn the_text_is_never_changed() {
        let code = "<script>alert(\"1\")</script>\n\t& 'a' é 你好\n";
        for language in [None, Some("html"), Some("js"), Some("nope"), Some("bash")] {
            let html = html(language, code, soon());
            let mut text = String::new();
            let mut tag = false;
            for c in html.chars() {
                match c {
                    '<' => tag = true,
                    '>' => tag = false,
                    c if !tag => text.push(c),
                    _ => {}
                }
            }
            let text = text
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&quot;", "\"")
                .replace("&#39;", "'")
                .replace("&amp;", "&");
            assert_eq!(text, code, "{language:?}");
        }
    }

    #[test]
    fn too_long_or_too_late_stays_plain() {
        let long = format!("let a = \"{}\";\n", "x".repeat(MAX_LINE));
        assert!(!html(Some("js"), &long, soon()).contains("<span"));
        assert!(!html(Some("js"), "const a = 1\n", Instant::now()).contains("<span"));
    }

    #[test]
    fn language_names() {
        assert_eq!(token("JS title=\"a\"").as_deref(), Some("js"));
        assert_eq!(token("\"><script>").as_deref(), Some("script"));
        assert_eq!(token("  "), None);
        assert_eq!(label("sh"), "Bash");
        assert_eq!(label("nope"), "nope");
    }
}
