use serde::{Deserialize, Serialize};

pub const MAX_RESULTS: usize = 5;
pub const MAX_URLS: usize = 20;

#[derive(Deserialize)]
pub struct SearchRequest {
    pub query: String,
    pub count: Option<usize>,
    /// With a profile the answer is a `SearchAnswer`; without one the plain result list (Open WebUI's external search engine format).
    pub profile: Option<String>,
    /// Open WebUI's message id: the result links may then be opened by /load in the same answer.
    #[serde(default)]
    pub turn: Option<String>,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct SearchAnswer {
    pub profile: String,
    pub query: String,
    pub removed: usize,
    pub results: Vec<SearchItem>,
}

/// SearXNG JSON search for exactly these engines; safe search off (uncensored).
pub fn searxng_url(base: &str, query: &str, engines: &[String]) -> Option<reqwest::Url> {
    let mut url = reqwest::Url::parse(&format!("{base}/search")).ok()?;
    url.query_pairs_mut().append_pair("q", query).append_pair("format", "json").append_pair("safesearch", "0").append_pair("engines", &engines.join(","));
    Some(url)
}

/// The same for photos (engines of the profile `pictures`), with the engines' own family filter on: the photos are only references for a picture.
pub fn searxng_pictures_url(base: &str, query: &str, engines: &[String]) -> Option<reqwest::Url> {
    let mut url = reqwest::Url::parse(&format!("{base}/search")).ok()?;
    url.query_pairs_mut().append_pair("q", query).append_pair("format", "json").append_pair("safesearch", "2").append_pair("engines", &engines.join(","));
    Some(url)
}

#[derive(Serialize, Debug, PartialEq)]
pub struct SearchItem {
    pub link: String,
    pub title: String,
    pub snippet: String,
}

#[derive(Deserialize, Default)]
pub struct LoadRequest {
    pub urls: Vec<String>,
    /// Set by the read_link tool (the model asks): links in the user's own messages. With it (or `turn`) every other link is refused.
    #[serde(default)]
    pub allowed: Option<Vec<String>>,
    /// The answer's message id: result links of its searches are allowed too.
    #[serde(default)]
    pub turn: Option<String>,
}

#[derive(Deserialize)]
pub struct ScrubRequest {
    pub texts: Vec<String>,
}

#[derive(Serialize)]
pub struct ScrubAnswer {
    pub texts: Vec<String>,
    pub removed: usize,
}

#[derive(Serialize)]
pub struct LoadItem {
    pub page_content: String,
    pub metadata: LoadMeta,
}

#[derive(Serialize)]
pub struct LoadMeta {
    pub source: String,
    pub title: String,
}

#[derive(Debug, PartialEq)]
pub struct Hit {
    pub url: String,
    pub title: String,
    pub content: String,
}

pub fn result_count(requested: Option<usize>) -> usize {
    requested.unwrap_or(3).clamp(1, MAX_RESULTS)
}

/// Page texts up to this long are treated as a failed load (the engine's snippet or a stub page).
pub const MIN_TEXT_CHARS: usize = 300;

/// Candidates asked from SearXNG per wanted result, so snippet-only ones can be dropped and the top N still have text.
pub const CANDIDATE_FACTOR: usize = 2;

pub fn candidate_count(count: usize) -> usize {
    (count * CANDIDATE_FACTOR).min(MAX_RESULTS * CANDIDATE_FACTOR)
}

/// Keeps the ranking order; results whose page did not load with real text are dropped, unless none has text (then the top `count` stay as they are).
pub fn select(items: Vec<(SearchItem, bool)>, count: usize) -> Vec<SearchItem> {
    let real = |(i, loaded): &(SearchItem, bool)| *loaded && i.snippet.chars().count() > MIN_TEXT_CHARS;
    if !items.iter().any(real) {
        return items.into_iter().map(|(i, _)| i).take(count).collect();
    }
    items.into_iter().filter(real).map(|(i, _)| i).take(count).collect()
}

pub fn parse_searxng(body: &[u8], count: usize) -> Option<Vec<Hit>> {
    let json: serde_json::Value = serde_json::from_slice(body).ok()?;
    let mut hits: Vec<Hit> = Vec::new();
    for r in json.get("results")?.as_array()? {
        let Some(url) = r.get("url").and_then(|u| u.as_str()) else { continue };
        // check_url also drops engine redirect paths that come back without a host (Brave's cloaked `http:///go/v1/…`)
        let hostless = url.split_once("://").is_none_or(|(_, rest)| rest.starts_with('/'));
        if hostless || crate::guard::check_url(url).is_err() || hits.iter().any(|h| h.url == url) {
            continue;
        }
        let text = |k: &str| r.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
        hits.push(Hit { url: url.to_string(), title: text("title"), content: text("content") });
        if hits.len() == count {
            break;
        }
    }
    Some(hits)
}

pub fn authorized(header: Option<&str>, key: &str) -> bool {
    let Some(given) = header.and_then(|h| h.strip_prefix("Bearer ")) else { return false };
    if key.is_empty() || given.len() != key.len() {
        return false;
    }
    given.bytes().zip(key.bytes()).fold(0u8, |acc, (a, b)| acc | (a ^ b)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn count_defaults_to_three_and_is_capped() {
        assert_eq!(result_count(None), 3);
        assert_eq!(result_count(Some(0)), 1);
        assert_eq!(result_count(Some(2)), 2);
        assert_eq!(result_count(Some(50)), MAX_RESULTS);
    }

    #[test]
    fn searxng_results_keep_http_links_dedup_and_count() {
        let body = br#"{"query":"q","results":[
            {"url":"https://a.example/1","title":"A","content":"first"},
            {"url":"ftp://b.example/","title":"B","content":"ftp"},
            {"url":"https://a.example/1","title":"A again","content":"dup"},
            {"url":"http://c.example/","title":"C"},
            {"url":"https://d.example/","title":"D","content":"fourth"}]}"#;
        assert_eq!(
            parse_searxng(body, 2).unwrap(),
            vec![
                Hit { url: "https://a.example/1".into(), title: "A".into(), content: "first".into() },
                Hit { url: "http://c.example/".into(), title: "C".into(), content: String::new() },
            ]
        );
    }

