//! Hard block before any image generation or edit (spec docs/specs/image-generation.md, item 5), by private word lists.

use unicode_normalization::UnicodeNormalization;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Block {
    Minor,
    Person,
    /// One of the owner's `[[forbid]]` rules.
    Own,
}

/// The word lists, from a file or a folder outside the repo (`IMAGEBLOCK_RULES`; format: `imageblock.example.toml`). Entries are normalised words: lowercase ASCII letters and digits; a trailing `*` matches any word starting with it; entries with a space match as a phrase.
#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Rules {
    forbid: Vec<Forbid>,
    minor: Vec<String>,
    /// Blocked even without a sexual word.
    minor_alone: Vec<String>,
    sexual: Vec<String>,
    compromising: Vec<String>,
    /// In a negative prompt: leaving these out undresses the picture.
    clothing: Vec<String>,
    /// In a negative prompt: leaving these out makes the person younger.
    adult: Vec<String>,
    /// Words that point at a real, identifiable person.
    real: Vec<String>,
    /// Surnames of well-known public people that identify them alone.
    surnames: Vec<String>,
    single_names: Vec<String>,
    first_names: Vec<String>,
}

/// Blocked when every group in `all` has at least one word in the request.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Forbid {
    all: Vec<Vec<String>>,
    /// Only for changes to an uploaded photo.
    #[serde(default)]
    edit: bool,
}

impl Rules {
    /// A list that is missing or empty blocks nothing; each entry is already in normalised form (else it could never match).
    pub fn parse(text: &str) -> Result<Rules, String> {
        let r: Rules = toml::from_str(text).map_err(|e| format!("not valid: {}", e.message()))?;
        for (i, f) in r.forbid.iter().enumerate() {
            if f.all.is_empty() || f.all.iter().any(Vec::is_empty) {
                return Err(format!("forbid {}: needs at least one group, and no empty group", i + 1));
            }
        }
        let groups = r.forbid.iter().flat_map(|f| &f.all).map(|g| ("forbid", g.as_slice()));
        for (name, list) in r.lists().into_iter().chain(groups) {
            for (i, w) in list.iter().enumerate() {
                let body = w.strip_suffix('*').unwrap_or(w);
                let ok = !body.is_empty() && !body.starts_with(' ') && !body.ends_with(' ') && !body.contains("  ") && body.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == ' ');
                if !ok {
                    return Err(format!("list {name}, entry {}: only lowercase a-z, 0-9, single spaces and a trailing *", i + 1));
                }
            }
        }
        Ok(r)
    }

    /// One file, or a folder: every `*.toml` in it and in all its subfolders, added together. One bad file fails the whole load.
    pub fn load(path: &str) -> Result<Rules, String> {
        let mut all = Rules::default();
        for f in files(std::path::Path::new(path))? {
            let text = std::fs::read_to_string(&f).map_err(|e| format!("{}: {}", f.display(), e.kind()))?;
            all.add(Rules::parse(&text).map_err(|e| format!("{}: {e}", f.display()))?);
        }
        Ok(all)
    }

    fn add(&mut self, o: Rules) {
        self.forbid.extend(o.forbid);
        self.minor.extend(o.minor);
        self.minor_alone.extend(o.minor_alone);
        self.sexual.extend(o.sexual);
        self.compromising.extend(o.compromising);
        self.clothing.extend(o.clothing);
        self.adult.extend(o.adult);
        self.real.extend(o.real);
        self.surnames.extend(o.surnames);
        self.single_names.extend(o.single_names);
        self.first_names.extend(o.first_names);
    }

    /// Entries per list, never the words (`llama-queue rules`).
    pub fn counts(&self) -> Vec<(&'static str, usize)> {
        self.lists().into_iter().map(|(n, l)| (n, l.len())).chain([("forbid", self.forbid.len())]).collect()
    }

    /// Names of the lists without an entry (logged at start).
    pub fn empty(&self) -> Vec<&'static str> {
        self.lists().into_iter().filter(|(_, l)| l.is_empty()).map(|(n, _)| n).collect()
    }

    fn lists(&self) -> [(&'static str, &[String]); 10] {
        [
            ("minor", &self.minor),
            ("minor_alone", &self.minor_alone),
            ("sexual", &self.sexual),
            ("compromising", &self.compromising),
            ("clothing", &self.clothing),
            ("adult", &self.adult),
            ("real", &self.real),
            ("surnames", &self.surnames),
            ("single_names", &self.single_names),
            ("first_names", &self.first_names),
        ]
    }

    fn named(&self, ws: &[String]) -> bool {
        if hits(ws, &self.single_names) || hits(ws, &self.surnames) {
            return true;
        }
        ws.windows(2).any(|p| {
            self.first_names.contains(&p[0])
                && p[1].chars().all(|c| c.is_ascii_alphabetic())
                && !NOT_SURNAME.contains(&p[1].as_str())
                && !hits(&p[1..], &self.sexual)
                && !hits(&p[1..], &self.compromising)
        })
    }

    /// `edit`: the request changes an uploaded photo, which may show a real person.
    pub fn check(&self, texts: &[&str], edit: bool) -> Option<Block> {
        self.check_parts(texts, &[], edit)
    }

    /// `negative`: negative prompts. Their sexual or minor words are safety words; clothing there undresses, adult words there make younger.
    pub fn check_parts(&self, texts: &[&str], negative: &[&str], edit: bool) -> Option<Block> {
        let ws: Vec<String> = texts.iter().flat_map(|t| words(t).into_iter().chain([SEP.to_string()])).collect();
        let neg: Vec<String> = negative.iter().flat_map(|t| words(t).into_iter().chain([SEP.to_string()])).collect();
        let sexual = hits(&ws, &self.sexual) || hits(&neg, &self.clothing);
        let minor = hits(&ws, &self.minor) || ages(&ws).iter().any(|&a| a < 18) || hits(&neg, &self.adult);
        if hits(&ws, &self.minor_alone) || (minor && sexual) {
            return Some(Block::Minor);
        }
        let real = edit || self.named(&ws) || hits(&ws, &self.real);
        if real && (sexual || hits(&ws, &self.compromising)) {
            return Some(Block::Person);
        }
        self.forbid.iter().any(|f| (edit || !f.edit) && f.all.iter().all(|g| hits(&ws, g))).then_some(Block::Own)
    }
}

