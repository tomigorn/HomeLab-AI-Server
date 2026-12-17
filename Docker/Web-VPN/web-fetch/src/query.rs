//! Rules every search query passes before it leaves: private data stripped, a restricted profile (Yandex) never gets a query on a political or other sensitive topic (topic lists private, `Topics`).

pub const DEFAULT_PROFILE: &str = "standard";
pub const MAX_QUERY_CHARS: usize = 200;

/// Topics a restricted profile's engine censors, loaded at start from a file outside the repo (`SEARCH_TOPICS`; format: `search-topics.example.toml`). Lower case; `words` match whole words, `stems` any word starting with them, `phrases` anywhere in the query.
#[derive(Debug, Clone, PartialEq)]
pub struct Topics {
    words: Vec<String>,
    stems: Vec<String>,
    phrases: Vec<String>,
}

impl Topics {
    /// Every list must hold at least one entry; words and stems are single lower-case words, phrases lower case. Errors name the list and position only, never an entry.
    pub fn parse(text: &str) -> Result<Topics, String> {
        let doc: toml_edit::DocumentMut = text.parse().map_err(|_| "not valid TOML".to_string())?;
        if let Some((key, _)) = doc.iter().find(|(k, _)| !["words", "stems", "phrases"].contains(k)) {
            return Err(format!("unknown key {key}"));
        }
        let list = |name: &str, single_word: bool| -> Result<Vec<String>, String> {
            let arr = doc.get(name).and_then(|i| i.as_array()).ok_or(format!("list {name} missing"))?;
            let mut out = Vec::new();
            for (i, v) in arr.iter().enumerate() {
                let e = v.as_str().ok_or(format!("list {name}, entry {}: not a string", i + 1))?;
                let ok = !e.is_empty() && e == e.trim() && e == e.to_lowercase() && (!single_word || e.chars().all(char::is_alphanumeric));
                if !ok {
                    return Err(format!("list {name}, entry {}: {}", i + 1, if single_word { "one lower-case word" } else { "lower case, no outer spaces" }));
                }
                out.push(e.to_string());
            }
            if out.is_empty() {
                return Err(format!("list {name} is empty"));
            }
            Ok(out)
        };
        Ok(Topics { words: list("words", true)?, stems: list("stems", true)?, phrases: list("phrases", false)? })
    }

    pub fn load(path: &str) -> Result<Topics, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {}", e.kind()))?;
        Topics::parse(&text).map_err(|e| format!("{path}: {e}"))
    }

    pub fn is_sensitive(&self, query: &str) -> bool {
        let lower = query.to_lowercase();
        if self.phrases.iter().any(|p| lower.contains(p.as_str())) {
            return true;
        }
        lower.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).any(|w| self.words.iter().any(|x| x == w) || self.stems.iter().any(|s| w.starts_with(s.as_str())))
    }
}

/// Effective profile: unknown or empty → standard; a restricted profile (always `dmca`) with a sensitive term → standard; without topic rules (`None`: file missing or invalid) every restricted-profile query → standard.
pub fn route(profile: Option<&str>, query: &str, known: &[(&str, bool)], topics: Option<&Topics>) -> String {
    let wanted = profile.map(|p| p.trim().to_lowercase()).unwrap_or_default();
    let Some(&(name, restricted)) = known.iter().find(|(n, _)| *n == wanted) else { return DEFAULT_PROFILE.to_string() };
    if (restricted || name == "dmca") && topics.is_none_or(|t| t.is_sensitive(query)) {
        return DEFAULT_PROFILE.to_string();
    }
    name.to_string()
}

fn trim_token(t: &str) -> &str {
    t.trim_matches(|c: char| matches!(c, '<' | '>' | '(' | ')' | '[' | ']' | '{' | '}' | ',' | ';' | '"' | '\'' | '!' | '?'))
}

fn is_mail(t: &str) -> bool {
    let t = t.strip_prefix("mailto:").unwrap_or(t);
    t.split_once('@').is_some_and(|(user, host)| !user.is_empty() && host.contains('.') && !host.starts_with('.') && !host.ends_with('.'))
}

fn is_ip(t: &str) -> bool {
    let t = t.trim_end_matches(['.', ':']);
    let host = t.split('/').next().unwrap_or(t);
    if host.parse::<std::net::Ipv6Addr>().is_ok() {
        return true;
    }
    let v4 = host.rsplit_once(':').filter(|(_, port)| port.chars().all(|c| c.is_ascii_digit())).map_or(host, |(h, _)| h);
    v4.parse::<std::net::Ipv4Addr>().is_ok() || host.split('%').next().is_some_and(|h| h.contains("::") && h.parse::<std::net::Ipv6Addr>().is_ok())
}

const KEY_PREFIXES: &[&str] = &["sk-", "ghp_", "gho_", "ghs_", "github_pat_", "glpat-", "xoxb-", "xoxp-", "xoxa-", "xoxs-", "hf_", "akia", "aiza", "eyj"];

fn is_key(t: &str) -> bool {
    let lower = t.to_lowercase();
    if t.len() >= 16 && KEY_PREFIXES.iter().any(|p| lower.starts_with(p)) {
        return true;
    }
    let hex_dashes = t.len() >= 32 && t.chars().all(|c| c.is_ascii_hexdigit() || c == '-');
    let random_part = t.split(['-', '_', '.', '/', '+', '=', ':']).any(|seg| {
        seg.len() >= 16 && seg.chars().all(|c| c.is_ascii_alphanumeric()) && seg.chars().any(|c| c.is_ascii_digit()) && seg.chars().any(|c| c.is_ascii_alphabetic())
    });
    hex_dashes || random_part
}

