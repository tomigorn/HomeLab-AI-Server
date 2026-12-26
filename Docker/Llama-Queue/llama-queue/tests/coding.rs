//! The model `coding-auto` against a fake llama router: sorting, one plan, busy others, planner down, streaming.

use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Request, Response};
use hyper_util::rt::TokioIo;
use llama_queue::class::Rules;
use llama_queue::coding;
use llama_queue::ini::Models;
use llama_queue::proxy::{self, App, Settings};
use llama_queue::sched::Config;
use serde_json::{Value, json};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const INI: &str = "[builder]\nparallel = 3\n[planner]\nparallel = 1\n";

struct Fake {
    /// What the sorting answers.
    level: &'static str,
    /// The planner answers 500.
    planner_down: bool,
    /// The builder's next answers want to write a file.
    writes: bool,
    /// The builder's next answers report the end with this tool ("" = in plain words).
    ends: Option<&'static str>,
    asked: Vec<Value>,
}

fn answer(v: &Value, f: &Fake) -> Value {
    if v["model"] == "planner" {
        return json!({"choices": [{"message": {"role": "assistant", "content": "1. PLAN-STEP in a.rs"}, "finish_reason": "stop"}]});
    }
    if v["max_tokens"] == coding::SORT_TOKENS {
        return json!({"choices": [{"message": {"role": "assistant", "content": format!("{{\"level\": \"{}\"}}", f.level)}}]});
    }
    if let Some(tool) = f.ends {
        let review = v["messages"].to_string().contains("Do not believe it");
        return match (review, tool) {
            (true, _) => json!({"choices": [{"message": {"role": "assistant", "content": "CHECKING", "tool_calls": [{"index": 0, "id": "9", "type": "function", "function": {"name": "run_commands", "arguments": "{}"}}]}, "finish_reason": "tool_calls"}]}),
            (false, "") => json!({"choices": [{"message": {"role": "assistant", "content": "ALL DONE."}, "finish_reason": "stop"}]}),
            (false, t) => json!({"choices": [{"message": {"role": "assistant", "content": null, "tool_calls": [{"index": 0, "id": "8", "type": "function", "function": {"name": t, "arguments": "{\"report\":\"MY REPORT\"}"}}]}, "finish_reason": "tool_calls"}]}),
        };
    }
    let planned = v["messages"].to_string().contains("PLAN-STEP");
    if f.writes && !planned && v["tools"].is_array() {
        return json!({"choices": [{"message": {"role": "assistant", "content": null, "tool_calls": [{"index": 0, "id": "1", "type": "function", "function": {"name": "replace_in_file", "arguments": "{}"}}]}}]});
    }
    json!({"choices": [{"message": {"role": "assistant", "content": "ANSWER"}, "finish_reason": "stop"}]})
}

