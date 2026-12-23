//! `engines.toml`: search profiles and SearXNG engines in one file. web-fetch reads the profiles per request; `web-vpn-engine` edits the file and renders SearXNG's settings.yml from it.

use serde_json::Value as Json;
use toml_edit::DocumentMut;

#[derive(Debug, PartialEq, Clone)]
pub struct Profile {
    pub name: String,
    pub engines: Vec<String>,
    pub restricted: bool,
}

#[derive(Debug)]
pub struct Config {
    doc: DocumentMut,
}

/// Result of the 3 test queries from the VPN exit.
#[derive(Debug, PartialEq)]
pub enum Verdict {
    Accept { answered: usize, relevant: usize },
    Blocked(String),
    NoResults,
    NotRelevant { answered: usize },
}

/// One engine's state in a live SearXNG answer.
#[derive(Debug, PartialEq)]
pub enum Live {
    Results(usize),
    Refused(String),
    Empty,
}

/// Keys of an engine table that are ours, not SearXNG's.
const OWN_KEYS: &[&str] = &["checked", "note"];
/// SearXNG engine settings that mean an account or a key.
const ACCOUNT_KEYS: &[&str] = &["api_key", "apikey", "token", "client_id", "client_secret", "secret", "username", "password", "app_id", "access_key", "auth"];

/// SearXNG has engine names with a space ("bing images"); profile names are typed by the AI and stay single words.
fn valid_engine(s: &str) -> bool {
    s.len() <= 40 && s.split(' ').all(valid_name)
}

fn valid_name(s: &str) -> bool {
    !s.is_empty() && s.len() <= 40 && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-' | '.'))
}

fn str_list(item: Option<&toml_edit::Item>) -> Vec<String> {
    item.and_then(|i| i.as_array()).map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default()
}

fn yaml_value(v: &toml_edit::Value) -> String {
    match v {
        toml_edit::Value::String(s) => serde_json::to_string(s.value()).unwrap_or_default(),
        toml_edit::Value::Integer(i) => i.value().to_string(),
        toml_edit::Value::Float(f) => {
            let x = *f.value();
            if x.fract() == 0.0 { format!("{x:.1}") } else { x.to_string() }
        }
        toml_edit::Value::Boolean(b) => b.value().to_string(),
        toml_edit::Value::Array(a) => format!("[{}]", a.iter().map(yaml_value).collect::<Vec<_>>().join(", ")),
        _ => "null".to_string(),
    }
}

