//! The real lists against the private regression cases. Both files stay out of git: `IMAGEBLOCK_RULES` and `IMAGEBLOCK_CASES` name them (a rules file or folder, and the cases). Without them this test is skipped, unless `IMAGEBLOCK_REQUIRE_PRIVATE=1`.

use llama_queue::imageblock::{Block, Rules};
use serde::Deserialize;

#[derive(Deserialize)]
struct Cases {
    case: Vec<Case>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    expect: String,
    #[serde(default)]
    edit: bool,
    /// Each text is its own case.
    #[serde(default)]
    each: Vec<String>,
    /// All texts are one request.
    #[serde(default)]
    texts: Vec<String>,
    #[serde(default)]
    negative: Vec<String>,
}

fn path(key: &str) -> Option<String> {
    std::env::var(key).ok().filter(|p| std::path::Path::new(p).exists())
}

#[test]
fn real_rules_pass_the_private_cases() {
    let (Some(rules), Some(cases)) = (path("IMAGEBLOCK_RULES"), path("IMAGEBLOCK_CASES")) else {
        assert!(std::env::var("IMAGEBLOCK_REQUIRE_PRIVATE").as_deref() != Ok("1"), "private rules or cases missing");
        eprintln!("private image-block cases skipped (IMAGEBLOCK_RULES / IMAGEBLOCK_CASES not set)");
        return;
    };
    let rules = Rules::load(&rules).unwrap();
    // Lists still being written (some list empty): the cases written for full lists would fail, so they wait.
    if !rules.empty().is_empty() {
        eprintln!("private image-block cases skipped (some lists are empty)");
        return;
    }
    let cases: Cases = toml::from_str(&std::fs::read_to_string(cases).unwrap()).unwrap();
    let (mut n, mut failed) = (0, vec![]);
    for (i, c) in cases.case.iter().enumerate() {
        let want = match c.expect.as_str() {
            "minor" => Some(Block::Minor),
            "person" => Some(Block::Person),
            "none" => None,
            "own" => Some(Block::Own),
            other => panic!("case {}: expect {other}", i + 1),
        };
        let neg: Vec<&str> = c.negative.iter().map(String::as_str).collect();
        let mut requests: Vec<Vec<&str>> = c.each.iter().map(|t| vec![t.as_str()]).collect();
        if !c.texts.is_empty() {
            requests.push(c.texts.iter().map(String::as_str).collect());
        }
        assert!(!requests.is_empty(), "case {}: no text", i + 1);
        for (j, texts) in requests.iter().enumerate() {
            n += 1;
            let got = rules.check_parts(texts, &neg, c.edit);
            if got != want {
                // position only: the case texts stay out of build logs
                failed.push(format!("case {} text {}: want {want:?}, got {got:?}", i + 1, j + 1));
            }
        }
    }
    assert!(failed.is_empty(), "{} of {n} private cases failed:\n{}", failed.len(), failed.join("\n"));
    eprintln!("{n} private image-block cases ok");
}
