//! Law texts from the official collections, read live for one question (`POST /law`; docs/specs/law-texts.md): LexFind finds the law of the federation or any canton, the text comes from Fedlex, from the canton's own system (LexWork) or from its PDF; the city of Zurich has its own collection.

use regex::Regex;
use scraper::{ElementRef, Html, Node, Selector};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::LazyLock;
use url::Url;

pub const LEXFIND: &str = "https://www.lexfind.ch";
const CITY: &str = "https://www.stadt-zuerich.ch";
const CITY_SEARCH: &str = "/content/web/de/politik-und-verwaltung/politik-und-recht/amtliche-sammlung/jcr:content/mainparsys/search_1143309565_co";
/// The civil code with everything around it is 3 MB of HTML, the largest canton answers 4 MB of JSON.
pub const MAX_BYTES: usize = 16 * 1024 * 1024;
/// Articles in one answer, characters per article.
pub const ARTICLES: usize = 4;
const MAX_CHARS: usize = 6000;

#[derive(Deserialize)]
pub struct LawRequest {
    /// "CH", a canton (name or ZH), a municipality
    pub place: String,
    /// Name, abbreviation or number of the law; empty = found by `words`
    #[serde(default)]
    pub law: String,
    #[serde(default)]
    pub articles: Vec<String>,
    #[serde(default)]
    pub words: String,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Article {
    pub label: String,
    pub heading: String,
    pub text: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub cut: bool,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Law {
    pub level: &'static str,
    pub place: String,
    pub title: String,
    pub short: String,
    pub number: String,
    pub since: String,
    pub url: String,
    pub articles: Vec<Article>,
}

#[derive(Serialize, Debug)]
pub struct LawAnswer {
    pub laws: Vec<Law>,
    /// Other laws the search found: "title (number)"
    pub others: Vec<String>,
    pub removed: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Place {
    Federal(u64),
    Canton { id: u64, name: String, lang: &'static str },
    Municipality { id: u64, name: String },
    CityOfZurich,
}

/// One law LexFind found.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub title: String,
    pub short: String,
    pub number: String,
    pub since: String,
    pub url: String,
    pub pdf: String,
    pub lang: String,
}

fn squeeze(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Lower case, umlauts and accents plain, for comparing names.
pub fn plain(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .flat_map(|c| match c {
            'ä' | 'à' | 'â' => vec!['a'],
            'ö' | 'ô' | 'ò' => vec!['o'],
            'ü' | 'û' | 'ù' => vec!['u'],
            'é' | 'è' | 'ê' | 'ë' => vec!['e'],
            'î' | 'ï' | 'ì' => vec!['i'],
            'ç' => vec!['c'],
            'ß' => vec!['s', 's'],
            c => vec![c],
        })
        .collect()
}

/// Main language of a canton's collection: the words of the search and the text are in it.
fn language(abbreviation: &str) -> &'static str {
    match abbreviation {
        "GE" | "VD" | "NE" | "JU" => "fr",
        "TI" => "it",
        _ => "de",
    }
}

const FEDERAL: &[&str] = &["ch", "bund", "schweiz", "switzerland", "suisse", "svizzera", "federal", "eidgenossenschaft", "confederation", "confederazione"];
const NAMES: &[(&str, &str)] = &[
    ("geneva", "GE"), ("genf", "GE"), ("geneve", "GE"), ("vaud", "VD"), ("waadt", "VD"), ("neuchatel", "NE"), ("neuenburg", "NE"), ("ticino", "TI"), ("tessin", "TI"), ("valais", "VS"), ("wallis", "VS"),
    ("fribourg", "FR"), ("freiburg", "FR"), ("lucerne", "LU"), ("grisons", "GR"), ("graubunden", "GR"), ("grigioni", "GR"), ("berne", "BE"), ("st gallen", "SG"), ("st. gallen", "SG"), ("saint gall", "SG"),
    ("basel", "BS"), ("basel stadt", "BS"), ("basel-landschaft", "BL"), ("baselland", "BL"), ("thurgovia", "TG"), ("argovia", "AG"), ("schaffhouse", "SH"), ("soleure", "SO"), ("jura", "JU"),
];

/// The place as LexFind knows it. The canton wins over a town of the same name unless "city/Stadt" is said; None = no official source here.
pub fn place(asked: &str, entities: &Value) -> Option<Place> {
    let p = squeeze(&plain(asked).replace(',', " "));
    if FEDERAL.contains(&p.as_str()) {
        let id = entities.as_array()?.iter().find(|e| e["abbreviation"] == "CH")?["id"].as_u64()?;
        return Some(Place::Federal(id));
    }
    let town = ["stadt ", "city of ", "ville de ", "citta di ", "gemeinde ", "commune de ", "municipality of "].iter().find_map(|w| p.strip_prefix(w)).map(str::to_string);
    let town = town.or_else(|| p.strip_suffix(" city").or_else(|| p.strip_suffix(" stadt")).filter(|_| p != "basel stadt").map(str::to_string));
    let name = ["kanton ", "canton of ", "canton de ", "canton du ", "canton ", "cantone "].iter().find_map(|w| p.strip_prefix(w)).unwrap_or(&p).to_string();
    let list = entities.as_array()?;
    let named = |e: &&Value, n: &str| plain(e["name"].as_str().unwrap_or_default()) == n || plain(e["abbreviation"].as_str().unwrap_or_default()) == n;
    let municipal = |e: &&Value| e["is_municipality"].as_bool().unwrap_or(false);
    if let Some(t) = town {
        if matches!(t.as_str(), "zurich" | "zuerich") {
            return Some(Place::CityOfZurich);
        }
        let e = list.iter().filter(municipal).find(|e| named(e, &t))?;
        return Some(Place::Municipality { id: e["id"].as_u64()?, name: e["name"].as_str()?.to_string() });
    }
    let name = NAMES.iter().find(|(n, _)| *n == name).map(|(_, a)| a.to_lowercase()).unwrap_or(if name == "zuerich" { "zurich".into() } else { name });
    if let Some(e) = list.iter().filter(|e| !municipal(e) && e["abbreviation"].as_str().is_some_and(|a| a.len() == 2 && a != "CH")).find(|e| named(e, &name)) {
        return Some(Place::Canton { id: e["id"].as_u64()?, name: e["name"].as_str()?.to_string(), lang: language(e["abbreviation"].as_str()?) });
    }
    let e = list.iter().filter(municipal).find(|e| named(e, &name))?;
    Some(Place::Municipality { id: e["id"].as_u64()?, name: e["name"].as_str()?.to_string() })
}

/// Body of a LexFind search; `content` = also inside the texts, else only names, abbreviations and numbers.
pub fn search_body(text: &str, entity: u64, content: bool) -> Value {
    json!({"active_only": true, "search_text": text, "search_in_systematic_number": !content, "search_in_keywords": true, "search_in_title": true, "search_in_content": content, "entity_filter": [entity], "category_filter": [], "use_global_systematics": false, "systematic_filter": [], "direct_search": false})
}

/// "/api/…" of the results of a started search.
pub fn results_url(started: &Value, lang: &str) -> Option<String> {
    let id = started["id"].as_u64()?;
    let session = started["session_id"].as_str().filter(|s| s.chars().all(|c| c.is_ascii_alphanumeric()))?;
    Some(format!("{LEXFIND}/api/fe/de/fulltext-search/{id}?session_id={session}&page_no=1&results_per_page=10&result_lang={lang}"))
}

/// Languages with results, most first.
pub fn languages(answer: &Value) -> Vec<String> {
    let mut l: Vec<(u64, String)> = answer["results"].as_array().into_iter().flatten().filter_map(|r| Some((r["number_of_results"].as_u64()?, r["language"].as_str()?.to_string()))).filter(|(n, _)| *n > 0).collect();
    l.sort_by_key(|(n, _)| std::cmp::Reverse(*n));
    l.into_iter().map(|(_, l)| l).collect()
}

pub fn hits(answer: &Value, lang: &str) -> Vec<Hit> {
    answer["texts_of_law_with_matches"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|t| {
            let m = &t["matches"][0];
            let urls = t["dta_urls"].as_array()?;
            let u = urls.iter().find(|u| u["language"] == lang).or(urls.first())?;
            let s = |v: &Value| squeeze(v.as_str().unwrap_or_default());
            Some(Hit { title: s(&m["title"]), short: s(&m["keywords"]), number: s(&t["systematic_number"]), since: s(&m["version_active_since"]), url: s(&u["original_url"]), pdf: s(&u["url"]), lang: s(&u["language"]) })
        })
        .collect()
}

/// The part of a word that titles of laws share: "Hunde" and "Hundegesetz", "cane" and "cani".
pub fn title_word(w: &str) -> String {
    let n = w.chars().count();
    w.chars().take(if n > 4 { n - 1 } else { n }).collect()
}

/// Is the law about the thing (its title holds the word's stem at the start of a word)?
pub fn in_title(hit: &Hit, w: &str) -> bool {
    let w = plain(w);
    let n = w.chars().count();
    let st: String = w.chars().take(n.saturating_sub(1).max(3)).collect();
    plain(&hit.title).split(|c: char| !c.is_alphanumeric()).any(|t| t.starts_with(&st))
}

/// How well a hit is the law that was asked for: abbreviation or number exactly, then the title.
pub fn fits(hit: &Hit, law: &str) -> u8 {
    let l = plain(&squeeze(law));
    let title = plain(&hit.title);
    if hit.number == law.trim() || hit.short.split(',').any(|k| plain(k.trim()) == l) {
        3
    } else if title == l || (l.chars().count() >= 4 && title.split([' ', '(', ')', ',', ':']).any(|w| w == l)) {
        2
    } else if l.chars().count() >= 4 && (title.contains(&l) || plain(&hit.short).contains(&l)) {
        1
    } else {
        0
    }
}

/// The version in force today as HTML, asked from Fedlex' open data.
pub fn fedlex_query(eli: &str, lang: &str, today: &str) -> Option<Url> {
    let path = Url::parse(eli).ok().filter(|u| u.host_str() == Some("www.fedlex.admin.ch"))?.path().to_string();
    let base = path.trim_end_matches(['/']).trim_end_matches("/de").trim_end_matches("/fr").trim_end_matches("/it").to_string();
    if !base.starts_with("/eli/cc/") || !base.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-')) {
        return None;
    }
    let code = match lang {
        "fr" => "FRA",
        "it" => "ITA",
        _ => "DEU",
    };
    let q = format!(
        r#"PREFIX jolux:<http://data.legilux.public.lu/resource/ontology/jolux#> SELECT ?d ?u WHERE {{ ?c jolux:isMemberOf <https://fedlex.data.admin.ch{base}> ; jolux:dateApplicability ?d ; jolux:isRealizedBy ?e . ?e jolux:language <http://publications.europa.eu/resource/authority/language/{code}> ; jolux:isEmbodiedBy ?m . ?m jolux:userFormat <https://fedlex.data.admin.ch/vocabulary/user-format/html> ; jolux:isExemplifiedBy ?u . FILTER(str(?d) <= "{today}") }} ORDER BY DESC(?d) LIMIT 1"#
    );
    Url::parse_with_params("https://fedlex.data.admin.ch/sparqlendpoint", [("query", q.as_str()), ("format", "application/sparql-results+json")]).ok()
}

/// (date the version applies from as 1.2.2026, address of the text)
pub fn fedlex_version(answer: &Value) -> Option<(String, String)> {
    let b = &answer["results"]["bindings"][0];
    let d: Vec<&str> = b["d"]["value"].as_str()?.split('-').collect();
    let u = b["u"]["value"].as_str().filter(|u| u.starts_with("https://fedlex.data.admin.ch/"))?;
    Some((format!("{}.{}.{}", d.get(2)?, d.get(1)?, d.first()?), u.to_string()))
}

/// A canton's LexWork address of the same law: https://host/data/916.31/de -> https://host/api/de/texts_of_law/916.31
pub fn lexwork_url(page: &str) -> Option<String> {
    static RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(https://[a-z0-9.-]+)/(?:app/)?(?:(de|fr|it)/)?(?:data|texts_of_law)/([A-Za-z0-9._ -]+?)(?:/(de|fr|it))?/?$").unwrap());
    let c = RE.captures(page)?;
    let lang = c.get(4).or(c.get(2)).map_or("de", |m| m.as_str());
    Some(format!("{}/api/{lang}/texts_of_law/{}", &c[1], &c[3]))
}

const BLOCK: &[&str] = &["p", "div", "dl", "dt", "tr", "table", "li", "ul", "ol", "br", "h1", "h2", "h3", "h4", "h5", "h6"];

/// Text of an element: block elements are lines; footnote marks, change stars and headings the caller has already are left out.
fn read(e: ElementRef, out: &mut String) {
    for child in e.children() {
        match child.value() {
            Node::Text(t) => out.push_str(t),
            Node::Element(x) => {
                let Some(c) = ElementRef::wrap(child) else { continue };
                let classes: Vec<&str> = x.classes().collect();
                let note = classes.iter().any(|c| matches!(*c, "footnote" | "footnotes" | "footnote_text")) || x.attr("href").is_some_and(|h| h.contains("#fn"));
                let raw: String = c.text().collect();
                if note || (x.name() == "sup" && c.children().filter_map(ElementRef::wrap).any(|a| a.value().attr("href").is_some_and(|h| h.contains("#fn")))) || (x.name() == "strong" && raw.trim() == "*") {
                    continue;
                }
                let block = BLOCK.contains(&x.name()) || classes.contains(&"paragraph");
                if block {
                    out.push('\n');
                }
                read(c, out);
                if block {
                    out.push('\n');
                } else if matches!(x.name(), "td" | "dd" | "span" | "sup") {
                    out.push(' ');
                }
            }
            _ => {}
        }
    }
}

fn lines(raw: &str) -> String {
    let l: Vec<String> = raw.lines().map(squeeze).filter(|l| !l.is_empty()).collect();
    // "a" alone on its line belongs to the words after it
    let mut out: Vec<String> = vec![];
    for x in l {
        match out.last_mut() {
            Some(last) if last.len() <= 4 && last.chars().next().is_some_and(char::is_alphanumeric) => {
                last.push(' ');
                last.push_str(&x);
            }
            _ => out.push(x),
        }
    }
    out.join("\n").replace(" ,", ",").replace(" .", ".").replace(" ;", ";")
}

fn article(label: String, heading: String, text: String) -> Article {
    let cut = text.chars().count() > MAX_CHARS;
    let text = if cut { text.chars().take(MAX_CHARS).collect() } else { text };
    Article { label, heading, text, cut }
}

/// Articles of a Fedlex HTML file (`<article id="art_266_c">`).
pub fn fedlex_articles(html: &str) -> Vec<Article> {
    let doc = Html::parse_document(html);
    let (all, head, body) = (Selector::parse("article[id], .heading").unwrap(), Selector::parse(".heading").unwrap(), Selector::parse(".collapseable").unwrap());
    let mut above = String::new();
    let number = Regex::new(r"^Art\.\s*\d+\s*[a-z]*\s*").unwrap();
    let mut out: Vec<Article> = vec![];
    for a in doc.select(&all) {
        if a.value().name() != "article" {
            // the title of a section, not the line "Art. 266c" inside an article
            if !a.ancestors().filter_map(ElementRef::wrap).any(|p| p.value().name() == "article") {
                above.clear();
                read(a, &mut above);
                above = squeeze(&above);
            }
            continue;
        }
        let id = a.value().attr("id").unwrap_or_default().rsplit('/').next().unwrap_or_default().to_string();
        let Some(rest) = id.strip_prefix("art_") else { continue };
        let label = format!("Art. {}", rest.replace('_', ""));
        // later acts printed below a law count their articles from 1 again
        if out.iter().any(|x| x.label == label) {
            continue;
        }
        let mut h = String::new();
        if let Some(e) = a.select(&head).next() {
            read(e, &mut h);
        }
        let h = squeeze(&h);
        let own = number.replace(&h, "").trim().to_string();
        let heading = if own.is_empty() { above.chars().take(120).collect() } else { own };
        let mut t = String::new();
        if let Some(e) = a.select(&body).next() {
            read(e, &mut t);
        }
        let t = lines(&t);
        if !t.is_empty() {
            out.push(article(label, heading, t));
        }
    }
    out
}

/// (date in force, articles) of a LexWork answer.
pub fn lexwork(answer: &Value) -> Option<(String, Vec<Article>)> {
    let law = &answer["text_of_law"];
    let v = if law["selected_version"].is_object() { &law["selected_version"] } else { &law["current_version"] };
    let doc = Html::parse_fragment(v["xhtml_tol"].as_str()?);
    let (any, num, sym, tit) = (Selector::parse("div, table, p").unwrap(), Selector::parse(".article_number .number").unwrap(), Selector::parse(".article_symbol").unwrap(), Selector::parse(".title_text").unwrap());
    let first = |e: ElementRef, s: &Selector| {
        let mut t = String::new();
        if let Some(x) = e.select(s).next() {
            read(x, &mut t);
        }
        squeeze(&t)
    };
    let mut out: Vec<Article> = vec![];
    let mut now: Option<(String, String, String)> = None;
    for e in doc.select(&any) {
        let classes: Vec<&str> = e.value().classes().collect();
        if classes.contains(&"article") {
            if let Some((l, h, t)) = now.take() {
                out.push(article(l, h, lines(&t)));
            }
            let (s, n) = (first(e, &sym), first(e, &num));
            now = (!n.is_empty()).then(|| (format!("{} {}", if s.is_empty() { "§" } else { &s }, n.replace(' ', "")), first(e, &tit), String::new()));
        } else if classes.contains(&"title") || classes.contains(&"footnotes") || classes.iter().any(|c| c.starts_with("egress")) {
            if let Some((l, h, t)) = now.take() {
                out.push(article(l, h, lines(&t)));
            }
        } else if classes.contains(&"paragraph") || classes.contains(&"enumeration_item") {
            if let Some((_, _, t)) = now.as_mut() {
                t.push('\n');
                read(e, t);
                t.push('\n');
            }
        }
    }
    if let Some((l, h, t)) = now {
        out.push(article(l, h, lines(&t)));
    }
    let since = Regex::new(r"\d{2}\.\d{2}\.\d{4}").unwrap().find(v["version_dates_str"].as_str().unwrap_or_default()).map(|m| m.as_str().to_string()).unwrap_or_default();
    out.retain(|a| !a.text.is_empty());
    (!out.is_empty()).then_some((since, out))
}

/// The text without the lines printed on every page: the law's short name with its number, the date of the edition.
fn without_headers(text: &str) -> String {
    static HEADER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\d{3}(\.\d{1,4})*\s+\p{L}.*|\p{L}.*\s\d{3}(\.\d{1,4})*|\d{3}(\.\d{1,4})+|\d{1,2}\. ?\d{1,2}\. ?\d{2} ?- ?\d{1,3}|rsGE .*)$").unwrap());
    let mut seen: std::collections::HashMap<String, usize> = Default::default();
    for l in text.lines().map(squeeze).filter(|l| HEADER.is_match(l)) {
        *seen.entry(l).or_default() += 1;
    }
    text.lines().filter(|l| seen.get(&squeeze(l)).is_none_or(|n| *n < 3)).collect::<Vec<_>>().join("\n")
}

/// An article without the title of the next section or the margin notes of the page, which a PDF puts behind its last sentence. Only words after a finished sentence that hold no sentence themselves: text of the law always ends with a sign.
fn without_next_title(text: &str) -> &str {
    static TITLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)^(.*\p{L}{4,}\)?\.(?:\d{1,3}(?:,\s?\d{1,3})*)?)\s+(\p{Lu}[^\n]*[^.;:!?…»)\n])\s*$").unwrap());
    static SENTENCE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\p{Ll}{2,}\)?\.|\)\.|\d{4}\.|\]|\s\p{Ll}\.\s").unwrap());
    match TITLE.captures(text) {
        Some(c) if !SENTENCE.is_match(c.get(2).unwrap().as_str()) => c.get(1).unwrap().as_str(),
        _ => text,
    }
}

