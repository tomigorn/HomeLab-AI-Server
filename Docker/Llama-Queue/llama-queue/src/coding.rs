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
    /// A task is forgotten after this long without a request.
    pub keep_s: f64,
}

impl Default for Config {
    fn default() -> Self {
        Config { builder: "qwen4-35b-a3b".into(), planner: "qwen3.8-flash-next".into(), quiet_s: 600.0, turn: Duration::from_secs(60), plan: Duration::from_secs(600), keep_s: 12.0 * 3600.0 }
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

#[derive(Clone, Debug)]
struct Task {
    way: Way,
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
    let head = text.split("<environment_details>").next().unwrap_or(text);
    if head.chars().count() > 6000 {
        return None;
    }
    head.split_whitespace().rev().find_map(|w| match w.trim_end_matches(['.', ',', '!', ':', ';']).trim_end_matches("</task>") {
        "#hard" => Some(true),
        "#normal" => Some(false),
        _ => None,
    })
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

/// The builder's request for this way.
fn request_for(body: &Value, way: &Way, builder: &str) -> Value {
    let mut v = body.clone();
    v["model"] = json!(builder);
    let extra = match way {
        Way::Alone { .. } => String::new(),
        Way::Reading => READ_FIRST.to_string(),
        Way::Planned(p) => format!("{FOLLOW}{p}"),
    };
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
        let v = json!({"model": self.cfg.builder, "messages": [{"role": "system", "content": SORT}, {"role": "user", "content": shortened(&last_user(&self.body), SORT_CHARS)}], "max_tokens": SORT_TOKENS, "temperature": 0, "chat_template_kwargs": {"enable_thinking": false}}); // leak-check: ok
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

    fn keep(&self, key: u64, way: &Way, tagged: u64) {
        let task = Task { way: way.clone(), tagged, seen: self.app.now() };
        self.app.tasks.lock().unwrap_or_else(|e| e.into_inner()).put(key, task, self.cfg.keep_s);
    }

    /// Picks the way, plans when it is time, asks the builder. The note is said once per decision.
    async fn run(&self) -> (Option<&'static str>, Option<Out>) {
        let starts = starts(&self.body, |t| self.app.hash(t));
        // the first message of what is asked now names the task
        let asked = asked(&self.body).iter().filter(|m| is_role(m, "user")).count().max(1);
        let last = starts.len().checked_sub(asked).and_then(|i| starts.get(i)).copied().unwrap_or(0);
        let known = self.app.tasks.lock().unwrap_or_else(|e| e.into_inner()).find(&starts);
        let wish = tag(&last_user(&self.body)).filter(|_| known.as_ref().is_none_or(|(_, t)| t.tagged != last));
        let (key, mut way, tagged, mut note) = match known {
            Some((k, t)) if wish.is_none() => (k, t.way, t.tagged, None),
            _ => {
                let hard = match wish {
                    Some(h) => h,
                    None => self.is_hard().await,
                };
                let (way, note) = match (hard, has_tools(&self.body)) {
                    (false, _) => (Way::Alone { hard: false }, "Normal task: Qwen4"),
                    (true, true) if self.app.quiet(self.user, self.cfg.quiet_s) => (Way::Reading, "Hard task: Qwen4 reads the code first, then Flash-Next writes the plan"),
                    (true, _) => self.planned().await,
                };
                eprintln!("coding: new task, {}", if hard { "hard" } else { "normal" });
                (last, way, if wish.is_some() { last } else { 0 }, Some(note))
            }
        };
        self.keep(key, &way, tagged);
        if way == Way::Reading {
            let steps = messages(&self.body).iter().filter(|m| is_role(m, "assistant")).count();
            if steps < READ_STEPS {
                let Some((status, raw)) = self.collect(&self.cfg.builder, &request_for(&self.body, &way, &self.cfg.builder), self.class).await else { return (note, None) };
                if !status.is_success() || !wants_change(&raw) {
                    return (note, Some(Out::Whole(status, raw)));
                }
            }
            let (w, n) = self.planned().await;
            (way, note) = (w, Some(n));
            self.keep(key, &way, tagged);
        }
        let Some(ticket) = proxy::admit(&self.app, &self.cfg.builder, self.user, self.class).await else { return (note, None) };
        let Some(req) = self.request(&request_for(&self.body, &way, &self.cfg.builder)) else { return (note, None) };
        (note, Some(Out::Live(proxy::forward(&self.app, req, Some(ticket)).await)))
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

/// The answer as events: a sign of life while planning, the way taken, then the builder's own events. Ends as soon as the client hangs up, which frees every place in the queue.
async fn stream(job: Job, tx: mpsc::Sender<Bytes>) {
    let (note, out) = {
        let work = job.run();
        tokio::pin!(work);
        let mut beat = tokio::time::interval(BEAT);
        loop {
            tokio::select! {
                r = &mut work => break r,
                _ = beat.tick() => {
                    if tx.send(Bytes::from_static(b": working\n\n")).await.is_err() {
                        return;
                    }
                }
                _ = tx.closed() => return,
            }
        }
    };
    if let Some(n) = note {
        let v = json!({"id": "coding-auto", "object": "chat.completion.chunk", "created": 0, "model": MODEL, "choices": [{"index": 0, "delta": {"role": "assistant", "content": note_line(n)}, "finish_reason": null}]});
        if tx.send(event(&v)).await.is_err() {
            return;
        }
    }
    let failed = |raw: &[u8]| {
        let v = serde_json::from_slice::<Value>(raw).ok().filter(|v| v.get("error").is_some());
        event(&v.unwrap_or_else(|| json!({"error": {"code": 502, "message": "coding-auto: the model server is not answering", "type": "llama_queue"}})))
    };
    match out {
        None => {
            let _ = tx.send(failed(b"")).await;
        }
        Some(Out::Whole(status, raw)) => {
            let _ = tx.send(if status.is_success() { raw } else { failed(&raw) }).await;
        }
        Some(Out::Live(res)) => {
            let status = res.status();
            let mut body = res.into_body();
            if !status.is_success() {
                let raw = body.collect().await.map(|c| c.to_bytes()).unwrap_or_default();
                let _ = tx.send(failed(&raw)).await;
                return;
            }
            loop {
                let frame = tokio::select! {
                    f = body.frame() => f,
                    _ = tx.closed() => return,
                };
                let Some(Ok(frame)) = frame else { return };
                if let Ok(data) = frame.into_data()
                    && tx.send(data).await.is_err()
                {
                    return;
                }
            }
        }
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
    let (note, out) = job.run().await;
    let (status, raw) = match out {
        None => return error(StatusCode::BAD_GATEWAY, "coding-auto: the model server is not answering"),
        Some(Out::Whole(status, raw)) => (status, raw),
        Some(Out::Live(res)) => (res.status(), res.into_body().collect().await.map(|c| c.to_bytes()).unwrap_or_default()),
    };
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
        let t = |seen| Task { way: Way::Reading, tagged: 0, seen };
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
