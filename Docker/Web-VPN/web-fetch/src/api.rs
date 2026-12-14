use serde::{Deserialize, Serialize};

pub const MAX_RESULTS: usize = 5;
pub const MAX_URLS: usize = 20;

#[derive(Deserialize)]
pub struct SearchRequest {
    pub query: String,
    pub count: Option<usize>,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct SearchItem {
    pub link: String,
    pub title: String,
    pub snippet: String,
}

#[derive(Deserialize)]
pub struct LoadRequest {
    pub urls: Vec<String>,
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
