//! Things a member would regret to publish: passwords, keys, tokens, e-mail addresses and card
//! numbers. Every expression runs in linear time (crate `regex`).

use std::sync::LazyLock;

use regex::Regex;

#[derive(Debug, Default, PartialEq)]
pub struct Found {
    /// password, key, token, email, card
    pub kinds: Vec<&'static str>,
    /// A card number or a private key: refused even when the author insists.
    pub refused: bool,
}

fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("valid")
}

static PRIVATE_KEY: LazyLock<Regex> = LazyLock::new(|| {
    regex(r"-----BEGIN (?:[A-Z0-9]+ ){0,3}PRIVATE KEY(?: BLOCK)?-----|PuTTY-User-Key-File-\d")
});

/// Keys that are recognised by their own shape.
static KEY: LazyLock<Regex> = LazyLock::new(|| {
    regex(concat!(
        r"\b(?:kh_(?:live|test)_[A-Za-z0-9_-]{8,}",
        r"|(?:AKIA|ASIA)[0-9A-Z]{16}\b",
        r"|AIza[0-9A-Za-z_-]{35}",
        r"|(?:sk|rk|pk|whsec)_(?:(?:live|test)_)?[0-9A-Za-z]{20,}",
        r"|sk-[A-Za-z0-9_-]{20,}",
        r"|gh[pousr]_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{30,}",
        r"|glpat-[A-Za-z0-9_-]{18,}",
        r"|xox[abeprs]-[A-Za-z0-9-]{10,}",
        r"|npm_[A-Za-z0-9]{30,}",
        r"|SG\.[A-Za-z0-9_-]{16,}\.[A-Za-z0-9_-]{16,}",
        r"|do[por]_v1_[a-f0-9]{40,}",
        r"|(?:sbp|sb_secret)_[A-Za-z0-9_-]{20,}",
        r"|hf_[A-Za-z0-9]{30,}",
        r"|[0-9]{8,10}:AA[A-Za-z0-9_-]{32,})",
    ))
});

static TOKEN: LazyLock<Regex> = LazyLock::new(|| {
    regex(concat!(
        r"\beyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}",
        r"|\bkh_(?:oauth|refresh|code|sso)_[A-Za-z0-9_-]{8,}",
        r"|(?i:\bbearer\s+[a-z0-9._~+/-]{24,})",
    ))
});

/// `API_KEY=…`, `"secret": "…"`.
static NAMED_KEY: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r#"(?i)(?:api[_ -]?key|secret(?:[_ -]?key)?|access[_ -]?key|private[_ -]?key|(?:access|auth|api|refresh)[_ -]?token)["'`*]{0,3}\s{0,3}(?:=>|[=:：])\s{0,3}["'`*]{0,3}([^\s"'`<>*,;]{12,200})"#,
    )
});

/// "password: …" and its translations. The value is judged by `looks_secret`.
static PASSWORD: LazyLock<Regex> = LazyLock::new(|| {
    regex(concat!(
        r"(?i)(?:passwor[dt]|passwd|passphrase|\bpwd|\bpass|mot de passe|\bmdp|contrase(?:ñ|n)a|\bclave|\bsenha|kennwort|wachtwoord|has(?:ł|l)o",
        r"|\bparola|(?:ş|s)ifre|kata sandi|m(?:ậ|a)t kh(?:ẩ|a)u|пароль|密码|密碼|パスワード|비밀번호|كلمة (?:المرور|السر)|رمز عبور|पासवर्ड|পাসওয়ার্ড)",
        r#"["'`*)]{0,3}\s{0,3}(?:=>|[=:：]|(?:is|est|es|é|ist|是|为)\s)["'`*\s]{0,6}([^\s"'`<>*]{6,100})"#,
    ))
});

/// `postgres://user:secret@host`
static ADDRESS_WITH_PASSWORD: LazyLock<Regex> =
    LazyLock::new(|| regex(r"\b[a-zA-Z][a-zA-Z0-9+.-]{1,20}://[^\s:/@]{1,100}:([^\s/@]{3,200})@"));

static EMAIL: LazyLock<Regex> =
    LazyLock::new(|| regex(r"(?i)([a-z0-9._%+-]{1,64})@((?:[a-z0-9-]{1,63}\.){1,8}[a-z]{2,24})\b"));

static DIGITS: LazyLock<Regex> = LazyLock::new(|| regex(r"[0-9](?:[ -]?[0-9]){12,18}"));

