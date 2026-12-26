//! The model name `coding-auto` (spec docs/specs/coding-auto.md): sorts a coding task, normal ones go to the builder alone, for hard ones the planner writes one plan and the builder works along it. Tasks and plans live only in RAM; the log holds the way taken and seconds, never a text.

use crate::class::{self, Ids};
use crate::proxy::{self, App, Body, error, full, header};
use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper::body::Frame;
use hyper::header::HeaderValue;
use hyper::http::request::Parts;
use hyper::{Response, StatusCode};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::net::IpAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

pub const MODEL: &str = "coding-auto";
/// Marks the sorting request.
pub const SORT_TOKENS: u64 = 80;
/// Tasks kept at once; the oldest go first.
const MAX_TASKS: usize = 300;
/// Text the planner gets: about 40k tokens of its 64k, the rest is for thinking and the plan.
const PLAN_CHARS: usize = 130_000;
const SORT_CHARS: usize = 8_000;
/// Of the 65,536 tokens the answer needs up to 16,384; above the first number old results go until the second is reached.
const MEMORY: usize = 48_000;
const MEMORY_AFTER: usize = 26_000;
/// The latest messages are never shortened.
const KEEP_LAST: usize = 4;
const LEFT_OUT: &str = "[left out to save room; read the file or run the command again if you need it]";
/// Longest answer when the client sets no limit.
const ANSWER_TOKENS: u64 = 16_384;
/// Tokens; the planner writes 17 a second and everybody waits for it: about 5 minutes with loading.
const PLAN_THINKS: u64 = 3072;
const PLAN_WRITES: u64 = 2048;
/// Steps of reading after which the plan is written even without an attempted change.
const READ_STEPS: usize = 15;
const BEAT: Duration = Duration::from_secs(10);

const SORT: &str = "You sort coding tasks for a small coding model that makes mistakes when many things must fit together. \"hard\": a new feature or program with several parts, a data structure or algorithm with several operations or special cases, anything with concurrency, locking, races, retries or cancellation, an interface or design others build on, a change through many files, speed or memory goals, a bug without a known cause, a second attempt after a failed one. \"normal\": questions, explanations, small edits, one simple function, a clear error message with its place, formatting, documentation, tests for existing code. When in doubt between the two: \"hard\" if a mistake would only show later. Answer with JSON only, first the parts, then the level: {\"parts\": \"<the things that must work together, at most twelve words>\", \"level\": \"normal\" or \"hard\"}";
const READ_FIRST: &str = "\n\n# This task\nIt is a hard one. A stronger planner writes the plan as soon as the relevant code has been read. So first only look: list, search and read the files that matter, change nothing. Once you know enough, begin with the first change.";
const PLANNER: &str = "You are the planner of a coding task. A smaller model writes the code from your plan; it is good at editing but loses the thread and misses traps. Read the task and everything already read. Write at most ten numbered steps, one to three sentences each: which file, which function or class with its signature in one line, what it must do, and where the order matters. After that the heading Traps with at most eight lines: edge cases, races, places that must change together, wrong assumptions in the task. Last line: the command that builds or tests. No code blocks, no function bodies, no introduction, no summary, at most 500 words in all.";
const EDITOR_LIMIT: &str = "\n\n# Editor\nThe editor refuses changes of more than 6000 characters, the work is lost then. Write a longer file in several calls: first the beginning, then add part after part, each below 5000 characters. Or split it into several files where that makes sense.";
/// The second look (measured with scripts/bench/coding-auto/samples.sh, text also in samples/REVIEW.md).
const CHECK: &str = "Somebody else has just finished the task below in this project and says it is done. Do not believe it: look for what is wrong or missing.\n\n1. Go through the task sentence by sentence. For each requirement find the code that does it. Note what is missing or only half done.\n2. For a bug report: what is the cause, and is the cause removed everywhere, or only the symptom at one place? Follow the values from where they are made.\n3. Write small throwaway checks for the edges of every requirement (nothing, one, exactly at the limit, just before and after it, negative, very large, the same thing twice, wrong input, things happening at the same time) and run them. Work out the expected result from the task, never from what the code prints.\n4. Fix what is really wrong, with the smallest change, and add a test for each. Leave alone what is right. Delete the throwaway checks. Run all tests.\n\nIf everything is right, change nothing. Your report at the end is the only one the person reads: what was built, and what you corrected.";
const CHECK_NOTE: &str = "Finished; now Qwen4 checks the result once more with fresh eyes";
const FOLLOW: &str = "\n\n# Plan for this task\nWritten by a stronger model that has seen the task and the code read so far. Work through it step by step, check after each step as it says, and only depart from it where the code proves it wrong.\n\n";

#[derive(Clone, Debug)]
pub struct Config {
    pub builder: String,
    pub planner: String,
    /// The planner only runs when nobody else used the AI for this long: it takes the card from everybody.
    pub quiet_s: f64,
    /// Longest wait for the card and longest planning.
    pub turn: Duration,
    pub plan: Duration,
    /// How often finished work of a hard task, or with #check, is checked with fresh eyes before the end is passed on; 0 = never.
    pub rounds: u8,
    /// A task is forgotten after this long without a request.
    pub keep_s: f64,
}