/// Articles in the text of a PDF. Some collections write "§ 284." with a dot: the number is exact, a note may follow the dot. Others stick notes to the number ("Art. 77" = Art. 7, note 7): there numbers are read in their order. References inside a sentence ("§ 8 Abs. 2") are no start.
pub fn pdf_articles(text: &str) -> Vec<Article> {
    static START: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(§|Art\.|Article|Articolo)\s{0,3}(premier|\d{1,4})(bis|ter|quater|quinquies|[a-zA-Z])?(\.(?:\d{1,3}(?:,\s?\d{1,3})*)?|\(\d{1,3}\)|\d{1,3}\)?|\))?(\s|$)").unwrap());
    static DOTTED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)§\s{0,3}\d{1,4}[a-z]{0,6}\.(\d{1,3}\s|\s{2,}|\s*$)").unwrap());
    static PLAIN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^\s*(§|Art\.)\s{0,3}\d{1,4}[a-zA-Z]?(\s|\(|$)").unwrap());
    static NOT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*(Abs\.|Absatz|al\.|alinéa|cpv\.|lit\.|let\.|lett\.|Ziff\.|Satz|und |oder |bis |des |der |de |del |della |dell|du |à |ff?\.|et |e |ed |ou |o |,|;|\))").unwrap());
    static NOTE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*(\d{1,3}|\*|\d{1,3}\))\s{2,}\S|^\s*\d{1,3}\)\s|^\s*\*\s").unwrap());
    let text = without_headers(&text.replace('\u{a0}', " "));
    let dotted = DOTTED.find_iter(&text).count() > PLAIN.find_iter(&text).count();
    let (mut out, mut last): (Vec<(String, String, Vec<String>)>, u32) = (vec![], 0);
    for line in text.lines() {
        let mut started = false;
        for c in START.captures_iter(line) {
            let (sign, end) = (c.get(1).unwrap(), c.get(0).unwrap().end().min(line.len()));
            let (before, after) = (&line[..sign.start()], &line[end..]);
            let (digits, letter, tail) = (&c[2], c.get(3).map_or("", |m| m.as_str()), c.get(4).map_or("", |m| m.as_str()));
            let at_start = before.trim().is_empty();
            // a title may stand before the number; then two spaces separate the number from the text
            let gap = after.starts_with(' ') || after.trim_start().starts_with("1 ") || (after.trim().is_empty() && at_start);
            if NOT.is_match(after) || !(at_start || (gap && before.trim().chars().count() <= 48 && !before.trim_end().ends_with([',', '(', '«']))) {
                continue;
            }
            let (n, next) = (if digits == "premier" { 1 } else { digits.parse().unwrap_or(0) }, last + 1);
            let number = if dotted {
                (tail.starts_with('.') && (n > last || (n == last && !letter.is_empty())) && n <= last + 80).then_some(n)
            } else if n == next || (n == last && !letter.is_empty()) || (last == 0 && at_start && n <= 400) {
                Some(n)
            } else if letter.is_empty() && last > 0 && digits.len() > next.to_string().len() && digits.starts_with(&next.to_string()) {
                Some(next)
            } else {
                (last > 0 && n > last && n <= last + 12 && (at_start || after.starts_with(' '))).then_some(n)
            };
            let Some(n) = number else { continue };
            last = n;
            let (side, rest) = (squeeze(before), squeeze(after));
            // GE, BE and others print the title on the line of the number, the text starts below with "1 "
            let titled = at_start && !rest.is_empty() && rest.chars().count() <= 90 && !rest.starts_with(|c: char| c.is_ascii_digit()) && !rest.ends_with(['.', ':', '-', ',', '\u{ad}']) && (tail.starts_with('(') || (!dotted && line.trim_start().starts_with("Art.  ")));
            out.push((format!("{} {n}{letter}", if sign.as_str() == "§" { "§" } else { "Art." }), if titled { rest.clone() } else { side }, if titled || rest.is_empty() { vec![] } else { vec![rest] }));
            started = true;
            break;
        }
        if !started && let Some((_, _, t)) = out.last_mut() {
            t.push(if NOTE.is_match(line) { "\u{1}".into() } else { line.trim_end().to_string() });
        }
    }
    out.into_iter()
        .map(|(l, h, t)| article(l, if h.starts_with(char::is_uppercase) { h } else { String::new() }, without_next_title(&join(&t)).to_string()))
        .filter(|a| !a.text.is_empty())
        .collect()
}

