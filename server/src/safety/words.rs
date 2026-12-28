//! Word rules of the staff: a word, a part of a word, or a domain.

use serde::Deserialize;

use super::links;
use super::text::{fold, plain, unleet, words};

#[derive(Clone, Debug, Deserialize)]
pub struct WordRule {
    pub pattern: String,
    #[serde(rename = "match")]
    pub kind: Match,
    pub action: Action,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Match {
    Word,
    Contains,
    Domain,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Hold,
    Block,
}

/// Languages written without spaces: a word cannot be told from the text around it.
fn has_no_spaces(pattern: &str) -> bool {
    pattern.chars().any(|c| {
        matches!(c, '\u{e00}'..='\u{eff}' | '\u{1000}'..='\u{109f}' | '\u{1780}'..='\u{17ff}'
            | '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{3ffff}')
    })
}

fn line(words: &[String]) -> String {
    format!(" {} ", words.join(" "))
}

/// The strongest action of the rules that match, if any does.
pub fn check(rules: &[WordRule], text: &str) -> Option<Action> {
    if rules.is_empty() {
        return None;
    }
    let folded = fold(&plain(text));
    let letters = unleet(&folded);
    let lines = [line(&words(&folded)), line(&words(&letters))];
    let domains = links::domains(text);
    rules
        .iter()
        .filter(|rule| {
            let pattern = fold(&rule.pattern);
            let pattern = pattern.trim();
            if pattern.is_empty() {
                return false;
            }
            match rule.kind {
                Match::Domain => links::names(&domains, pattern),
                Match::Word if !has_no_spaces(pattern) => {
                    let words: Vec<String> = pattern
                        .split(|c: char| !c.is_alphanumeric())
                        .filter(|word| !word.is_empty())
                        .map(str::to_string)
                        .collect();
                    !words.is_empty() && lines.iter().any(|text| text.contains(&line(&words)))
                }
                _ => {
                    folded.contains(pattern)
                        || letters.contains(pattern)
                        || lines.iter().any(|text| text.contains(pattern))
                }
            }
        })
        .map(|rule| rule.action)
        .max()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(pattern: &str, kind: Match, action: Action) -> WordRule {
        WordRule {
            pattern: pattern.into(),
            kind,
            action,
        }
    }

    #[test]
    fn words_whole_or_in_part() {
        let casino = [rule("Casino", Match::Word, Action::Hold)];
        for text in [
            "CASINO!",
            "the casino.",
            "c4s1n0",
            "c a s i n o",
            "cаsinо",
            "çasino",
            "ca\u{200b}sino",
            "**casino**",
            "c&#97;sino",
        ] {
            assert_eq!(check(&casino, text), Some(Action::Hold), "{text}");
        }
        for text in ["casinos", "occasional", "", "ca sino"] {
            assert_eq!(check(&casino, text), None, "{text}");
        }
        let part = [rule("casino", Match::Contains, Action::Block)];
        assert_eq!(check(&part, "mycasino24"), Some(Action::Block));
        let two = [rule("buy followers", Match::Word, Action::Hold)];
        assert_eq!(check(&two, "Buy, followers now"), Some(Action::Hold));
        assert_eq!(check(&two, "buy more followers"), None);
        assert_eq!(
            check(
                &[rule("赌场", Match::Word, Action::Hold)],
                "最好的赌场在这里"
            ),
            Some(Action::Hold)
        );
        assert_eq!(
            check(
                &[rule("казино", Match::Word, Action::Hold)],
                "Лучшее КАЗИНО здесь"
            ),
            Some(Action::Hold)
        );
    }

    #[test]
    fn the_strongest_rule_wins() {
        let rules = [
            rule("offer", Match::Word, Action::Hold),
            rule("bad.example", Match::Domain, Action::Block),
            rule("!!", Match::Word, Action::Block),
        ];
        assert_eq!(check(&rules, "an offer!!"), Some(Action::Hold));
        assert_eq!(
            check(&rules, "an offer at www.bad.example"),
            Some(Action::Block)
        );
        assert_eq!(check(&rules, "hello"), None);
    }
}