/// A made-up value of a documentation, a variable, or an ordinary word?
fn looks_secret(value: &str) -> bool {
    let value = value.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '}']);
    if value.chars().count() < 6 {
        return false;
    }
    if value.starts_with(['/', '$', '{', '[', '%', '(', '&']) || value.contains("://") {
        return false;
    }
    let lower = value.to_lowercase();
    let invented = [
        "password",
        "passwd",
        "your",
        "example",
        "changeme",
        "change_me",
        "placeholder",
        "xxxx",
        "****",
        "....",
        "env.",
        "env(",
        "getenv",
        "redacted",
        "secret_here",
        "motdepasse",
    ];
    if invented.iter().any(|word| lower.contains(word)) {
        return false;
    }
    let first = value.chars().next();
    if value.chars().all(|c| Some(c) == first) {
        return false;
    }
    let digit = value.chars().any(|c| c.is_ascii_digit());
    let sign = value
        .chars()
        .any(|c| c.is_ascii_punctuation() && !matches!(c, '-' | '_' | '.' | '/' | ',' | '(' | ')'));
    digit || (sign && value.chars().any(char::is_alphabetic))
}

fn is_public_address(user: &str, domain: &str, before: &str) -> bool {
    let (user, domain) = (user.to_ascii_lowercase(), domain.to_ascii_lowercase());
    let reserved = [
        "example.com",
        "example.org",
        "example.net",
        "kmerhosting.com",
    ];
    reserved
        .iter()
        .any(|known| domain == *known || domain.ends_with(&format!(".{known}")))
        || [".example", ".test", ".local", ".invalid"]
            .iter()
            .any(|end| domain.ends_with(end))
        // ssh and git destinations.
        || matches!(user.as_str(), "git" | "root" | "user" | "noreply" | "no-reply")
        || before.trim_end().ends_with("ssh")
}

fn is_card(digits: &[u8]) -> bool {
    let prefix = |length: usize| {
        digits[..length]
            .iter()
            .fold(0u32, |number, digit| number * 10 + u32::from(*digit))
    };
    let known = match digits.len() {
        13 => digits[0] == 4,
        15 => matches!(prefix(2), 34 | 37),
        16 => {
            digits[0] == 4
                || (51..=55).contains(&prefix(2))
                || (2221..=2720).contains(&prefix(4))
                || matches!(prefix(2), 35 | 62 | 65)
                || prefix(4) == 6011
        }
        17..=19 => prefix(2) == 62,
        _ => false,
    };
    // Luhn: every second digit from the right counts double.
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(index, digit)| {
            let digit = u32::from(*digit);
            match index % 2 {
                0 => digit,
                _ if digit > 4 => digit * 2 - 9,
                _ => digit * 2,
            }
        })
        .sum();
    known && sum.is_multiple_of(10)
}

fn has_card(text: &str) -> bool {
    DIGITS.find_iter(text).any(|found| {
        let before = text[..found.start()].chars().next_back();
        let after = text[found.end()..].chars().next();
        // Part of a longer number or of an identifier.
        let apart = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric() && c != '_');
        let digits: Vec<u8> = found
            .as_str()
            .bytes()
            .filter(u8::is_ascii_digit)
            .map(|digit| digit - b'0')
            .collect();
        apart(before) && apart(after) && is_card(&digits)
    })
}