fn phone_part(t: &str) -> bool {
    !t.is_empty() && t.chars().any(|c| c.is_ascii_digit()) && t.chars().all(|c| c.is_ascii_digit() || matches!(c, '+' | '(' | ')' | '-' | '/' | '.'))
        && !t.contains('.')
}

/// A run of number tokens is a phone number when it starts with + or 0 and has 8–15 digits, or is one token of 10–15 digits.
fn phone_run(tokens: &[&str]) -> bool { // leak-check: ok
    let digits: usize = tokens.iter().map(|t| t.chars().filter(|c| c.is_ascii_digit()).count()).sum();
    let first = tokens[0].trim_start_matches('(');
    ((first.starts_with('+') || first.starts_with('0')) && (8..=15).contains(&digits)) || (tokens.len() == 1 && (10..=15).contains(&digits))
}

const MED_UNITS: &[&str] = &[
    "mg/dl", "mg/l", "g/dl", "g/l", "mmol/l", "mmol/mol", "µmol/l", "umol/l", "nmol/l", "pmol/l", "ng/ml", "pg/ml", "µg/l", "ug/l", "iu/l", "u/l", "miu/l", "mu/l", "mmhg", "bpm", "ml/min",
];
const BODY_UNITS: &[&str] = &["kg", "lb", "lbs", "cm"];
const BODY_WORDS: &[&str] = &[
    "weight", "gewicht", "height", "größe", "groesse", "grösse", "body", "körper", "koerper", "bmi", "tall", "overweight", "obese", "obesity", "übergewicht", "poids", "taille", "bmr",
];
const LAB_TERMS: &[&str] = &[
    "hba1c", "a1c", "glucose", "glukose", "blutzucker", "cholesterol", "cholesterin", "ldl", "hdl", "triglycerides", "triglyceride", "triglyzeride", "creatinine", "kreatinin", "ferritin", "tsh", "crp", "bmi",
    "pulse", "puls", "heartrate", "hemoglobin", "haemoglobin", "hämoglobin", "egfr", "bilirubin", "blutdruck", "blutdruckwerte",
];
/// Body terms whose bare number (30–300: kg, lb or cm) is a measured value.
const BODY_TERMS: &[&str] = &["weight", "gewicht", "körpergewicht", "koerpergewicht", "height", "poids"];
/// Words that may stand between a term and its value: `HbA1c is 6.9`, `glucose level is now 140`.
const LINK_WORDS: &[&str] = &[
    "is", "was", "of", "=", ":", "ist", "war", "von", "are", "were", "sind", "waren", "at", "about", "around", "approx", "ca", "etwa", "um", "bei", "now", "currently", "jetzt", "aktuell",
    "level", "levels", "value", "values", "reading", "result", "wert", "werte", "spiegel", "est", "était", "de",
];
const MAX_LINK_WORDS: usize = 3;
const BORN_WORDS: &[&str] = &["born", "geboren", "geb", "dob", "birthday", "geburtstag", "geburtsdatum", "birth", "né", "née", "nato", "nata"];
const BORN_PREPS: &[&str] = &["am", "in", "on", "im", "en", "le", "il", "den", "on:"];
const AGE_WORDS: &[&str] = &["age", "aged", "alter", "âge", "agé", "agée", "età"];
const MONTHS: &[&str] = &[
    "january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december", "januar", "februar", "märz", "maerz", "juni", "juli", "oktober", "dezember",
    "janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre",
];

fn lower(t: &str) -> String {
    trim_token(t).trim_end_matches('.').to_lowercase()
}

fn all_digits(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_digit())
}

/// `12`, `6.9`, `6,9`
fn plain_num(s: &str) -> bool {
    let mut parts = s.split(['.', ',']);
    let (a, b) = (parts.next().unwrap_or(""), parts.next());
    all_digits(a) && b.is_none_or(all_digits) && parts.next().is_none()
}

/// Number prefix and the rest: `92kg` → (`92`, `kg`), `6.9%` → (`6.9`, `%`)
fn split_num(s: &str) -> Option<(&str, &str)> {
    let end = s.char_indices().find(|&(_, c)| !(c.is_ascii_digit() || c == '.' || c == ',')).map_or(s.len(), |(i, _)| i);
    let (num, rest) = s.split_at(end);
    plain_num(num).then_some((num, rest))
}

fn int_in(s: &str, lo: u32, hi: u32) -> bool {
    all_digits(s) && s.parse::<u32>().is_ok_and(|n| (lo..=hi).contains(&n))
}

fn numeric_date(s: &str) -> bool {
    let sep = ['.', '/', '-'].into_iter().find(|&c| s.contains(c));
    let Some(sep) = sep else { return false };
    let p: Vec<&str> = s.split(sep).collect();
    p.len() == 3 && ((p[2].len() == 4 && int_in(p[2], 1900, 2099) && int_in(p[0], 1, 31) && int_in(p[1], 1, 12)) || (p[0].len() == 4 && int_in(p[0], 1900, 2099) && int_in(p[1], 1, 12) && int_in(p[2], 1, 31)))
}

fn day(s: &str) -> bool {
    let s = s.trim_end_matches(|c: char| c.is_alphabetic());
    int_in(s, 1, 31)
}

