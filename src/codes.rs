//! A sign-in or verification code in a message, for the reader's card with Copy code (as
//! Gmail shows). Read here, from the message's own text: nothing is sent anywhere.
//!
//! A code is 4 to 8 digits (or two even groups, "123 456" or "1234-5678") that the
//! message names as a code, in any language Nimbra speaks:
//! - on a line of its own, in a message that speaks of a code ("Please enter the following
//!   code:", then "319132");
//! - or in the sentence that names it, with no other number between ("Your code is
//!   123456", "123456 is your login code", "認証コードは123456です").
//!
//! A number that is part of something else is never one: a price, a date or time, a phone
//! number, an address, a link or an order "#". Nor is a promo, gift, postal or tracking
//! code. When a message names two different codes, it shows none.

use crate::rich::{Block, Kind};

/// How much of a message is read: a code is at its start.
const READ: usize = 6000;
/// How far a code may stand from the word that names it, in characters.
const NEAR: usize = 32;

/// The words for a code, lowercase, as stems: (stem, must start a word, must end one).
const NAMES: &[(&str, bool, bool)] = &[
    // English, French, German, Dutch ("Bestätigungscode", "verificatiecode"), "passcode".
    ("code", false, false),
    ("one-time password", false, false),
    ("otp", true, true),
    ("pin", true, true),
    // Spanish and Portuguese, Italian ("codice"), Romanian ("codul").
    ("código", true, false),
    ("cod", true, false),
    // Polish, Swedish, Danish, Norwegian, Turkish, Albanian ("kodu", "engangskode").
    ("kod", false, false),
    // Czech and Hungarian, Finnish ("vahvistuskoodi").
    ("kód", false, false),
    ("koodi", false, false),
    // Russian and Ukrainian, Greek.
    ("код", true, false),
    ("κωδικ", true, false),
    // Japanese, Chinese, Korean: written without spaces.
    ("コード", false, false),
    ("認証番号", false, false),
    ("確認番号", false, false),
    ("验证码", false, false),
    ("驗證碼", false, false),
    ("校验码", false, false),
    ("动态码", false, false),
    ("인증번호", false, false),
    ("코드", false, false),
];

/// Words that make the code next to them some other kind ("promo code", "código postal").
const OTHER: &[&str] = &[
    "promo",
    "promotion",
    "promotional",
    "discount",
    "coupon",
    "voucher",
    "gift",
    "referral",
    "invite",
    "zip",
    "postal",
    "post",
    "area",
    "country",
    "tracking",
    "qr",
    "bar",
    "source",
    "rabatt",
    "gutschein",
    "postale",
    "sconto",
    "descuento",
    "desconto",
    "réduction",
    "parrainage",
];

/// The code the message gives, if it gives exactly one (`subject` and its text are read).
pub fn code(subject: &str, blocks: &[Block]) -> Option<String> {
    let mut lines = vec![subject.to_string()];
    let mut read = subject.len();
    for block in blocks {
        if read > READ {
            break;
        }
        if block.quote > 0 || matches!(block.kind, Kind::Image { .. } | Kind::Rule) {
            continue;
        }
        let text = unlinked(block);
        read += text.len();
        lines.push(text);
    }
    let named = lines.iter().any(|line| !names(line).is_empty());
    if !named {
        return None;
    }
    // Codes on a line of their own outrank those in a sentence.
    let (mut alone, mut inline) = (Vec::new(), Vec::new());
    for line in &lines {
        if let Some(code) = whole_line(line) {
            alone.push(code);
            continue;
        }
        inline.extend(in_sentence(line));
    }
    let pick = |found: Vec<String>| match found.split_first() {
        Some((first, rest)) if rest.iter().all(|c| c == first) => Some(Some(first.clone())),
        Some(_) => Some(None),
        None => None,
    };
    pick(alone).or_else(|| pick(inline)).flatten()
}

/// A block's text with its links' words blanked: a link's text is not a code.
fn unlinked(block: &Block) -> String {
    let linked = |i: usize| {
        block
            .spans
            .iter()
            .any(|s| s.link.is_some() && s.range.contains(&i))
    };
    block
        .text
        .char_indices()
        .map(|(i, ch)| if linked(i) { ' ' } else { ch })
        .collect()
}

/// The digits of a line that is only a code ("319132", "319 132", "3 1 9 1 3 2").
fn whole_line(line: &str) -> Option<String> {
    let line = line.trim().trim_end_matches('.');
    if line.is_empty()
        || !line
            .chars()
            .all(|c| c.is_ascii_digit() || c == ' ' || c == '-')
    {
        return None;
    }
    let digits: String = line.chars().filter(char::is_ascii_digit).collect();
    let groups: Vec<&str> = line.split([' ', '-']).filter(|g| !g.is_empty()).collect();
    let even = match groups[..] {
        [_] => true,
        [a, b] => a.len() == b.len(),
        _ => groups.iter().all(|g| g.len() == 1),
    };
    ((4..=8).contains(&digits.len()) && even).then_some(digits)
}