pub fn find(text: &str) -> Found {
    // Invisible characters would hide a number from the expressions, not from a reader.
    let text: String = text
        .chars()
        .filter(|c| {
            !matches!(
                c,
                '\u{200b}'..='\u{200f}' | '\u{2060}' | '\u{feff}' | '\u{ad}'
            )
        })
        .map(|c| if c == '\u{a0}' { ' ' } else { c })
        .collect();
    let mut kinds = Vec::new();
    let private_key = PRIVATE_KEY.is_match(&text);
    let secret = |pattern: &Regex| {
        pattern
            .captures_iter(&text)
            .any(|found| looks_secret(&found[1]))
    };
    if secret(&PASSWORD)
        || ADDRESS_WITH_PASSWORD
            .captures_iter(&text)
            // Short or plain ones count here: the place says what it is.
            .any(|found| &found[1] != "pass" && looks_secret(&format!("{}000", &found[1])))
    {
        kinds.push("password");
    }
    if private_key || KEY.is_match(&text) || secret(&NAMED_KEY) {
        kinds.push("key");
    }
    if TOKEN.is_match(&text) {
        kinds.push("token");
    }
    if EMAIL.captures_iter(&text).any(|found| {
        let start = found.get(0).map_or(0, |whole| whole.start());
        !is_public_address(&found[1], &found[2], &text[..start])
    }) {
        kinds.push("email");
    }
    let card = has_card(&text);
    if card {
        kinds.push("card");
    }
    Found {
        kinds,
        refused: private_key || card,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[track_caller]
    fn expect(text: &str, kinds: &[&str], refused: bool) {
        let found = find(text);
        assert_eq!(
            (found.kinds.as_slice(), found.refused),
            (kinds, refused),
            "{text}"
        );
    }

    #[test]
    fn passwords() {
        for text in [
            "My password is Tr0ub4dor&3",
            "root password: hunter2024",
            "DB_PASSWORD=s3cr3t-value",
            "mot de passe : Soleil2024!",
            "contraseña: gato1234",
            "密码：abc12345",
            "пароль: qwerty99",
            "\"password\": \"a!bcdefg\"",
            "**Password:** `Zx9kkkkk`",
            "password = 12345678",
            "postgres://admin:hunter2@db.example.com/app",
        ] {
            expect(text, &["password"], false);
        }
        for text in [
            "My password is incorrect",
            "password: your_password1",
            "Password: ********",
            "password: <new password 1>",
            "password=$DB_PASS1",
            "DB_PASSWORD=process.env.DB_PASS1",
            "I forgot my password. Is 2FA required?",
            "pwd: /var/www/html1",
            "password: min-length",
            "The password must have 12 characters",
            "http://user@host.example:8080/",
        ] {
            expect(text, &[], false);
        }
    }

    // The samples are put together here so that no scanner takes them for real ones.
    #[test]
    fn keys_and_tokens() {
        let many = "a1B2c3D4e5F6g7H8i9J0k1L2m3N4o5P6q7R8s9T0";
        for text in [
            format!("kh_{}_{many}", "live"),
            format!("AK{}ABCDEFGHIJ234567", "IA"),
            format!("g{}_{many}", "hp"),
            format!("sk_{}_{many}", "live"),
            format!("s{}-proj-{many}", "k"),
            format!("API_KEY=\"{many}\""),
            format!("client secret: {many}"),
        ] {
            expect(&text, &["key"], false);
        }
        expect(&format!("eyJ{many}.{many}.{many}"), &["token"], false);
        expect(&format!("kh_{}_{many}", "oauth"), &["token"], false);
        expect(&format!("Authorization: Bearer {many}"), &["token"], false);
        expect(
            &format!("-----BEGIN OPENSSH {} KEY-----\nabc", "PRIVATE"),
            &["key"],
            true,
        );
        expect("-----BEGIN PUBLIC KEY-----", &[], false);
        expect("ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIabc", &[], false);
        expect("API_KEY=your_api_key_here", &[], false);
        expect(
            "commit 2cb521b7e1a94f0d8c3b2a1908f7e6d5c4b3a291",
            &[],
            false,
        );
    }

    #[test]
    fn addresses() {
        expect("write to jane.doe@gmail.com", &["email"], false);
        for text in [
            "support@kmerhosting.com",
            "me@example.com",
            "ssh root@vps.my-domain.net",
            "ssh ubuntu@vps.my-domain.net",
            "git@github.com:KmerHosting/forum.git",
            "@anna hello",
            "npm i @scope/name@1.2.3",
        ] {
            expect(text, &[], false);
        }
    }

    #[test]
    fn cards() {
        for text in [
            "4111 1111 1111 1111",
            "card 5555-5555-5555-4444.",
            "378282246310005",
            "4111\u{200b}111111111111",
        ] {
            expect(text, &["card"], true);
        }
        for text in [
            "4111 1111 1111 1112",
            "order 1735372800123456",
            "x4111111111111111",
            "41111111111111110000",
            "0000 0000 0000 0000",
            "+237 6 12 34 56 78",
            "2026-12-28 07:30:00 1234567890123",
        ] {
            expect(text, &[], false);
        }
    }

    #[test]
    fn long_hostile_texts_are_quick() {
        let started = std::time::Instant::now();
        for piece in [
            "password: ",
            "a",
            "1 ",
            "a@",
            "a.",
            "eyJ",
            "://a:",
            "secret=",
            "-",
        ] {
            find(&piece.repeat(40_000 / piece.len()));
        }
        assert!(started.elapsed().as_secs() < 10, "{:?}", started.elapsed());
    }
}