async fn fake_llama(state: Arc<Mutex<Fake>>) -> SocketAddr {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let (s, _) = l.accept().await.unwrap();
            let state = state.clone();
            tokio::spawn(async move {
                let svc = service_fn(move |req: Request<Incoming>| {
                    let state = state.clone();
                    async move {
                        if req.method() == hyper::Method::GET {
                            return Ok::<_, std::convert::Infallible>(Response::new(Full::new(Bytes::from_static(br#"{"object":"list","data":[{"id":"builder"}]}"#))));
                        }
                        let v: Value = serde_json::from_slice(&req.into_body().collect().await.unwrap().to_bytes()).unwrap();
                        let mut f = state.lock().unwrap();
                        f.asked.push(v.clone());
                        if v["model"] == "planner" && f.planner_down {
                            let mut r = Response::new(Full::new(Bytes::from_static(b"{}")));
                            *r.status_mut() = hyper::StatusCode::INTERNAL_SERVER_ERROR;
                            return Ok(r);
                        }
                        let a = answer(&v, &f);
                        let body = if v["stream"] == true { format!("data: {}\n\n", json!({"choices": [{"index": 0, "delta": a["choices"][0]["message"], "finish_reason": null}]})) + &format!("data: {}\n\ndata: [DONE]\n\n", json!({"choices": [{"index": 0, "delta": {}, "finish_reason": a["choices"][0]["finish_reason"]}]})) } else { a.to_string() };
                        Ok(Response::new(Full::new(Bytes::from(body))))
                    }
                });
                let _ = http1::Builder::new().serve_connection(TokioIo::new(s), svc).await;
            });
        }
    });
    addr
}

async fn start(level: &'static str) -> (SocketAddr, Arc<Mutex<Fake>>) {
    let fake = Arc::new(Mutex::new(Fake { level, planner_down: false, writes: false, ends: None, asked: vec![] }));
    let up = fake_llama(fake.clone()).await;
    let s = Settings {
        upstream: format!("http://{up}"),
        keys: vec!["k".into()],
        models: Models::parse(INI),
        rules: Rules { webui: "127.0.0.9".parse().unwrap(), interactive_peers: vec!["127.0.0.1".parse().unwrap()], background_models: vec!["planner".into()], api_proxy: "127.0.0.2".parse().unwrap(), trusted: vec!["127.0.0.1".parse().unwrap()] },
        status_peers: vec![],
        cfg: Config::default(),
        max_body: 1 << 20,
        current: Some("builder".into()),
        comfy: None,
        image_rules: llama_queue::imageblock::Source::Fixed(None),
        coding: Some(coding::Config { builder: "builder".into(), planner: "planner".into(), rounds: 1, ..Default::default() }),
    };
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(proxy::serve(App::new(s), l));
    (addr, fake)
}

async fn call(addr: SocketAddr, method: &str, path: &str, user: &str, body: &str) -> String {
    let mut s = TcpStream::connect(addr).await.unwrap();
    let head = format!("{method} {path} HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer k\r\nX-Queue-User: {user}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
    s.write_all(head.as_bytes()).await.unwrap();
    let mut out = String::new();
    tokio::time::timeout(Duration::from_secs(20), s.read_to_string(&mut out)).await.unwrap().unwrap();
    out
}

async fn ask(addr: SocketAddr, body: Value) -> String {
    call(addr, "POST", "/v1/chat/completions", "me", &body.to_string()).await
}

fn task(messages: Value, tools: bool) -> Value {
    let mut v = json!({"model": "coding-auto", "messages": messages});
    if tools {
        v["tools"] = json!([{"type": "function", "function": {"name": "replace_in_file"}}]);
    }
    v
}

fn models(f: &Arc<Mutex<Fake>>) -> Vec<String> {
    f.lock().unwrap().asked.iter().map(|v| if v["max_tokens"] == coding::SORT_TOKENS { "sort".into() } else { v["model"].as_str().unwrap().to_string() }).collect()
}

#[tokio::test]
async fn a_normal_task_stays_with_the_builder() {
    let (a, f) = start("normal").await;
    let out = ask(a, task(json!([{"role": "user", "content": "fix the typo"}]), false)).await;
    assert!(out.contains("ANSWER") && out.contains("Normal task"), "{out}");
    assert_eq!(models(&f), ["sort", "builder"]);
    assert_eq!(f.lock().unwrap().asked[1]["reasoning_budget_tokens"], 8192);
    let out = ask(a, task(json!([{"role": "user", "content": "fix the typo"}, {"role": "assistant", "content": "ANSWER"}, {"role": "user", "content": "thanks, and the other"}]), false)).await;
    assert!(!out.contains("Normal task"), "said once per task: {out}");
    assert_eq!(models(&f), ["sort", "builder", "builder"], "sorted once per task");
}

#[tokio::test]
async fn a_reminder_of_the_client_behind_the_task_changes_nothing() {
    let (a, f) = start("hard").await;
    let reminder = json!({"role": "user", "content": "[SYSTEM] call a tool"});
    ask(a, task(json!([{"role": "user", "content": "THE TASK"}, reminder]), true)).await;
    assert!(f.lock().unwrap().asked[0]["messages"].to_string().contains("THE TASK"), "sorted by the task, not by the reminder");
    ask(a, task(json!([{"role": "user", "content": "THE TASK"}, {"role": "assistant", "content": "ANSWER"}, reminder]), true)).await;
    assert_eq!(models(&f), ["sort", "builder", "builder"], "the same task without the reminder in its place");
}

#[tokio::test]
async fn a_hard_task_without_tools_is_planned_at_once_and_only_once() {
    let (a, f) = start("hard").await;
    let out = ask(a, task(json!([{"role": "system", "content": "SYS"}, {"role": "user", "content": "write a scheduler"}]), false)).await;
    assert!(out.contains("ANSWER") && out.contains("Hard task"), "{out}");
    assert_eq!(models(&f), ["sort", "planner", "builder"]);
    ask(a, task(json!([{"role": "system", "content": "SYS"}, {"role": "user", "content": "write a scheduler"}, {"role": "assistant", "content": "ANSWER"}, {"role": "user", "content": "go on"}]), false)).await;
    assert_eq!(models(&f), ["sort", "planner", "builder", "builder"]);
    let g = f.lock().unwrap();
    for i in [2, 3] {
        let system = g.asked[i]["messages"][0]["content"].as_str().unwrap();
        assert!(system.starts_with("SYS") && system.contains("PLAN-STEP"), "the plan is in every later request");
    }
}

#[tokio::test]
async fn with_tools_the_code_is_read_first_and_the_first_change_starts_the_plan() {
    let (a, f) = start("hard").await;
    let first = json!([{"role": "user", "content": "add a cache"}]);
    let out = ask(a, task(first, true)).await;
    assert!(out.contains("ANSWER"));
    assert_eq!(models(&f), ["sort", "builder"], "reading: no plan yet");
    f.lock().unwrap().writes = true;
    let read = json!([{"role": "user", "content": "add a cache"}, {"role": "assistant", "content": null, "tool_calls": [{"id": "1", "type": "function", "function": {"name": "read_file", "arguments": "{\"path\":\"a.rs\"}"}}]}, {"role": "tool", "tool_call_id": "1", "content": "fn FILE_TEXT() {}"}]);
    let out = ask(a, task(read, true)).await;
    assert!(out.contains("ANSWER") && !out.contains("replace_in_file"), "the change made without a plan is not passed on: {out}");
    assert_eq!(models(&f), ["sort", "builder", "builder", "planner", "builder"]);
    let g = f.lock().unwrap();
    assert!(g.asked[3]["messages"].to_string().contains("FILE_TEXT"), "the planner sees what was read");
}

#[tokio::test]
async fn while_somebody_else_uses_the_ai_there_is_no_planner() {
    let (a, f) = start("hard").await;
    call(a, "POST", "/v1/chat/completions", "somebody", r#"{"model":"builder","messages":[]}"#).await;
    let out = ask(a, task(json!([{"role": "user", "content": "write a scheduler"}]), false)).await;
    assert!(out.contains("somebody else"), "{out}");
    assert_eq!(models(&f), ["builder", "sort", "builder"]);
}

#[tokio::test]
async fn the_user_overrules_the_choice() {
    let (a, f) = start("hard").await;
    ask(a, task(json!([{"role": "user", "content": "write a scheduler #normal"}]), false)).await;
    assert_eq!(models(&f), ["builder"]);
    ask(a, task(json!([{"role": "user", "content": "write a scheduler #normal"}, {"role": "assistant", "content": "ANSWER"}, {"role": "user", "content": "that was wrong, #hard please"}]), false)).await;
    assert_eq!(models(&f), ["builder", "planner", "builder"]);
}

#[tokio::test]
async fn without_the_planner_the_builder_goes_on_and_says_so() {
    let (a, f) = start("hard").await;
    f.lock().unwrap().planner_down = true;
    let out = ask(a, task(json!([{"role": "user", "content": "write a scheduler"}]), false)).await;
    assert!(out.contains("ANSWER") && out.contains("planner did not answer"), "{out}");
    assert_eq!(models(&f), ["sort", "planner", "builder"]);
}

#[tokio::test]
async fn streaming_says_the_way_first_and_passes_the_answer_on() {
    let (a, f) = start("hard").await;
    let mut v = task(json!([{"role": "user", "content": "add a cache"}]), true);
    v["stream"] = json!(true);
    f.lock().unwrap().writes = true;
    let out = ask(a, v).await;
    assert!(out.contains("text/event-stream"), "{out}");
    let (note, text) = (out.find("Hard task").unwrap(), out.find("ANSWER").unwrap());
    assert!(note < text && out.contains("[DONE]") && !out.contains("replace_in_file"), "{out}");
    assert_eq!(models(&f), ["sort", "builder", "planner", "builder"]);
}

/// A task in which a file was changed and which now waits for the next step.
fn changed(more: &[Value]) -> Value {
    let mut m = vec![json!({"role": "system", "content": "SYS"}), json!({"role": "user", "content": "THE TASK #check"}), json!({"role": "assistant", "content": "OLD THOUGHTS", "tool_calls": [{"id": "1", "type": "function", "function": {"name": "editor", "arguments": "{}"}}]}), json!({"role": "tool", "tool_call_id": "1", "content": "ok"})];
    m.extend_from_slice(more);
    json!(m)
}

#[tokio::test]
async fn done_is_checked_once_with_fresh_eyes() {
    for live in [false, true] {
        for tool in ["submit_and_exit", "attempt_completion", ""] {
            let (a, f) = start("normal").await;
            f.lock().unwrap().ends = Some(tool);
            let mut v = task(changed(&[]), true);
            v["stream"] = json!(live);
            let out = ask(a, v).await;
            assert!(out.contains("CHECKING") && out.contains("run_commands") && !out.contains("submit_and_exit") && !out.contains("attempt_completion"), "{live} {tool}: {out}");
            assert!(out.contains("checks the result"), "says so: {out}");
            assert_eq!(out.matches("[DONE]").count(), usize::from(live), "{out}");
            assert_eq!(out.matches("\"finish_reason\":\"").count(), 1, "one end only: {out}");
            {
                let g = f.lock().unwrap();
                let m = g.asked.last().unwrap()["messages"].to_string();
                assert!(m.contains("SYS") && m.contains("THE TASK") && m.contains(if tool.is_empty() { "ALL DONE" } else { "MY REPORT" }) && !m.contains("OLD THOUGHTS"), "{m}");
            }
            // the check goes on: its own steps are sent along, the old ones still not
            let step = [json!({"role": "assistant", "content": "CHECKING", "tool_calls": [{"id": "9", "type": "function", "function": {"name": "run_commands", "arguments": "{}"}}]}), json!({"role": "tool", "tool_call_id": "9", "content": "RESULT"})];
            ask(a, task(changed(&step), true)).await;
            {
                let g = f.lock().unwrap();
                let m = g.asked.last().unwrap()["messages"].to_string();
                assert!(m.contains("Do not believe it") && m.contains("RESULT") && !m.contains("OLD THOUGHTS"), "{m}");
            }
            // a new wish of the person: the whole conversation again
            let mut more = step.to_vec();
            more.extend([json!({"role": "assistant", "content": "finished"}), json!({"role": "user", "content": "NOW ALSO THIS"})]);
            f.lock().unwrap().ends = None;
            ask(a, task(changed(&more), true)).await;
            let g = f.lock().unwrap();
            let m = g.asked.last().unwrap()["messages"].to_string();
            assert!(m.contains("OLD THOUGHTS") && m.contains("NOW ALSO THIS") && !m.contains("Do not believe it"), "{m}");
        }
    }
}

#[tokio::test]
async fn the_second_end_is_let_through() {
    let (a, f) = start("normal").await;
    f.lock().unwrap().ends = Some("submit_and_exit");
    ask(a, task(changed(&[]), true)).await;
    let step = [json!({"role": "assistant", "content": "fine", "tool_calls": [{"id": "9", "type": "function", "function": {"name": "run_commands", "arguments": "{}"}}]}), json!({"role": "tool", "tool_call_id": "9", "content": "RESULT"})];
    // the fake answers the check with run_commands; count what reaches it instead
    let before = f.lock().unwrap().asked.len();
    ask(a, task(changed(&step), true)).await;
    assert_eq!(f.lock().unwrap().asked.len(), before + 1, "no second check");
}

#[tokio::test]
async fn unasked_only_hard_tasks_are_checked() {
    for (level, note) in [("normal", false), ("hard", true)] {
        let (a, f) = start(level).await;
        // somebody else is active: a hard task goes to the builder at once
        call(a, "POST", "/v1/chat/completions", "somebody", r#"{"model":"builder","messages":[]}"#).await;
        f.lock().unwrap().ends = Some("submit_and_exit");
        let mut v = task(changed(&[]), true);
        v["messages"][1]["content"] = json!("THE TASK");
        let out = ask(a, v).await;
        assert_eq!((out.contains("CHECKING"), out.contains("submit_and_exit")), (note, !note), "{level}: {out}");
    }
}

#[tokio::test]
async fn the_word_check_does_not_change_the_sorting() {
    let (a, f) = start("normal").await;
    ask(a, task(json!([{"role": "user", "content": "THE TASK #check"}]), true)).await;
    let g = f.lock().unwrap();
    assert_eq!(g.asked[0]["max_tokens"], coding::SORT_TOKENS);
    assert_eq!(g.asked[0]["messages"][1]["content"], "THE TASK");
}

#[tokio::test]
async fn a_later_message_can_ask_for_the_check() {
    let (a, f) = start("normal").await;
    let mut v = task(changed(&[]), true);
    v["messages"][1]["content"] = json!("THE TASK");
    ask(a, v.clone()).await;
    f.lock().unwrap().ends = Some("submit_and_exit");
    let edit = v["messages"][2].clone();
    let result = v["messages"][3].clone();
    let m = v["messages"].as_array_mut().unwrap();
    m.extend([json!({"role": "assistant", "content": "finished"}), json!({"role": "user", "content": "now the other file #check"})]);
    ask(a, v.clone()).await;
    v["messages"].as_array_mut().unwrap().extend([edit, result]);
    let out = ask(a, v).await;
    assert!(out.contains("CHECKING"), "{out}");
}

#[tokio::test]
async fn nothing_to_check_without_a_change_or_when_it_asks_back() {
    let (a, f) = start("normal").await;
    f.lock().unwrap().ends = Some("");
    let out = ask(a, task(json!([{"role": "user", "content": "what does this do #check"}]), true)).await;
    assert!(out.contains("ALL DONE") && !out.contains("CHECKING"), "{out}");
    let out = ask(a, task(json!([{"role": "user", "content": "no tools here #check"}]), false)).await;
    assert!(out.contains("ALL DONE") && !out.contains("CHECKING"), "{out}");
}

#[tokio::test]
async fn the_builder_knows_the_limit_of_the_editor() {
    let (a, f) = start("normal").await;
    let mut v = task(json!([{"role": "user", "content": "x"}]), true);
    ask(a, v.clone()).await;
    v["tools"] = json!([{"type": "function", "function": {"name": "editor"}}]);
    v["messages"][0]["content"] = json!("y");
    ask(a, v).await;
    let g = f.lock().unwrap();
    let said: Vec<bool> = g.asked.iter().filter(|r| r["max_tokens"] != coding::SORT_TOKENS).map(|r| r["messages"].to_string().contains("6000 characters")).collect();
    assert_eq!(said, [false, true]);
}

#[tokio::test]
async fn the_model_is_listed_and_needs_the_key() {
    let (a, f) = start("normal").await;
    let out = call(a, "GET", "/v1/models", "me", "").await;
    assert!(out.contains("coding-auto") && out.contains("builder"), "{out}");
    let mut s = TcpStream::connect(a).await.unwrap();
    s.write_all(b"POST /v1/chat/completions HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer no\r\nContent-Length: 23\r\nConnection: close\r\n\r\n{\"model\":\"coding-auto\"}").await.unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).await.unwrap();
    assert!(out.starts_with("HTTP/1.1 401"), "{out}");
    assert!(f.lock().unwrap().asked.is_empty());
}