    #[test]
    fn searxng_links_without_a_public_host_are_dropped() {
        let body = br#"{"query":"q","results":[
            {"url":"http:///go/v1/AeduSj5abc","title":"Brave cloaked","content":"x"},
            {"url":"http://go/v1/AeduSj5abc","title":"bare name","content":"x"},
            {"url":"https://192.168.1.2/","title":"LAN","content":"x"},
            {"url":"https://www.estv.admin.ch/estv/en/home.html","title":"ESTV","content":"tax"}]}"#;
        assert_eq!(
            parse_searxng(body, 3).unwrap(),
            vec![Hit { url: "https://www.estv.admin.ch/estv/en/home.html".into(), title: "ESTV".into(), content: "tax".into() }]
        );
    }

    fn item(link: &str, chars: usize) -> SearchItem {
        SearchItem { link: link.into(), title: String::new(), snippet: "x".repeat(chars) }
    }

    #[test]
    fn candidates_are_double_the_count_and_capped() {
        assert_eq!(candidate_count(1), 2);
        assert_eq!(candidate_count(3), 6);
        assert_eq!(candidate_count(MAX_RESULTS), 2 * MAX_RESULTS);
    }

    #[test]
    fn snippet_only_results_are_dropped_and_order_kept() {
        let items = vec![
            (item("a", 154), false),
            (item("b", 4000), true),
            (item("c", 300), true),
            (item("d", 301), true),
            (item("e", 6000), true),
        ];
        let links: Vec<String> = select(items, 2).into_iter().map(|i| i.link).collect();
        assert_eq!(links, ["b", "d"]);
    }

    #[test]
    fn without_any_real_page_the_top_results_stay() {
        let items = vec![(item("a", 154), false), (item("b", 200), true), (item("c", 90), false)];
        let links: Vec<String> = select(items, 2).into_iter().map(|i| i.link).collect();
        assert_eq!(links, ["a", "b"]);
    }

    #[test]
    fn searxng_is_asked_for_the_profile_engines_only() {
        let url = searxng_url("http://127.0.0.1:8080", "ubuntu iso & more", &["yandex".into(), "yacy".into()]).unwrap();
        assert_eq!(url.as_str(), "http://127.0.0.1:8080/search?q=ubuntu+iso+%26+more&format=json&safesearch=0&engines=yandex%2Cyacy");
    }

    #[test]
    fn request_profile_is_optional() {
        let r: SearchRequest = serde_json::from_str(r#"{"query":"q","count":3}"#).unwrap();
        assert_eq!(r.profile, None);
        let r: SearchRequest = serde_json::from_str(r#"{"query":"q","profile":"dmca"}"#).unwrap();
        assert_eq!(r.profile.as_deref(), Some("dmca"));
    }

    #[test]
    fn searxng_garbage_is_none() {
        assert_eq!(parse_searxng(b"<html>rate limited</html>", 3), None);
    }

    #[test]
    fn bearer_key_must_match_exactly() {
        assert!(authorized(Some("Bearer s3cret"), "s3cret"));
        assert!(!authorized(Some("Bearer s3cre"), "s3cret"));
        assert!(!authorized(Some("Bearer s3cretX"), "s3cret"));
        assert!(!authorized(Some("s3cret"), "s3cret"));
        assert!(!authorized(None, "s3cret"));
        assert!(!authorized(Some("Bearer "), ""));
    }
}
