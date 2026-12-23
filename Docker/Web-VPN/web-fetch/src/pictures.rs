//! Real pictures of a named thing (`POST /pictures`): the preview and product photos of the pages a normal web search finds.

use crate::guard::check_url;
use scraper::{Html, Selector};
use serde::{Deserialize, Serialize};
use url::Url;

pub const MAX_PICTURES: usize = 6;
/// Search hits whose pages are read, pictures taken per page.
pub const PAGES: usize = 8;
pub const PER_PAGE: usize = 3;
pub const MAX_PICTURE_BYTES: usize = 6 * 1024 * 1024;
/// Smaller files are icons, logos or tracking pixels.
pub const MIN_PICTURE_BYTES: usize = 12 * 1024;

#[derive(Deserialize)]
pub struct PicturesRequest {
    pub query: String,
    pub count: Option<usize>,
}

#[derive(Serialize)]
pub struct PicturesAnswer {
    pub query: String,
    pub removed: usize,
    pub pictures: Vec<Picture>,
}

#[derive(Serialize)]
pub struct Picture {
    pub mime: &'static str,
    pub data: String,
    pub source: String,
    pub title: String,
}

pub fn picture_count(requested: Option<usize>) -> usize {
    requested.unwrap_or(4).clamp(1, MAX_PICTURES)
}

/// File type by its first bytes, never by the server's claim. SVG and GIF are left out.
pub fn sniff(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.len() > 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

/// Words of the query that a picture's alt text can match.
fn words(query: &str) -> Vec<String> {
    query.split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() >= 3).map(str::to_lowercase).collect()
}

/// Picture links of a page, best first: preview pictures (og, twitter), then photos whose alt text shares at least two words with the query.
pub fn candidates(html: &str, page: &str, query: &str) -> Vec<String> {
    let Ok(base) = Url::parse(page) else { return vec![] };
    let doc = Html::parse_document(html);
    let mut found: Vec<String> = vec![];
    let mut add = |raw: &str| {
        let Some(url) = base.join(raw.trim()).ok().filter(|u| check_url(u.as_str()).is_ok()) else { return };
        let path = url.path().to_ascii_lowercase();
        if !(path.ends_with(".svg") || path.ends_with(".gif") || path.ends_with(".ico")) && !found.iter().any(|f| f == url.as_str()) {
            found.push(url.to_string());
        }
    };
    for sel in [r#"meta[property="og:image"]"#, r#"meta[property="og:image:secure_url"]"#, r#"meta[name="twitter:image"]"#] {
        for m in Selector::parse(sel).ok().iter().flat_map(|s| doc.select(s)) {
            if let Some(c) = m.value().attr("content") {
                add(c);
            }
        }
    }
    let wanted = words(query);
    let need = wanted.len().min(2);
    for img in Selector::parse("img[alt]").ok().iter().flat_map(|s| doc.select(s)) {
        let alt = img.value().attr("alt").unwrap_or("").to_lowercase();
        if need == 0 || wanted.iter().filter(|w| alt.contains(w.as_str())).count() < need {
            continue;
        }
        let largest = img.value().attr("srcset").and_then(|s| s.rsplit(", ").next()).and_then(|s| s.split_whitespace().next());
        if let Some(src) = largest.or_else(|| img.value().attr("src")).or_else(|| img.value().attr("data-src")) {
            add(src);
        }
    }
    found.truncate(PER_PAGE);
    found
}

/// The first picture of every page before the second of any, so one shop page does not fill the answer.
pub fn interleave<T>(pages: Vec<Vec<T>>) -> Vec<T> {
    let mut rows: Vec<_> = pages.into_iter().map(Vec::into_iter).collect();
    let mut out = vec![];
    loop {
        let before = out.len();
        out.extend(rows.iter_mut().filter_map(Iterator::next));
        if out.len() == before {
            return out;
        }
    }
}

pub fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (u32::from(c[0]) << 16) | (u32::from(*c.get(1).unwrap_or(&0)) << 8) | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            out.push(if i <= c.len() { ABC[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_pictures_come_first_then_photos_with_a_matching_alt() {
        let html = r#"<head><meta property="og:image" content="/hero.jpg"><meta name="twitter:image" content="https://cdn.example.com/hero2.png"></head>
            <img alt="Logo" src="/logo.png"><img alt="Acme Lamp in green, front view" src="/small.jpg" srcset="/s.jpg 200w, /l.jpg 1200w"><img alt="green" src="/x.jpg">"#;
        assert_eq!(
            candidates(html, "https://shop.example.com/lamp", "Acme Lamp green"),
            ["https://shop.example.com/hero.jpg", "https://cdn.example.com/hero2.png", "https://shop.example.com/l.jpg"]
        );
    }

    #[test]
    fn local_and_vector_pictures_are_dropped() {
        let html = r#"<meta property="og:image" content="http://192.168.1.2/a.jpg"><meta property="og:image" content="file:///etc/passwd"><meta name="twitter:image" content="/logo.svg">"#;
        assert!(candidates(html, "https://shop.example.com/", "lamp").is_empty());
    }

    #[test]
    fn a_page_gives_only_a_few() {
        let html = (0..9).map(|i| format!(r#"<img alt="acme lamp" src="/{i}.jpg">"#)).collect::<String>();
        assert_eq!(candidates(&html, "https://a.example.com/", "acme lamp").len(), PER_PAGE);
    }

    #[test]
    fn type_by_content() {
        assert_eq!(sniff(&[0xff, 0xd8, 0xff, 0xe0]), Some("image/jpeg"));
        assert_eq!(sniff(b"\x89PNG\r\n\x1a\nxxxx"), Some("image/png"));
        assert_eq!(sniff(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
        assert_eq!(sniff(b"<html>not a picture"), None);
        assert_eq!(sniff(b"GIF89a"), None);
    }

    #[test]
    fn pages_take_turns() {
        assert_eq!(interleave(vec![vec![1, 2, 3], vec![], vec![4], vec![5, 6]]), [1, 4, 5, 2, 6, 3]);
    }

    #[test]
    fn base64_as_the_standard_says() {
        for (raw, want) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foobar", "Zm9vYmFy")] {
            assert_eq!(base64(raw.as_bytes()), want);
        }
    }

    #[test]
    fn count_is_bounded() {
        assert_eq!((picture_count(None), picture_count(Some(0)), picture_count(Some(99))), (4, 1, MAX_PICTURES));
    }
}