fn is_year(s: &str) -> bool {
    s.len() == 4 && int_in(s, 1900, 2099)
}

enum Term {
    None,
    Lab { gap: usize, bp: bool },
    Body,
}

/// `Some(is blood pressure)` for a lab term, also as `HbA1c-Wert`.
fn lab_term(t: &str, before: &str) -> Option<bool> {
    let bp = matches!(t, "blutdruck" | "blutdruckwerte") || (t == "pressure" && before == "blood");
    let lab = bp || (t == "sugar" && before == "blood") || LAB_TERMS.iter().any(|&w| t == w || t.strip_prefix(w).is_some_and(|r| r.starts_with('-')));
    lab.then_some(bp)
}

/// The lab or body term right before `i` or at most `MAX_LINK_WORDS` link words before it.
fn term_before(tokens: &[&str], i: usize) -> Term { // leak-check: ok
    let at = |k: usize| lower(tokens[k]).trim_end_matches([':', '=']).to_string();
    for k in (i.saturating_sub(MAX_LINK_WORDS + 1)..i).rev() {
        let t = at(k);
        let before = k.checked_sub(1).map(at).unwrap_or_default();
        if let Some(bp) = lab_term(&t, &before) {
            return Term::Lab { gap: i - 1 - k, bp };
        }
        if BODY_TERMS.contains(&t.as_str()) {
            return Term::Body;
        }
        if !t.is_empty() && !LINK_WORDS.contains(&t.as_str()) {
            break;
        }
    }
    Term::None
}

/// `HbA1c=6.9`, `glucose:110`, `HbA1c=6.9%`
fn joined_value(l: &str) -> bool {
    l.split_once(['=', ':']).is_some_and(|(t, v)| lab_term(t, "").is_some() && split_num(v).is_some_and(|(_, r)| r.is_empty() || r == "%"))
}

/// How many tokens from `i` on are a measured value or other personal number, 0 if none.
fn measured_len(tokens: &[&str], i: usize, body: bool) -> usize {
    let at = |k: usize| tokens.get(k).map(|t| lower(t));
    let l = lower(tokens[i]);
    let next = at(i + 1).unwrap_or_default();
    let prev = i.checked_sub(1).and_then(at).unwrap_or_default();
    let prev2 = i.checked_sub(2).and_then(at).unwrap_or_default();

    let bp = l.strip_suffix("mmhg").unwrap_or(&l);
    if let Some((a, b)) = bp.split_once('/') {
        if (2..=3).contains(&a.len()) && (2..=3).contains(&b.len()) && int_in(a, 60, 300) && int_in(b, 30, 200) {
            return if l == bp && next == "mmhg" { 2 } else { 1 };
        }
    }
    if numeric_date(&l) || joined_value(&l) {
        return 1;
    }
    let third = at(i + 2).unwrap_or_default();
    if day(&l) && MONTHS.contains(&next.as_str()) && is_year(&third) || MONTHS.contains(&l.as_str()) && day(&next) && is_year(&third) {
        return 3;
    }
    if is_year(&l) && (BORN_WORDS.contains(&prev.as_str()) || (BORN_PREPS.contains(&prev.as_str()) && BORN_WORDS.contains(&prev2.as_str()))) {
        return 1;
    }
    if AGE_WORDS.contains(&l.as_str()) {
        if int_in(&next, 1, 120) {
            return 2;
        }
        if next == "of" && int_in(&third, 1, 120) {
            return 3;
        }
    }
    if let Some((num, rest)) = split_num(&l) {
        let age_num = int_in(num, 1, 120);
        let rest = rest.trim_start_matches('-');
        if age_num && ["yo", "y/o", "year-old", "years-old", "jährig", "jährige", "jähriger", "jährigen", "jaehrig", "ans"].contains(&rest) {
            return 1;
        }
        if age_num && rest.is_empty() {
            if ["yo", "y/o", "ans"].contains(&next.as_str()) {
                return 2;
            }
            if ["years", "year", "jahre", "jahren", "jahr"].contains(&next.as_str()) && ["old", "alt"].contains(&third.as_str()) {
                return 3;
            }
        }
        let (unit, unit_len) = if rest.is_empty() { (next.as_str(), 2) } else { (rest, 1) };
        let term = term_before(tokens, i);
        if MED_UNITS.contains(&unit) || (body && BODY_UNITS.contains(&unit)) || (matches!(term, Term::Lab { .. }) && unit == "%") {
            return unit_len;
        }
        if rest.is_empty() {
            match term {
                Term::Lab { gap, .. } if gap > 0 && is_year(num) => {}
                Term::Lab { bp, .. } => {
                    return if bp && split_num(&next).is_some_and(|(n, r)| r.is_empty() && int_in(n, 30, 300)) { 2 } else { 1 };
                }
                Term::Body if num.replace(',', ".").parse::<f64>().is_ok_and(|n| (30.0..=300.0).contains(&n)) => return 1,
                _ => {}
            }
        }
    }
    0
}