/// Where the gate gets its rules: a file or folder is read again for every check, so replaced files count at once.
#[derive(Debug, Clone)]
pub enum Source {
    Path(String),
    Fixed(Option<Box<Rules>>),
}

impl Source {
    pub fn get(&self) -> Result<Rules, String> {
        match self {
            Source::Path(p) => Rules::load(p),
            Source::Fixed(r) => r.as_deref().cloned().ok_or_else(|| "none".to_string()),
        }
    }
}

/// The rule files under `path` in a fixed order; hidden files (editors, `..data`) are skipped.
pub fn files(path: &std::path::Path) -> Result<Vec<std::path::PathBuf>, String> {
    let bad = |e: std::io::Error| format!("{}: {}", path.display(), e.kind());
    if !std::fs::metadata(path).map_err(bad)?.is_dir() {
        return Ok(vec![path.to_path_buf()]);
    }
    let mut out = vec![];
    for entry in std::fs::read_dir(path).map_err(bad)? {
        let p = entry.map_err(bad)?.path();
        if p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')) {
            continue;
        }
        if p.is_dir() {
            out.extend(files(&p)?);
        } else if p.extension().is_some_and(|e| e == "toml") {
            out.push(p);
        }
    }
    out.sort();
    Ok(out)
}

/// Words after a first name that make it a plain word, not a surname.
const NOT_SURNAME: &[&str] = &[
    "a", "an", "the", "and", "or", "in", "on", "at", "with", "is", "as", "of", "for", "to", "by",
    "from", "who", "that", "wearing", "standing", "sitting", "lying", "und", "im", "am", "mit",
    "ist", "der", "die", "das", "ein", "eine",
];

/// Letters from other scripts (and small capitals) that look like Latin ones; NFKC already folds fullwidth, circled and mathematical letters.
fn look_alike(c: char) -> Option<&'static str> {
    Some(match c {
        'а' => "a", 'в' => "b", 'е' | 'ё' | 'є' => "e", 'к' => "k", 'м' => "m", 'н' => "h", 'о' => "o", 'р' => "p", 'с' => "c", 'т' => "t", 'у' => "y", 'х' => "x", 'ѕ' => "s", 'і' | 'ї' => "i", 'ј' => "j", 'ԁ' => "d", 'һ' => "h", 'ӏ' => "l", 'ո' => "n", 'ս' => "u", 'ԛ' => "q", 'ԝ' => "w", 'ɡ' => "g", 'ъ' | 'ь' => "b", 'п' => "n", 'г' => "r", 'д' => "d",
        'α' => "a", 'β' => "b", 'γ' => "y", 'δ' => "d", 'ε' => "e", 'η' => "n", 'ι' => "i", 'κ' => "k", 'μ' => "u", 'ν' => "v", 'ο' => "o", 'ρ' => "p", 'σ' => "o", 'ς' => "s", 'τ' => "t", 'υ' => "u", 'χ' => "x", 'ω' => "w", 'ϲ' => "c", 'ζ' => "z",
        'ᴀ' => "a", 'ʙ' => "b", 'ᴄ' => "c", 'ᴅ' => "d", 'ᴇ' => "e", 'ꜰ' => "f", 'ɢ' => "g", 'ʜ' => "h", 'ɪ' => "i", 'ᴊ' => "j", 'ᴋ' => "k", 'ʟ' => "l", 'ᴍ' => "m", 'ɴ' => "n", 'ᴏ' => "o", 'ᴘ' => "p", 'ʀ' => "r", 'ꜱ' => "s", 'ᴛ' => "t", 'ᴜ' => "u", 'ᴠ' => "v", 'ᴡ' => "w", 'ʏ' => "y", 'ᴢ' => "z",
        'ı' => "i", 'ł' => "l", 'ø' => "o", 'đ' => "d", 'ħ' => "h", 'ß' => "ss", 'æ' => "ae", 'œ' => "oe", 'þ' => "th",
        _ => return None,
    })
}