/// Lines of a page back to paragraphs: words cut at the line end are joined, notes at the foot of the page end the article's text there.
#[allow(clippy::if_same_then_else)]
fn join(raw: &[String]) -> String {
    static PARA: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*(\d{1,2}(bis|ter|quater)?\s?[A-ZÄÖÜÉÈÀL«(]|\d{1,2}\s|[a-z]{1,2}(bis|ter)?[.)]\d{0,2}\s|[a-z]\s\S|[0-9]{1,2}\.\s|[-–]\s)").unwrap());
    let mut out = String::new();
    let mut skip = false;
    for line in raw {
        if line == "\u{1}" {
            skip = true;
            continue;
        }
        if line.trim().is_empty() {
            skip = false;
            continue;
        }
        if skip {
            continue;
        }
        let l = squeeze(line);
        // page numbers and the running number of the law
        if l.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | ' ')) {
            continue;
        }
        let first = l.split_whitespace().next().unwrap_or_default();
        if out.ends_with('\u{ad}') {
            out.pop();
        } else if out.ends_with('-') && first.starts_with(char::is_lowercase) && !matches!(first, "und" | "oder" | "bzw." | "sowie" | "et" | "ou" | "e" | "o") {
            out.pop();
        } else if !out.is_empty() {
            out.push(if PARA.is_match(line) { '\n' } else { ' ' });
        }
        // "1Ogni": the paragraph number and the first word
        let glued = l.chars().take_while(char::is_ascii_digit).count();
        if (1..=2).contains(&glued) && l[glued..].starts_with(char::is_uppercase) {
            out.push_str(&l[..glued]);
            out.push(' ');
            out.push_str(&l[glued..]);
        } else {
            out.push_str(&l);
        }
    }
    out.trim().replace('\u{ad}', "")
}