/// Where the line names a code: the byte range of each such word.
fn names(line: &str) -> Vec<std::ops::Range<usize>> {
    let lower = line.to_lowercase();
    // Lowercasing can change byte lengths; such a line is read as it is.
    let text = if lower.len() == line.len() {
        lower.as_str()
    } else {
        line
    };
    let mut found = Vec::new();
    for (stem, starts, ends) in NAMES {
        for (at, _) in text.match_indices(stem) {
            let end = at + stem.len();
            let before = text[..at].chars().next_back();
            let after = text[end..].chars().next();
            if (*starts && before.is_some_and(char::is_alphanumeric))
                || (*ends && after.is_some_and(char::is_alphanumeric))
                || other_kind(text, at, end)
            {
                continue;
            }
            found.push(at..end);
        }
    }
    found
}

/// Whether a word right before or after the code's name makes it another kind of code.
fn other_kind(text: &str, at: usize, end: usize) -> bool {
    let word_before = text[..at]
        .trim_end_matches([' ', '-'])
        .rsplit(|c: char| !c.is_alphanumeric())
        .next()
        .unwrap_or_default();
    let word_after = text[end..]
        .trim_start_matches(|c: char| c.is_alphanumeric())
        .trim_start_matches([' ', '-'])
        .split(|c: char| !c.is_alphanumeric())
        .find(|w| !w.is_empty() && *w != "de")
        .unwrap_or_default();
    // "Post" and the like name the code only when written apart from it, or as one word
    // ending in "code" ("postcode", "barcode").
    OTHER.contains(&word_before)
        || OTHER.contains(&word_after)
        || OTHER.iter().any(|o| text[..at].ends_with(o))
}

/// The code a sentence names: its one number, near the word for a code, with no
/// sentence's end between them.
fn in_sentence(line: &str) -> Option<String> {
    let names = names(line);
    if names.is_empty() {
        return None;
    }
    // A line of several numbers (backup codes, an order and its total) names none of them.
    let standing: Vec<_> = numbers(line)
        .into_iter()
        .filter(|m| stands_alone(line, m.start, m.end) && !year(&line[m.clone()]))
        .collect();
    let [m] = &standing[..] else {
        return None;
    };
    let near = names.iter().any(|name| {
        let between = if name.end <= m.start {
            line.get(name.end..m.start)
        } else {
            line.get(m.end..name.start)
        };
        between.is_some_and(|between| {
            between.chars().count() <= NEAR
                && !between
                    .chars()
                    .any(|c| c.is_ascii_digit() || matches!(c, '.' | '!' | '?' | '。' | '\n'))
        })
    });
    near.then(|| {
        line[m.clone()]
            .chars()
            .filter(char::is_ascii_digit)
            .collect()
    })
}

/// Where the line has 4 to 8 digits, or two even groups ("123 456", "1234-5678").
fn numbers(line: &str) -> Vec<std::ops::Range<usize>> {
    let bytes = line.as_bytes();
    let run = |from: usize| {
        from + bytes[from..]
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .count()
    };
    let mut found = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        if !bytes[at].is_ascii_digit() {
            at += 1;
            continue;
        }
        let end = run(at);
        let len = end - at;
        let second = (matches!(len, 3 | 4) && matches!(bytes.get(end), Some(b' ' | b'-')))
            .then(|| run(end + 1))
            .filter(|&e| e - (end + 1) == len);
        match second {
            Some(e) => found.push(at..e),
            None if (4..=8).contains(&len) => found.push(at..end),
            None => {}
        }
        at = second.unwrap_or(end);
    }
    found
}

/// Whether the number is a whole thing of its own: not part of a longer number or word,
/// a price, a time, a date, a phone number, an address or an order number.
fn stands_alone(line: &str, start: usize, end: usize) -> bool {
    let mut back = line[..start].chars().rev();
    let before = back.next();
    let ok_before = match before {
        None => true,
        // Google's "G-123456".
        Some('-') => {
            back.next().is_some_and(|c| c.is_ascii_uppercase())
                && back.next().is_none_or(|c| !c.is_alphanumeric())
        }
        Some(c) => !joined(c) && !"$€£¥#+./:,@".contains(c),
    };
    let mut ahead = line[end..].chars();
    let ok_after = match ahead.next() {
        None => true,
        // The end of a sentence, not a decimal or a thousands separator.
        Some('.' | ',') => ahead.next().is_none_or(char::is_whitespace),
        Some(c) => !joined(c) && !"%/:-@€$".contains(c),
    };
    ok_before && ok_after
}