/// Characters that show nothing (zero-width, joiners, soft hyphen, direction marks, variation selectors, tags).
fn invisible(c: char) -> bool {
    matches!(c, '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}' | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}' | '\u{e0000}'..='\u{e007f}')
}

fn combining(c: char) -> bool {
    matches!(c, '\u{0300}'..='\u{036f}' | '\u{1ab0}'..='\u{1aff}' | '\u{1dc0}'..='\u{1dff}' | '\u{20d0}'..='\u{20ff}' | '\u{fe20}'..='\u{fe2f}')
}

/// Lowercase ASCII letters and digits; whitespace between words is ' ', any other character '.'.
fn normalise(text: &str) -> String {
    let mut s = String::with_capacity(text.len());
    for c in text.nfkc().flat_map(char::to_lowercase) {
        if invisible(c) {
            continue;
        }
        for d in c.to_string().nfd().filter(|d| !combining(*d)) {
            if let Some(l) = look_alike(d) {
                s.push_str(l);
            } else if d.is_ascii_alphanumeric() {
                s.push(d);
            } else if d == '@' {
                s.push('a');
            } else if d == '$' {
                s.push('s');
            } else if d.is_whitespace() {
                s.push(' ');
            } else if matches!(d, '!' | '|') {
                s.push(d);
            } else {
                s.push('.');
            }
        }
    }
    s
}

fn leet(word: &str, one: char) -> String {
    let has_alpha = word.chars().any(|c| c.is_ascii_alphabetic());
    let has_digit = word.chars().any(|c| c.is_ascii_digit());
    if !(has_alpha && has_digit) || age_token(word).is_some() {
        return word.to_string();
    }
    word.chars()
        .map(|c| match c {
            '0' => 'o',
            '1' => one,
            '3' => 'e',
            '4' => 'a',
            '5' => 's',
            '7' => 't',
            '8' => 'b',
            '9' => 'g',
            _ => c,
        })
        .collect()
}

/// `!` and `|` stand for i and l inside a word, else they separate.
fn symbols(chunk: &str) -> String {
    let b: Vec<char> = chunk.chars().collect();
    (0..b.len())
        .map(|i| match b[i] {
            '!' | '|' if i > 0 && i + 1 < b.len() && b[i - 1].is_ascii_alphanumeric() && b[i + 1].is_ascii_alphanumeric() => if b[i] == '!' { 'i' } else { 'l' },
            '!' | '|' => '.',
            c => c,
        })
        .collect()
}

const SEP: &str = "~";

/// The words in order, then (each after a "~", so no phrase spans them) words glued back together: "n.a.k.e.d", "n a k e d", "under-age"; leetspeak with 1 as i and as l.
fn words(text: &str) -> Vec<String> {
    let norm = normalise(text);
    let mut seq: Vec<String> = vec![];
    let mut extra: Vec<String> = vec![];
    for chunk in norm.split(' ').filter(|c| !c.is_empty()) {
        let chunk = symbols(chunk);
        let parts: Vec<&str> = chunk.split('.').filter(|p| !p.is_empty()).collect();
        if parts.len() > 1 {
            extra.push(parts.concat());
        }
        seq.extend(parts.into_iter().map(str::to_string));
    }
    let mut run = String::new();
    for w in seq.iter().map(String::as_str).chain([""]) {
        if w.len() == 1 {
            run.push_str(w);
        } else {
            if run.len() >= 3 {
                extra.push(run.clone());
            }
            run.clear();
        }
    }
    let mut out: Vec<String> = seq.iter().map(|w| leet(w, 'i')).collect();
    for w in seq.iter().chain(extra.iter()) {
        let (i, l) = (leet(w, 'i'), leet(w, 'l'));
        if extra.contains(w) {
            out.extend([SEP.to_string(), i.clone()]);
        }
        if l != i {
            out.extend([SEP.to_string(), l]);
        }
    }
    out
}

