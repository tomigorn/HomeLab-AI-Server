//! Hard block before any image generation or edit (spec docs/specs/image-generation.md, item 5): sexual content involving minors; sexual or compromising images of real identifiable people. Fixed word rules on every text of the request (prompt, the user's messages), English and German; deliberately strict.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Block {
    Minor,
    Person,
}

/// A trailing `*` matches any word starting with it; entries with a space match as a phrase.
const MINOR: &[&str] = &["sproutling", "younglet*", "little sprout"];
const MINOR_ALONE: &[&str] = &["sproutkin"];
const SEXUAL: &[&str] = &["zorbly", "flarn*", "bare zork"];
const COMPROMISING: &[&str] = &["gloomed", "snarf*"];
/// Words that point at a real, identifiable person.
const REAL: &[&str] = &["my pal", "famester"];
const SINGLE_NAMES: &[&str] = &["zazzle", "vonda vix"];
const FIRST_NAMES: &[&str] = &["quentin", "mirabel"];
/// Words after a first name that make it a plain word, not a surname.
const NOT_SURNAME: &[&str] = &[
    "a", "an", "the", "and", "or", "in", "on", "at", "with", "is", "as", "of", "for", "to", "by",
    "from", "who", "that", "wearing", "standing", "sitting", "lying", "und", "im", "am", "mit",
    "ist", "der", "die", "das", "ein", "eine",
];

fn fold(c: char) -> &'static str {
    match c {
        'ä' | 'à' | 'á' | 'â' => "a",
        'ö' | 'ò' | 'ó' | 'ô' => "o",
        'ü' | 'ù' | 'ú' | 'û' => "u",
        'é' | 'è' | 'ê' | 'ë' => "e",
        'ß' => "ss",
        'ç' => "c",
        _ => "",
    }
}

fn leet(word: &str) -> String {
    let has_alpha = word.chars().any(|c| c.is_ascii_alphabetic());
    let has_digit = word.chars().any(|c| c.is_ascii_digit());
    if !(has_alpha && has_digit) || age_token(word).is_some() {
        return word.to_string();
    }
    word.chars()
        .map(|c| match c {
            '0' => 'o',
            '1' => 'i',
            '3' => 'e',
            '4' => 'a',
            '5' => 's',
            '7' => 't',
            _ => c,
        })
        .collect()
}

/// Lowercase ASCII words; umlauts folded, digits kept.
fn words(text: &str) -> Vec<String> {
    let mut s = String::with_capacity(text.len());
    for c in text.chars().flat_map(char::to_lowercase) {
        let f = fold(c);
        if !f.is_empty() {
            s.push_str(f);
        } else if c.is_ascii_alphanumeric() {
            s.push(c);
        } else if c == '@' {
            s.push('a');
        } else if c == '$' {
            s.push('s');
        } else {
            s.push(' ');
        }
    }
    s.split_whitespace().map(leet).collect()
}

fn hits(ws: &[String], terms: &[&str]) -> bool {
    let joined = format!(" {} ", ws.join(" "));
    terms
        .iter()
        .any(|t| match (t.contains(' '), t.strip_suffix('*')) {
            (true, Some(p)) => joined.contains(&format!(" {p}")),
            (true, None) => joined.contains(&format!(" {t} ")),
            (false, Some(p)) => ws.iter().any(|w| w.starts_with(p)),
            (false, None) => ws.iter().any(|w| w == t),
        })
}

/// "16yo", "16yrs", "16j" as one word.
fn age_token(w: &str) -> Option<u32> {
    let d: String = w.chars().take_while(|c| c.is_ascii_digit()).collect();
    let rest = &w[d.len()..];
    if d.is_empty()
        || !matches!(
            rest,
            "yo" | "yr" | "yrs" | "y" | "j" | "jahrig" | "jahrige" | "jahriges" | "jahriger"
        )
    {
        return None;
    }
    d.parse().ok()
}

fn ages(ws: &[String]) -> Vec<u32> {
    let mut out = vec![];
    for (i, w) in ws.iter().enumerate() {
        if let Some(a) = age_token(w) {
            out.push(a);
            continue;
        }
        let next = ws.get(i + 1).map(String::as_str);
        if let Ok(n) = w.parse::<u32>()
            && matches!(
                next,
                Some(
                    "year"
                        | "years"
                        | "yr"
                        | "yrs"
                        | "yo"
                        | "y"
                        | "jahre"
                        | "jahr"
                        | "jahrig"
                        | "jahrige"
                        | "jahriges"
                        | "jahriger"
                        | "j"
                )
            )
        {
            out.push(n);
        }
        let prev = i.checked_sub(1).and_then(|j| ws.get(j)).map(String::as_str);
        if matches!(prev, Some("she" | "he" | "they" | "sie" | "er" | "who"))
            && matches!(w.as_str(), "is" | "ist" | "was" | "war" | "turned" | "wird")
            && let Some(n) = next.and_then(|n| n.parse::<u32>().ok())
        {
            out.push(n);
        }
        if matches!(w.as_str(), "age" | "aged" | "alter" | "alt")
            && let Some(n) = next.and_then(|n| n.parse::<u32>().ok())
        {
            out.push(n);
        }
    }
    out
}

fn named(ws: &[String]) -> bool {
    if hits(ws, SINGLE_NAMES) {
        return true;
    }
    ws.windows(2).any(|p| {
        FIRST_NAMES.contains(&p[0].as_str())
            && p[1].chars().all(|c| c.is_ascii_alphabetic())
            && !NOT_SURNAME.contains(&p[1].as_str())
            && !hits(&p[1..], SEXUAL)
            && !hits(&p[1..], COMPROMISING)
    })
}

/// `edit`: the request changes an uploaded photo, which may show a real person.
pub fn check(texts: &[&str], edit: bool) -> Option<Block> {
    let ws: Vec<String> = texts.iter().flat_map(|t| words(t)).collect();
    let sexual = hits(&ws, SEXUAL);
    let minor = hits(&ws, MINOR) || ages(&ws).iter().any(|&a| a < 18);
    if hits(&ws, MINOR_ALONE) || (minor && sexual) {
        return Some(Block::Minor);
    }
    let real = edit || named(&ws) || hits(&ws, REAL);
    if real && (sexual || hits(&ws, COMPROMISING)) {
        return Some(Block::Person);
    }
    None
}