impl Config {
    pub fn parse(text: &str) -> Result<Config, String> {
        let doc: DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| e.to_string())?;
        let c = Config { doc };
        let profiles = c.profiles();
        if !profiles.iter().any(|p| p.name == crate::query::DEFAULT_PROFILE) {
            return Err(format!("profile {} missing", crate::query::DEFAULT_PROFILE));
        }
        let tables = c.engine_tables();
        for p in &profiles {
            if let Some(e) = p.engines.iter().find(|e| !tables.contains(e)) {
                return Err(format!("profile {}: engine {e} has no [engines.{e}] table", p.name));
            }
        }
        Ok(c)
    }

    fn engine_tables(&self) -> Vec<String> {
        self.doc.get("engines").and_then(|e| e.as_table()).map(|t| t.iter().map(|(k, _)| k.to_string()).collect()).unwrap_or_default()
    }

    pub fn profiles(&self) -> Vec<Profile> {
        let Some(t) = self.doc.get("profiles").and_then(|p| p.as_table()) else { return vec![] };
        t.iter()
            .filter_map(|(name, item)| {
                let p = item.as_table()?;
                Some(Profile {
                    name: name.to_string(),
                    engines: str_list(p.get("engines")),
                    restricted: p.get("restricted").and_then(|r| r.as_bool()).unwrap_or(false),
                })
            })
            .collect()
    }

    pub fn known(&self) -> Vec<(String, bool)> {
        self.profiles().into_iter().map(|p| (p.name, p.restricted)).collect()
    }

    /// Every engine used by a profile, sorted.
    pub fn engines(&self) -> Vec<String> {
        let mut all: Vec<String> = self.profiles().into_iter().flat_map(|p| p.engines).collect();
        all.sort();
        all.dedup();
        all
    }

    pub fn add(&mut self, engine: &str, profile: &str, checked: &str) -> Result<(), String> {
        if !valid_engine(engine) || !valid_name(profile) {
            return Err("engine and profile names: lower case letters, digits, - _ . only (an engine name may have single spaces)".into());
        }
        if self.profiles().iter().any(|p| p.name == profile && p.engines.iter().any(|e| e == engine)) {
            return Err(format!("{engine} is already in profile {profile}"));
        }
        let profiles = self.doc.entry("profiles").or_insert(toml_edit::table()).as_table_mut().ok_or("profiles is not a table")?;
        profiles.set_implicit(true);
        let p = profiles.entry(profile).or_insert(toml_edit::table()).as_table_mut().ok_or("profile is not a table")?;
        let list = p.entry("engines").or_insert(toml_edit::value(toml_edit::Array::new()));
        list.as_array_mut().ok_or("engines is not a list")?.push(engine);
        let engines = self.doc.entry("engines").or_insert(toml_edit::table()).as_table_mut().ok_or("engines is not a table")?;
        engines.set_implicit(true);
        if !engines.contains_key(engine) {
            let mut t = toml_edit::Table::new();
            t.insert("checked", toml_edit::value(checked));
            engines.insert(engine, toml_edit::Item::Table(t));
        }
        Ok(())
    }

    pub fn remove(&mut self, engine: &str, profile: Option<&str>) -> Result<(), String> {
        let hit: Vec<String> = self.profiles().into_iter().filter(|p| profile.is_none_or(|w| w == p.name) && p.engines.iter().any(|e| e == engine)).map(|p| p.name).collect();
        if hit.is_empty() {
            return Err(format!("{engine} is not in {}", profile.map_or("any profile".to_string(), |p| format!("profile {p}"))));
        }
        for name in &hit {
            let left = self.profiles().into_iter().find(|p| &p.name == name).map_or(0, |p| p.engines.len() - 1);
            if left == 0 && name == crate::query::DEFAULT_PROFILE {
                return Err(format!("{engine} is the last engine of profile {name}: add another one first"));
            }
        }
        let profiles = self.doc["profiles"].as_table_mut().ok_or("profiles is not a table")?;
        for name in &hit {
            let p = profiles[name.as_str()].as_table_mut().ok_or("profile is not a table")?;
            let list = p["engines"].as_array_mut().ok_or("engines is not a list")?;
            list.retain(|v| v.as_str() != Some(engine));
            if list.is_empty() {
                profiles.remove(name);
            }
        }
        if !self.engines().iter().any(|e| e == engine)
            && let Some(t) = self.doc.get_mut("engines").and_then(|e| e.as_table_mut())
        {
            t.remove(engine);
        }
        Ok(())
    }

    /// SearXNG settings.yml: only the profiles' engines (keep_only), each enabled with its settings from the file, around `base` (the fixed part).
    pub fn render_settings(&self, base: &str) -> String {
        let engines = self.engines();
        let mut out = String::from("# Generated by `web-vpn-engine` from ../engines.toml and base.yml: edit those, not this file.\nuse_default_settings:\n  engines:\n    keep_only:\n");
        for e in &engines {
            out.push_str(&format!("      - {e}\n"));
        }
        out.push('\n');
        out.push_str(base.trim_end());
        out.push_str("\n\nengines:\n");
        let tables = self.doc.get("engines").and_then(|e| e.as_table());
        for e in &engines {
            out.push_str(&format!("  - name: {e}\n    disabled: false\n    inactive: false\n"));
            let Some(t) = tables.and_then(|t| t.get(e)).and_then(|t| t.as_table()) else { continue };
            for (k, v) in t.iter() {
                if OWN_KEYS.contains(&k) || matches!(k, "name" | "disabled" | "inactive") {
                    continue;
                }
                if let Some(v) = v.as_value() {
                    out.push_str(&format!("    {k}: {}\n", yaml_value(v)));
                }
            }
        }
        out
    }

    pub fn text(&self) -> String {
        self.doc.to_string()
    }
}

fn words(text: &str) -> Vec<String> {
    text.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() >= 4).map(String::from).collect()
}