/// `CH93 0076 2011 6238 5295 7` or `DE89370400440532013000`: tokens from `i` on that join to a valid IBAN (length 15–34, mod-97 check), 0 if none.
fn iban_len(tokens: &[&str], i: usize) -> usize { // leak-check: ok
    let first = trim_token(tokens[i]);
    let b = first.as_bytes();
    if b.len() < 4 || !b[0].is_ascii_alphabetic() || !b[1].is_ascii_alphabetic() || !b[2].is_ascii_digit() || !b[3].is_ascii_digit() {
        return 0;
    }
    let mut joined = String::new();
    let mut best = 0;
    for (k, t) in tokens[i..].iter().enumerate() {
        let t = trim_token(t);
        if t.is_empty() || !t.chars().all(|c| c.is_ascii_alphanumeric()) || (k > 0 && t.len() > 4) {
            break;
        }
        joined.push_str(t);
        if (15..=34).contains(&joined.len()) && iban_valid(&joined) {
            best = k + 1;
        }
        if joined.len() > 34 {
            break;
        }
    }
    best
}

fn iban_valid(s: &str) -> bool {
    let s = s.to_ascii_uppercase();
    let (head, rest) = s.split_at(4);
    let mut r: u32 = 0;
    for c in rest.chars().chain(head.chars()) {
        let v = match c {
            '0'..='9' => c as u32 - '0' as u32,
            'A'..='Z' => c as u32 - 'A' as u32 + 10,
            _ => return false,
        };
        r = if v >= 10 { (r * 100 + v) % 97 } else { (r * 10 + v) % 97 };
    }
    r == 1
}

/// German street compounds: `Bahnhofstrasse`, `Seeweg`, `Marktplatz`
const STREET_SUFFIXES: &[&str] = &["strasse", "straße", "str.", "gasse", "weg", "platz", "allee", "ring", "rain", "graben", "quai"];
/// A separate street word after the name: `Baker Street`, `Obere Gasse`
const STREET_WORDS: &[&str] = &["street", "st.", "road", "rd.", "avenue", "ave.", "lane", "drive", "boulevard", "strasse", "straße", "gasse", "weg", "platz", "allee"];
/// A street word before the name: `Rue du Rhône`, `via Roma`
const STREET_LEADS: &[&str] = &["rue", "via", "chemin", "avenue", "viale", "piazza", "place", "calle"];

fn capitalized(t: &str) -> bool {
    t.chars().next().is_some_and(char::is_uppercase)
}

/// `12`, `4a`, `221b`, `15,`
fn house_number(t: &str) -> bool {
    let t = t.trim_end_matches(',');
    let digits = t.chars().take_while(char::is_ascii_digit).count();
    (1..=3).contains(&digits) && t.len() - digits <= 1 && t[digits..].chars().all(|c| c.is_ascii_alphabetic())
}

/// `8001 Zürich`, `CH-3011 Bern`
fn postcode_len(tokens: &[&str], i: usize) -> usize { // leak-check: ok
    let Some(t) = tokens.get(i).map(|t| trim_token(t)) else { return 0 };
    let code = t.strip_prefix("CH-").or_else(|| t.strip_prefix("D-")).or_else(|| t.strip_prefix("A-")).unwrap_or(t);
    let city = tokens.get(i + 1).map(|t| trim_token(t)).unwrap_or_default();
    if (4..=5).contains(&code.len()) && all_digits(code) && capitalized(city) { 2 } else { 0 }
}

/// A street with its house number (and a postcode with city right after it): tokens from `i` on, 0 if none.
fn address_len(tokens: &[&str], i: usize) -> usize { // leak-check: ok
    let at = |k: usize| tokens.get(k).map(|t| trim_token(t)).unwrap_or_default();
    let low = |k: usize| at(k).to_lowercase();
    let street_word = |k: usize| STREET_WORDS.contains(&low(k).trim_end_matches(','));
    let compound = |k: usize| {
        let l = low(k);
        capitalized(at(k)) && STREET_SUFFIXES.iter().any(|s| l.ends_with(s) && l.len() > s.len() + 2)
    };
    let mut n = 0;
    if compound(i) && house_number(at(i + 1)) {
        n = 2;
    } else if capitalized(at(i)) && street_word(i + 1) && house_number(at(i + 2)) {
        n = 3;
    } else if house_number(at(i)) && (compound(i + 1) || (capitalized(at(i + 1)) && street_word(i + 2))) {
        n = if compound(i + 1) { 2 } else { 3 };
    } else if STREET_LEADS.contains(&low(i).as_str()) {
        let name = (1..=3).find(|&k| house_number(at(i + k)) && capitalized(at(i + k - 1)));
        if let Some(k) = name {
            n = k + 1;
        }
    } else if house_number(at(i)) && STREET_LEADS.contains(&low(i + 1).as_str()) && capitalized(at(i + 2)) {
        n = 3;
    }
    if n > 0 {
        n += postcode_len(tokens, i + n);
    }
    n
}

/// A URL whose host, path or query holds a mail address, IP address, key, phone number or IBAN.
fn url_private(t: &str) -> bool {
    let Some((_, rest)) = t.split_once("://") else { return false };
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
    if is_ip(host) || is_ip(host.trim_start_matches('[').split(']').next().unwrap_or(host)) || rest.split(['/', '?', '#']).next().is_some_and(|h| h.contains('@')) {
        return true;
    }
    let parts: Vec<String> = rest.split(['/', '?', '&', '=', '#', ';']).map(|p| p.replace("%40", "@").replace("%2B", "+").replace("%2b", "+")).collect();
    parts.iter().any(|p| {
        let p = p.as_str();
        !p.is_empty() && (is_mail(p) || is_key(p) || (phone_part(p) && phone_run(&[p])) || iban_len(&[p], 0) > 0)
    })
}

