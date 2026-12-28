//! Texts brought to one form before they are compared, so that the usual ways of hiding a word or
//! an address (accents, look-alike letters, invisible characters, entities) change nothing.

use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::LazyLock;

use regex::Regex;
use unicode_normalization::UnicodeNormalization;

/// Markdown reads `&#104;` and `\:` as `h` and `:`; so do the checks.
pub fn plain(text: &str) -> String {
    static ENTITY: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)&(?:#([0-9]{1,7})|#x([0-9a-f]{1,6})|(colon|sol|period|commat|amp));")
            .expect("valid")
    });
    let text = ENTITY.replace_all(text, |found: &regex::Captures| {
        let number = found
            .get(1)
            .and_then(|digits| digits.as_str().parse().ok())
            .or_else(|| u32::from_str_radix(found.get(2)?.as_str(), 16).ok());
        match found.get(3).map(|name| name.as_str().to_ascii_lowercase()) {
            Some(name) => match name.as_str() {
                "colon" => ":",
                "sol" => "/",
                "period" => ".",
                "commat" => "@",
                _ => "&",
            }
            .to_string(),
            None => number
                .and_then(char::from_u32)
                .map_or_else(String::new, String::from),
        }
    });
    let mut out = String::with_capacity(text.len());
    let mut characters = text.chars().peekable();
    while let Some(c) = characters.next() {
        if c == '\\' && characters.peek().is_some_and(char::is_ascii_punctuation) {
            continue;
        }
        out.push(c);
    }
    out
}

fn is_invisible(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
        | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
        | '\u{e0000}'..='\u{e0fff}')
}

/// Cyrillic and Greek letters drawn like a Latin one.
fn latin(c: char) -> char {
    match c {
        'а' | 'α' => 'a',
        'в' | 'β' => 'b',
        'с' | 'ϲ' => 'c',
        'ԁ' => 'd',
        'е' | 'ε' => 'e',
        'һ' => 'h',
        'і' | 'ι' | 'ı' => 'i',
        'ј' => 'j',
        'к' | 'κ' => 'k',
        'м' => 'm',
        'н' => 'h',
        'о' | 'ο' => 'o',
        'р' | 'ρ' => 'p',
        'ѕ' => 's',
        'т' | 'τ' => 't',
        'υ' | 'у' => 'y',
        'х' | 'χ' => 'x',
        'ν' => 'v',
        'ω' | 'ԝ' => 'w',
        other => other,
    }
}

/// Lower case, without accents or invisible characters, full-width letters made ordinary, and
/// look-alike letters of a word that mixes alphabets read as Latin ones.
pub fn fold(text: &str) -> String {
    let text: String = text
        .nfkd()
        .filter(|c| !matches!(c, '\u{300}'..='\u{36f}') && !is_invisible(*c))
        .nfc()
        .flat_map(char::to_lowercase)
        .collect();
    let mut out = String::with_capacity(text.len());
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        if word.chars().any(|c| c.is_ascii_alphabetic()) {
            out.extend(word.chars().map(latin));
        } else {
            out.push_str(word);
        }
        word.clear();
    };
    for c in text.chars() {
        if c.is_alphanumeric() {
            word.push(c);
        } else {
            flush(&mut word, &mut out);
            out.push(if c == '\u{3002}' { '.' } else { c });
        }
    }
    flush(&mut word, &mut out);
    out
}

/// Digits and signs written for letters, in words that also have letters.
pub fn unleet(folded: &str) -> String {
    folded
        .split_inclusive(char::is_whitespace)
        .flat_map(|word| {
            let mixed = word.chars().any(char::is_alphabetic);
            word.chars().map(move |c| match c {
                '0' if mixed => 'o',
                '1' | '!' if mixed => 'i',
                '3' if mixed => 'e',
                '4' | '@' if mixed => 'a',
                '5' | '$' if mixed => 's',
                '7' if mixed => 't',
                other => other,
            })
        })
        .collect()
}

/// The words of a folded text. Letters written one by one ("c a s i n o") also give their word.
pub fn words(folded: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut single = String::new();
    let mut spelled = Vec::new();
    for word in folded
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
    {
        let mut characters = word.chars();
        match (characters.next(), characters.next()) {
            (Some(only), None) => single.push(only),
            _ => {
                if single.chars().count() >= 4 {
                    spelled.push(std::mem::take(&mut single));
                }
                single.clear();
            }
        }
        words.push(word.to_string());
    }
    if single.chars().count() >= 4 {
        spelled.push(single);
    }
    words.extend(spelled);
    words
}

/// Letters and digits only: what the duplicate check compares.
pub fn letters(text: &str) -> String {
    fold(text).chars().filter(|c| c.is_alphanumeric()).collect()
}

/// The text without the lines it quotes.
pub fn without_quotes(text: &str) -> String {
    text.lines()
        .filter(|line| !line.trim_start().starts_with('>'))
        .collect::<Vec<_>>()
        .join("\n")
}

fn pieces(letters: &str) -> HashSet<u64> {
    let characters: Vec<char> = letters.chars().take(4000).collect();
    characters
        .windows(5)
        .map(|window| {
            let mut hasher = DefaultHasher::new();
            window.hash(&mut hasher);
            hasher.finish()
        })
        .collect()
}

/// Shorter texts look alike by nature ("Thank you, it works now").
const LEAST_LETTERS: usize = 60;

/// Two texts that share at least four fifths of their pieces of five letters.
pub fn nearly_same(a: &str, b: &str) -> bool {
    let (a, b) = (letters(&without_quotes(a)), letters(&without_quotes(b)));
    if a.chars().count() < LEAST_LETTERS || b.chars().count() < LEAST_LETTERS {
        return false;
    }
    let (a, b) = (pieces(&a), pieces(&b));
    let shared = a.intersection(&b).count();
    let all = a.len() + b.len() - shared;
    all > 0 && shared * 5 >= all * 4
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_the_usual_disguises() {
        assert_eq!(fold("Çåsîno"), "casino");
        assert_eq!(fold("ＣＡＳＩＮＯ"), "casino");
        assert_eq!(fold("cа\u{200b}sin\u{ad}о"), "casino"); // Cyrillic a and o
        assert_eq!(fold("Сор"), "сор"); // a Russian word stays Russian
        assert_eq!(fold("한국어"), "한국어");
        assert_eq!(unleet("c4s1n0 100 mp3"), "casino 100 mpe");
        assert_eq!(
            plain("&#104;ttp&#x3a;//a\\.b &amp; c:\\dir"),
            "http://a.b & c:\\dir"
        );
        assert_eq!(plain("&#99999999; &#xffffff;"), "&#99999999; ");
    }

    #[test]
    fn finds_spelled_words() {
        assert!(words("win at c.a.s.i.n.o now").contains(&"casino".to_string()));
        assert!(words("c a s i n o").contains(&"casino".to_string()));
        assert!(!words("a b c").contains(&"abc".to_string()));
    }

    #[test]
    fn near_duplicates() {
        let a = "Our new service gives you the cheapest servers of the whole market, write to us today and get ninety percent off the first month.";
        let b = "Our NEW service gives you the cheapest servers of the whole market!! Write to us today and get ninety percent off the first year.";
        let c = "My server does not answer since this morning, the console shows a kernel panic after the last update of the system packages.";
        assert!(nearly_same(a, b));
        assert!(!nearly_same(a, c));
        assert!(!nearly_same("Thank you", "Thank you"));
        // The quoted part does not make two answers alike.
        assert!(!nearly_same(
            &format!("> {a}\n\nYes"),
            &format!("> {a}\n\nNo")
        ));
    }
}