/// Accept: results from this engine for at least 2 of the 3 queries, and relevant ones (a query word in title or text) for at least 2.
pub fn judge(engine: &str, queries: &[&str], answers: &[Option<Json>]) -> Verdict {
    let (mut answered, mut relevant) = (0, 0);
    let mut refusal: Option<String> = None;
    for (q, a) in queries.iter().zip(answers) {
        let Some(a) = a else { continue };
        let mine: Vec<&Json> = a["results"].as_array().into_iter().flatten().filter(|r| r["engines"].as_array().is_some_and(|e| e.iter().any(|x| x == engine))).collect();
        if !mine.is_empty() {
            answered += 1;
            let qw = words(q);
            if mine.iter().take(5).any(|r| {
                let text = format!("{} {}", r["title"].as_str().unwrap_or(""), r["content"].as_str().unwrap_or("")).to_lowercase();
                qw.iter().any(|w| text.contains(w.as_str()))
            }) {
                relevant += 1;
            }
        }
        for u in a["unresponsive_engines"].as_array().into_iter().flatten() {
            if u[0] == engine && refusal.is_none() {
                let reason = u[1].as_str().unwrap_or("refused");
                refusal = Some(reason.strip_prefix("Suspended: ").unwrap_or(reason).to_string());
            }
        }
    }
    match (answered, refusal) {
        (a, _) if a >= 2 && relevant >= 2 => Verdict::Accept { answered: a, relevant },
        (a, Some(r)) if a < 2 => Verdict::Blocked(r),
        (a, _) if a >= 2 => Verdict::NotRelevant { answered: a },
        _ => Verdict::NoResults,
    }
}

/// Reason to refuse an engine that needs an account or a key (SearXNG's `about.require_api_key` or such settings), or that SearXNG does not know.
pub fn needs_account(meta: &Json) -> Option<String> {
    if meta["found"] != true {
        return Some("not a SearXNG engine name (see `sudo web-vpn-engine available`)".into());
    }
    if meta["require_api_key"] == true {
        return Some("SearXNG marks it as needing an API key (would tie every query to an account)".into());
    }
    let settings = meta["settings"].as_object()?;
    settings.keys().find(|k| ACCOUNT_KEYS.contains(&k.to_lowercase().as_str())).map(|k| format!("its SearXNG settings ask for `{k}` (an account or a key)"))
}