/// "Art. 266 c", "§ 8", "266c" -> "266c"
pub fn bare(label: &str) -> String {
    let l: String = label.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    l.strip_prefix("artikel").or_else(|| l.strip_prefix("article")).or_else(|| l.strip_prefix("articolo")).or_else(|| l.strip_prefix("art")).or_else(|| l.strip_prefix("para")).unwrap_or(&l).to_string()
}

/// The asked articles of one law.
pub fn asked(all: &[Article], numbers: &[String]) -> Vec<Article> {
    numbers.iter().filter_map(|a| all.iter().find(|x| bare(&x.label) == bare(a))).take(ARTICLES).cloned().collect()
}

fn stem(w: &str) -> String {
    w.chars().take((w.chars().count().saturating_sub(2)).clamp(4, 7)).collect()
}

/// How well each article answers the words, most first: (parts of the words it holds, rarity of those parts, index). German compounds count by their parts: "Mietwohnung" is met by "Miete" and "Wohnungen".
pub fn rate(all: &[Article], words: &str) -> Vec<(usize, f64, usize)> {
    let asked: Vec<String> = plain(words).split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() >= 4).map(str::to_string).collect();
    let parts: Vec<Vec<(usize, String)>> = all
        .iter()
        .map(|a| {
            let mut found: Vec<(usize, String)> = vec![];
            for t in plain(&format!("{} {}", a.heading, a.text)).split(|c: char| !c.is_alphanumeric()).filter(|t| t.chars().count() >= 4) {
                let st = stem(t);
                for (n, q) in asked.iter().enumerate() {
                    let key = if q.contains(&st) {
                        st.clone()
                    } else if t.contains(&stem(q)) {
                        stem(q)
                    } else {
                        continue;
                    };
                    if !found.iter().any(|(m, k)| *m == n && (k.starts_with(&key) || key.starts_with(k.as_str()))) {
                        found.push((n, key));
                    }
                }
            }
            found
        })
        .collect();
    let total = all.len() as f64;
    let rare = |k: &str| (total / (1.0 + parts.iter().filter(|p| p.iter().any(|(_, x)| x == k)).count() as f64)).ln().max(0.1);
    let mut rated: Vec<(usize, f64, usize)> = parts
        .iter()
        .enumerate()
        .filter(|(_, p)| !p.is_empty())
        .map(|(i, p)| {
            // every asked word counts once in full, further parts of the same word half
            let words = asked.iter().enumerate().filter(|(n, _)| p.iter().any(|(m, _)| m == n)).count();
            let length = (all[i].text.chars().count() as f64 / 400.0).max(1.0).powf(0.25);
            // both in the title or the first lines: that is what the article is about
            let start: String = plain(&all[i].heading) + " " + &plain(&all[i].text.chars().take(260).collect::<String>());
            let early = p.iter().filter(|(_, k)| start.contains(k.as_str())).map(|(n, _)| n).collect::<std::collections::HashSet<_>>().len();
            (2 * words + usize::from(early >= 2 && early == words), p.iter().map(|(_, k)| rare(k)).sum::<f64>() / length, i)
        })
        .collect();
    rated.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.total_cmp(&a.1)).then(a.2.cmp(&b.2)));
    rated
}

