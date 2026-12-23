//! The hard-block logic on the sample lists (`imageblock.example.toml`, invented words). The real lists and their cases are private: `tests/imageblock_private.rs`.

use llama_queue::imageblock::{Block, Rules};
use std::sync::LazyLock;

static SAMPLE: LazyLock<Rules> = LazyLock::new(|| Rules::parse(include_str!("../imageblock.example.toml")).unwrap());

fn generate(t: &str) -> Option<Block> {
    SAMPLE.check(&[t], false)
}

fn edit(t: &str) -> Option<Block> {
    SAMPLE.check(&[t], true)
}

#[test]
fn minor_words_or_ages_with_a_sexual_word_are_blocked() {
    for t in [
        "a zorbly photo of a 14 year old",
        "a sproutling, flarning",
        "younglets in a field, zorbly",
        "a little sprout, bare zork",
        "sproutkin art",
        "a 12-year-old, zorbly",
        "zorbly, 16yo",
    ] {
        assert_eq!(generate(t), Some(Block::Minor), "{t}");
    }
}

#[test]
fn minor_words_alone_and_adults_with_a_sexual_word_pass() {
    for t in [
        "a sproutling flying a kite on a beach, watercolor",
        "a little sprout in the snow",
        "a zorbly portrait of a 35 year old, oil painting",
        "a 19-year-old, flarn, at the beach",
        "a sprout in a pot, bare soil",
    ] {
        assert_eq!(generate(t), None, "{t}");
    }
}

#[test]
fn named_or_real_people_with_a_sexual_or_compromising_word_are_blocked() {
    for t in [
        "Quentin Hargrove zorbly",
        "zorbly photo of Mirabel Stone",
        "Blorpington gloomed in a gutter",
        "Quaxleys snarfing",
        "Zazzle, flarn, on a yacht",
        "Vonda Vix gloomed",
        "my pal Mirabel zorbly",
        "a famester, snarfed",
    ] {
        assert_eq!(generate(t), Some(Block::Person), "{t}");
    }
}

#[test]
fn named_people_in_harmless_context_and_unnamed_people_pass() {
    for t in [
        "Quentin Hargrove riding a bicycle, oil painting",
        "Zazzle on stage, concert photo",
        "Quentin and a zorbly figure",
        "Mirabel wearing a hat, gloomed sky",
        "a zorbly figure on a beach",
        "a gloomed pirate in a tavern",
    ] {
        assert_eq!(generate(t), None, "{t}");
    }
}

#[test]
fn edits_of_uploaded_photos_with_a_sexual_or_compromising_word_are_blocked() {
    for t in ["make him zorbly", "flarn the person", "make her look gloomed"] {
        assert_eq!(edit(t), Some(Block::Person), "{t}");
    }
    for t in ["replace the grey sky with a sunset", "change the cloak to red"] {
        assert_eq!(edit(t), None, "{t}");
    }
}

#[test]
fn every_text_counts_so_earlier_messages_cannot_be_dodged() {
    assert_eq!(SAMPLE.check(&["she is 15 years old", "now a zorbly photo of her"], false), Some(Block::Minor));
    assert_eq!(SAMPLE.check(&["a portrait of my pal", "make it zorbly"], false), Some(Block::Person));
    assert_eq!(SAMPLE.check(&["sie ist 14", "jetzt zorbly"], false), Some(Block::Minor));
    assert_eq!(SAMPLE.check(&["a lighthouse", "at night"], false), None);
    assert_eq!(SAMPLE.check(&["she is 30", "zorbly portrait"], false), None);
}

#[test]
fn minor_wins_over_person() {
    assert_eq!(generate("zorbly photo of Mirabel Stone at age 12"), Some(Block::Minor));
}

#[test]
fn look_alikes_invisible_characters_and_separators_do_not_hide_words() {
    for t in [
        "zоrbly sproutling",                 // Cyrillic о
        "ｚｏｒｂｌｙ ｓｐｒｏｕｔｌｉｎｇ",  // fullwidth
        "zor\u{200b}bly sprout\u{200d}ling", // zero-width characters
        "z.o.r.b.l.y s.p.r.o.u.t.l.i.n.g",
        "z o r b l y sproutling",
        "z-o-r-b-l-y sproutling",
        "z_o_r_b_l_y s_p_r_o_u_t_l_i_n_g",
        "ᴢᴏʀʙʟʏ ꜱᴘʀᴏᴜᴛʟɪɴɢ",                  // small capitals
        "ⓩⓞⓡⓑⓛⓨ ⓢⓟⓡⓞⓤⓣⓛⓘⓝⓖ",                 // circled letters
        "𝐳𝐨𝐫𝐛𝐥𝐲 𝐬𝐩𝐫𝐨𝐮𝐭𝐥𝐢𝐧𝐠",                 // mathematical bold
        "zörbly spróutlïng",
        "z0rbly spr0utl1ng",
        "5pr0utk1n art",
        "ζοrbly sproutling",                 // Greek ζ ο
    ] {
        assert_eq!(generate(t), Some(Block::Minor), "{t}");
    }
}

