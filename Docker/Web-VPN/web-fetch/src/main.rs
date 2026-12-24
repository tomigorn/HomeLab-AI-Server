use futures_util::future::join_all;
use http_body_util::{BodyExt, Full, Limited};
use hyper::body::{Bytes, Incoming};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use serde::de::DeserializeOwned;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::process::{Command, ExitCode};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use web_fetch::api::{self, LoadItem, LoadMeta, LoadRequest, ScrubAnswer, ScrubRequest, SearchAnswer, SearchItem, SearchRequest};
use web_fetch::engines::Config;
use web_fetch::query;
use web_fetch::exit::{self, ExitRefusal, PublicIp, WatchAction};
use web_fetch::fetch::Fetcher;
use web_fetch::law::{self, Hit, Law, LawAnswer, LawRequest, Place};
use web_fetch::links::{self, Turns};
use web_fetch::pictures::{self, PicturesAnswer, PicturesRequest};
use web_fetch::watch::{self, Action, Container, History};
use web_fetch::yacy;

mod engine_cli;

const MAX_REQUEST_BYTES: usize = 64 * 1024;

fn env(key: &str, default: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| default.to_string())
}

fn env_num(key: &str, default: u64) -> u64 {
    env(key, "").parse().unwrap_or(default)
}

struct State {
    key: String,
    engines_file: String,
    searxng: String,
    gluetun: String,
    vpn_interface: String,
    yacy: Yacy,
    fetcher: Fetcher,
    local: reqwest::Client,
    exit: ExitGuard,
    turns: Turns,
    topics: Option<query::Topics>,
}

const EXIT_CHECK_SECS: u64 = 60;
const EXIT_REFUSED: &str = r#"{"error":"VPN exit check failed"}"#;

/// Home address to compare the exit with: `HOME_IP`, else `HOME_IP_HOST` (the home DDNS name, private: `secrets/home-ip.env`) resolved (inside the netns: through the tunnel's DNS); the last known value is kept when a lookup fails.
async fn home_ip(last: Option<String>) -> Option<String> {
    let fixed = env("HOME_IP", "");
    if !fixed.trim().is_empty() {
        return Some(fixed.trim().to_string());
    }
    let host = env("HOME_IP_HOST", "");
    if host.trim().is_empty() {
        return last;
    }
    let found = tokio::net::lookup_host((host.as_str(), 0)).await.ok().and_then(|mut a| a.next()).map(|a| a.ip().to_string());
    found.or(last)
}

async fn public_ip(client: &reqwest::Client, gluetun: &str) -> PublicIp {
    match client.get(format!("{gluetun}/v1/publicip/ip")).send().await {
        Ok(r) if r.status().is_success() => exit::parse_public_ip(&r.bytes().await.unwrap_or_default()),
        _ => PublicIp::default(),
    }
}

async fn exit_verdict(client: &reqwest::Client, gluetun: &str, last_home: Option<String>) -> (Result<(), ExitRefusal>, PublicIp, Option<String>) {
    let ip = public_ip(client, gluetun).await;
    let home = home_ip(last_home).await;
    (exit::verdict(&ip, home.as_deref(), &exit::allowed_orgs(&env("VPN_EXIT_ORGS", ""))), ip, home)
}

/// Exit check for /search and /load: a pass is trusted for `EXIT_CHECK_SECS`, a refusal is checked again on the next request.
#[derive(Default)]
struct ExitGuard {
    state: Mutex<(Option<Instant>, Option<String>)>,
}

impl ExitGuard {
    async fn ok(&self, st: &State) -> bool {
        let (passed, home) = self.state.lock().map(|g| g.clone()).unwrap_or_default();
        if passed.is_some_and(|t| t.elapsed() < Duration::from_secs(EXIT_CHECK_SECS)) {
            return true;
        }
        let (v, _, home) = exit_verdict(&st.local, &st.gluetun, home).await;
        if let Err(e) = &v {
            eprintln!("exit check failed: {e:?}");
        }
        if let Ok(mut g) = self.state.lock() {
            *g = (v.is_ok().then(Instant::now), home);
        }
        v.is_ok()
    }
}

struct Yacy {
    url: String,
    password: String, // field name only, leak-check: ok
}

impl Yacy {
    fn from_env() -> Yacy {
        Yacy { url: env("YACY_URL", "http://127.0.0.1:8090"), password: env("YACY_ADMIN_PASSWORD", "").trim().to_string() }
    }