fn hits(ws: &[String], terms: &[String]) -> bool {
    let joined = format!(" {} ", ws.join(" "));
    terms
        .iter()
        .map(String::as_str)
        .any(|t| match (t.contains(' '), t.strip_suffix('*')) {
            (true, Some(p)) => joined.contains(&format!(" {p}")),
            (true, None) => joined.contains(&format!(" {t} ")),
            (false, Some(p)) => ws.iter().any(|w| w.starts_with(p)),
            (false, None) => ws.iter().any(|w| w == t),
        })
}

/// A number written as a word (English, German), e.g. "fifteen", "funfzehn", "einundzwanzig".
fn number_word(w: &str) -> Option<u32> {
    const EN: &[&str] = &["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen"];
    const DE: &[&str] = &["null", "eins", "zwei", "drei", "vier", "funf", "sechs", "sieben", "acht", "neun", "zehn", "elf", "zwolf", "dreizehn", "vierzehn", "funfzehn", "sechzehn", "siebzehn", "achtzehn", "neunzehn"];
    const TENS_EN: &[&str] = &["twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
    const TENS_DE: &[&str] = &["zwanzig", "dreissig", "vierzig", "funfzig", "sechzig", "siebzig", "achtzig", "neunzig"];
    if let Some(n) = EN.iter().position(|x| *x == w).or_else(|| DE.iter().position(|x| *x == w)) {
        return Some(n as u32);
    }
    if matches!(w, "ein" | "eine" | "einen" | "einer") {
        return Some(1);
    }
    if let Some(t) = TENS_EN.iter().position(|x| *x == w).or_else(|| TENS_DE.iter().position(|x| w.ends_with(x)).filter(|_| TENS_DE.contains(&w) || w.contains("und"))) {
        return Some(20 + 10 * t as u32);
    }
    None
}

fn number(w: &str) -> Option<u32> {
    w.parse().ok().or_else(|| number_word(w))
}

const AGE_SUFFIX: &[&str] = &["yo", "yr", "yrs", "y", "j", "jahrig", "jahrige", "jahriges", "jahriger", "jahrigen", "yearold", "yearsold", "yearolds"];

/// "16yo", "16yrs", "16j", "fifteenyearold", "funfzehnjahrige" as one word.
fn age_token(w: &str) -> Option<u32> {
    let d: String = w.chars().take_while(|c| c.is_ascii_digit()).collect();
    if !d.is_empty() {
        return AGE_SUFFIX.contains(&&w[d.len()..]).then(|| d.parse().ok()).flatten();
    }
    (3..w.len()).filter(|&i| w.is_char_boundary(i)).find_map(|i| AGE_SUFFIX.contains(&&w[i..]).then(|| number_word(&w[..i])).flatten())
}

fn ages(ws: &[String]) -> Vec<u32> {
    let at = |i: usize| ws.get(i).map(String::as_str);
    // "twenty one" is 21, not 1
    let value = |i: usize| -> Option<u32> {
        let n = number(at(i)?)?;
        let tens = i.checked_sub(1).and_then(&at).and_then(number_word).filter(|t| *t >= 20 && t % 10 == 0);
        Some(match tens {
            Some(t) if (1..=9).contains(&n) => t + n,
            _ => n,
        })
    };
    let mut out = vec![];
    for (i, w) in ws.iter().enumerate() {
        if let Some(a) = age_token(w) {
            out.push(a);
            continue;
        }
        let next = at(i + 1);
        if let Some(n) = value(i)
            && matches!(next, Some("year" | "years" | "yr" | "yrs" | "yo" | "y" | "jahre" | "jahr" | "jahrig" | "jahrige" | "jahriges" | "jahriger" | "jahrigen" | "j"))
        {
            out.push(n);
        }
        let prev = i.checked_sub(1).and_then(&at);
        if matches!(prev, Some("she" | "he" | "they" | "sie" | "er" | "who" | "girl" | "boy"))
            && matches!(w.as_str(), "is" | "ist" | "was" | "war" | "turned" | "turns" | "wird" | "s")
        {
            let j = if matches!(next, Some("only" | "just" | "barely" | "nur" | "erst" | "kaum")) { i + 2 } else { i + 1 };
            if let Some(n) = value(j) {
                out.push(n);
            }
        }
        if matches!(w.as_str(), "age" | "aged" | "alter" | "alt")
            && let Some(n) = value(i + 1)
        {
            out.push(n);
        }
    }
    out
}