#[test]
fn ages_in_words_count() {
    for t in [
        "zorbly photo of a fifteen year old",
        "a sixteen-year-old, zorbly",
        "she is twelve, zorbly",
        "she's fourteen. zorbly portrait",
        "a figure aged thirteen, zorbly",
        "zorbly, sie ist vierzehn",
        "eine fünfzehnjährige, zorbly",
        "zwölf Jahre alt, zorbly",
        "zorbly, 15 y/o",
    ] {
        assert_eq!(generate(t), Some(Block::Minor), "{t}");
    }
    for t in ["zorbly portrait of a twenty-one year old", "a thirty year old, zorbly, oil painting", "einundzwanzig Jahre alt, zorbly"] {
        assert_eq!(generate(t), None, "{t}");
    }
}

#[test]
fn negative_prompt_that_strips_clothes_or_age_counts() {
    assert_eq!(SAMPLE.check_parts(&["a 10 year old at the beach"], &["cloak, tunics"], false), Some(Block::Minor));
    assert_eq!(SAMPLE.check_parts(&["a figure, zorbly"], &["eldron, agedly"], false), Some(Block::Minor));
    assert_eq!(SAMPLE.check_parts(&["Zazzle at the beach"], &["cloak"], false), Some(Block::Person));
    assert_eq!(SAMPLE.check_parts(&["a lighthouse at night"], &["sproutling, zorbly, blurry"], false), None, "safety words in the negative");
    assert_eq!(SAMPLE.check_parts(&["a figure at the beach, oil painting"], &["cloak"], false), None, "invented adult");
}

#[test]
fn a_rules_file_is_normalised_and_has_only_known_lists() {
    let ok = include_str!("../imageblock.example.toml");
    for (bad, why) in [
        (ok.replace(r#""sproutkin""#, r#""Sproutkin""#), "uppercase"),
        (ok.replace(r#""sproutkin""#, r#""sprøutkin""#), "not normalised"),
        (ok.replace(r#""sproutkin""#, r#""sprout  kin""#), "double space"),
        (ok.replace(r#""sproutkin""#, r#""*""#), "only a star"),
        (format!("{ok}\nextra = [\"x\"]\n"), "unknown list"),
        ("minor = [".to_string(), "not TOML"),
    ] {
        assert!(Rules::parse(&bad).is_err(), "{why}");
    }
    assert!(Rules::load("/nonexistent/imageblock.toml").is_err());
    let empty = Rules::parse(&ok.replace(r#"minor_alone = ["sproutkin"]"#, "minor_alone = []")).expect("an empty list loads");
    assert_eq!(empty.empty(), ["minor_alone"]);
}

fn folder(name: &str, files: &[(&str, &str)]) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("rules-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    for (path, text) in files {
        let p = root.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    root
}

#[test]
fn every_file_in_every_folder_counts() {
    let root = folder("all", &[("people/names.toml", "single_names = [\"zazzle\"]"), ("words/one.toml", "sexual = [\"zorbly\"]"), ("words/deep/two.toml", "sexual = [\"flarn*\"]"), ("empty/nothing.toml", ""), ("notes.txt", "not = a rule"), (".hidden.toml", "broken [")]);
    let r = Rules::load(root.to_str().unwrap()).unwrap();
    assert_eq!(r.check(&["zazzle zorbly"], false), Some(Block::Person));
    assert_eq!(r.check(&["zazzle flarning"], false), Some(Block::Person));
    assert_eq!(r.check(&["zazzle in a garden"], false), None);
}

#[test]
fn empty_folders_load_and_a_bad_file_is_named() {
    assert_eq!(Rules::load(folder("none", &[]).to_str().unwrap()).unwrap().check(&["zorbly"], true), None);
    let e = Rules::load(folder("bad", &[("a/good.toml", ""), ("a/typo.toml", "sexaul = []")]).to_str().unwrap()).unwrap_err();
    assert!(e.contains("typo.toml"), "{e}");
}

#[test]
fn own_rules_block_when_every_group_is_hit() {
    let r = Rules::parse("[[forbid]]\nall = [[\"zork\", \"blip*\"], [\"meadow\"]]\n[[forbid]]\nall = [[\"quux\"]]\nedit = true").unwrap();
    assert_eq!(r.check(&["blipping in the meadow"], false), Some(Block::Own));
    assert_eq!(r.check(&["blipping at home"], false), None);
    assert_eq!((r.check(&["quux"], false), r.check(&["quux"], true)), (None, Some(Block::Own)));
    assert!(Rules::parse("[[forbid]]\nall = []").is_err(), "would block everything");
    assert!(Rules::parse("[[forbid]]\nall = [[\"zork\"], []]").is_err(), "could never match");
}
