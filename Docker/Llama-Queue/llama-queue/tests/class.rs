use llama_queue::class::*;
use llama_queue::ini::Models;
use llama_queue::sched::Class;
use std::net::IpAddr;

fn ip(s: &str) -> IpAddr {
    s.parse().unwrap()
}

fn rules() -> Rules {
    Rules {
        webui: ip("172.30.10.11"),
        interactive_peers: vec![ip("172.30.10.11"), ip("172.30.10.30")],
        background_models: vec!["qwen3.8-flash-next".into(), "laguna-s-2.1".into()],
        api_proxy: ip("172.30.10.30"),
        trusted: vec![ip("172.30.10.1")],
    }
}

const INI: &str = r#"
version = 1
[*]
n-gpu-layers = 99
parallel = 1
stop-timeout = 600

[qwen4-35b-a3b]
model = /models/a.gguf
alias = qwen4-35b-a3b-nothink
parallel = 3

[qwen4-35b-a3b-uncensored]
; comment
parallel = 3

[qwen3.8-flash-next]
ctx-size = 65536
"#;

#[test]
fn models_ini_gives_slots_and_aliases() {
    let m = Models::parse(INI);
    assert_eq!(m.instance("qwen4-35b-a3b"), Some("qwen4-35b-a3b"));
    assert_eq!(m.instance("qwen4-35b-a3b-nothink"), Some("qwen4-35b-a3b"));
    assert_eq!(m.instance("qwen3.8-flash-next"), Some("qwen3.8-flash-next"));
    assert_eq!(m.instance("nope"), None);
    assert_eq!(m.slots().get("qwen4-35b-a3b"), Some(&3));
    assert_eq!(m.slots().get("qwen4-35b-a3b-uncensored"), Some(&3));
    assert_eq!(m.slots().get("qwen3.8-flash-next"), Some(&1), "default from [*]");
    assert!(!m.slots().contains_key("*"));
}

#[test]
fn several_aliases_in_one_line() {
    let m = Models::parse("[x]\nalias = a, b\n");
    assert_eq!((m.instance("a"), m.instance("b")), (Some("x"), Some("x")));
}

#[test]
fn open_webui_and_coding_api_are_interactive() {
    let r = rules();
    assert_eq!(class_of(&r, ip("172.30.10.11"), "qwen4-35b-a3b", None), Class::Interactive);
    assert_eq!(class_of(&r, ip("172.30.10.30"), "qwen4-35b-a3b", None), Class::Interactive);
}

#[test]
fn bench_peers_host_scripts_and_planner_models_are_background() {
    let r = rules();
    for peer in ["172.30.10.2", "172.30.10.50", "172.30.10.1", "127.0.0.1"] {
        assert_eq!(class_of(&r, ip(peer), "qwen4-35b-a3b", None), Class::Background, "{peer}");
    }
    assert_eq!(class_of(&r, ip("172.30.10.30"), "qwen3.8-flash-next", None), Class::Background, "🎯 precise planner");
    assert_eq!(class_of(&r, ip("172.30.10.11"), "laguna-s-2.1", None), Class::Background);
}

#[test]
fn class_header_only_lowers_except_from_the_host() {
    let r = rules();
    assert_eq!(class_of(&r, ip("172.30.10.30"), "qwen4-35b-a3b", Some("background")), Class::Background);
    assert_eq!(class_of(&r, ip("172.30.10.11"), "qwen4-35b-a3b", Some("background")), Class::Background);
    assert_eq!(class_of(&r, ip("172.30.10.50"), "qwen4-35b-a3b", Some("Interactive")), Class::Background, "bench peer cannot climb");
    assert_eq!(class_of(&r, ip("172.30.10.30"), "qwen3.8-flash-next", Some("interactive")), Class::Background, "API client cannot climb");
    assert_eq!(class_of(&r, ip("172.30.10.50"), "qwen4-35b-a3b", Some("junk")), Class::Background);
    assert_eq!(class_of(&r, ip("172.30.10.1"), "qwen4-35b-a3b", Some("interactive")), Class::Interactive, "scripts on the host");
}

#[test]
fn open_webui_user_is_its_email_and_matches_the_viewer() {
    let r = rules();
    let k = user_key(&r, ip("172.30.10.11"), &Ids { email: Some(" Someone@Example.org "), ..Ids::default() });
    assert_eq!(k, viewer_key("someone@example.org"));
    let other = user_key(&r, ip("172.30.10.11"), &Ids { email: Some("someone@example.org"), queue_user: Some("x"), ..Ids::default() });
    assert_eq!(other, k, "X-Queue-User never replaces the email");
}

#[test]
fn email_header_only_trusted_from_open_webui() {
    let r = rules();
    for peer in ["172.30.10.30", "172.30.10.50", "172.30.10.1"] {
        let k = user_key(&r, ip(peer), &Ids { email: Some("someone@example.org"), key: Some("k1"), ..Ids::default() });
        assert_ne!(k, viewer_key("someone@example.org"), "{peer}");
    }
}

#[test]
fn api_clients_are_their_key_and_certificate_never_their_headers() {
    let r = rules();
    let api = |key, cn, user, xff| user_key(&r, ip("172.30.10.30"), &Ids { key, client_cn: cn, queue_user: user, forwarded_for: xff, ..Ids::default() });
    let a = api(Some("k1"), Some("traefik"), Some("fresh-1"), Some("192.168.1.50"));
    assert_eq!(a, api(Some("k1"), Some("traefik"), Some("fresh-2"), Some("192.168.1.51")), "a new X-Queue-User or address is still the same client");
    assert_eq!(a, api(Some("k1"), Some("traefik"), None, None));
    assert_ne!(a, api(Some("k2"), Some("traefik"), None, None), "another key");
    assert_ne!(a, api(Some("k1"), Some("waker"), None, None), "another client certificate");
}

#[test]
fn queue_user_only_from_the_host() {
    let r = rules();
    let host = |u| user_key(&r, ip("172.30.10.1"), &Ids { queue_user: u, ..Ids::default() });
    assert!(host(Some("bench-a")) != host(Some("bench-b")) && host(Some("bench-a")) != host(None));
    let bench = |u| user_key(&r, ip("172.30.10.50"), &Ids { queue_user: u, ..Ids::default() });
    assert_eq!(bench(Some("bench-a")), bench(Some("bench-b")), "other peers are their address");
    assert_ne!(bench(None), user_key(&r, ip("172.30.10.2"), &Ids::default()));
}

#[test]
fn identity_and_queue_headers_never_reach_llama() {
    for h in ["X-OpenWebUI-User-Email", "x-openwebui-chat-id", "x-openwebui-user-name", "X-Queue-Class", "x-queue-user", "connection", "keep-alive", "transfer-encoding", "upgrade", "proxy-connection", "x-authentik-email", "host"] {
        assert!(dropped_header(h), "{h}");
    }
    for h in ["authorization", "content-type", "accept", "content-length"] {
        assert!(!dropped_header(h), "{h}");
    }
}
