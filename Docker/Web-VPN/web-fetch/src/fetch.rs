use crate::extract::{html_to_text, truncate_chars};
use crate::guard::{check_url, public_only};
use crate::pictures::{MAX_PICTURE_BYTES, MIN_PICTURE_BYTES, sniff};
use futures_util::StreamExt;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::redirect::{Attempt, Policy};
use std::net::SocketAddr;
use std::time::Duration;

const MAX_REDIRECTS: usize = 5;
const USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Gecko/20100101 Firefox/140.0";

/// System resolver (resolv.conf points at gluetun's DNS on 127.0.0.1), every answer must be public: no rebinding window, the checked addresses are the ones connected to.
struct PublicResolver;

impl Resolve for PublicResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_string();
        Box::pin(async move {
            let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), 0)).await?.collect();
            let ok = public_only(addrs).map_err(|e| format!("{host}: {e:?}"))?;
            Ok(Box::new(ok.into_iter()) as Addrs)
        })
    }
}

fn redirect(attempt: Attempt) -> reqwest::redirect::Action {
    if attempt.previous().len() >= MAX_REDIRECTS {
        attempt.error("too many redirects")
    } else if check_url(attempt.url().as_str()).is_err() {
        attempt.error("redirect target refused")
    } else {
        attempt.follow()
    }
}

pub struct Page {
    pub title: Option<String>,
    pub text: String,
}

pub struct Fetcher {
    client: reqwest::Client,
    max_bytes: usize,
    max_chars: usize,
}

impl Fetcher {
    pub fn new(timeout: Duration, max_bytes: usize, max_chars: usize) -> Fetcher {
        let client = reqwest::Client::builder()
            .no_proxy()
            .dns_resolver(PublicResolver)
            .redirect(Policy::custom(redirect))
            .connect_timeout(Duration::from_secs(5))
            .timeout(timeout)
            .user_agent(USER_AGENT)
            .build()
            .expect("http client");
        Fetcher { client, max_bytes, max_chars }
    }

    /// Body of a public URL up to `max` bytes; None when it is longer (`whole`) or not a success. Same guards as a page.
    async fn bytes(&self, raw: &str, max: usize, whole: bool) -> Option<Vec<u8>> {
        let resp = self.client.get(check_url(raw).ok()?).send().await.ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let mut body = Vec::new();
        let mut stream = resp.bytes_stream();
        while let Some(chunk) = stream.next().await {
            body.extend_from_slice(&chunk.ok()?);
            if body.len() > max {
                if whole {
                    return None;
                }
                body.truncate(max);
                break;
            }
        }
        Some(body)
    }

    /// A whole file of a public address, None when it is longer than `max`.
    pub async fn file(&self, raw: &str, max: usize) -> Option<Vec<u8>> {
        self.bytes(raw, max, true).await
    }

    /// JSON answer to a posted JSON body (LexFind's search).
    pub async fn post_json(&self, raw: &str, body: &serde_json::Value) -> Option<serde_json::Value> {
        let resp = self.client.post(check_url(raw).ok()?).header("content-type", "application/json").body(body.to_string()).send().await.ok()?;
        if !resp.status().is_success() {
            return None;
        }
        serde_json::from_slice(&resp.bytes().await.ok()?).ok()
    }

    pub async fn html(&self, raw: &str) -> Option<String> {
        Some(String::from_utf8_lossy(&self.bytes(raw, self.max_bytes, false).await?).into_owned())
    }

    /// A picture file and its type (by content).
    pub async fn picture(&self, raw: &str) -> Option<(&'static str, Vec<u8>)> {
        let body = self.bytes(raw, MAX_PICTURE_BYTES, true).await?;
        let mime = sniff(&body).filter(|_| body.len() >= MIN_PICTURE_BYTES)?;
        Some((mime, body))
    }

    pub async fn page(&self, raw: &str) -> Option<Page> {
        let url = check_url(raw).ok()?;
        let resp = self.client.get(url).send().await.ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let ctype = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("text/html")
            .to_ascii_lowercase();
        let html = ctype.contains("html");
        if !html && !ctype.starts_with("text/plain") {
            return None;
        }
        let mut body = Vec::new();
        let mut stream = resp.bytes_stream();
        while let Some(chunk) = stream.next().await {
            body.extend_from_slice(&chunk.ok()?);
            if body.len() >= self.max_bytes {
                body.truncate(self.max_bytes);
                break;
            }
        }
        let raw = String::from_utf8_lossy(&body);
        let (title, text) = if html {
            let e = html_to_text(&raw);
            (e.title, e.text)
        } else {
            (None, raw.trim().to_string())
        };
        if text.is_empty() {
            return None;
        }
        Some(Page { title, text: truncate_chars(&text, self.max_chars) })
    }
}
