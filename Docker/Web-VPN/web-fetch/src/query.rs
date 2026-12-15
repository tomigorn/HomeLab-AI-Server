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

/// Removes mail addresses, phone numbers, IP addresses and keys/tokens; returns the query and how many items were removed. The result is cut to `MAX_QUERY_CHARS` on a word.
pub fn sanitize(query: &str) -> (String, usize) {
    let tokens: Vec<&str> = query.split_whitespace().collect();
    let mut keep: Vec<&str> = Vec::new();
    let mut removed = 0;
    let mut i = 0;
    while i < tokens.len() {
        let t = trim_token(tokens[i]);
        if t.is_empty() {
            i += 1;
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
        for q in ["llama.cpp latest release", "Qwen4-35B-A3B gguf", "python 3.13 changelog", "HbA1c 6.9 meaning", "Mehrwertsteuer Schweiz 2026", "RTX 3060 price CHF", "star trek s01e01 1080p", "1 000 000 CHF in EUR"] {
            assert_eq!(sanitize(q), (q.to_string(), 0), "{q}");
        }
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