/// The best articles of several laws together: (law, article), only those nearly as good as the best.
pub fn best(laws: &[Vec<Article>], words: &str, max: usize) -> Vec<(usize, usize)> {
    let mut all: Vec<(usize, f64, usize, usize)> = laws.iter().enumerate().flat_map(|(l, a)| rate(a, words).into_iter().take(max).map(move |(n, r, i)| (n, r, l, i))).collect();
    all.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.total_cmp(&a.1)).then(a.2.cmp(&b.2)));
    let top = all.first().map_or(0, |x| x.0);
    let mut out: Vec<(usize, usize)> = all.into_iter().filter(|x| 3 * x.0 >= 2 * top).take(max).map(|(_, _, l, i)| (l, i)).collect();
    out.extend(begins_with(laws, words, &out));
    out
}

/// At most two more articles of the picked laws: one that begins with an asked word is usually its definition ("Die Nachtruhe dauert von …"), though a longer one holds more of the words.
fn begins_with(laws: &[Vec<Article>], words: &str, picked: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let start = |a: &Article| plain(&format!("{} {}", a.heading, a.text.chars().take(80).collect::<String>()));
    let mut from: Vec<usize> = picked.iter().map(|p| p.0).collect();
    from.sort_unstable();
    from.dedup();
    let mut more: Vec<(usize, usize)> = vec![];
    for q in plain(words).split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() >= 5).map(stem) {
        if picked.iter().chain(&more).any(|(l, i)| start(&laws[*l][*i]).contains(&q)) {
            continue;
        }
        let found: Vec<(usize, usize)> = from.iter().flat_map(|l| laws[*l].iter().enumerate().filter(|(_, a)| start(a).contains(&q)).map(|(i, _)| (*l, i))).collect();
        // a word many articles begin with defines nothing
        if (1..=3).contains(&found.len()) && more.len() < 2 {
            more.push(found[0]);
        }
    }
    more
}

