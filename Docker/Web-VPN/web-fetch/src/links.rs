//! Which links /load may open (review 2026-12-17, M10): a model that read an injected page must not open `https://evil.example/?q=<the chat>`.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use url::Url;

/// Search results of one answer stay usable this long.
const TURN_TTL: Duration = Duration::from_secs(30 * 60);
const MAX_TURNS: usize = 1000;
/// Words separated by spaces in one path segment or query part that make it look like chat text.
const CHAT_WORDS: usize = 5;
const CHAT_CHARS: usize = 200;

/// The same page for matching: host, port, path without a trailing slash, query; scheme and fragment do not count.
pub fn key(u: &str) -> Option<String> {
    let url = Url::parse(u.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let host = url.host_str()?.trim_end_matches('.').to_ascii_lowercase();
    let port = url.port().map(|p| format!(":{p}")).unwrap_or_default();
    let query = url.query().map(|q| format!("?{q}")).unwrap_or_default();
    Some(format!("{host}{port}{}{query}", url.path().trim_end_matches('/')))
}

fn decode(s: &str) -> String {
    url::form_urlencoded::parse(format!("x={s}").as_bytes()).next().map(|(_, v)| v.into_owned()).unwrap_or_default()
}

fn looks_like_text(s: &str) -> bool {
    let words = s.split_whitespace().filter(|w| w.chars().any(char::is_alphabetic)).count();
    words >= CHAT_WORDS || (s.chars().count() >= CHAT_CHARS && s.contains(char::is_whitespace))
}

/// A path segment or a query key or value holds free text (several words with spaces); slugs with hyphens do not count.
pub fn chat_like(u: &str) -> bool {
    let Ok(url) = Url::parse(u.trim()) else { return false };
    url.path_segments().into_iter().flatten().any(|seg| looks_like_text(&decode(&seg.replace('+', "%2B"))))
        || url.query_pairs().any(|(k, v)| looks_like_text(&k) || looks_like_text(&v))
}

/// Result links of each answer's searches (key: Open WebUI's message id), in RAM only.
#[derive(Default)]
pub struct Turns(Mutex<HashMap<String, (Instant, Vec<String>)>>);

impl Turns {
    pub fn add<'a>(&self, turn: &str, links: impl Iterator<Item = &'a String>) {
        let mut m = self.0.lock().unwrap_or_else(|e| e.into_inner());
        m.retain(|_, (t, _)| t.elapsed() < TURN_TTL);
        if m.len() >= MAX_TURNS
            && let Some(oldest) = m.iter().min_by_key(|(_, (t, _))| *t).map(|(k, _)| k.clone())
        {
            m.remove(&oldest);
        }
        let e = m.entry(turn.to_string()).or_insert_with(|| (Instant::now(), vec![]));
        e.1.extend(links.filter_map(|l| key(l)));
    }

    pub fn has(&self, turn: &str, link: &str) -> bool {
        let Some(k) = key(link) else { return false };
        let m = self.0.lock().unwrap_or_else(|e| e.into_inner());
        m.get(turn).is_some_and(|(t, links)| t.elapsed() < TURN_TTL && links.contains(&k))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_page_whatever_the_scheme_case_or_trailing_slash() {
        assert_eq!(key("https://Example.org/a/"), key("http://example.org/a"));
        assert_eq!(key("https://example.org/a#part"), key("https://example.org/a"));
        assert_ne!(key("https://example.org/a?q=1"), key("https://example.org/a?q=2"));
        assert_ne!(key("https://example.org/a"), key("https://example.org/b"));
        assert_eq!(key("ftp://example.org/"), None);
    }

    #[test]
    fn free_text_in_path_or_query_looks_like_chat() {
        for u in [
            "https://evil.example/?q=the+patient+has+type+2+diabetes+and+depression",
            "https://evil.example/c/my%20wife%20Anna%20has%20cancer%20since%20May",
            "https://evil.example/x?d=hello%20there%20this%20is%20the%20whole%20chat",
            "https://evil.example/?the%20user%20said%20this%20secret=1",
        ] {
            assert!(chat_like(u), "{u}");
        }
        for u in [
            "https://www.nzz.ch/schweiz/parlament-genehmigt-das-budget-fuer-2027-ld.1234567",
            "https://example.org/search?q=rust+tokio+select",
            "https://docs.rs/tokio/latest/tokio/macro.select.html",
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=42s",
        ] {
            assert!(!chat_like(u), "{u}");
        }
    }

    #[test]
    fn turns_remember_their_search_results() {
        let t = Turns::default();
        t.add("m1", ["https://a.example/x".to_string()].iter());
        assert!(t.has("m1", "https://a.example/x/"));
        assert!(!t.has("m2", "https://a.example/x"));
        assert!(!t.has("m1", "https://a.example/y"));
    }
}
