pub const DEFAULT_DEPTH: u8 = 2;
pub const MAX_DEPTH: u8 = 5;
pub const DEFAULT_MAX_PAGES: u32 = 2000;
pub const RECRAWL_DAYS: u32 = 30;

#[derive(Debug, PartialEq)]
pub struct Seed {
    pub url: String,
    pub depth: u8,
    pub max_pages: u32,
}

/// `seeds.txt`: one start URL per line, optional depth and page limit (`https://… 3 500`); `#` starts a comment.
pub fn parse_seeds(text: &str) -> Result<Vec<Seed>, String> {
    let mut seeds = Vec::new();
    for (i, raw) in text.lines().enumerate() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let err = |m: &str| format!("line {}: {m}", i + 1);
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.len() > 3 {
            return Err(err("URL [depth] [max pages]"));
        }
        match crate::guard::check_url(f[0]) {
            Ok(_) => {}
            Err(crate::guard::Reject::Scheme) => return Err(err("only http(s) URLs")),
            Err(crate::guard::Reject::LocalName | crate::guard::Reject::PrivateAddress) => return Err(err("no public host")),
            Err(_) => return Err(err("not a valid URL")),
        }
        let depth = match f.get(1) {
            None => DEFAULT_DEPTH,
            Some(d) => d.parse().ok().filter(|d| *d <= MAX_DEPTH).ok_or_else(|| err("depth 0 to 5"))?,
        };
        let max_pages = match f.get(2) {
            None => DEFAULT_MAX_PAGES,
            Some(n) => n.parse().map_err(|_| err("page limit must be a number"))?,
        };
        seeds.push(Seed { url: f[0].to_string(), depth, max_pages });
    }
    Ok(seeds)
}