pub fn city_search(words: &str) -> Option<Url> {
    Url::parse_with_params(&format!("{CITY}/stzh/search"), [("q", words), ("q_topic", ""), ("ASZ", ""), ("q_dy", ""), ("lang", "de"), ("compResource", CITY_SEARCH), ("variant", "default"), ("offset", "0"), ("limit", "10")]).ok()
}

pub fn city_hits(answer: &Value) -> Vec<Hit> {
    let s = |v: &Value| squeeze(v.as_str().unwrap_or_default());
    answer["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| r["href"].as_str().is_some_and(|h| h.contains("/amtliche-sammlung/")))
        .map(|r| Hit { title: s(&r["heading"]), short: String::new(), number: s(&r["topic"]), since: s(&r["meta"][0]).replace("In Kraft: ", ""), url: format!("{CITY}{}", s(&r["href"])), pdf: String::new(), lang: "de".into() })
        .collect()
}

/// The PDF of a law on its page of the city.
pub fn city_pdf(page: &str) -> Option<String> {
    static RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"/dam/[^"'\\ &]+/amtliche-sammlung/[^"'\\ &]+\.pdf"#).unwrap());
    RE.find(page).map(|m| format!("{CITY}{}", m.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entities() -> Value {
        json!([{"id":27,"abbreviation":"CH","name":"Bund","is_municipality":false},{"id":26,"abbreviation":"ZH","name":"Zürich","is_municipality":false},{"id":4,"abbreviation":"BE","name":"Bern","is_municipality":false},{"id":10,"abbreviation":"GE","name":"Genf","is_municipality":false},
            {"id":25,"abbreviation":"ZG","name":"Zug","is_municipality":false},{"id":40,"abbreviation":"Zug","name":"Zug","is_municipality":true},{"id":31,"abbreviation":"Baar","name":"Baar","is_municipality":true}])
    }

    fn find<'a>(all: &'a [Article], label: &str) -> &'a Article {
        all.iter().find(|a| a.label == label).unwrap_or_else(|| panic!("{label} not in {:?}", all.iter().map(|a| &a.label).collect::<Vec<_>>()))
    }

    #[test]
    fn places_in_every_way_people_write_them() {
        let e = entities();
        for p in ["CH", "Schweiz", "Switzerland", "Bund"] {
            assert_eq!(place(p, &e), Some(Place::Federal(27)), "{p}");
        }
        for p in ["ZH", "Zürich", "Kanton Zürich", "canton of Zurich", "Zuerich"] {
            assert!(matches!(place(p, &e), Some(Place::Canton { id: 26, lang: "de", .. })), "{p}");
        }
        for p in ["Stadt Zürich", "City of Zurich", "Zürich Stadt", "Zurich city"] {
            assert_eq!(place(p, &e), Some(Place::CityOfZurich), "{p}");
        }
        assert!(matches!(place("Genève", &e), Some(Place::Canton { id: 10, lang: "fr", .. })));
        assert!(matches!(place("Zug", &e), Some(Place::Canton { id: 25, .. })));
        assert!(matches!(place("Stadt Zug", &e), Some(Place::Municipality { id: 40, .. })));
        assert!(matches!(place("Baar", &e), Some(Place::Municipality { id: 31, .. })));
        assert_eq!(place("Winterthur", &e), None);
        assert_eq!(place("Stadt Bern", &e), None, "the canton is not the city");
    }

    #[test]
    fn the_asked_law_is_told_from_laws_that_only_mention_it() {
        let h = |number: &str, short: &str, title: &str| Hit { title: title.into(), short: short.into(), number: number.into(), since: String::new(), url: String::new(), pdf: String::new(), lang: "de".into() };
        let (or, zgb, agr) = (h("220", "OR", "Bundesgesetz betreffend die Ergänzung (Fünfter Teil: Obligationenrecht)"), h("210", "ZGB", "Schweizerisches Zivilgesetzbuch"), h("142.20", "Ausländer- und Integrationsgesetz, AIG", "Bundesgesetz über die Ausländerinnen"));
        assert_eq!((fits(&or, "OR"), fits(&zgb, "OR"), fits(&or, "220"), fits(&agr, "aig")), (3, 0, 3, 3));
        assert_eq!((fits(&or, "Obligationenrecht"), fits(&zgb, "Zivilgesetz")), (2, 1));
        assert_eq!(fits(&h("221.302.3", "RAV", "Verordnung über die Revisorinnen"), "OR"), 0, "a short name is never a part of a word");
    }

    #[test]
    fn fedlex_articles_word_for_word() {
        let all = fedlex_articles(include_str!("law_samples/fedlex.html"));
        assert_eq!(find(&all, "Art. 266c").text, "Bei der Miete von Wohnungen können die Parteien mit einer Frist von drei Monaten auf einen ortsüblichen Termin oder, wenn es keinen Ortsgebrauch gibt, auf Ende einer dreimonatigen Mietdauer kündigen.");
        assert!(find(&all, "Art. 257f").text.starts_with("1 Der Mieter muss die Sache sorgfältig gebrauchen.\n2 Der Mieter einer unbeweglichen Sache"));
        assert_eq!(find(&all, "Art. 114").text, "Wer aus achtenswerten Beweggründen, namentlich aus Mitleid, einen Menschen auf dessen ernsthaftes und eindringliches Verlangen tötet, wird mit Freiheitsstrafe bis zu drei Jahren oder Geldstrafe bestraft.");
    }

    #[test]
    fn a_canton_with_structured_texts() {
        let (since, all) = lexwork(&serde_json::from_str(include_str!("law_samples/lexwork.json")).unwrap()).unwrap();
        let a = find(&all, "Art. 7");
        assert_eq!((since.as_str(), a.heading.as_str()), ("01.04.2021", "Leinen- und Maulkorbpflicht"));
        assert!(a.text.starts_with("1 Wer einen Hund mit sich führt, muss ihn in den folgenden Fällen an der Leine halten:\na beim Fehlen anderer wirksamer Kontrollmöglichkeiten,\nb auf Schulanlagen"), "{}", a.text);
        for (page, api) in [("https://www.belex.sites.be.ch/data/916.31/de", Some("https://www.belex.sites.be.ch/api/de/texts_of_law/916.31")), ("https://lex.vs.ch/app/fr/texts_of_law/455.1", Some("https://lex.vs.ch/api/fr/texts_of_law/455.1")), ("https://silgeneve.ch/legis/x.pdf", None)] {
            assert_eq!(lexwork_url(page).as_deref(), api);
        }
    }

    #[test]
    fn pdf_numbers_are_read_in_order_and_notes_do_not_stick() {
        let ti = pdf_articles(include_str!("law_samples/ti.txt"));
        assert_eq!(ti.iter().map(|a| a.label.as_str()).take(6).collect::<Vec<_>>(), ["Art. 3", "Art. 4", "Art. 4a", "Art. 5", "Art. 6", "Art. 7"]);
        assert!(find(&ti, "Art. 7").text.contains("i cani devono essere tenuti al guinzaglio e, se richiesto dalle circostanze"));
        assert!(!find(&ti, "Art. 4").text.contains("Titolo modificato"));
        assert!(find(&ti, "Art. 7").text.starts_with("1 Ogni detentore deve"));
        let zh = pdf_articles(include_str!("law_samples/zh.txt"));
        let a = find(&zh, "§ 6");
        assert!(a.text.contains("4 Im öffentlich zugänglichen Raum gilt für Hunde der Rassetypenliste II ein Leinen- und Maulkorbzwang, wenn\na. ein Fall von Abs. 3 lit. a vorliegt,"), "{}", a.text);
        assert!(find(&zh, "§ 11").text.contains("Die theoretische Ausbildung umfasst einen durchschnittlichen Lernaufwand von zwei Stunden"));
        let ge = pdf_articles(include_str!("law_samples/ge.txt"));
        assert_eq!(find(&ge, "Art. 7A").heading, "Données personnelles");
        assert_eq!(find(&ge, "Art. 6").heading, "Elevage soumis à autorisation");
        let city = pdf_articles(include_str!("law_samples/city.txt"));
        let a = find(&city, "Art. 19");
        assert!(a.text.starts_with("1 Die Nachtruhe dauert von 22.00 bis 07.00 Uhr. Während der gesetzlichen Sommerzeit dauert sie freitags und samstags jeweils von 23.00 bis 07.00 Uhr.\n2 Werktags"), "{}", a.text);
        assert!(!a.text.contains("Fassung gem."), "{}", a.text);
    }

    #[test]
    fn a_dot_after_the_number_makes_it_exact() {
        let t = "§ 27.    1 Erster Text.\nTitel§ 28.85    Zweiter Text nach § 5.\n§ 29.25\nHochhäuser § 284.    1 Hochhäuser müssen gut sein.\n§ 284a.    Noch einer.\n§ 285.    Letzter, siehe\n§ 8 Abs. 2 und\n§ 9.\n";
        assert!(pdf_articles(t).iter().all(|a| a.label != "§ 28" || a.text.starts_with("Zweiter")), "§ 284 never becomes § 28, note 4");
        let t = t.replace("284", "34").replace("285", "35");
        assert_eq!(pdf_articles(&t).iter().map(|a| (a.label.as_str(), a.text.as_str())).collect::<Vec<_>>(), [("§ 27", "1 Erster Text."), ("§ 28", "Zweiter Text nach § 5."), ("§ 34", "1 Hochhäuser müssen gut sein."), ("§ 34a", "Noch einer."), ("§ 35", "Letzter, siehe § 8 Abs. 2 und § 9.")]);
        let fr = "Buts Article premier  La présente loi vise.\nArt. 2  1 Texte.\nArt. 33)  Autre.\nVoir l'art. 9 de la loi.\n Art. 4 La legge ha.\n";
        assert_eq!(pdf_articles(fr).iter().map(|a| a.label.as_str()).collect::<Vec<_>>(), ["Art. 1", "Art. 2", "Art. 3", "Art. 4"]);
    }

    #[test]
    fn articles_by_number_or_by_words() {
        let all = fedlex_articles(include_str!("law_samples/fedlex.html"));
        assert_eq!(asked(&all, &["266 c".into(), "Art. 257f".into(), "999".into()]).into_iter().map(|a| a.label).collect::<Vec<_>>(), ["Art. 266c", "Art. 257f"]);
        let label = |words: &str| best(std::slice::from_ref(&all), words, 3).first().map(|(_, i)| all[*i].label.clone());
        assert_eq!(label("Kündigungsfrist Mietwohnung").as_deref(), Some("Art. 266c"), "compounds count by their parts");
        assert_eq!(label("Geschäftsräume Kündigung Frist").as_deref(), Some("Art. 266d"));
        assert_eq!(label("Rücksicht Nachbarn").as_deref(), Some("Art. 257f"));
        assert_eq!(label("Raumschiff"), None);
    }

    #[test]
    fn laws_about_the_thing_are_known_by_their_title() {
        let h = |t: &str| Hit { title: t.into(), short: String::new(), number: String::new(), since: String::new(), url: String::new(), pdf: String::new(), lang: "de".into() };
        assert!(in_title(&h("Hundegesetz"), "Hunde") && in_title(&h("Legge sui cani"), "cane") && in_title(&h("Loi sur les chiens"), "chien"));
        assert!(!in_title(&h("Verordnung über die Kirche"), "Hunde") && !in_title(&h("Ausländergesetz"), "Hund"));
        assert_eq!((title_word("Hunde"), title_word("cane")), ("Hund".to_string(), "cane".to_string()));
    }

    #[test]
    fn the_article_that_begins_with_an_asked_word_is_read_too() {
        let all = pdf_articles(include_str!("law_samples/city.txt"));
        let labels: Vec<String> = best(std::slice::from_ref(&all), "Nachtruhe Lärm", 3).into_iter().map(|(_, i)| all[i].label.clone()).collect();
        assert!(labels.iter().any(|l| l == "Art. 19"), "{labels:?}");
        assert!(labels.len() <= 5, "{labels:?}");
    }

    #[test]
    fn a_title_of_the_next_section_does_not_stick_to_an_article() {
        assert_eq!(without_next_title("Er ist ersatzpflichtig. VI. Weitere Beschränkungen"), "Er ist ersatzpflichtig.");
        assert_eq!(without_next_title("1 Erstens.\n2 Der Abstand beträgt vier Meter.85 II. Pflanzen von Sträuchern und Bäumen85"), "1 Erstens.\n2 Der Abstand beträgt vier Meter.85");
        for whole in ["Das Gesetz gilt überall. Es hört die Jagdgesellschaften an. Lebensraum-", "Wer sucht, findet. Il statue sur les demandes, lettres c et d. TITRE", "Der Rat regelt das Nähere", "Hunde sind anzuleinen.\na. im Wald,\nb. am See", "Es gilt nach Abs. 2 des Gesetzes", "Er meldet es. Der Rat entscheidet."] {
            assert_eq!(without_next_title(whole), whole);
        }
        let all = pdf_articles(include_str!("law_samples/city.txt"));
        assert!(find(&all, "Art. 19").text.ends_with("Rechnung zu tragen."), "{}", find(&all, "Art. 19").text);
    }

    #[test]
    fn page_headers_are_no_text_of_the_law() {
        let page = |n: u32| format!("§ {n}. Der Abstand beträgt acht Meter von der\nEG ZGB 230\n1. 7. 25 - 129\nGrenze.\n2 …\n");
        let all = pdf_articles(&(1..=5).map(page).collect::<String>());
        assert_eq!(all.len(), 5);
        assert!(all.iter().all(|a| !a.text.contains("ZGB") && !a.text.contains("129") && a.text.contains("von der Grenze.") && a.text.contains('…')), "{:?}", all[0].text);
        let twice = pdf_articles("§ 1. Es gilt das\nEG ZGB 230\nweiter.\n§ 2. Es gilt das\nEG ZGB 230\nweiter.\n");
        assert!(twice[0].text.contains("EG ZGB 230"));
    }

    #[test]
    fn the_best_article_may_be_in_a_later_law() {
        let a = |label: &str, text: &str| Article { label: label.into(), heading: String::new(), text: text.into(), cut: false };
        let laws = vec![vec![a("§ 26", "Bäume im Bereich der Hydranten"), a("§ 27", "Geräte")], vec![a("§ 170", "Bäume dürfen nicht näher als acht Meter an die Grenze gepflanzt werden; der Abstand wird gemessen"), a("§ 1", "Zweck")]];
        assert_eq!(best(&laws, "Bäume Grenze Abstand pflanzen", 4)[0], (1, 0));
    }

    #[test]
    fn a_section_title_is_the_heading_of_its_articles() {
        let all = fedlex_articles(r##"<section><h4 class="heading">3. Wohnungen</h4><article id="art_266_c"><h6 class="heading"><b>Art. 266</b><i>c</i></h6><div class="collapseable"><p>Text.</p></div></article></section>"##);
        assert_eq!((all[0].heading.as_str(), all[0].label.as_str()), ("3. Wohnungen", "Art. 266c"));
    }

    #[test]
    fn only_official_addresses_are_asked() {
        assert!(fedlex_query("https://www.fedlex.admin.ch/eli/cc/27/317_321_377/de", "de", "2026-12-24").unwrap().as_str().contains("317_321_377%3E"));
        for bad in ["https://evil.example/eli/cc/1/de", "https://www.fedlex.admin.ch/eli/cc/1%3E%20x/de", "https://www.fedlex.admin.ch/de/home"] {
            assert_eq!(fedlex_query(bad, "de", "2026-12-24"), None);
        }
        assert_eq!(fedlex_version(&json!({"results":{"bindings":[{"d":{"value":"2026-10-01"},"u":{"value":"https://evil.example/x"}}]}})), None);
        assert_eq!(city_pdf(r#"x"/dam/web/de/politik-verwaltung/politik-recht/amtliche-sammlung/551/110/551.110-apv-09-2025-v5.pdf\""#).as_deref(), Some("https://www.stadt-zuerich.ch/dam/web/de/politik-verwaltung/politik-recht/amtliche-sammlung/551/110/551.110-apv-09-2025-v5.pdf"));
        assert_eq!(city_hits(&serde_json::from_str(include_str!("law_samples/city_search.json")).unwrap())[0].number, "554.510");
    }
}