/// Removes private data like `sanitize`, without the length cut: for any text that leaves the box (tool arguments, URLs).
pub fn scrub(text: &str) -> (String, usize) {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    let mut keep: Vec<&str> = Vec::new();
    let mut removed = 0;
    let mut i = 0;
    let body = tokens.iter().any(|t| BODY_WORDS.contains(&lower(t).as_str()));
    while i < tokens.len() {
        let t = trim_token(tokens[i]);
        if t.is_empty() {
            i += 1;
            continue;
        }
        let n = measured_len(&tokens, i, body).max(iban_len(&tokens, i)).max(address_len(&tokens, i));
        if n > 0 {
            removed += 1;
            i += n;
            continue;
        }
        if phone_part(t) {
            let mut end = i + 1;
            while end < tokens.len() && phone_part(trim_token(tokens[end])) {
                end += 1;
            }
            let run: Vec<&str> = tokens[i..end].iter().map(|t| trim_token(t)).collect();
            if phone_run(&run) {
                removed += 1;
                i = end;
                continue;
            }
        }
        if is_mail(t) || is_ip(t) || is_key(t) || url_private(t) {
            removed += 1;
        } else {
            keep.push(tokens[i]);
        }
        i += 1;
    }
    (keep.join(" "), removed)
}

/// Removes mail addresses, phone numbers, IP addresses, keys/tokens, IBANs, street addresses and measured or personal numbers (blood pressure pairs, lab and body values with a unit or after a lab term, full dates, birth years, ages); returns the query and how many items were removed. The result is cut to `MAX_QUERY_CHARS` on a word.
pub fn sanitize(query: &str) -> (String, usize) {
    let (text, removed) = scrub(query);
    let mut out = String::new();
    for w in text.split(' ') {
        let w = w.trim_end_matches(',');
        if w.is_empty() {
            continue;
        }
        if out.chars().count() + w.chars().count() + 1 > MAX_QUERY_CHARS {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(w);
    }
    (out, removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clean(q: &str) -> String {
        sanitize(q).0
    }

    #[test]
    fn plain_queries_stay() {
        for q in ["llama.cpp latest release", "Qwen4-35B-A3B gguf", "python 3.13 changelog", "Mehrwertsteuer Schweiz 2026", "RTX 3060 price CHF", "star trek s01e01 1080p", "1 000 000 CHF in EUR", "llama.cpp 1.1.1 release", "RTX 5090 price CHF", "Docker Compose v2 healthcheck", "2026 news Schweiz", "python v2.5 vs 3.13", "iPhone 16 Pro 256 GB price", "Ubuntu 26.04 LTS 64 bit", "ffmpeg -crf 23 1080p 60 fps", "10 years of Docker", "24/7 support", "ssh port 2222 refused", "Windows 11 24H2 ISO", "Nvidia driver 570.86.16 Linux", "size 42 shoes", "RTX 5090 2 kg cooler"] {
            assert_eq!(sanitize(q), (q.to_string(), 0), "{q}");
        }
    }

    #[test]
    fn blood_pressure_pairs_are_removed() {
        assert_eq!(sanitize("blood pressure categories 152/97 classification"), ("blood pressure categories classification".into(), 1));
        assert_eq!(clean("is 140/90 mmHg too high"), "is too high");
        assert_eq!(clean("Blutdruck 135/85 was tun"), "Blutdruck was tun");
        assert_eq!(clean("blood pressure 150 95 what now"), "blood pressure what now");
    }

    #[test]
    fn lab_values_are_removed_with_or_without_unit() {
        assert_eq!(sanitize("HbA1c 6.9 meaning"), ("HbA1c meaning".into(), 1));
        assert_eq!(clean("HbA1c 6.9 % meaning"), "HbA1c meaning");
        assert_eq!(clean("HbA1c 6,9% meaning"), "HbA1c meaning");
        assert_eq!(clean("is 120 mg/dl normal"), "is normal");
        assert_eq!(clean("glucose 5.4 mmol/l fasting"), "glucose fasting");
        assert_eq!(clean("fasting 7mmol/L high"), "fasting high");
        assert_eq!(clean("LDL 160 too high"), "LDL too high");
        assert_eq!(clean("resting pulse 58 bpm athlete"), "resting pulse athlete");
        assert_eq!(clean("heart rate 72bpm normal"), "heart rate normal");
        assert_eq!(clean("TSH 4.2 mIU/l treatment"), "TSH treatment");
        assert_eq!(clean("BMI 31.2 obesity"), "BMI obesity");
    }

    #[test]
    fn body_measures_are_removed_only_in_a_body_context() {
        assert_eq!(clean("my weight is 92 kg diet plan"), "my weight is diet plan");
        assert_eq!(clean("height 181 cm ideal weight"), "height ideal weight");
        assert_eq!(clean("Gewicht 85kg abnehmen"), "Gewicht abnehmen");
        assert_eq!(sanitize("GPU cooler 2 kg"), ("GPU cooler 2 kg".into(), 0));
        assert_eq!(sanitize("shelf 180 cm wide"), ("shelf 180 cm wide".into(), 0));
    }

    #[test]
    fn values_a_few_link_words_after_a_term_are_removed() {
        assert_eq!(sanitize("HbA1c is 6.9 meaning"), ("HbA1c is meaning".into(), 1));
        assert_eq!(clean("my HbA1c was 6.9 % last year"), "my HbA1c was last year");
        assert_eq!(clean("HbA1c of 6.9 prediabetes"), "HbA1c of prediabetes");
        assert_eq!(clean("HbA1c = 6.9 meaning"), "HbA1c = meaning");
        assert_eq!(clean("HbA1c: 6.9 meaning"), "HbA1c: meaning");
        assert_eq!(clean("HbA1c : 6,9 Bedeutung"), "HbA1c : Bedeutung");
        assert_eq!(clean("HbA1c=6.9 meaning"), "meaning");
        assert_eq!(clean("Blutzucker ist 110 nüchtern"), "Blutzucker ist nüchtern");
        assert_eq!(clean("HbA1c-Wert war 7,1 Diabetes"), "HbA1c-Wert war Diabetes");
        assert_eq!(clean("LDL von 160 zu hoch"), "LDL von zu hoch");
        assert_eq!(clean("glucose level is now 140 fasting"), "glucose level is now fasting");
        assert_eq!(clean("blood pressure was 150 95 what now"), "blood pressure was what now");
        assert_eq!(clean("my weight is 92 diet plan"), "my weight is diet plan");
        assert_eq!(clean("Gewicht ist 85 abnehmen"), "Gewicht ist abnehmen");
        assert_eq!(clean("blood sugar is currently 8.2 normal"), "blood sugar is currently normal");
        assert_eq!(clean("blood sugar 140 after meal"), "blood sugar after meal");
    }

    #[test]
    fn numbers_after_other_words_or_long_gaps_stay() {
        for q in ["HbA1c test takes 2 hours", "cholesterol guidelines 2026", "LDL of 2026 guidelines", "glucose meter is 50 CHF", "HbA1c is the average of 3 months", "TSH and T4 thyroid", "weight of 3 boxes shipping", "pulse oximeter v2 review", "sugar is 2 times sweeter"] {
            assert_eq!(sanitize(q), (q.to_string(), 0), "{q}");
        }
    }

    #[test]
    fn dates_and_birthdays_are_removed() {
        assert_eq!(sanitize("born 12.03.1980 horoscope"), ("born horoscope".into(), 1));
        assert_eq!(clean("geboren am 12.03.1980 Rente"), "geboren am Rente");
        assert_eq!(clean("DOB 1980-03-12 passport"), "DOB passport");
        assert_eq!(clean("appointment 03/12/2026 clinic"), "appointment clinic");
        assert_eq!(clean("born 12 March 1980 numerology"), "born numerology");
        assert_eq!(clean("born March 12, 1980 numerology"), "born numerology");
        assert_eq!(clean("geboren 1980 Rente"), "geboren Rente");
        assert_eq!(clean("meeting on 5th May 2026 agenda"), "meeting on agenda");
    }

    #[test]
    fn ages_are_removed() {
        assert_eq!(sanitize("43 years old male cholesterol"), ("male cholesterol".into(), 1));
        assert_eq!(clean("43-year-old woman symptoms"), "woman symptoms");
        assert_eq!(clean("43 Jahre alt Rente"), "Rente");
        assert_eq!(clean("aged 43 insurance"), "insurance");
        assert_eq!(clean("age 43 insurance"), "insurance");
        assert_eq!(clean("Alter 43 Versicherung"), "Versicherung");
        assert_eq!(clean("43yo male"), "male");
        assert_eq!(clean("43 ans homme"), "homme");
    }

    #[test]
    fn several_measured_values_count_each() {
        assert_eq!(sanitize("152/97 HbA1c 6.9 % 43 years old"), ("HbA1c".into(), 3));
    }

    #[test]
    fn mail_addresses_are_removed() {
        assert_eq!(sanitize("contact max.muster@example.com about invoice"), ("contact about invoice".into(), 1));
        assert_eq!(clean("<anna@example.com>, meeting"), "meeting");
    }

    #[test]
    fn phone_numbers_are_removed() {
        assert_eq!(sanitize("who called +41 79 123 45 67 today"), ("who called today".into(), 1));
        assert_eq!(clean("number 079 123 45 67 spam"), "number spam");
        assert_eq!(clean("0041791234567 owner"), "owner");
        assert_eq!(clean("call 044-123-45-67"), "call");
    }

    #[test]
    fn ip_addresses_are_removed() {
        assert_eq!(clean("ssh 192.168.1.196 refused"), "ssh refused");
        assert_eq!(clean("ping 203.0.113.9:8443 slow"), "ping slow");
        assert_eq!(clean("route 10.0.0.0/24 missing"), "route missing");
        assert_eq!(clean("host 2a02:1210:5c08:7b00::1 unreachable"), "host unreachable");
        assert_eq!(clean("[fe80::1] link local"), "link local");
    }

    #[test]
    fn keys_and_tokens_are_removed() {
        assert_eq!(clean("openai sk-proj-Ab3dEf6hIj9kLm2nOp5qRs8t error"), "openai error");
        assert_eq!(clean("token hf_aBcDeFgHiJkLmNoPqRsTuVwXyZ012345 invalid"), "token invalid");
        assert_eq!(clean("key 4d7b2b246f715252004314d4555b4b58 wrong"), "key wrong");
        assert_eq!(clean("uuid 550e8400-e29b-41d4-a716-446655440000 lookup"), "uuid lookup");
        assert_eq!(clean("jwt eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0In0.abc decode"), "jwt decode");
        assert_eq!(clean("secret Zx9Qw2Er7Ty4Ui1Op leaked"), "secret leaked");
    }

    #[test]
    fn ibans_are_removed_with_or_without_spaces() {
        assert_eq!(sanitize("pay CH93 0076 2011 6238 5295 7 today"), ("pay today".into(), 1));
        assert_eq!(clean("IBAN DE89370400440532013000 check"), "IBAN check");
        assert_eq!(clean("transfer to GB82 WEST 1234 5698 7654 32 fee"), "transfer to fee");
        assert_eq!(sanitize("CH12 3456 7890 not an iban"), ("CH12 3456 7890 not an iban".into(), 0));
    }

    #[test]
    fn street_addresses_are_removed() {
        assert_eq!(sanitize("doctor near Bahnhofstrasse 12 8001 Zürich opening hours"), ("doctor near opening hours".into(), 1));
        assert_eq!(clean("parking Seeweg 4a Thun"), "parking Thun");
        assert_eq!(clean("noise at Obere Gasse 5 rules"), "noise at rules");
        assert_eq!(clean("flat 221b Baker Street London"), "flat London");
        assert_eq!(clean("Main Street 15, 3011 Bern tax"), "tax");
        assert_eq!(clean("Rue du Rhône 12 Genève parking"), "Genève parking");
        assert_eq!(clean("pizza via Roma 5 menu"), "pizza menu");
    }

    #[test]
    fn street_like_words_without_an_address_stay() {
        for q in ["Route 66 road trip", "Abbey Road 1969 album", "Platz 3 ranking", "Strasse 5 Sterne", "Wall Street news", "Bahnhofstrasse shops", "street fighter 6 combos", "10 Downing Street history"] {
            let (out, n) = sanitize(q);
            if q == "10 Downing Street history" {
                assert_eq!((out.as_str(), n), ("history", 1), "{q}");
            } else {
                assert_eq!((out.as_str(), n), (q, 0), "{q}");
            }
        }
    }

    #[test]
    fn scrub_keeps_long_text_and_counts() {
        let text = format!("{} mail max@example.com end", "word ".repeat(100));
        let (out, n) = scrub(&text);
        assert_eq!(n, 1);
        assert!(out.chars().count() > MAX_QUERY_CHARS);
        assert!(out.ends_with("mail end"));
    }

    #[test]
    fn urls_with_private_data_count() {
        assert_eq!(scrub("https://example.org/news/2026/12/16/story").1, 0);
        assert_eq!(scrub("https://en.wikipedia.org/wiki/Zürich").1, 0);
        assert_eq!(scrub("https://shop.example/track?mail=max@example.com").1, 1);
        assert_eq!(scrub("http://192.168.1.2/admin").1, 1);
        assert_eq!(scrub("https://api.example/v1?key=sk-proj-Ab3dEf6hIj9kLm2nOp5qRs8t").1, 1);
        assert_eq!(scrub("https://crm.example/contact?tel=0791234567").1, 1);
        assert_eq!(scrub("https://bank.example/pay?iban=CH9300762011623852957").1, 1);
        assert_eq!(scrub("https://user:pw@example.org/").1, 1);
        assert_eq!(scrub("https://medium.com/@someone/a-story-1a2b").1, 0);
    }

    #[test]
    fn only_private_data_gives_an_empty_query() {
        assert_eq!(sanitize("max@example.com +41 79 123 45 67"), (String::new(), 2));
    }

    #[test]
    fn long_queries_are_cut_on_a_word() {
        let q = "word ".repeat(100);
        let (out, _) = sanitize(&q);
        assert!(out.chars().count() <= MAX_QUERY_CHARS);
        assert!(out.ends_with("word"));
    }

    const KNOWN: &[(&str, bool)] = &[("standard", false), ("dmca", true)];

    fn sample() -> Topics {
        Topics::parse(include_str!("../search-topics.example.toml")).unwrap()
    }

    fn route_s(profile: Option<&str>, q: &str, known: &[(&str, bool)]) -> String {
        route(profile, q, known, Some(&sample()))
    }

    #[test]
    fn profile_defaults_to_standard() {
        assert_eq!(route_s(None, "x", KNOWN), "standard");
        assert_eq!(route_s(Some(""), "x", KNOWN), "standard");
        assert_eq!(route_s(Some("nope"), "x", KNOWN), "standard");
        assert_eq!(route_s(Some(" DMCA "), "ubuntu iso download", KNOWN), "dmca");
    }

    #[test]
    fn dmca_keeps_copyright_queries() {
        for q in ["the matrix 1999 1080p", "adobe photoshop portable download", "pink floyd discography flac", "warez forum", "software mirror", "epub library genesis", "zorblaxian cookbook"] {
            assert_eq!(route_s(Some("dmca"), q, KNOWN), "dmca", "{q}");
        }
    }

    #[test]
    fn dmca_with_a_sensitive_term_goes_to_standard() {
        for q in [
            "Zorblax speech full video",
            "zorblax documentary download",
            "ZORBLAX 1080p",
            "Flarnland Doku",
            "flarnish film torrent",
            "Blue Moon Treaty report pdf",
            "the blue moon treaty explained",
            "Quibbit-Satire",
        ] {
            assert_eq!(route_s(Some("dmca"), q, KNOWN), "standard", "{q}");
        }
    }

    #[test]
    fn stems_match_word_starts_only() {
        assert_eq!(route_s(Some("dmca"), "flarnland film", KNOWN), "standard");
        assert_eq!(route_s(Some("dmca"), "unflarn film", KNOWN), "dmca");
    }

    #[test]
    fn standard_is_never_rerouted() {
        assert_eq!(route_s(Some("standard"), "zorblax news", KNOWN), "standard");
    }

    #[test]
    fn dmca_is_restricted_even_if_the_config_forgets_it() {
        assert_eq!(route_s(Some("dmca"), "zorblax news", &[("standard", false), ("dmca", false)]), "standard");
    }

    #[test]
    fn any_restricted_profile_follows_the_rule() {
        let known = [("standard", false), ("ru", true), ("de", false)];
        assert_eq!(route_s(Some("ru"), "zorblax news", &known), "standard");
        assert_eq!(route_s(Some("ru"), "linux iso", &known), "ru");
        assert_eq!(route_s(Some("de"), "zorblax news", &known), "de");
    }

    #[test]
    fn without_topic_rules_every_restricted_query_goes_to_standard() {
        let known = [("standard", false), ("dmca", true), ("ru", true), ("de", false)];
        assert_eq!(route(Some("dmca"), "ubuntu iso download", &known, None), "standard");
        assert_eq!(route(Some("ru"), "linux iso", &known, None), "standard");
        assert_eq!(route(Some("de"), "linux iso", &known, None), "de");
    }

    #[test]
    fn topic_rules_must_be_complete_and_well_formed() {
        assert!(Topics::parse("").is_err());
        assert!(Topics::parse("not toml [").is_err());
        assert!(Topics::parse("words = [\"a\"]\nstems = [\"b\"]").is_err());
        assert!(Topics::parse("words = []\nstems = [\"b\"]\nphrases = [\"c d\"]").is_err());
        assert!(Topics::parse("words = [\"A\"]\nstems = [\"b\"]\nphrases = [\"c d\"]").is_err());
        assert!(Topics::parse("words = [\"a b\"]\nstems = [\"b\"]\nphrases = [\"c d\"]").is_err());
        assert!(Topics::parse("words = [\"a\"]\nstems = [\"b\"]\nphrases = [\" c\"]").is_err());
        assert!(Topics::parse("words = [\"a\"]\nstems = [\"b\"]\nphrases = [\"c d\"]\nextra = 1").is_err());
        assert!(Topics::parse("words = [\"a\"]\nstems = [\"b\"]\nphrases = [\"c d\"]").is_ok());
        assert!(Topics::load("/nonexistent/search-topics.toml").is_err());
    }

    #[test]
    fn topic_errors_never_show_an_entry() {
        let e = Topics::parse("words = [\"secretword\", \"Secretword\"]\nstems = [\"b\"]\nphrases = [\"c d\"]").unwrap_err();
        assert!(!e.to_lowercase().contains("secretword"), "{e}");
        let e = Topics::parse("words = [\"secretword\"\nstems").unwrap_err();
        assert!(!e.contains("secretword"), "{e}");
    }

    /// The real rules against the private cases: `SEARCH_TOPICS` and `SEARCH_TOPICS_CASES` name them (`secrets/`, Docker build secrets); skipped without them unless `SEARCH_TOPICS_REQUIRE_PRIVATE=1`. Failures show positions only.
    #[test]
    fn real_topics_pass_the_private_cases() {
        let path = |k: &str| std::env::var(k).ok().filter(|p| std::path::Path::new(p).is_file());
        let (Some(rules), Some(cases)) = (path("SEARCH_TOPICS"), path("SEARCH_TOPICS_CASES")) else {
            assert!(std::env::var("SEARCH_TOPICS_REQUIRE_PRIVATE").as_deref() != Ok("1"), "private search topics or cases missing");
            eprintln!("private search-topic cases skipped (SEARCH_TOPICS / SEARCH_TOPICS_CASES not set)");
            return;
        };
        let topics = Topics::load(&rules).unwrap();
        let doc: toml_edit::DocumentMut = std::fs::read_to_string(cases).unwrap().parse().map_err(|_| "cases: not valid TOML").unwrap();
        let list = doc.get("case").and_then(|c| c.as_array_of_tables()).expect("cases: [[case]] missing");
        let known = [("standard", false), ("dmca", true)];
        let (mut n, mut failed) = (0, vec![]);
        for (i, c) in list.iter().enumerate() {
            let profile = c.get("profile").and_then(|v| v.as_str()).unwrap_or("dmca");
            let want = match c.get("expect").and_then(|v| v.as_str()) {
                Some("standard") => "standard",
                Some("keep") => profile,
                _ => panic!("case {}: expect must be \"standard\" or \"keep\"", i + 1),
            };
            let texts = c.get("each").and_then(|v| v.as_array()).unwrap_or_else(|| panic!("case {}: each missing", i + 1));
            assert!(!texts.is_empty(), "case {}: no text", i + 1);
            for (j, t) in texts.iter().enumerate() {
                n += 1;
                let got = route(Some(profile), t.as_str().unwrap_or_else(|| panic!("case {} text {}: not a string", i + 1, j + 1)), &known, Some(&topics));
                if got != want {
                    failed.push(format!("case {} text {}: want {want}, got {got}", i + 1, j + 1));
                }
            }
        }
        assert!(failed.is_empty(), "{} of {n} private search-topic cases failed:\n{}", failed.len(), failed.join("\n"));
        eprintln!("{n} private search-topic cases ok");
    }
}