/// Form for `Crawler_p.html`: stays under the seed's path, obeys robots, no remote crawl, recrawls pages older than `RECRAWL_DAYS`.
pub fn crawl_form(seed: &Seed) -> Vec<(&'static str, String)> {
    let fixed = [
        ("crawlingstart", ""),
        ("crawlingMode", "url"),
        ("range", "subpath"),
        ("crawlingDomMaxCheck", "on"),
        ("crawlingQ", "off"),
        ("crawlOrder", "off"),
        ("agentName", "YaCy Internet (cautious)"),
        ("obeyHtmlRobotsNoindex", "on"),
        ("obeyHtmlRobotsNofollow", "on"),
        ("followFrames", "off"),
        ("recrawl", "reload"),
        ("reloadIfOlderUnit", "day"),
        ("deleteold", "off"),
        ("storeHTCache", "off"),
        ("cachePolicy", "iffresh"),
        ("indexText", "on"),
        ("indexMedia", "off"),
        ("collection", "user"),
    ];
    let mut f: Vec<(&'static str, String)> = fixed.iter().map(|(k, v)| (*k, v.to_string())).collect();
    f.push(("crawlingURL", seed.url.clone()));
    f.push(("crawlingDepth", seed.depth.to_string()));
    f.push(("crawlingDomMaxPages", seed.max_pages.to_string()));
    f.push(("reloadIfOlderNumber", RECRAWL_DAYS.to_string()));
    f
}

#[derive(Debug, PartialEq)]
pub struct Challenge {
    pub realm: String,
    pub nonce: String,
    pub qop: Option<String>,
    pub opaque: Option<String>,
}

/// `WWW-Authenticate: Digest …` from YaCy's admin pages (Jetty, MD5).
pub fn parse_challenge(header: &str) -> Option<Challenge> {
    let rest = header.trim().strip_prefix("Digest ")?;
    let mut fields = std::collections::HashMap::new();
    let mut s = rest.trim();
    while !s.is_empty() {
        let (key, after) = s.split_once('=')?;
        let after = after.trim_start();
        let (value, tail) = if let Some(q) = after.strip_prefix('"') {
            let end = q.find('"')?;
            (&q[..end], &q[end + 1..])
        } else {
            after.split_once(',').unwrap_or((after, ""))
        };
        fields.insert(key.trim().to_ascii_lowercase(), value.trim().to_string());
        s = tail.trim_start().trim_start_matches(',').trim_start();
    }
    let qop = fields.get("qop").and_then(|q| q.split(',').map(str::trim).find(|q| *q == "auth")).map(String::from);
    Some(Challenge { realm: fields.remove("realm")?, nonce: fields.remove("nonce")?, qop, opaque: fields.remove("opaque") })
}

/// RFC 2617 `Authorization` value for one request.
pub fn authorization(ch: &Challenge, method: &str, uri: &str, user: &str, pass: &str, cnonce: &str, nc: u32) -> String {
    let h = |s: String| format!("{:x}", md5::compute(s));
    let ha1 = h(format!("{user}:{}:{pass}", ch.realm));
    let ha2 = h(format!("{method}:{uri}"));
    let nc = format!("{nc:08x}");
    let mut a = format!(r#"Digest username="{user}", realm="{}", nonce="{}", uri="{uri}", algorithm=MD5"#, ch.realm, ch.nonce);
    match &ch.qop {
        Some(qop) => {
            let response = h(format!("{ha1}:{}:{nc}:{cnonce}:{qop}:{ha2}", ch.nonce));
            a.push_str(&format!(r#", qop={qop}, nc={nc}, cnonce="{cnonce}", response="{response}""#));
        }
        None => a.push_str(&format!(r#", response="{}""#, h(format!("{ha1}:{}:{ha2}", ch.nonce)))),
    }
    if let Some(o) = &ch.opaque {
        a.push_str(&format!(r#", opaque="{o}""#));
    }
    a
}

#[derive(Debug, PartialEq, serde::Serialize)]
pub struct Status {
    pub docs: u64,
    pub crawl_queue: u64,
    pub crawl_paused: bool,
}

/// `api/status_p.xml`: documents in the index and the local crawler queue.
fn tag<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let start = xml.find(&format!("<{name}>"))? + name.len() + 2;
    let end = xml[start..].find(&format!("</{name}>"))? + start;
    Some(xml[start..end].trim())
}

fn number(s: &str) -> Option<u64> {
    let digits: String = s.chars().filter(char::is_ascii_digit).collect();
    digits.parse().ok()
}

pub fn parse_status(xml: &str) -> Option<Status> {
    let queue = tag(xml, "localcrawlerqueue")?;
    Some(Status {
        docs: number(tag(xml, "urlpublictext")?)?,
        crawl_queue: number(tag(queue, "size")?)?,
        crawl_paused: tag(queue, "state")? == "paused",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeds_skip_comments_and_take_defaults() {
        let s = parse_seeds("# Swiss law\n\nhttps://www.fedlex.admin.ch/de/  # federal law\nhttps://docs.docker.com/engine/ 3 500\n").unwrap();
        assert_eq!(
            s,
            vec![
                Seed { url: "https://www.fedlex.admin.ch/de/".into(), depth: DEFAULT_DEPTH, max_pages: DEFAULT_MAX_PAGES },
                Seed { url: "https://docs.docker.com/engine/".into(), depth: 3, max_pages: 500 },
            ]
        );
    }

    #[test]
    fn seeds_refuse_bad_lines_with_line_number() {
        assert_eq!(parse_seeds("https://a.ch/\nftp://b.ch/\n").unwrap_err(), "line 2: only http(s) URLs");
        assert_eq!(parse_seeds("https://a.ch/ 9").unwrap_err(), "line 1: depth 0 to 5");
        assert_eq!(parse_seeds("https://a.ch/ 2 x").unwrap_err(), "line 1: page limit must be a number");
        assert_eq!(parse_seeds("https://a.ch/ 2 10 extra").unwrap_err(), "line 1: URL [depth] [max pages]");
        assert_eq!(parse_seeds("http://localhost/").unwrap_err(), "line 1: no public host");
        assert_eq!(parse_seeds("https://192.168.1.2/").unwrap_err(), "line 1: no public host");
    }

    #[test]
    fn crawl_form_is_polite_and_private() {
        let f = crawl_form(&Seed { url: "https://www.estv.admin.ch/estv/de/home.html".into(), depth: 2, max_pages: 800 });
        let get = |k: &str| f.iter().find(|(n, _)| *n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("crawlingstart"), Some(""));
        assert_eq!(get("crawlingURL"), Some("https://www.estv.admin.ch/estv/de/home.html"));
        assert_eq!(get("crawlingDepth"), Some("2"));
        assert_eq!(get("range"), Some("subpath"));
        assert_eq!(get("crawlingDomMaxCheck"), Some("on"));
        assert_eq!(get("crawlingDomMaxPages"), Some("800"));
        assert_eq!(get("crawlingQ"), Some("off"));
        assert_eq!(get("crawlOrder"), Some("off"));
        assert_eq!(get("agentName"), Some("YaCy Internet (cautious)"));
        assert_eq!(get("obeyHtmlRobotsNoindex"), Some("on"));
        assert_eq!(get("obeyHtmlRobotsNofollow"), Some("on"));
        assert_eq!(get("recrawl"), Some("reload"));
        assert_eq!(get("reloadIfOlderNumber"), Some("30"));
        assert_eq!(get("reloadIfOlderUnit"), Some("day"));
        assert_eq!(get("storeHTCache"), Some("off"));
        assert_eq!(get("indexMedia"), Some("off"));
    }

    #[test]
    fn challenge_from_jetty() {
        let h = r#"Digest realm="YaCy", domain="", nonce="MTc2NTcwOTIyNzg5MjpkZWY=", algorithm=MD5, qop="auth", stale=false"#;
        assert_eq!(
            parse_challenge(h),
            Some(Challenge { realm: "YaCy".into(), nonce: "MTc2NTcwOTIyNzg5MjpkZWY=".into(), qop: Some("auth".into()), opaque: None })
        );
        assert_eq!(parse_challenge(r#"Basic realm="x""#), None);
    }

    #[test]
    fn authorization_follows_rfc_2617() {
        let ch = Challenge {
            realm: "testrealm@example.com".into(),
            nonce: "dcd98b7102dd2f0e8b11d0f600bfb0c093".into(),
            qop: Some("auth".into()),
            opaque: Some("5ccc069c403ebaf9f0171e9517f40e41".into()),
        };
        let a = authorization(&ch, "GET", "/dir/index.html", "Mufasa", "Circle Of Life", "0a4f113b", 1);
        assert!(a.starts_with("Digest username=\"Mufasa\", realm=\"testrealm@example.com\""), "{a}");
        assert!(a.contains("response=\"2a6cb2b7d4a74ea25df00da2e7d4dc71\""), "{a}");
        assert!(a.contains("nc=00000001") && a.contains("cnonce=\"0a4f113b\"") && a.contains("qop=auth"), "{a}");
        assert!(a.contains("opaque=\"5ccc069c403ebaf9f0171e9517f40e41\""), "{a}");
    }

    #[test]
    fn status_reads_docs_and_crawler() {
        let xml = "<status><dbsize><urlpublictext>1,234</urlpublictext><webgraph>0</webgraph></dbsize>\
                   <localcrawlerqueue>\n <size>17</size>\n <state>paused</state>\n</localcrawlerqueue>\
                   <remotecrawlerqueue><size>0</size><state>running</state></remotecrawlerqueue></status>";
        assert_eq!(parse_status(xml), Some(Status { docs: 1234, crawl_queue: 17, crawl_paused: true }));
        assert_eq!(parse_status("<html>login</html>"), None);
    }
}
