//! Rules every search query passes before it leaves: private data stripped, a restricted profile (Yandex) never gets a political query.

pub const DEFAULT_PROFILE: &str = "standard";
pub const MAX_QUERY_CHARS: usize = 200;

/// Words that make a restricted profile's engine the wrong place; whole words, lower case. Sample words: the real lists are private.
const SENSITIVE_WORDS: &[&str] = &["zorblax", "quuxland"];
/// Stems: any word starting with one of these counts.
const SENSITIVE_STEMS: &[&str] = &["flarn"];
const SENSITIVE_PHRASES: &[&str] = &["blue moon treaty"];

pub fn is_sensitive(query: &str) -> bool {
    let lower = query.to_lowercase();
    if SENSITIVE_PHRASES.iter().any(|p| lower.contains(p)) {
        return true;
    }
    lower.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).any(|w| SENSITIVE_WORDS.contains(&w) || SENSITIVE_STEMS.iter().any(|s| w.starts_with(s)))
}

/// Effective profile: unknown or empty → standard; a restricted profile (always `dmca`) with a sensitive term → standard.
pub fn route(profile: Option<&str>, query: &str, known: &[(&str, bool)]) -> String {
    let wanted = profile.map(|p| p.trim().to_lowercase()).unwrap_or_default();
    let Some(&(name, restricted)) = known.iter().find(|(n, _)| *n == wanted) else { return DEFAULT_PROFILE.to_string() };
    if (restricted || name == "dmca") && is_sensitive(query) {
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
    if numeric_date(&l) {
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
        let term = LAB_TERMS.contains(&prev.as_str()) || (prev == "pressure" && prev2 == "blood");
        if MED_UNITS.contains(&unit) || (body && BODY_UNITS.contains(&unit)) || (term && unit == "%") {
            return unit_len;
        }
        if term && rest.is_empty() {
            let bp_term = prev == "blutdruck" || prev == "pressure";
            return if bp_term && split_num(&next).is_some_and(|(n, r)| r.is_empty() && int_in(n, 30, 300)) { 2 } else { 1 };
        }
    }
    0
}

/// Removes mail addresses, phone numbers, IP addresses, keys/tokens and measured or personal numbers (blood pressure pairs, lab and body values with a unit or after a lab term, full dates, birth years, ages); returns the query and how many items were removed. The result is cut to `MAX_QUERY_CHARS` on a word.
pub fn sanitize(query: &str) -> (String, usize) {
    let tokens: Vec<&str> = query.split_whitespace().collect();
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
        let n = measured_len(&tokens, i, body);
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
        if is_mail(t) || is_ip(t) || is_key(t) {
            removed += 1;
        } else {
            keep.push(tokens[i]);
        }
        i += 1;
    }
    let mut out = String::new();
    for w in keep {
        let w = w.trim_end_matches(',');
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
        assert_eq!(clean("ping 198.51.100.9:51820 slow"), "ping slow");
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

    #[test]
    fn profile_defaults_to_standard() {
        assert_eq!(route(None, "x", KNOWN), "standard");
        assert_eq!(route(Some(""), "x", KNOWN), "standard");
        assert_eq!(route(Some("nope"), "x", KNOWN), "standard");
        assert_eq!(route(Some(" DMCA "), "ubuntu iso download", KNOWN), "dmca");
    }

    #[test]
    fn dmca_keeps_copyright_queries() {
        for q in ["the matrix 1999 1080p", "adobe photoshop portable download", "pink floyd discography flac", "warez forum", "software mirror", "epub library genesis"] {
            assert_eq!(route(Some("dmca"), q, KNOWN), "dmca", "{q}");
        }
    }

    #[test]
    fn dmca_with_a_sensitive_term_goes_to_standard() {
        for q in [
            "zorblax documentary",
            "Quuxland report pdf",
            "flarnish satire",
            "blue moon treaty film",
        ] {
            assert_eq!(route(Some("dmca"), q, KNOWN), "standard", "{q}");
        }
    }

    #[test]
    fn standard_is_never_rerouted() {
        assert_eq!(route(Some("standard"), "zorblax news", KNOWN), "standard");
    }

    #[test]
    fn dmca_is_restricted_even_if_the_config_forgets_it() {
        assert_eq!(route(Some("dmca"), "quuxland news", &[("standard", false), ("dmca", false)]), "standard");
    }

    #[test]
    fn any_restricted_profile_follows_the_rule() {
        let known = [("standard", false), ("ru", true), ("de", false)];
        assert_eq!(route(Some("ru"), "quuxland news", &known), "standard");
        assert_eq!(route(Some("ru"), "linux iso", &known), "ru");
        assert_eq!(route(Some("de"), "quuxland news", &known), "de");
    }
}