impl Default for Config {
    fn default() -> Self {
        Config { builder: "qwen4-35b-a3b".into(), planner: "qwen3.8-flash-next".into(), quiet_s: 600.0, turn: Duration::from_secs(60), plan: Duration::from_secs(600), rounds: 1, keep_s: 12.0 * 3600.0 }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Way {
    /// The builder alone; hard tasks think longer.
    Alone { hard: bool },
    /// Hard: the builder reads the code, the plan comes with the first change.
    Reading,
    Planned(Arc<str>),
}

/// A check under way: what it was told, and how many messages the conversation had when the work was reported as done. Those stay out: the check sees the task, the report and the project, not the thoughts that led there.
#[derive(Debug)]
struct Check {
    told: String,
    from: usize,
}

#[derive(Clone, Debug)]
struct Task {
    way: Way,
    checks: u8,
    check: Option<Arc<Check>>,
    /// Messages already shortened, see `fitted`.
    cut: usize,
    /// The message whose #hard or #normal was obeyed.
    tagged: u64,
    seen: f64,
}

#[derive(Default)]
pub struct Tasks(HashMap<u64, Task>);

impl Tasks {
    /// The task this conversation belongs to: the longest known beginning.
    fn find(&self, starts: &[u64]) -> Option<(u64, Task)> {
        starts.iter().rev().find_map(|k| self.0.get(k).map(|t| (*k, t.clone())))
    }

    fn put(&mut self, key: u64, task: Task, keep_s: f64) {
        let now = task.seen;
        self.0.retain(|_, t| now - t.seen < keep_s);
        while self.0.len() >= MAX_TASKS && !self.0.contains_key(&key) {
            let Some(old) = self.0.iter().min_by(|a, b| a.1.seen.total_cmp(&b.1.seen)).map(|(k, _)| *k) else { break };
            self.0.remove(&old);
        }
        self.0.insert(key, task);
    }
}

fn text_of(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts.iter().filter_map(|p| p.get("text").and_then(Value::as_str)).collect::<Vec<_>>().join("\n"),
        _ => String::new(),
    }
}

fn messages(body: &Value) -> &[Value] {
    body.get("messages").and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn is_role(m: &Value, role: &str) -> bool {
    m.get("role").and_then(Value::as_str) == Some(role)
}

/// The user messages since the last answer: the task, often followed by a reminder of the client.
fn asked(body: &Value) -> &[Value] {
    let all = messages(body);
    let from = all.iter().rposition(|m| is_role(m, "assistant")).map_or(0, |i| i + 1);
    &all[from..]
}

fn last_user(body: &Value) -> String {
    asked(body).iter().filter(|m| is_role(m, "user")).map(|m| text_of(&m["content"])).collect::<Vec<_>>().join("\n\n")
}

/// Rough size of a request; code has about 3.3 characters a token, so this is on the safe side.
fn tokens(body: &Value) -> usize {
    let long = |v: Option<&Value>| v.filter(|v| !v.is_null()).map_or(0, |v| v.to_string().len());
    (long(body.get("messages")) + long(body.get("tools"))) / 3
}

/// Without this a client that does not know the model's limit stops in the middle of its work (Cline 3.0.77, 65,762 of 65,536 tokens). Old results, thoughts and written texts are left out, oldest first; what was asked, said and called stays. `cut` = messages already shortened: it moves rarely and far, because every move costs the model its prompt cache.
fn fitted(body: &Value, cut: &mut usize) -> Value {
    let mut v = body.clone();
    let size = messages(body).len();
    *cut = (*cut).min(size.saturating_sub(KEEP_LAST));
    let shorten = |m: &mut Value| {
        if let Some(m) = m.as_object_mut() {
            m.remove("reasoning_content");
            m.remove("reasoning");
        }
        if is_role(m, "tool") && text_of(&m["content"]).len() > LEFT_OUT.len() + 200 {
            m["content"] = json!(LEFT_OUT);
        }
        for t in m.get_mut("tool_calls").and_then(Value::as_array_mut).into_iter().flatten() {
            if let Some(a) = t.pointer_mut("/function/arguments").filter(|a| a.as_str().is_some_and(|a| a.len() > 600)) {
                *a = json!(json!({"left_out": LEFT_OUT}).to_string());
            }
        }
    };
    let Some(all) = v.get_mut("messages").and_then(Value::as_array_mut) else { return v };
    all.iter_mut().take(*cut).for_each(shorten);
    if tokens(&v) <= MEMORY {
        return v;
    }
    while *cut < size.saturating_sub(KEEP_LAST) && tokens(&v) > MEMORY_AFTER {
        shorten(&mut v["messages"][*cut]);
        *cut += 1;
    }
    v
}

/// Written by a person, not by the client behind their back (Cline: "[SYSTEM] This run is not complete …").
fn by_person(m: &Value) -> bool {
    is_role(m, "user") && !text_of(&m["content"]).trim_start().starts_with("[SYSTEM]")
}

/// Was a file changed since the person last wrote something?
fn changed(body: &Value) -> bool {
    let all = messages(body);
    let from = all.iter().rposition(by_person).unwrap_or(0);
    all[from..].iter().flat_map(|m| m.get("tool_calls").and_then(Value::as_array).into_iter().flatten()).any(|t| t.pointer("/function/name").and_then(Value::as_str).is_some_and(writes))
}

/// Tools that only report the end.
fn ends(tool: &str) -> bool {
    ["submit_and_exit", "attempt_completion", "task_complete", "finish_task"].contains(&tool)
}

/// One number per user message: that message and all user messages before it. Requests of one task share the first ones.
fn starts(body: &Value, hash: impl Fn(&str) -> u64) -> Vec<u64> {
    let mut so_far = 0;
    messages(body)
        .iter()
        .filter(|m| is_role(m, "user"))
        .map(|m| {
            so_far = hash(&format!("{so_far}\n{}", text_of(&m["content"])));
            so_far
        })
        .collect()
}

/// `#hard` or `#normal` as a word of its own, written by a person: not in a long message full of file text.
fn tag(text: &str) -> Option<bool> {
    words(text).rev().find_map(|w| match w {
        "#hard" => Some(true),
        "#normal" => Some(false),
        _ => None,
    })
}

/// `#check`: look at the finished work once more, also for a normal task.
fn wants_check(text: &str) -> bool {
    words(text).any(|w| w == "#check")
}

fn words(text: &str) -> impl DoubleEndedIterator<Item = &str> {
    let head = text.split("<environment_details>").next().unwrap_or(text);
    let head = if head.chars().count() > 6000 { "" } else { head };
    head.split_whitespace().map(|w| w.trim_end_matches(['.', ',', '!', ':', ';']).trim_end_matches("</task>"))
}

/// The level in the sorting's answer; the word may also stand in its description of the parts.
fn hard_level(answer: &str) -> bool {
    answer.rsplit_once("\"level\"").is_some_and(|(_, l)| l.contains("hard"))
}

/// Beginning and end of a text that is too long.
fn shortened(text: &str, most: usize) -> String {
    let n = text.chars().count();
    if n <= most {
        return text.to_string();
    }
    let head: String = text.chars().take(most / 2).collect();
    let tail: String = text.chars().skip(n - most / 2).collect();
    format!("{head}\n[… left out …]\n{tail}")
}

/// Cline's older format describes its tools in the system message instead of `tools`.
fn has_tools(body: &Value) -> bool {
    body.get("tools").and_then(Value::as_array).is_some_and(|t| !t.is_empty()) || messages(body).iter().take(2).any(|m| is_role(m, "system") && text_of(&m["content"]).contains("<write_to_file>"))
}

fn writes(tool: &str) -> bool {
    let t = tool.to_lowercase();
    !t.contains("todo") && ["write", "edit", "replace", "patch", "create_new_file", "create_file"].iter().any(|w| t.contains(w))
}

/// Does this finished answer (JSON or event stream) want to change a file?
fn wants_change(raw: &[u8]) -> bool {
    let raw = String::from_utf8_lossy(raw);
    let mut text = String::new();
    let mut look = |v: &Value| {
        for c in v.get("choices").and_then(Value::as_array).into_iter().flatten() {
            for part in ["message", "delta"] {
                let Some(m) = c.get(part) else { continue };
                text.push_str(m.get("content").and_then(Value::as_str).unwrap_or_default());
                if m.get("tool_calls").and_then(Value::as_array).into_iter().flatten().any(|t| t.pointer("/function/name").and_then(Value::as_str).is_some_and(writes)) {
                    return true;
                }
            }
        }
        false
    };
    let called = match serde_json::from_str::<Value>(&raw) {
        Ok(v) => look(&v),
        Err(_) => raw.lines().filter_map(|l| l.strip_prefix("data:")).filter_map(|d| serde_json::from_str::<Value>(d.trim()).ok()).any(|v| look(&v)),
    };
    called || ["<write_to_file>", "<replace_in_file>", "<apply_patch>"].iter().any(|t| text.contains(t))
}

/// The conversation as one text for the planner: the task in full, then the latest that fits.
fn transcript(body: &Value) -> String {
    let mut parts: Vec<String> = vec![];
    for m in messages(body) {
        let role = m.get("role").and_then(Value::as_str).unwrap_or("");
        if role == "system" || role == "developer" {
            continue;
        }
        let mut t = text_of(&m["content"]);
        for c in m.get("tool_calls").and_then(Value::as_array).into_iter().flatten() {
            t += &format!("\n[calls {} {}]", c.pointer("/function/name").and_then(Value::as_str).unwrap_or(""), c.pointer("/function/arguments").and_then(Value::as_str).unwrap_or(""));
        }
        if !t.trim().is_empty() {
            parts.push(format!("## {}\n{}", if role == "tool" { "result" } else { role }, t.trim()));
        }
    }
    if parts.is_empty() {
        return String::new();
    }
    let first = shortened(&parts.remove(0), PLAN_CHARS / 2);
    let mut left = PLAN_CHARS - first.chars().count();
    let mut rest: Vec<String> = vec![];
    for p in parts.into_iter().rev() {
        let n = p.chars().count();
        if n > left {
            rest.push("[… earlier steps left out …]".into());
            break;
        }
        left -= n;
        rest.push(p);
    }
    rest.push(first);
    rest.reverse();
    rest.join("\n\n")
}

/// The conversation of a check: the client's rules, the assignment, and what happened since.
fn checked(body: &Value, check: &Check) -> Value {
    let all = messages(body);
    let mut m: Vec<Value> = all.iter().take_while(|m| is_role(m, "system") || is_role(m, "developer")).cloned().collect();
    m.push(json!({"role": "user", "content": check.told}));
    m.extend(all.get(check.from..).unwrap_or_default().iter().cloned());
    let mut v = body.clone();
    v["messages"] = json!(m);
    v
}

fn assignment(body: &Value, report: &str) -> String {
    let task: Vec<String> = messages(body).iter().filter(|m| by_person(m)).map(|m| text_of(&m["content"])).collect();
    format!("{CHECK}\n\n# The report\n{}\n\n# The task\n{}", shortened(report.trim(), 4000), shortened(&task.join("\n\n"), 24_000))
}

/// An answer on its way to the client, held back where it reports the end.
#[derive(Default)]
struct Watch {
    rest: Vec<u8>,
    /// The end tool's place in the list of calls, its arguments, its events.
    end: Option<u64>,
    report: String,
    kept: Vec<Bytes>,
    /// Other tools were called: the work goes on.
    others: bool,
    said: String,
}

impl Watch {
    /// The events that may go on now.
    fn feed(&mut self, data: &[u8]) -> Vec<Bytes> {
        self.rest.extend_from_slice(data);
        let mut out = vec![];
        while let Some(i) = self.rest.windows(2).position(|w| w == b"\n\n") {
            let one: Vec<u8> = self.rest.drain(..i + 2).collect();
            let text = String::from_utf8_lossy(&one);
            let Some(data) = text.trim().strip_prefix("data:") else {
                out.push(Bytes::from(one));
                continue;
            };
            let v: Value = serde_json::from_str(data.trim()).unwrap_or_default();
            let last = data.trim() == "[DONE]" || v.pointer("/choices/0").is_none() || v.pointer("/choices/0/finish_reason").is_some_and(|f| !f.is_null());
            let end = self.look(v.pointer("/choices/0/delta").unwrap_or(&Value::Null));
            if (last && v.get("error").is_none()) || end { self.kept.push(Bytes::from(one)) } else { out.push(Bytes::from(one)) }
        }
        out
    }

    /// Reads a message or a piece of one; does it belong to the end tool?
    fn look(&mut self, m: &Value) -> bool {
        self.said.push_str(m.get("content").and_then(Value::as_str).unwrap_or_default());
        let mut end = false;
        for t in m.get("tool_calls").and_then(Value::as_array).into_iter().flatten() {
            let at = t.get("index").and_then(Value::as_u64).unwrap_or(0);
            match t.pointer("/function/name").and_then(Value::as_str).filter(|n| !n.is_empty()) {
                Some(n) if ends(n) => self.end = Some(at),
                Some(_) => self.others = true,
                None => {}
            }
            if self.end == Some(at) {
                end = true;
                self.report.push_str(t.pointer("/function/arguments").and_then(Value::as_str).unwrap_or_default());
            }
        }
        end
    }

    /// The report when this answer says that the work is done; a question back is no end.
    fn over(&self) -> Option<&str> {
        let said = self.said.trim();
        match (self.others, self.end) {
            (true, _) => None,
            (false, Some(_)) => Some(if self.report.trim().is_empty() { said } else { &self.report }),
            (false, None) => (!said.is_empty() && !said.ends_with('?')).then_some(said),
        }
    }
}

/// The builder's request for this way.
fn request_for(body: &Value, way: &Way, builder: &str) -> Value {
    let mut v = body.clone();
    v["model"] = json!(builder);
    let mut extra = match way {
        Way::Alone { .. } => String::new(),
        Way::Reading => READ_FIRST.to_string(),
        Way::Planned(p) => format!("{FOLLOW}{p}"),
    };
    // Cline's editor (3.0.77)
    if body.get("tools").and_then(Value::as_array).into_iter().flatten().any(|t| t.pointer("/function/name").and_then(Value::as_str) == Some("editor")) {
        extra += EDITOR_LIMIT;
    }
    if !extra.is_empty() && let Some(m) = v.get_mut("messages").and_then(Value::as_array_mut) {
        match m.first_mut().filter(|f| is_role(f, "system") || is_role(f, "developer")) {
            Some(f) => match &mut f["content"] {
                Value::Array(parts) => parts.push(json!({"type": "text", "text": extra})),
                c => *c = json!(text_of(c) + &extra),
            },
            None => m.insert(0, json!({"role": "system", "content": extra.trim_start()})),
        }
    }
    if body.get("max_tokens").is_none() && body.get("max_completion_tokens").is_none() {
        v["max_tokens"] = json!(ANSWER_TOKENS);
    }
    if body.get("reasoning_budget_tokens").is_none() && body.get("chat_template_kwargs").is_none() {
        // measured: alone it needs its thinking (45 % against 18 %), along a plan it does not
        match (way, has_tools(body)) {
            (Way::Planned(_), false) => v["chat_template_kwargs"] = json!({"enable_thinking": false}),
            (_, false) => v["reasoning_budget_tokens"] = json!(8192),
            (Way::Alone { hard: true } | Way::Planned(_), true) => v["reasoning_budget_tokens"] = json!(4096),
            (_, true) => v["reasoning_budget_tokens"] = json!(1024),
        }
    }
    v
}

/// One request of one client.
struct Job {
    app: Arc<App>,
    cfg: Config,
    parts: Parts,
    body: Value,
    user: u64,
    class: crate::sched::Class,
}

/// What goes to the client.
enum Out {
    /// A finished answer that had to be looked at first.
    Whole(StatusCode, Bytes),
    /// The builder's answer, passed on as it comes.
    Live(Response<Body>),
}

/// The task as it stands after `run`.
struct Now {
    key: u64,
    task: Task,
}

impl Job {
    fn request(&self, v: &Value) -> Option<hyper::Request<Body>> {
        proxy::request_to(&self.app.s.upstream, &self.parts, Full::new(Bytes::from(v.to_string())).map_err(|e| match e {}).boxed(), false)
    }

    /// A whole answer; None when the model server fails.
    async fn collect(&self, model: &str, v: &Value, class: crate::sched::Class) -> Option<(StatusCode, Bytes)> {
        let ticket = proxy::admit(&self.app, model, self.user, class).await?;
        let res = proxy::forward(&self.app, self.request(v)?, Some(ticket)).await;
        let status = res.status();
        Some((status, res.into_body().collect().await.ok()?.to_bytes()))
    }

    async fn text(&self, model: &str, v: &Value, class: crate::sched::Class) -> Option<String> {
        let (status, raw) = self.collect(model, v, class).await?;
        let v: Value = serde_json::from_slice(&raw).ok()?;
        let t = v.pointer("/choices/0/message/content")?.as_str()?.trim().to_string();
        (status.is_success() && !t.is_empty()).then_some(t)
    }

    /// Without a usable answer a task counts as normal: that disturbs nobody.
    async fn is_hard(&self) -> bool {
        let v = json!({"model": self.cfg.builder, "messages": [{"role": "system", "content": SORT}, {"role": "user", "content": shortened(last_user(&self.body).replace("#check", "").trim(), SORT_CHARS)}], "max_tokens": SORT_TOKENS, "temperature": 0, "chat_template_kwargs": {"enable_thinking": false}}); // leak-check: ok
        self.text(&self.cfg.builder, &v, self.class).await.is_some_and(|t| hard_level(&t))
    }

    async fn plan(&self) -> Option<Arc<str>> {
        let v = json!({"model": self.cfg.planner, "messages": [{"role": "system", "content": PLANNER}, {"role": "user", "content": transcript(&self.body)}], "max_tokens": PLAN_THINKS + PLAN_WRITES, "temperature": 0.3, "reasoning_budget_tokens": PLAN_THINKS}); // leak-check: ok
        let class = class::class_of(&self.app.s.rules, IpAddr::from([0, 0, 0, 0]), &self.cfg.planner, None);
        let Ok(Some(ticket)) = tokio::time::timeout(self.cfg.turn, proxy::admit(&self.app, &self.cfg.planner, self.user, class)).await else {
            eprintln!("coding: no turn for the planner");
            return None;
        };
        let begun = Instant::now();
        let work = async {
            let res = proxy::forward(&self.app, self.request(&v)?, Some(ticket)).await;
            let ok = res.status().is_success();
            let a: Value = serde_json::from_slice(&res.into_body().collect().await.ok()?.to_bytes()).ok()?;
            let t = a.pointer("/choices/0/message/content")?.as_str()?.trim().to_string();
            (ok && !t.is_empty()).then(|| Arc::from(t))
        };
        let plan = tokio::time::timeout(self.cfg.plan, work).await.ok().flatten();
        eprintln!("coding: plan {} after {} s", if plan.is_some() { "written" } else { "failed" }, begun.elapsed().as_secs());
        plan
    }

    /// The plan when it may be made and is; the note for the user.
    async fn planned(&self) -> (Way, &'static str) {
        if !self.app.quiet(self.user, self.cfg.quiet_s) {
            eprintln!("coding: hard, alone (others active)");
            return (Way::Alone { hard: true }, "Hard task, but somebody else is using the AI: Qwen4 works alone and thinks longer");
        }
        match self.plan().await {
            Some(p) => (Way::Planned(p), "Hard task: planned by Flash-Next, built by Qwen4"),
            None => (Way::Alone { hard: true }, "Hard task, but the planner did not answer: Qwen4 works alone and thinks longer"),
        }
    }

    fn keep(&self, now: &mut Now) {
        now.task.seen = self.app.now();
        self.app.tasks.lock().unwrap_or_else(|e| e.into_inner()).put(now.key, now.task.clone(), self.cfg.keep_s);
    }

    /// May the end still be held back for a check?
    fn watches(&self, now: &Now) -> bool {
        let wanted = now.task.way != Way::Alone { hard: false } || messages(&self.body).iter().rfind(|m| by_person(m)).is_some_and(|m| wants_check(&text_of(&m["content"])));
        wanted && now.task.checks < self.cfg.rounds && self.body.get("tools").and_then(Value::as_array).is_some_and(|t| !t.is_empty()) && changed(&self.body)
    }

    async fn build(&self, now: &mut Now) -> Option<Response<Body>> {
        let (body, way) = match &now.task.check {
            Some(c) => (checked(&self.body, c), Way::Alone { hard: true }),
            None => (self.body.clone(), now.task.way.clone()),
        };
        let before = now.task.cut;
        let v = request_for(&fitted(&body, &mut now.task.cut), &way, &self.cfg.builder);
        if now.task.cut != before {
            eprintln!("coding: long conversation, old results left out");
            self.keep(now);
        }
        let ticket = proxy::admit(&self.app, &self.cfg.builder, self.user, self.class).await?;
        Some(proxy::forward(&self.app, self.request(&v)?, Some(ticket)).await)
    }

    /// Starts a check instead of passing the end on; None when the model server fails, then the end counts.
    async fn check(&self, now: &mut Now, report: &str) -> Option<Response<Body>> {
        eprintln!("coding: done, checking");
        now.task.checks += 1;
        now.task.cut = 0;
        now.task.check = Some(Arc::new(Check { told: assignment(&self.body, report), from: messages(&self.body).len() }));
        self.keep(now);
        self.build(now).await.filter(|r| r.status().is_success())
    }

    /// Picks the way, plans when it is time, asks the builder. The note is said once per decision.
    async fn run(&self) -> (Option<&'static str>, Option<Out>, Now) {
        let starts = starts(&self.body, |t| self.app.hash(t));
        let new = asked(&self.body);
        // the first message of what is asked now names the task
        let last = starts.len().checked_sub(new.iter().filter(|m| is_role(m, "user")).count().max(1)).and_then(|i| starts.get(i)).copied().unwrap_or(0);
        let known = self.app.tasks.lock().unwrap_or_else(|e| e.into_inner()).find(&starts);
        let wish = tag(&last_user(&self.body)).filter(|_| known.as_ref().is_none_or(|(_, t)| t.tagged != last));
        let mut note = None;
        let mut now = match known {
            Some((key, mut task)) if wish.is_none() => {
                // the person goes on: the whole conversation counts again, and its end is checked anew
                if key != last && new.iter().any(by_person) {
                    (task.checks, task.check, task.cut) = (0, None, 0);
                }
                Now { key, task }
            }
            _ => {
                let hard = match wish {
                    Some(h) => h,
                    None => self.is_hard().await,
                };
                let (way, n) = match (hard, has_tools(&self.body)) {
                    (false, _) => (Way::Alone { hard: false }, "Normal task: Qwen4"),
                    (true, true) if self.app.quiet(self.user, self.cfg.quiet_s) => (Way::Reading, "Hard task: Qwen4 reads the code first, then Flash-Next writes the plan"),
                    (true, _) => self.planned().await,
                };
                eprintln!("coding: new task, {}", if hard { "hard" } else { "normal" });
                note = Some(n);
                Now { key: last, task: Task { way, checks: 0, check: None, cut: 0, tagged: if wish.is_some() { last } else { 0 }, seen: 0.0 } }
            }
        };
        self.keep(&mut now);
        if now.task.way == Way::Reading {
            let steps = messages(&self.body).iter().filter(|m| is_role(m, "assistant")).count();
            if steps < READ_STEPS {
                let Some((status, raw)) = self.collect(&self.cfg.builder, &request_for(&self.body, &now.task.way, &self.cfg.builder), self.class).await else { return (note, None, now) };
                if !status.is_success() || !wants_change(&raw) {
                    return (note, Some(Out::Whole(status, raw)), now);
                }
            }
            let (way, n) = self.planned().await;
            (now.task.way, note) = (way, Some(n));
            self.keep(&mut now);
        }
        let res = self.build(&mut now).await;
        (note, res.map(Out::Live), now)
    }
}

fn note_line(note: &str) -> String {
    format!("> 🧭 {note}\n\n")
}

fn event(v: &Value) -> Bytes {
    Bytes::from(format!("data: {v}\n\n"))
}

type Failure = Box<dyn std::error::Error + Send + Sync>;

struct Events(mpsc::Receiver<Bytes>);

impl hyper::body::Body for Events {
    type Data = Bytes;
    type Error = Failure;
    fn poll_frame(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Result<Frame<Bytes>, Failure>>> {
        self.0.poll_recv(cx).map(|o| o.map(|b| Ok(Frame::data(b))))
    }
}

fn note_event(note: &str) -> Bytes {
    event(&json!({"id": "coding-auto", "object": "chat.completion.chunk", "created": 0, "model": MODEL, "choices": [{"index": 0, "delta": {"role": "assistant", "content": note_line(note)}, "finish_reason": null}]}))
}

/// Signs of life while something takes long; None when the client has hung up.
async fn beating<T>(tx: &mpsc::Sender<Bytes>, work: impl Future<Output = T>) -> Option<T> {
    tokio::pin!(work);
    let mut beat = tokio::time::interval(BEAT);
    loop {
        tokio::select! {
            r = &mut work => return Some(r),
            _ = beat.tick() => tx.send(Bytes::from_static(b": working\n\n")).await.ok()?,
            _ = tx.closed() => return None,
        }
    }
}

/// The answer as events: a sign of life while planning, the way taken, then the builder's own events. Ends as soon as the client hangs up, which frees every place in the queue.
async fn stream(job: Job, tx: mpsc::Sender<Bytes>) {
    let _ = send(&job, &tx).await;
}

async fn send(job: &Job, tx: &mpsc::Sender<Bytes>) -> Option<()> {
    let (note, out, mut now) = beating(tx, job.run()).await?;
    if let Some(n) = note {
        tx.send(note_event(n)).await.ok()?;
    }
    let failed = |raw: &[u8]| {
        let v = serde_json::from_slice::<Value>(raw).ok().filter(|v| v.get("error").is_some());
        event(&v.unwrap_or_else(|| json!({"error": {"code": 502, "message": "coding-auto: the model server is not answering", "type": "llama_queue"}})))
    };
    let mut res = match out {
        None => return tx.send(failed(b"")).await.ok(),
        Some(Out::Whole(status, raw)) => return tx.send(if status.is_success() { raw } else { failed(&raw) }).await.ok(),
        Some(Out::Live(res)) => res,
    };
    if !res.status().is_success() {
        let raw = res.into_body().collect().await.map(|c| c.to_bytes()).unwrap_or_default();
        return tx.send(failed(&raw)).await.ok();
    }
    loop {
        let mut watch = job.watches(&now).then(Watch::default);
        let mut body = res.into_body();
        loop {
            let frame = match watch {
                Some(_) => beating(tx, body.frame()).await?,
                None => tokio::select! {
                    f = body.frame() => f,
                    _ = tx.closed() => return None,
                },
            };
            let Some(Ok(frame)) = frame else { break };
            let Ok(data) = frame.into_data() else { continue };
            match &mut watch {
                Some(w) => {
                    for e in w.feed(&data) {
                        tx.send(e).await.ok()?;
                    }
                }
                None => tx.send(data).await.ok()?,
            }
        }
        let w = watch?;
        if let Some(report) = w.over() {
            tx.send(note_event(CHECK_NOTE)).await.ok()?;
            if let Some(r) = beating(tx, job.check(&mut now, report)).await? {
                res = r;
                continue;
            }
        }
        // the end tool next to others is dropped: the client first does the others
        for e in w.kept.iter().filter(|e| !w.others || w.end.is_none() || !String::from_utf8_lossy(e).contains("\"tool_calls\":[")) {
            tx.send(e.clone()).await.ok()?;
        }
        return Some(());
    }
}

fn with_note(raw: Bytes, note: Option<&str>) -> Bytes {
    let (Some(n), Ok(mut v)) = (note, serde_json::from_slice::<Value>(&raw)) else { return raw };
    let Some(c) = v.pointer_mut("/choices/0/message/content") else { return raw };
    *c = json!(note_line(n) + c.as_str().unwrap_or_default());
    Bytes::from(v.to_string())
}

/// POST /v1/chat/completions with the model `coding-auto`; the key is checked already.
pub(crate) async fn answer(app: &Arc<App>, cfg: &Config, peer: IpAddr, parts: Parts, body: Value) -> Response<Body> {
    let class = class::class_of(&app.s.rules, peer, &cfg.builder, header(&parts.headers, "x-queue-class"));
    let user = app.hash(&class::user_key(&app.s.rules, peer, &Ids::of(&parts.headers)));
    let live = body.get("stream").and_then(Value::as_bool) == Some(true);
    // the texts sent on have other lengths than the client's
    let mut parts = parts;
    parts.headers.remove("content-length");
    let job = Job { app: app.clone(), cfg: cfg.clone(), parts, body, user, class };
    if live {
        let (tx, rx) = mpsc::channel(16);
        tokio::spawn(stream(job, tx));
        let mut r = Response::new(Events(rx).boxed());
        r.headers_mut().insert("content-type", HeaderValue::from_static("text/event-stream"));
        r.headers_mut().insert("cache-control", HeaderValue::from_static("no-store"));
        return r;
    }
    let (mut note, out, mut now) = job.run().await;
    let (status, mut raw) = match out {
        None => return error(StatusCode::BAD_GATEWAY, "coding-auto: the model server is not answering"),
        Some(Out::Whole(status, raw)) => (status, raw),
        Some(Out::Live(res)) => (res.status(), res.into_body().collect().await.map(|c| c.to_bytes()).unwrap_or_default()),
    };
    while status.is_success() && job.watches(&now) {
        let mut w = Watch::default();
        w.look(serde_json::from_slice::<Value>(&raw).unwrap_or_default().pointer("/choices/0/message").unwrap_or(&Value::Null));
        let Some(report) = w.over() else { break };
        let Some(r) = job.check(&mut now, report).await else { break };
        let Ok(c) = r.into_body().collect().await else { break };
        (raw, note) = (c.to_bytes(), Some(CHECK_NOTE));
    }
    full(status, "application/json", if status.is_success() { with_note(raw, note) } else { raw })
}

/// The model list with `coding-auto` in it.
pub(crate) async fn listed(res: Response<Body>) -> Response<Body> {
    let status = res.status();
    let Ok(raw) = res.into_body().collect().await.map(|c| c.to_bytes()) else { return error(StatusCode::BAD_GATEWAY, "llama-queue: the model server is not answering") };
    let Ok(mut v) = serde_json::from_slice::<Value>(&raw) else { return full(status, "application/json", raw) };
    if let Some(d) = v.get_mut("data").and_then(Value::as_array_mut) {
        d.push(json!({"id": MODEL, "object": "model", "created": 0, "owned_by": "llama-queue"}));
    }
    full(status, "application/json", v.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_are_words_a_person_wrote() {
        assert_eq!(tag("do it #hard"), Some(true));
        assert_eq!(tag("<task>\ndo it #normal.\n</task>\n<environment_details>#hard</environment_details>"), Some(false));
        assert_eq!(tag("#hard</task>"), Some(true));
        assert_eq!(tag("the css class #hardware and a#hard"), None);
        assert_eq!(tag(&format!("{} #hard", "x ".repeat(4000))), None);
        assert!(wants_check("fix it, #check.") && wants_check("#check</task>") && !wants_check("a #checkbox") && !wants_check("check it"));
        assert_eq!(tag("#normal #check"), Some(false));
    }

    #[test]
    fn only_the_level_counts() {
        assert!(hard_level(r#"{"parts": "x", "level": "hard"}"#));
        assert!(!hard_level(r#"{"parts": "hard disk path", "level": "normal"}"#) && !hard_level("hard") && !hard_level(""));
    }

    #[test]
    fn requests_of_one_task_share_their_beginning() {
        let h = |t: &str| t.bytes().fold(7u64, |a, b| a.wrapping_mul(31).wrapping_add(b as u64));
        let a = starts(&json!({"messages": [{"role": "system", "content": "10:01"}, {"role": "user", "content": "task"}]}), h);
        let b = starts(&json!({"messages": [{"role": "system", "content": "10:02"}, {"role": "user", "content": [{"type": "text", "text": "task"}]}, {"role": "assistant", "content": "x"}, {"role": "user", "content": "more"}]}), h);
        let c = starts(&json!({"messages": [{"role": "user", "content": "example"}, {"role": "user", "content": "task"}]}), h);
        assert_eq!((a.len(), b.len(), a[0] == b[0], c.contains(&a[0])), (1, 2, true, false));
    }

    #[test]
    fn only_changes_of_files_start_the_plan() {
        for t in ["write_to_file", "replace_in_file", "edit", "Write", "apply_patch", "create_new_file", "edit_existing_file"] {
            assert!(writes(t), "{t}");
        }
        for t in ["read_file", "list_files", "todowrite", "search_files", "bash", "attempt_completion"] {
            assert!(!writes(t), "{t}");
        }
        assert!(wants_change(br#"data: {"choices":[{"delta":{"content":"ok "}}]}

data: {"choices":[{"delta":{"content":"<write_to_"}}]}

data: {"choices":[{"delta":{"content":"file>"}}]}

data: [DONE]"#));
        assert!(!wants_change(br#"{"choices":[{"message":{"content":"I would write a file"}}]}"#));
    }

    #[test]
    fn an_end_beside_other_work_is_no_end() {
        let e = |v: Value| format!("data: {v}\n\n").into_bytes();
        let call = |i: u64, n: &str, a: &str| e(json!({"choices": [{"delta": {"tool_calls": [{"index": i, "function": {"name": n, "arguments": a}}]}, "finish_reason": null}]}));
        let mut w = Watch::default();
        assert_eq!(w.feed(&call(0, "editor", "{}")).len(), 1);
        assert_eq!(w.feed(&call(1, "submit_and_exit", "x")).len(), 0);
        assert!(w.over().is_none());
        // events cut anywhere, arguments in pieces without a name
        let mut w = Watch::default();
        let all = [call(0, "submit_and_exit", ""), e(json!({"choices": [{"delta": {"tool_calls": [{"index": 0, "function": {"arguments": "all g"}}]}}]})), e(json!({"choices": [{"delta": {"tool_calls": [{"index": 0, "function": {"arguments": "ood"}}]}}]})), e(json!({"choices": [{"delta": {}, "finish_reason": "tool_calls"}]})), b"data: [DONE]\n\n".to_vec()].concat();
        assert!(all.chunks(7).flat_map(|c| w.feed(c)).next().is_none());
        assert_eq!((w.over(), w.kept.len()), (Some("all good"), 5));
        let mut w = Watch::default();
        w.look(&json!({"content": "Which database do you use?"}));
        assert!(w.over().is_none());
    }

    #[test]
    fn a_long_conversation_loses_its_oldest_results_in_big_steps() {
        let step = |i: usize| [json!({"role": "assistant", "content": format!("thought {i}"), "tool_calls": [{"id": "1", "type": "function", "function": {"name": "editor", "arguments": json!({"new_text": "z".repeat(9_000)}).to_string()}}]}), json!({"role": "tool", "tool_call_id": "1", "content": format!("result {i} {}", "y".repeat(9_000))})];
        let talk = |n: usize| {
            let mut all = vec![json!({"role": "system", "content": "SYS"}), json!({"role": "user", "content": "THE TASK"})];
            all.extend((0..n).flat_map(step));
            json!({"messages": all})
        };
        let (mut cut, mut moved, mut before) = (0, 0, 0);
        assert_eq!(fitted(&talk(4), &mut cut), talk(4), "short ones stay as they are");
        for n in 5..60 {
            let v = fitted(&talk(n), &mut cut);
            let m = v["messages"].to_string();
            assert!(tokens(&v) <= MEMORY, "{n}: {}", tokens(&v));
            assert!(m.contains("THE TASK") && m.contains("thought 0") && m.contains(&format!("result {} y", n - 1)) && m.contains(&format!("result {} y", n - 2)));
            assert_eq!(messages(&v).len(), 2 + 2 * n, "every call keeps its answer");
            assert!(messages(&v).iter().flat_map(|m| m["tool_calls"].as_array().into_iter().flatten()).all(|t| serde_json::from_str::<Value>(t["function"]["arguments"].as_str().unwrap()).is_ok()));
            moved += usize::from(cut != before);
            before = cut;
        }
        assert!((1..=22).contains(&moved), "the model's prompt cache survives most steps: {moved}");
    }

    #[test]
    fn old_thoughts_go_too_so_that_shortening_stays_rare() {
        let step = |i: usize| [json!({"role": "assistant", "content": "", "reasoning_content": format!("idea {i} {}", "x".repeat(2_400)), "tool_calls": [{"id": "1", "type": "function", "function": {"name": "run_commands", "arguments": "{}"}}]}), json!({"role": "tool", "tool_call_id": "1", "content": format!("result {i} {}", "y".repeat(3_000))})];
        let (mut cut, mut moved) = (0, 0);
        for n in 1..=90 {
            let mut all = vec![json!({"role": "user", "content": "THE TASK"})];
            all.extend((0..n).flat_map(step));
            let before = cut;
            let v = fitted(&json!({"messages": all}), &mut cut);
            assert!(tokens(&v) <= MEMORY && v["messages"].to_string().contains(&format!("idea {} x", n - 1)));
            moved += usize::from(cut != before);
        }
        assert!((1..=7).contains(&moved), "{moved}");
    }

    #[test]
    fn a_change_counts_since_the_person_last_wrote() {
        let edit = json!({"role": "assistant", "tool_calls": [{"function": {"name": "editor"}}]});
        let user = |t: &str| json!({"role": "user", "content": t});
        assert!(changed(&json!({"messages": [user("a"), edit, user("[SYSTEM] call a tool")]})));
        assert!(!changed(&json!({"messages": [user("a"), edit, user("thanks, what is a mutex")]})));
    }

    #[test]
    fn the_planner_gets_the_task_and_the_latest() {
        let big = "y".repeat(PLAN_CHARS);
        let t = transcript(&json!({"messages": [{"role": "system", "content": "SYS"}, {"role": "user", "content": "THE TASK"}, {"role": "tool", "content": big}, {"role": "assistant", "content": null, "tool_calls": [{"function": {"name": "read_file", "arguments": "a.rs"}}]}, {"role": "tool", "content": "LATEST"}]}));
        assert!(t.contains("THE TASK") && t.contains("[calls read_file a.rs]") && t.contains("LATEST") && t.contains("left out") && !t.contains("SYS"));
        assert!(t.find("THE TASK") < t.find("LATEST") && t.chars().count() < PLAN_CHARS + 200);
    }

    #[test]
    fn the_clients_own_thinking_settings_win() {
        let body = json!({"model": MODEL, "reasoning_budget_tokens": 5, "messages": [{"role": "user", "content": "x"}]});
        let v = request_for(&body, &Way::Planned("P".into()), "b");
        assert_eq!((v["reasoning_budget_tokens"].as_u64(), v.get("chat_template_kwargs")), (Some(5), None));
        assert_eq!((v["model"].as_str(), v["messages"][0]["role"].as_str()), (Some("b"), Some("system")));
        assert_eq!(v["max_tokens"], ANSWER_TOKENS, "a client without a limit gets one: an answer in a loop would run for hours");
        for own in ["max_tokens", "max_completion_tokens"] {
            let mut body = body.clone();
            body[own] = json!(7);
            let v = request_for(&body, &Way::Reading, "b");
            assert!(v[own] == 7 && (own == "max_tokens" || v.get("max_tokens").is_none()));
        }
    }

    #[test]
    fn old_tasks_are_forgotten() {
        let t = |seen| Task { way: Way::Reading, checks: 0, check: None, cut: 0, tagged: 0, seen };
        let mut all = Tasks::default();
        all.put(1, t(0.0), 100.0);
        all.put(2, t(50.0), 100.0);
        assert_eq!(all.find(&[1, 2]).map(|x| x.0), Some(2));
        all.put(3, t(120.0), 100.0);
        assert!(all.find(&[1]).is_none() && all.find(&[2]).is_some());
        (10..10 + 2 * MAX_TASKS as u64).for_each(|k| all.put(k, t(121.0), 100.0));
        assert!(all.0.len() <= MAX_TASKS);
    }
}