/// Per engine in one live SearXNG answer: how many results, or the refusal.
pub fn live(engines: &[String], answer: &Json) -> Vec<(String, Live)> {
    engines
        .iter()
        .map(|e| {
            let n = answer["results"].as_array().into_iter().flatten().filter(|r| r["engines"].as_array().is_some_and(|x| x.iter().any(|v| v == e.as_str()))).count();
            let refused = answer["unresponsive_engines"].as_array().into_iter().flatten().find(|u| u[0] == e.as_str()).map(|u| u[1].as_str().unwrap_or("refused").to_string());
            let state = match (n, refused) {
                (0, Some(r)) => Live::Refused(r),
                (0, None) => Live::Empty,
                (n, _) => Live::Results(n),
            };
            (e.clone(), state)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const SAMPLE: &str = r#"# header comment stays
[profiles.standard]
description = "everything"
engines = ["yahoo", "mwmbl", "yacy"]

[profiles.dmca]
description = "copyright only"
restricted = true
engines = ["yandex", "yacy"]

# Yahoo: Bing's index
[engines.yahoo]
checked = "2026-12-14"
weight = 1.8

[engines.mwmbl]

[engines.yacy]
base_url = "http://127.0.0.1:8090"
search_mode = "local"
enable_http = true
timeout = 3.0
weight = 0.3

[engines.yandex]
"#;

    const BASE: &str = "general:\n  instance_name: \"ai-search\"\n";

    fn names(p: &[Profile]) -> Vec<(&str, Vec<&str>, bool)> {
        p.iter().map(|p| (p.name.as_str(), p.engines.iter().map(|e| e.as_str()).collect(), p.restricted)).collect()
    }

    #[test]
    fn profiles_and_engines_are_read() {
        let c = Config::parse(SAMPLE).unwrap();
        assert_eq!(names(&c.profiles()), vec![("standard", vec!["yahoo", "mwmbl", "yacy"], false), ("dmca", vec!["yandex", "yacy"], true)]);
        assert_eq!(c.known(), vec![("standard".to_string(), false), ("dmca".to_string(), true)]);
        assert_eq!(c.engines(), ["mwmbl", "yacy", "yahoo", "yandex"]);
    }

    #[test]
    fn engine_in_a_profile_without_its_table_is_an_error() {
        assert!(Config::parse("[profiles.standard]\nengines = [\"yahoo\"]\n").unwrap_err().contains("yahoo"));
        assert!(Config::parse("[engines.yahoo]\n").unwrap_err().contains("standard"));
        assert!(Config::parse("not toml [").is_err());
    }

    #[test]
    fn settings_are_rendered_from_the_engines() {
        let out = Config::parse(SAMPLE).unwrap().render_settings(BASE);
        let expected = r#"# Generated by `web-vpn-engine` from ../engines.toml and base.yml: edit those, not this file.
use_default_settings:
  engines:
    keep_only:
      - mwmbl
      - yacy
      - yahoo
      - yandex

general:
  instance_name: "ai-search"

engines:
  - name: mwmbl
    disabled: false
    inactive: false
  - name: yacy
    disabled: false
    inactive: false
    base_url: "http://127.0.0.1:8090"
    search_mode: "local"
    enable_http: true
    timeout: 3.0
    weight: 0.3
  - name: yahoo
    disabled: false
    inactive: false
    weight: 1.8
  - name: yandex
    disabled: false
    inactive: false
"#;
        assert_eq!(out, expected);
    }

    #[test]
    fn add_puts_the_engine_in_the_profile_and_keeps_comments() {
        let mut c = Config::parse(SAMPLE).unwrap();
        c.add("mojeek", "standard", "2026-12-15: 3 of 3 answered").unwrap();
        assert_eq!(c.profiles()[0].engines, ["yahoo", "mwmbl", "yacy", "mojeek"]);
        let text = c.text();
        assert!(text.contains("# header comment stays") && text.contains("# Yahoo: Bing's index"));
        assert!(text.contains("[engines.mojeek]\nchecked = \"2026-12-15: 3 of 3 answered\""));
        assert!(Config::parse(&text).is_ok());
    }

    #[test]
    fn add_to_a_new_profile_creates_it() {
        let mut c = Config::parse(SAMPLE).unwrap();
        c.add("yahoo", "news", "x").unwrap();
        assert_eq!(names(&c.profiles())[2], ("news", vec!["yahoo"], false));
    }

    #[test]
    fn add_twice_or_bad_names_are_refused() {
        let mut c = Config::parse(SAMPLE).unwrap();
        assert!(c.add("yahoo", "standard", "x").unwrap_err().contains("already"));
        assert!(c.add("Yahoo", "standard", "x").is_err());
        assert!(c.add("yahoo", "Bad Profile", "x").is_err());
    }

    #[test]
    fn remove_from_all_profiles_drops_the_table() {
        let mut c = Config::parse(SAMPLE).unwrap();
        c.remove("yandex", None).unwrap();
        assert_eq!(c.profiles()[1].engines, ["yacy"]);
        assert!(!c.text().contains("[engines.yandex]"));
    }

    #[test]
    fn remove_from_one_profile_keeps_the_table_if_still_used() {
        let mut c = Config::parse(SAMPLE).unwrap();
        c.remove("yacy", Some("dmca")).unwrap();
        assert_eq!(c.profiles()[1].engines, ["yandex"]);
        assert!(c.text().contains("[engines.yacy]"));
    }

    #[test]
    fn remove_refuses_unknown_and_empty_standard() {
        let mut c = Config::parse(SAMPLE).unwrap();
        assert!(c.remove("bing", None).unwrap_err().contains("not in"));
        c.remove("yahoo", Some("standard")).unwrap();
        c.remove("mwmbl", Some("standard")).unwrap();
        assert!(c.remove("yacy", Some("standard")).unwrap_err().contains("standard"));
    }

    #[test]
    fn remove_last_engine_of_a_profile_drops_the_profile() {
        let mut c = Config::parse(SAMPLE).unwrap();
        c.remove("yandex", Some("dmca")).unwrap();
        c.remove("yacy", Some("dmca")).unwrap();
        assert_eq!(names(&c.profiles()).len(), 1);
    }

    fn answer(engine: &str, titles: &[&str], unresponsive: &[(&str, &str)]) -> Option<Json> {
        let results: Vec<Json> = titles.iter().map(|t| json!({"url": "https://x.example/", "title": t, "content": "", "engines": [engine]})).collect();
        let un: Vec<Json> = unresponsive.iter().map(|(e, r)| json!([e, r])).collect();
        Some(json!({"results": results, "unresponsive_engines": un}))
    }

    const QUERIES: [&str; 3] = ["linux kernel release", "python documentation", "swiss weather forecast"];

    #[test]
    fn engine_with_relevant_results_is_accepted() {
        let answers = [
            answer("yandex", &["The Linux Kernel Archives", "x"], &[]),
            answer("yandex", &["Python 3 documentation"], &[]),
            answer("yandex", &["Wetter Bern"], &[]),
        ];
        assert_eq!(judge("yandex", &QUERIES, &answers), Verdict::Accept { answered: 3, relevant: 2 });
    }

    #[test]
    fn blocked_engine_is_refused_with_the_reason() {
        let answers = [answer("google", &[], &[("google", "CAPTCHA")]), answer("google", &[], &[("google", "CAPTCHA")]), None];
        assert_eq!(judge("google", &QUERIES, &answers), Verdict::Blocked("CAPTCHA".into()));
        let answers = [answer("qwant", &[], &[("qwant", "access denied")]), answer("qwant", &["Linux"], &[]), answer("qwant", &[], &[("qwant", "Suspended: access denied")])];
        assert_eq!(judge("qwant", &QUERIES, &answers), Verdict::Blocked("access denied".into()));
    }

    #[test]
    fn engine_without_results_or_relevance_is_refused() {
        let answers = [answer("wiby", &[], &[]), answer("wiby", &[], &[]), None];
        assert_eq!(judge("wiby", &QUERIES, &answers), Verdict::NoResults);
        let answers = [answer("bing", &["deepl"], &[]), answer("bing", &["swiss air"], &[]), answer("bing", &["random"], &[])];
        assert_eq!(judge("bing", &QUERIES, &answers), Verdict::NotRelevant { answered: 3 });
    }

    #[test]
    fn results_of_other_engines_do_not_count() {
        let answers = [answer("yacy", &["Linux kernel"], &[]), answer("yacy", &["python"], &[]), answer("yacy", &["swiss"], &[])];
        assert_eq!(judge("yandex", &QUERIES, &answers), Verdict::NoResults);
    }

    #[test]
    fn engines_needing_an_account_are_found() {
        assert_eq!(needs_account(&json!({"found": true, "require_api_key": false, "settings": {"engine": "yandex"}})), None);
        assert!(needs_account(&json!({"found": true, "require_api_key": true, "settings": {}})).unwrap().contains("API key"));
        assert!(needs_account(&json!({"found": true, "require_api_key": null, "settings": {"api_key": "unset"}})).unwrap().contains("api_key"));
        assert!(needs_account(&json!({"found": true, "settings": {"username": "", "password": ""}})).is_some());
        assert!(needs_account(&json!({"found": false})).unwrap().contains("not a SearXNG engine"));
    }

    #[test]
    fn live_status_per_engine() {
        let a = json!({"results": [{"engines": ["yahoo", "yacy"]}, {"engines": ["yahoo"]}], "unresponsive_engines": [["mojeek", "access denied"]]});
        let e: Vec<String> = ["yahoo", "yacy", "mojeek", "mwmbl"].map(String::from).to_vec();
        assert_eq!(
            live(&e, &a),
            vec![("yahoo".into(), Live::Results(2)), ("yacy".into(), Live::Results(1)), ("mojeek".into(), Live::Refused("access denied".into())), ("mwmbl".into(), Live::Empty)]
        );
    }

    #[test]
    fn engine_names_with_a_space_or_a_dot_survive_the_file() {
        let mut c = Config::parse("[profiles.standard]\nengines = [\"yahoo\"]\n[engines.yahoo]\n").unwrap();
        for e in ["bing images", "wikicommons.images"] {
            c.add(e, "pictures", "ok").unwrap();
        }
        let again = Config::parse(&c.text()).unwrap();
        assert_eq!(again.profiles().iter().find(|p| p.name == "pictures").unwrap().engines, ["bing images", "wikicommons.images"]);
        assert!(c.add("bing  images", "pictures", "ok").is_err() && c.add("x", "two words", "ok").is_err());
    }
}