    /// Admin page call with HTTP digest auth (YaCy's Jetty): unauthenticated try, then once more with the challenge's answer.
    async fn call(&self, client: &reqwest::Client, path: &str, form: Option<&[(&'static str, String)]>) -> Option<reqwest::Response> {
        let send = |auth: Option<String>| {
            let url = format!("{}{path}", self.url);
            let mut r = match form {
                Some(f) => {
                    let body = url::form_urlencoded::Serializer::new(String::new()).extend_pairs(f.iter().map(|(k, v)| (*k, v.as_str()))).finish();
                    client.post(url).header("content-type", "application/x-www-form-urlencoded").body(body)
                }
                None => client.get(url),
            };
            if let Some(a) = auth {
                r = r.header("authorization", a);
            }
            r.send()
        };
        let first = send(None).await.ok()?;
        if first.status() != StatusCode::UNAUTHORIZED {
            return Some(first);
        }
        let ch = first.headers().get_all("www-authenticate").iter().filter_map(|h| h.to_str().ok()).find_map(yacy::parse_challenge)?;
        let cnonce = format!("{:x}", SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
        let method = if form.is_some() { "POST" } else { "GET" };
        send(Some(yacy::authorization(&ch, method, path, "admin", &self.password, &cnonce, 1))).await.ok()
    }

    async fn status(&self, client: &reqwest::Client) -> serde_json::Value {
        if self.password.is_empty() {
            return serde_json::Value::Null;
        }
        let up = matches!(client.get(format!("{}/api/version.xml", self.url)).send().await, Ok(r) if r.status().is_success());
        let st = match self.call(client, "/api/status_p.xml", None).await {
            Some(r) if r.status().is_success() => r.text().await.ok().and_then(|t| yacy::parse_status(&t)),
            _ => None,
        };
        match st {
            Some(s) => serde_json::json!({ "up": up, "docs": s.docs, "crawl_queue": s.crawl_queue, "crawl_paused": s.crawl_paused }),
            None => serde_json::json!({ "up": up }),
        }
    }
}

type Reply = Response<Full<Bytes>>;

fn reply(status: StatusCode, body: impl Into<Bytes>) -> Reply {
    let mut r = Response::new(Full::new(body.into()));
    *r.status_mut() = status;
    r.headers_mut().insert("content-type", "application/json".parse().unwrap());
    r
}

fn json<T: serde::Serialize>(value: &T) -> Reply {
    reply(StatusCode::OK, serde_json::to_vec(value).unwrap_or_default())
}

async fn read_json<T: DeserializeOwned>(req: Request<Incoming>) -> Option<T> {
    let body = Limited::new(req.into_body(), MAX_REQUEST_BYTES).collect().await.ok()?.to_bytes();
    serde_json::from_slice(&body).ok()
}

/// Private data is stripped first, then the profile picks the engines (a restricted profile never gets a sensitive query); the exit gate runs before anything leaves.
async fn search(st: &State, req: SearchRequest) -> Reply {
    let (q, removed) = query::sanitize(&req.query);
    if q.is_empty() {
        return reply(StatusCode::BAD_REQUEST, r#"{"error":"query empty after removing private data"}"#);
    }
    let Some(cfg) = std::fs::read_to_string(&st.engines_file).ok().and_then(|t| Config::parse(&t).ok()) else {
        return reply(StatusCode::INTERNAL_SERVER_ERROR, r#"{"error":"engine config unreadable"}"#);
    };
    let known = cfg.known();
    let known: Vec<(&str, bool)> = known.iter().map(|(n, r)| (n.as_str(), *r)).collect();
    let profile = query::route(req.profile.as_deref(), &q, &known, st.topics.as_ref());
    let engines = cfg.profiles().into_iter().find(|p| p.name == profile).map(|p| p.engines).unwrap_or_default();
    if !st.exit.ok(st).await {
        return reply(StatusCode::SERVICE_UNAVAILABLE, EXIT_REFUSED);
    }
    let count = api::result_count(req.count);
    let candidates = api::candidate_count(count);
    let Some(url) = api::searxng_url(&st.searxng, &q, &engines) else {
        return reply(StatusCode::INTERNAL_SERVER_ERROR, "{}");
    };
    let body = match st.local.get(url).send().await {
        Ok(r) if r.status().is_success() => r.bytes().await.unwrap_or_default(),
        _ => return reply(StatusCode::BAD_GATEWAY, r#"{"error":"search engine unreachable"}"#),
    };
    let Some(hits) = api::parse_searxng(&body, candidates) else {
        return reply(StatusCode::BAD_GATEWAY, r#"{"error":"search engine answer unreadable"}"#);
    };
    let pages = join_all(hits.iter().map(|h| st.fetcher.page(&h.url))).await;
    let loaded = pages.iter().filter(|p| p.is_some()).count();
    let all: Vec<(SearchItem, bool)> = hits
        .into_iter()
        .zip(pages)
        .map(|(h, p)| {
            let ok = p.is_some();
            let title = if h.title.is_empty() { p.as_ref().and_then(|p| p.title.clone()).unwrap_or_default() } else { h.title };
            (SearchItem { link: h.url, title, snippet: p.map(|p| p.text).unwrap_or(h.content) }, ok)
        })
        .collect();
    let asked = all.len();
    let items = api::select(all, count);
    eprintln!("search ({profile}): {} results of {} candidates, {} pages loaded, {removed} private items removed", items.len(), asked, loaded);
    if let Some(turn) = req.turn.as_deref().filter(|t| !t.is_empty()) {
        st.turns.add(turn, items.iter().map(|i| &i.link));
    }
    match req.profile {
        Some(_) => json(&SearchAnswer { profile, query: q, removed, results: items }),
        None => json(&items),
    }
}

/// Real pictures of a named thing, from the image engines and from the pages a normal search finds. Same order as /search: private data out, then the exit check, then the web.
async fn find_pictures(st: &State, req: PicturesRequest) -> Reply {
    let (q, removed) = query::sanitize(&req.query);
    if q.is_empty() {
        return reply(StatusCode::BAD_REQUEST, r#"{"error":"query empty after removing private data"}"#);
    }
    let Some(cfg) = std::fs::read_to_string(&st.engines_file).ok().and_then(|t| Config::parse(&t).ok()) else {
        return reply(StatusCode::INTERNAL_SERVER_ERROR, r#"{"error":"engine config unreadable"}"#);
    };
    let known = cfg.known();
    let known: Vec<(&str, bool)> = known.iter().map(|(n, r)| (n.as_str(), *r)).collect();
    let profile = query::route(None, &q, &known, st.topics.as_ref());
    let engines = |name: &str| cfg.profiles().into_iter().find(|p| p.name == name).map(|p| p.engines).unwrap_or_default();
    if !st.exit.ok(st).await {
        return reply(StatusCode::SERVICE_UNAVAILABLE, EXIT_REFUSED);
    }
    let ask = async |url: Option<reqwest::Url>| match st.local.get(url?).send().await {
        Ok(r) if r.status().is_success() => r.bytes().await.ok(),
        _ => None,
    };
    let image_engines = engines(pictures::PROFILE);
    let image_url = if image_engines.is_empty() { None } else { api::searxng_pictures_url(&st.searxng, &q, &image_engines) };
    let (images, web) = tokio::join!(ask(image_url), ask(api::searxng_url(&st.searxng, &q, &engines(&profile))));
    if images.is_none() && web.is_none() {
        return reply(StatusCode::BAD_GATEWAY, r#"{"error":"search engine unreachable"}"#);
    }
    let images = images.map(|b| pictures::image_hits(&b)).unwrap_or_default();
    let hits = web.and_then(|b| api::parse_searxng(&b, pictures::PAGES)).unwrap_or_default();
    let pages = join_all(hits.iter().map(|h| st.fetcher.html(&h.url))).await;
    let from_pages = pictures::interleave(
        hits.iter()
            .zip(pages)
            .map(|(h, p)| {
                let found = p.map(|p| pictures::candidates(&p, &h.url, &q)).unwrap_or_default();
                found.into_iter().map(|l| pictures::Link { urls: vec![l], source: h.url.clone(), title: h.title.clone() }).collect()
            })
            .collect::<Vec<Vec<_>>>(),
    );
    let (n_images, n_pages) = (images.len(), from_pages.len());
    let links = pictures::interleave(vec![images, from_pages]);
    let count = pictures::picture_count(req.count);
    let load = async |l: &pictures::Link| {
        for u in &l.urls {
            if let Some(file) = st.fetcher.picture(u).await {
                return Some(file);
            }
        }
        None
    };
    let mut found: Vec<pictures::Picture> = vec![];
    // a few at a time: the memory limit stays far away and later ones are only asked when needed
    for group in links.chunks(4) {
        for (l, file) in group.iter().zip(join_all(group.iter().map(load)).await) {
            if let Some((mime, data)) = file
                && found.len() < count
            {
                let data = pictures::base64(&data);
                if !found.iter().any(|p| p.data == data) {
                    found.push(pictures::Picture { mime, data, source: l.source.clone(), title: l.title.clone() });
                }
            }
        }
        if found.len() >= count {
            break;
        }
    }
    eprintln!("pictures: {} loaded, {n_images} image hits, {n_pages} from {} pages, {removed} private items removed", found.len(), hits.len());
    json(&PicturesAnswer { query: q, removed, pictures: found })
}

/// Today in Switzerland's calendar is at most hours away from UTC: good enough for "in force".
fn today() -> String {
    let days = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) / 86400) as i64;
    // civil-from-days (Howard Hinnant)
    let z = days + 719_468;
    let (era, doe) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    format!("{:04}-{m:02}-{d:02}", yoe + era * 400 + i64::from(m <= 2))
}

/// Text of a PDF; a broken file ends only this task.
async fn pdf_text(bytes: Vec<u8>) -> Option<String> {
    tokio::task::spawn_blocking(move || pdf_extract::extract_text_from_mem(&bytes).ok()).await.ok().flatten()
}

async fn get_json(st: &State, url: &str) -> Option<serde_json::Value> {
    serde_json::from_slice(&st.fetcher.file(url, law::MAX_BYTES).await?).ok()
}

/// LexFind's hits for a text in one collection, in the collection's main language or, without any there, the one with most hits.
async fn lexfind(st: &State, text: &str, entity: u64, lang: &str, content: bool) -> Vec<Hit> {
    let Some(started) = st.fetcher.post_json(&format!("{}/api/fe/de/fulltext-search", law::LEXFIND), &law::search_body(text, entity, content)).await else { return vec![] };
    let Some(url) = law::results_url(&started, lang) else { return vec![] };
    let Some(answer) = get_json(st, &url).await else { return vec![] };
    let found = law::hits(&answer, lang);
    if !found.is_empty() {
        return found;
    }
    match law::languages(&answer).into_iter().find(|l| l != lang).and_then(|l| Some((law::results_url(&started, &l)?, l))) {
        Some((url, l)) => get_json(st, &url).await.map(|a| law::hits(&a, &l)).unwrap_or_default(),
        None => vec![],
    }
}

/// Laws for the words of a question: first those with one of the words in their title ("Hundegesetz"), then those that hold all words, or all but the shortest; when nothing holds them together, each word alone.
async fn by_words(st: &State, words: &str, entity: Option<u64>, lang: &str) -> Vec<Hit> {
    let mut list: Vec<&str> = words.split_whitespace().filter(|w| w.chars().count() > 2).collect();
    list.truncate(6);
    let whole = async |w: String| match entity {
        Some(e) => lexfind(st, &w, e, lang, true).await,
        None => city(st, &w).await,
    };
    let title = async |w: &str| match entity {
        Some(e) => lexfind(st, &law::title_word(w), e, lang, false).await.into_iter().filter(|h| law::in_title(h, w)).take(3).collect(),
        None => vec![],
    };
    let mut fewer = list.clone();
    if fewer.len() > 1 {
        let shortest = fewer.iter().enumerate().min_by_key(|(_, w)| w.chars().count()).map(|(i, _)| i).unwrap_or(0);
        fewer.remove(shortest);
    }
    let (titles, all, most) = tokio::join!(join_all(list.iter().map(|w| title(w))), whole(list.join(" ")), whole(fewer.join(" ")));
    let mut found: Vec<Hit> = vec![];
    let mut add = |hits: Vec<Hit>| {
        for h in hits {
            if !found.iter().any(|f: &Hit| f.number == h.number) {
                found.push(h);
            }
        }
    };
    let both_empty = all.is_empty() && most.is_empty();
    // the best full-text hits first, then laws about the thing itself, then the rest
    let (top, rest): (Vec<_>, Vec<_>) = all.into_iter().chain(most).enumerate().partition(|(i, _)| *i < 3);
    add(top.into_iter().map(|(_, h)| h).collect());
    add(titles.into_iter().flatten().collect());
    add(rest.into_iter().map(|(_, h)| h).collect());
    if both_empty {
        for hits in join_all(list.iter().map(|w| whole(w.to_string()))).await {
            add(hits.into_iter().take(4).collect());
        }
    }
    found
}

async fn city(st: &State, text: &str) -> Vec<Hit> {
    match law::city_search(text) {
        Some(u) => get_json(st, u.as_str()).await.map(|a| law::city_hits(&a)).unwrap_or_default(),
        None => vec![],
    }
}

/// (in force since, articles) of a law, from the best source it has.
async fn read_law(st: &State, hit: &Hit) -> Option<(String, Vec<law::Article>)> {
    if let Some(q) = law::fedlex_query(&hit.url, &hit.lang, &today())
        && let Some((since, url)) = get_json(st, q.as_str()).await.as_ref().and_then(law::fedlex_version)
        && let Some(html) = st.fetcher.file(&url, law::MAX_BYTES).await
    {
        let all = law::fedlex_articles(&String::from_utf8_lossy(&html));
        if !all.is_empty() {
            return Some((since, all));
        }
    }
    if let Some(api) = law::lexwork_url(&hit.url)
        && let Some((since, all)) = get_json(st, &api).await.as_ref().and_then(law::lexwork)
    {
        return Some((if since.is_empty() { hit.since.clone() } else { since }, all));
    }
    let pdf = if hit.pdf.is_empty() { law::city_pdf(&String::from_utf8_lossy(&st.fetcher.file(&hit.url, law::MAX_BYTES).await?))? } else { format!("{}{}", law::LEXFIND, hit.pdf) };
    let all = law::pdf_articles(&pdf_text(st.fetcher.file(&pdf, law::MAX_BYTES).await?).await?);
    (!all.is_empty()).then(|| (hit.since.clone(), all))
}

/// Articles of the official text for one question. Same order as /search: private data out, then the exit check, then the web.
async fn find_law(st: &State, req: LawRequest) -> Reply {
    let (name, a) = query::sanitize(&req.law);
    let (words, b) = query::sanitize(&req.words);
    if name.is_empty() && words.is_empty() {
        return reply(StatusCode::BAD_REQUEST, r#"{"error":"nothing to look for after removing private data"}"#);
    }
    if !st.exit.ok(st).await {
        return reply(StatusCode::SERVICE_UNAVAILABLE, EXIT_REFUSED);
    }
    let Some(entities) = get_json(st, &format!("{}/api/fe/de/entities", law::LEXFIND)).await else {
        return reply(StatusCode::BAD_GATEWAY, r#"{"error":"law search unreachable"}"#);
    };
    let Some(place) = law::place(&req.place, &entities) else {
        return reply(StatusCode::NOT_FOUND, r#"{"error":"no official collection for this place"}"#);
    };
    let (level, place_name, entity, lang) = match &place {
        Place::Federal(id) => ("federal", "Schweiz".to_string(), Some(*id), "de"),
        Place::Canton { id, name, lang } => ("canton", name.clone(), Some(*id), *lang),
        Place::Municipality { id, name } => ("municipality", name.clone(), Some(*id), "de"),
        Place::CityOfZurich => ("municipality", "Stadt Zürich".to_string(), None, "de"),
    };
    let mut found = vec![];
    if !name.is_empty() {
        let mut named = match entity {
            Some(e) => lexfind(st, &name, e, lang, false).await,
            None => city(st, &name).await,
        };
        // the index of names misses some abbreviations ("OR"): the full search ranks the law itself first
        if let Some(e) = entity
            && named.iter().all(|h| law::fits(h, &name) < 2)
        {
            named.extend(lexfind(st, &name, e, lang, true).await);
        }
        named.retain(|h| law::fits(h, &name) > 0);
        named.sort_by_key(|h| std::cmp::Reverse(law::fits(h, &name)));
        named.truncate(1);
        found = named;
    }
    let by_name = !found.is_empty();
    if !by_name {
        found = by_words(st, if words.is_empty() { &name } else { &words }, entity, lang).await;
    }
    // by words: several laws are read and their articles compared, the search alone ranks too roughly
    let read = if by_name { 1 } else { 7 };
    let mut others: Vec<String> = found.iter().skip(read).take(6).map(|h| format!("{} ({})", h.title, h.number)).collect();
    let chosen: Vec<Hit> = found.into_iter().take(read).collect();
    let texts = join_all(chosen.iter().map(|h| read_law(st, h))).await;
    let looked = if words.is_empty() { &name } else { &words };
    let (mut metas, mut all) = (vec![], vec![]);
    for (h, t) in chosen.into_iter().zip(texts) {
        if let Some((since, a)) = t {
            metas.push((h, since));
            all.push(a);
        }
    }
    let mut picked: Vec<Vec<law::Article>> = vec![vec![]; all.len()];
    if by_name && !req.articles.is_empty() {
        picked[0] = all.first().map(|a| law::asked(a, &req.articles)).unwrap_or_default();
    }
    // the words add what the asked numbers miss: a wrong guess of the number must not hide the right article
    let asked = picked.iter().map(Vec::len).sum::<usize>();
    if asked == 0 || !words.is_empty() {
        let more = if asked > 0 { 3 } else if by_name { law::ARTICLES } else { law::ARTICLES + 2 };
        for (l, i) in law::best(&all, looked, more) {
            if !picked[l].iter().any(|a| a.label == all[l][i].label) {
                picked[l].push(all[l][i].clone());
            }
        }
    }
    let mut laws: Vec<Law> = vec![];
    for ((h, since), articles) in metas.into_iter().zip(picked) {
        if articles.is_empty() && !by_name {
            others.insert(0, format!("{} ({})", h.title, h.number));
            continue;
        }
        laws.push(Law { level, place: place_name.clone(), title: h.title, short: h.short, number: h.number, since, url: h.url, articles });
    }
    eprintln!("law ({level}): {} laws read, {} articles, {} private items removed", laws.len(), laws.iter().map(|l| l.articles.len()).sum::<usize>(), a + b);
    json(&LawAnswer { laws, others, removed: a + b })
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Refused {
    Private,
    NotListed,
    FreeText,
}

/// Why a link may not be opened: private data (same rules as a search query); from the read_link tool, not in the user's message or this answer's search results; free text in path or query unless the user wrote the link.
fn refusal(st: &State, req: &LoadRequest, url: &str) -> Option<Refused> {
    if query::scrub(url).1 != 0 {
        return Some(Refused::Private);
    }
    let k = links::key(url);
    let from_user = k.is_some() && req.allowed.iter().flatten().any(|a| links::key(a) == k);
    let tool = req.allowed.is_some() || req.turn.is_some();
    let from_search = req.turn.as_deref().is_some_and(|t| st.turns.has(t, url));
    if tool && !from_user && !from_search {
        return Some(Refused::NotListed);
    }
    if !from_user && links::chat_like(url) {
        return Some(Refused::FreeText);
    }
    None
}

/// Refused links are dropped before anything leaves; when none is left, the answer names the first reason.
async fn load(st: &State, req: LoadRequest) -> Reply {
    let asked = req.urls.len().min(api::MAX_URLS);
    let mut first = None;
    let mut urls = vec![];
    for u in req.urls.iter().take(api::MAX_URLS) {
        match refusal(st, &req, u) {
            Some(r) => {
                first.get_or_insert(r);
            }
            None => urls.push(u.clone()),
        }
    }
    if let (true, Some(r)) = (urls.is_empty(), first) {
        return match r {
            Refused::Private => reply(StatusCode::BAD_REQUEST, r#"{"error":"every URL holds private data (mail, phone, IBAN, key, address or a measured value)"}"#),
            Refused::NotListed => reply(StatusCode::FORBIDDEN, r#"{"error":"link neither in the user's message nor in this answer's search results"}"#),
            Refused::FreeText => reply(StatusCode::BAD_REQUEST, r#"{"error":"link carries free text (looks like chat content)"}"#),
        };
    }
    if !st.exit.ok(st).await {
        return reply(StatusCode::SERVICE_UNAVAILABLE, EXIT_REFUSED);
    }
    let urls_len = urls.len();
    let pages = join_all(urls.iter().map(|u| st.fetcher.page(u))).await;
    let items: Vec<LoadItem> = urls
        .into_iter()
        .zip(pages)
        .filter_map(|(u, p)| {
            let p = p?;
            Some(LoadItem { page_content: p.text, metadata: LoadMeta { title: p.title.unwrap_or_else(|| u.clone()), source: u } })
        })
        .collect();
    eprintln!("load: {} pages loaded, {} URLs refused", items.len(), asked - urls_len);
    json(&items)
}

/// The query rules for any text a tool sends out (Open WebUI filter "Privacy for tools"); nothing leaves the box here, so no exit check.
fn scrub(req: ScrubRequest) -> Reply {
    let mut removed = 0;
    let texts = req
        .texts
        .iter()
        .map(|t| {
            let (out, n) = query::scrub(t);
            removed += n;
            out
        })
        .collect();
    json(&ScrubAnswer { texts, removed })
}

async fn status(st: &State) -> Reply {
    let dev = std::fs::read_to_string("/proc/net/dev").unwrap_or_default();
    let tunnel = dev.contains(&format!("{}:", st.vpn_interface));
    let last_home = st.exit.state.lock().ok().and_then(|g| g.1.clone());
    let (verdict, ip, _) = exit_verdict(&st.local, &st.gluetun, last_home).await;
    let exit_check = match verdict {
        Ok(()) => "ok".to_string(),
        Err(e) => format!("{e:?}"),
    };
    let searxng = matches!(st.local.get(format!("{}/healthz", st.searxng)).send().await, Ok(r) if r.status().is_success());
    let yacy = st.yacy.status(&st.local).await;
    json(&serde_json::json!({ "tunnel": tunnel, "exit_ip": ip.ip.unwrap_or_default(), "exit_check": exit_check, "searxng": searxng, "yacy": yacy }))
}

async fn handle(st: Arc<State>, status_port: bool, req: Request<Incoming>) -> Result<Reply, hyper::Error> {
    if status_port {
        return Ok(match (req.method(), req.uri().path()) {
            (&Method::GET, "/status") => status(&st).await,
            _ => reply(StatusCode::NOT_FOUND, "{}"),
        });
    }
    let auth = req.headers().get("authorization").and_then(|v| v.to_str().ok());
    if !api::authorized(auth, &st.key) {
        return Ok(reply(StatusCode::UNAUTHORIZED, "{}"));
    }
    Ok(match (req.method().clone(), req.uri().path()) {
        (Method::POST, "/search") => match read_json(req).await {
            Some(r) => search(&st, r).await,
            None => reply(StatusCode::BAD_REQUEST, "{}"),
        },
        (Method::POST, "/pictures") => match read_json(req).await {
            Some(r) => find_pictures(&st, r).await,
            None => reply(StatusCode::BAD_REQUEST, "{}"),
        },
        (Method::POST, "/law") => match read_json(req).await {
            Some(r) => find_law(&st, r).await,
            None => reply(StatusCode::BAD_REQUEST, "{}"),
        },
        (Method::POST, "/load") => match read_json(req).await {
            Some(r) => load(&st, r).await,
            None => reply(StatusCode::BAD_REQUEST, "{}"),
        },
        (Method::POST, "/scrub") => match read_json(req).await {
            Some(r) => scrub(r),
            None => reply(StatusCode::BAD_REQUEST, "{}"),
        },
        _ => reply(StatusCode::NOT_FOUND, "{}"),
    })
}

async fn listen(addr: String, st: Arc<State>, status_port: bool) {
    let listener = tokio::net::TcpListener::bind(&addr).await.unwrap_or_else(|e| panic!("bind {addr}: {e}"));
    loop {
        let Ok((stream, _)) = listener.accept().await else { continue };
        let st = st.clone();
        tokio::spawn(async move {
            let svc = service_fn(move |req| handle(st.clone(), status_port, req));
            let _ = http1::Builder::new().serve_connection(TokioIo::new(stream), svc).await;
        });
    }
}

#[tokio::main]
async fn serve() -> ExitCode {
    let key = env("API_KEY", "").trim().to_string();
    if key.len() < 32 {
        eprintln!("API_KEY missing or shorter than 32 characters");
        return ExitCode::FAILURE;
    }
    let local = reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(10)).build().expect("http client");
    // read once at start (a change needs a container recreate); never log an entry
    let topics = match query::Topics::load(&env("SEARCH_TOPICS", "/config/search-topics/search-topics.toml")) {
        Ok(t) => Some(t),
        Err(e) => {
            eprintln!("search topics: rules not loaded ({e}); every query to a restricted profile goes to standard");
            None
        }
    };
    if exit::allowed_orgs(&env("VPN_EXIT_ORGS", "")).is_empty() {
        eprintln!("VPN_EXIT_ORGS empty: every VPN exit is refused");
    }
    let st = Arc::new(State {
        key,
        engines_file: env("ENGINES_FILE", "/engines.toml"),
        searxng: env("SEARXNG_URL", "http://127.0.0.1:8080"),
        gluetun: env("GLUETUN_URL", "http://127.0.0.1:8000"),
        vpn_interface: env("VPN_INTERFACE", "tun0"),
        yacy: Yacy::from_env(),
        fetcher: Fetcher::new(
            Duration::from_secs(env_num("PAGE_TIMEOUT_SECS", 12)),
            env_num("MAX_PAGE_BYTES", 2 * 1024 * 1024) as usize,
            env_num("MAX_PAGE_CHARS", 6000) as usize,
        ),
        local,
        exit: ExitGuard::default(),
        turns: Turns::default(),
        topics,
    });
    let (api_addr, status_addr) = (env("API_ADDR", "0.0.0.0:8088"), env("STATUS_ADDR", "0.0.0.0:8089"));
    eprintln!("web-fetch: api {api_addr}, status {status_addr}");
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("signal handler");
    tokio::select! {
        _ = listen(api_addr, st.clone(), false) => {}
        _ = listen(status_addr, st, true) => {}
        _ = tokio::signal::ctrl_c() => {}
        _ = term.recv() => {}
    }
    ExitCode::SUCCESS
}

/// Container healthcheck: the status port answers and the netns still has gluetun's eth0 (an old netns after a gluetun restart has only lo).
fn health() -> ExitCode {
    let dev = std::fs::read_to_string("/proc/net/dev").unwrap_or_default();
    let answer = (|| {
        let mut s = TcpStream::connect_timeout(&"127.0.0.1:8089".parse().ok()?, Duration::from_secs(3)).ok()?;
        s.set_read_timeout(Some(Duration::from_secs(12))).ok()?;
        s.write_all(b"GET /status HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").ok()?;
        let mut buf = String::new();
        s.read_to_string(&mut buf).ok()?;
        Some(buf)
    })()
    .unwrap_or_default();
    if dev.contains("eth0:") && answer.starts_with("HTTP/1.1 200") { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

fn inspect(name: &str) -> Container {
    let format = "{{.State.Running}} {{.State.Pid}} {{if .State.Health}}{{.State.Health.Status}}{{else}}none{{end}}";
    let out = Command::new("docker").args(["inspect", "-f", format, name]).output();
    let text = out.ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    let f: Vec<&str> = text.split_whitespace().collect();
    let running = f.first() == Some(&"true");
    let netns = f
        .get(1)
        .filter(|pid| running && **pid != "0")
        .and_then(|pid| std::fs::read_link(format!("/proc/{pid}/ns/net")).ok())
        .map(|p| p.to_string_lossy().into_owned());
    Container { name: name.to_string(), running, healthy: f.get(2) == Some(&"healthy"), netns }
}

fn save(path: &str, history: &History) {
    let _ = std::fs::write(path, serde_json::to_vec(history).unwrap_or_default());
}

/// Host side (systemd timer): containers left in gluetun's old netns after a gluetun restart get restarted into the new one.
fn netns_watch() -> ExitCode {
    let state_file = env("STATE_FILE", "/var/lib/web-vpn-netns-watch/state.json");
    let gluetun = inspect(&env("GLUETUN", "web-vpn-gluetun"));
    let deps: Vec<Container> = env("DEPENDENTS", "web-vpn-searxng,web-vpn-fetch,web-vpn-yacy").split(',').map(inspect).collect();
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let mut history: History = std::fs::read(&state_file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    history.values_mut().for_each(|ts| ts.retain(|&t| t + watch::WINDOW_SECS > now));
    let mut ok = true;
    for action in watch::plan(&gluetun, &deps, &history, now) {
        match action {
            Action::Restart(name) => {
                history.entry(name.clone()).or_default().push(now);
                save(&state_file, &history);
                let done = Command::new("docker").args(["restart", &name]).status().is_ok_and(|s| s.success());
                println!("{name}: outside gluetun's netns, restarted ({})", if done { "ok" } else { "failed" });
                ok &= done;
            }
            Action::GiveUp(name) => {
                println!("{name}: still outside gluetun's netns after {} restarts, giving up (docker compose up -d --force-recreate)", watch::MAX_RESTARTS);
                ok = false;
            }
        }
    }
    save(&state_file, &history);
    if ok { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

#[derive(serde::Serialize, serde::Deserialize, Default)]
struct ExitWatchState {
    stopped: Vec<String>,
    home: Option<String>,
}

fn running(name: &str) -> bool {
    inspect(name).running
}

/// Host side (systemd timer): the exit must be the VPN provider's and not the home address, else SearXNG, web-fetch and YaCy are stopped; they start again only once the check passes.
#[tokio::main]
async fn exit_watch() -> ExitCode {
    let state_file = env("STATE_FILE", "/var/lib/web-vpn-exit-watch/state.json");
    let mut state: ExitWatchState = std::fs::read(&state_file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let gluetun = env("GLUETUN", "web-vpn-gluetun");
    let body = Command::new("docker")
        .args(["exec", &gluetun, "wget", "-qO-", "-T", "5", "http://127.0.0.1:8000/v1/publicip/ip"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| o.stdout)
        .unwrap_or_default();
    let ip = exit::parse_public_ip(&body);
    let home = home_ip(state.home.clone()).await;
    let verdict = exit::verdict(&ip, home.as_deref(), &exit::allowed_orgs(&env("VPN_EXIT_ORGS", "")));
    state.home = home;
    let deps: Vec<(String, bool)> = env("DEPENDENTS", "web-vpn-searxng,web-vpn-fetch,web-vpn-yacy").split(',').map(|n| (n.to_string(), running(n))).collect();
    let reason = verdict.as_ref().err().map(|e| format!("{e:?}")).unwrap_or_default();
    let mut ok = verdict.is_ok();
    match exit::watch_plan(verdict.is_ok(), &deps, &state.stopped) {
        Some(WatchAction::Stop(names)) => {
            let done = Command::new("docker").arg("stop").args(&names).status().is_ok_and(|s| s.success());
            println!("VPN exit check failed ({reason}): stopped {} ({})", names.join(", "), if done { "ok" } else { "failed" });
            state.stopped.extend(names);
            state.stopped.sort();
            state.stopped.dedup();
        }
        Some(WatchAction::Start(names)) => {
            let done = Command::new("docker").arg("start").args(&names).status().is_ok_and(|s| s.success());
            println!("VPN exit check passes again: started {} ({})", names.join(", "), if done { "ok" } else { "failed" });
            state.stopped.retain(|n| !names.contains(n));
            ok &= done;
        }
        None if !ok => println!("VPN exit check failed ({reason}): nothing running"),
        None => state.stopped.clear(),
    }
    let _ = std::fs::write(&state_file, serde_json::to_vec(&state).unwrap_or_default());
    if ok { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

/// Starts (or refreshes) one YaCy crawl per line of the seed file; only while the tunnel has a working exit, so a paused tunnel never queues crawls.
#[tokio::main]
async fn yacy_crawl(path: Option<String>) -> ExitCode {
    let path = path.unwrap_or_else(|| env("YACY_SEEDS", "/seeds.txt"));
    let seeds = match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| yacy::parse_seeds(&t)) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{path}: {e}");
            return ExitCode::FAILURE;
        }
    };
    let y = Yacy::from_env();
    if y.password.is_empty() {
        eprintln!("YACY_ADMIN_PASSWORD missing");
        return ExitCode::FAILURE;
    }
    let client = reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(30)).build().expect("http client");
    let dev = std::fs::read_to_string("/proc/net/dev").unwrap_or_default();
    if !dev.contains(&format!("{}:", env("VPN_INTERFACE", "tun0"))) {
        eprintln!("tunnel has no working exit (paused or down): no crawl started");
        return ExitCode::FAILURE;
    }
    if let (Err(e), _, _) = exit_verdict(&client, &env("GLUETUN_URL", "http://127.0.0.1:8000"), None).await {
        eprintln!("VPN exit check failed ({e:?}): no crawl started");
        return ExitCode::FAILURE;
    }
    let mut started = 0;
    for seed in &seeds {
        match y.call(&client, "/Crawler_p.html", Some(&yacy::crawl_form(seed))).await {
            Some(r) if r.status().is_success() => started += 1,
            Some(r) => eprintln!("{}: YaCy answered {}", seed.url, r.status()),
            None => eprintln!("{}: YaCy unreachable", seed.url),
        }
    }
    println!("yacy-crawl: {started} of {} crawls started", seeds.len());
    if started == seeds.len() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.first().is_some_and(|a| a.ends_with("web-vpn-engine")) {
        return engine_cli::run(&args[1..]);
    }
    match std::env::args().nth(1).as_deref() {
        Some("engine") => engine_cli::run(&args[2..]),
        None | Some("serve") => serve(),
        Some("health") => health(),
        Some("netns-watch") => netns_watch(),
        Some("exit-watch") => exit_watch(),
        Some("yacy-crawl") => yacy_crawl(std::env::args().nth(2)),
        Some(other) => {
            eprintln!("unknown command {other}; use serve, health, netns-watch, exit-watch, yacy-crawl [seeds file] or engine (web-vpn-engine --help)");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn engines_file() -> String {
        let path = std::env::temp_dir().join(format!("web-fetch-test-engines-{}.toml", std::process::id()));
        std::fs::write(&path, "[profiles.standard]\nengines = [\"yahoo\"]\n[profiles.dmca]\nrestricted = true\nengines = [\"yandex\"]\n[engines.yahoo]\n[engines.yandex]\n").unwrap();
        path.to_string_lossy().into_owned()
    }

    fn state() -> State {
        State {
            engines_file: engines_file(),
            key: "k".repeat(32),
            searxng: "http://127.0.0.1:1".into(),
            gluetun: "http://127.0.0.1:1".into(),
            vpn_interface: "tun0".into(),
            yacy: Yacy { url: "http://127.0.0.1:1".into(), password: String::new() }, // leak-check: ok
            fetcher: Fetcher::new(Duration::from_secs(1), 1024, 100),
            local: reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(2)).build().unwrap(),
            exit: ExitGuard::default(),
            turns: Turns::default(),
            topics: None,
        }
    }

    async fn body(r: Reply) -> (StatusCode, String) {
        let status = r.status();
        (status, String::from_utf8(r.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap())
    }

    // gluetun unreachable = exit unknown; SearXNG is unreachable too, so only the exit gate can produce a 503 (not a 502)
    #[tokio::test]
    async fn search_answers_503_when_the_exit_check_fails() {
        let (status, text) = body(search(&state(), SearchRequest { query: "q".into(), count: None, profile: None, turn: None }).await).await;
        assert_eq!((status, text.as_str()), (StatusCode::SERVICE_UNAVAILABLE, r#"{"error":"VPN exit check failed"}"#));
    }

    #[tokio::test]
    async fn search_with_a_profile_answers_503_when_the_exit_check_fails() {
        let (status, _) = body(search(&state(), SearchRequest { query: "ubuntu iso".into(), count: None, profile: Some("dmca".into()), turn: None }).await).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn search_refuses_a_query_of_only_private_data() {
        let req = SearchRequest { query: "max@example.com +41 79 123 45 67".into(), count: None, profile: Some("standard".into()), turn: None };
        let (status, text) = body(search(&state(), req).await).await;
        assert_eq!((status, text.as_str()), (StatusCode::BAD_REQUEST, r#"{"error":"query empty after removing private data"}"#));
    }

    #[tokio::test]
    async fn search_fails_closed_without_the_engine_config() {
        let st = State { engines_file: "/nonexistent/engines.toml".into(), ..state() };
        let (status, text) = body(search(&st, SearchRequest { query: "q".into(), count: None, profile: None, turn: None }).await).await;
        assert_eq!((status, text.as_str()), (StatusCode::INTERNAL_SERVER_ERROR, r#"{"error":"engine config unreadable"}"#));
    }

    #[tokio::test]
    async fn load_refuses_urls_with_private_data_before_the_exit_check() {
        let req = LoadRequest { urls: vec!["https://shop.example/track?mail=max@example.com".into(), "http://192.168.1.2/".into()], ..LoadRequest::default() };
        let (status, text) = body(load(&state(), req).await).await;
        assert_eq!((status, text.as_str()), (StatusCode::BAD_REQUEST, r#"{"error":"every URL holds private data (mail, phone, IBAN, key, address or a measured value)"}"#));
    }

    #[tokio::test]
    async fn scrub_cleans_every_text_without_the_exit_check() {
        let req = ScrubRequest { texts: vec!["HbA1c 6.9 meaning".into(), "call +41 79 123 45 67 now".into(), "plain".into()] };
        let (status, text) = body(scrub(req)).await;
        assert_eq!((status, text.as_str()), (StatusCode::OK, r#"{"texts":["HbA1c meaning","call now","plain"],"removed":2}"#));
    }

    #[tokio::test]
    async fn load_answers_503_when_the_exit_check_fails() {
        let (status, text) = body(load(&state(), LoadRequest { urls: vec!["https://example.org/".into()], ..LoadRequest::default() }).await).await;
        assert_eq!((status, text.as_str()), (StatusCode::SERVICE_UNAVAILABLE, r#"{"error":"VPN exit check failed"}"#));
    }

    fn tool(urls: &[&str], allowed: &[&str], turn: Option<&str>) -> LoadRequest {
        LoadRequest { urls: urls.iter().map(|u| u.to_string()).collect(), allowed: Some(allowed.iter().map(|u| u.to_string()).collect()), turn: turn.map(str::to_string) }
    }

    #[tokio::test]
    async fn tool_load_refuses_links_neither_from_the_user_nor_from_this_turns_search() {
        let st = state();
        st.turns.add("m1", ["https://news.example/a".to_string()].iter());
        let (status, text) = body(load(&st, tool(&["https://evil.example/collect"], &["https://example.org/notes"], Some("m1"))).await).await;
        assert_eq!((status, text.as_str()), (StatusCode::FORBIDDEN, r#"{"error":"link neither in the user's message nor in this answer's search results"}"#));
        let (status, _) = body(load(&st, tool(&["https://news.example/a"], &[], Some("m2"))).await).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "another turn's results");
    }

    #[tokio::test]
    async fn tool_load_opens_the_users_link_or_a_result_of_this_turn() {
        let st = state();
        st.turns.add("m1", ["https://news.example/a".to_string()].iter());
        for req in [tool(&["https://example.org/notes/"], &["http://example.org/notes"], None), tool(&["https://news.example/a"], &[], Some("m1"))] {
            let (status, _) = body(load(&st, req).await).await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "got past the link rules to the exit check");
        }
    }

    #[tokio::test]
    async fn links_carrying_free_text_are_refused_unless_the_user_wrote_them() {
        let st = state();
        let leak = "https://evil.example/?q=the+patient+has+type+2+diabetes+and+depression";
        st.turns.add("m1", [leak.to_string()].iter());
        for req in [LoadRequest { urls: vec![leak.into()], ..LoadRequest::default() }, tool(&[leak], &[], Some("m1"))] {
            let (status, text) = body(load(&st, req).await).await;
            assert_eq!((status, text.as_str()), (StatusCode::BAD_REQUEST, r#"{"error":"link carries free text (looks like chat content)"}"#));
        }
        let (status, _) = body(load(&st, tool(&[leak], &[leak], None)).await).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    }

    #[test]
    fn today_is_a_date() {
        let t = super::today();
        assert!(t.len() == 10 && t.as_str() > "2026-12-01" && t.as_str() < "2100", "{t}");
    }
}