/// A character that would make the number part of a word ("A1234", "1234B"). Chinese,
/// Japanese and Korean write words and numbers together, so theirs do not.
fn joined(c: char) -> bool {
    c.is_alphanumeric()
        && !matches!(c as u32,
            0x3040..=0x30ff | 0x3400..=0x9fff | 0xac00..=0xd7af | 0xf900..=0xfaff | 0xff00..=0xffef)
}

/// A year: in a sentence, "2026" is a date, not a code.
fn year(number: &str) -> bool {
    number.len() == 4 && (number.starts_with("19") || number.starts_with("20"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blocks(lines: &[&str]) -> Vec<Block> {
        crate::rich::from_text(lines.iter().map(|l| l.to_string()).collect())
    }

    fn found(subject: &str, lines: &[&str]) -> Option<String> {
        code(subject, &blocks(lines))
    }

    #[test]
    fn a_code_on_its_own_line_is_found() {
        let twitch = [
            "Hey there,",
            "Someone is trying to log in into Twitch with a new device.",
            "Location: Springfield, United States",
            "IP address: 65.130.39.249",
            "Please enter the following code to complete the login:",
            "319132",
            "Please note that this code will expire on December 11, 2026 10:50:00 pm UTC.",
        ];
        assert_eq!(
            found("Your Twitch Login Verification Code", &twitch),
            Some("319132".into())
        );
        assert_eq!(
            found("Sign in", &["Your code:", "482 913"]),
            Some("482913".into())
        );
        assert_eq!(
            found("Sign in", &["Your code:", "4 8 2 9 1 3"]),
            Some("482913".into())
        );
    }

    #[test]
    fn a_code_in_the_sentence_that_names_it_is_found() {
        let cases = [
            ("", "Your verification code is 482913."),
            ("", "Your one-time passcode: 4829"),
            ("Amazon", "Your One-Time Password is 482913"),
            ("482913 is your Instagram code", ""),
            ("G-482913 is your Google verification code", ""),
            ("", "Ihr Bestätigungscode lautet 482913"),
            ("", "Votre code de vérification est 482913."),
            ("", "Tu código es 482-913"),
            ("", "Ваш код подтверждения: 482913"),
            ("", "認証コードは482913です。"),
            ("", "您的验证码是482913，请勿泄露。"),
            ("", "인증번호 [482913]를 입력하세요"),
            ("", "Din engangskode er 482913"),
        ];
        for (subject, line) in cases {
            let want = if line.contains("4829 ") || line.ends_with("4829") {
                "4829"
            } else {
                "482913"
            };
            assert_eq!(
                found(subject, &[line]),
                Some(want.into()),
                "{subject}{line}"
            );
        }
    }

    #[test]
    fn numbers_that_are_not_codes_are_left() {
        let cases: [(&str, &[&str]); 13] = [
            (
                "Your order #482913 has shipped",
                &["Order #482913", "Tracking code 1Z999"],
            ),
            (
                "Receipt",
                &["Your code for returns is below.", "Total: $1234.00"],
            ),
            ("Save 20% today", &["Use promo code 482913 at checkout."]),
            ("Delivery", &["Postal code 90210, call 1-800-555-1234"]),
            ("Call us", &["Questions about your code?", "555-1234"]),
            ("Your code", &["The code will expire on December 11, 2026."]),
            ("Your code", &["Meet at 10:30, room 4821"]),
            ("Lunch", &["482913"]),
            ("Hi", &["My PIN number changed on 12/04/2026"]),
            (
                "Verification",
                &["Visit example.com/verify/482913 to confirm"],
            ),
            ("Your code", &["Your backup codes: 482913, 551234"]),
            ("Two codes", &["123456", "Your code", "654321"]),
            ("Barcode", &["barcode 482913"]),
        ];
        for (subject, lines) in cases {
            assert_eq!(found(subject, lines), None, "{subject} {lines:?}");
        }
    }

    #[test]
    fn a_linked_number_and_quoted_history_are_not_read() {
        let mut linked = blocks(&["Your code is 482913"]);
        linked[0].spans.push(crate::rich::Span {
            range: 13..19,
            bold: false,
            italic: false,
            code: false,
            link: Some("https://example.com/482913".into()),
        });
        assert_eq!(code("", &linked), None);
        let mut quoted = blocks(&["Your code is 482913"]);
        quoted[0].quote = 1;
        assert_eq!(code("", &quoted), None);
    }

    #[test]
    fn the_same_code_twice_is_one_code() {
        assert_eq!(
            found("482913 is your code", &["Your code is 482913.", "482913"]),
            Some("482913".into())
        );
    }
}
