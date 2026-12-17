//! Who sent a request and how urgent it is. Identities leave this module only as text the caller hashes at once; nothing here is logged.

use crate::sched::Class;
use hyper::HeaderMap;
use std::net::IpAddr;

pub struct Rules {
    /// Open WebUI: the only peer whose forwarded user email is trusted.
    pub webui: IpAddr,
    /// Peers whose requests are chats by default (Open WebUI, the TLS proxy = coding API); every other peer is background.
    pub interactive_peers: Vec<IpAddr>,
    /// Models that are always background (planner and evaluation models).
    pub background_models: Vec<String>,
    /// The TLS proxy (coding API): its clients are their bearer key plus the client certificate's CN, never a header they send.
    pub api_proxy: IpAddr,
    /// The host (its bridge gateways): scripts there may set `X-Queue-User` and raise `X-Queue-Class` to interactive.
    pub trusted: Vec<IpAddr>,
}

#[derive(Default)]
pub struct Ids<'a> {
    /// X-OpenWebUI-User-Email
    pub email: Option<&'a str>,
    /// X-Queue-User
    pub queue_user: Option<&'a str>,
    /// X-Forwarded-For
    pub forwarded_for: Option<&'a str>,
    /// The bearer key
    pub key: Option<&'a str>,
    /// X-Queue-Client: the client certificate's CN, set by the TLS proxy
    pub client_cn: Option<&'a str>,
}

impl<'a> Ids<'a> {
    pub fn of(h: &'a HeaderMap) -> Ids<'a> {
        let get = |n: &str| h.get(n).and_then(|v| v.to_str().ok());
        Ids {
            email: get("x-openwebui-user-email"),
            queue_user: get("x-queue-user"),
            forwarded_for: get("x-forwarded-for"),
            key: get("authorization").and_then(|a| a.strip_prefix("Bearer ")).map(str::trim),
            client_cn: get("x-queue-client"),
        }
    }
}

/// `X-Queue-Class: background` lowers anyone's request; only the host may raise one to interactive.
pub fn class_of(r: &Rules, peer: IpAddr, instance: &str, header: Option<&str>) -> Class {
    match header.map(|h| h.trim().to_ascii_lowercase()).as_deref() {
        Some("interactive") if r.trusted.contains(&peer) => return Class::Interactive,
        Some("background") => return Class::Background,
        _ => {}
    }
    if r.background_models.iter().any(|m| m == instance) || !r.interactive_peers.contains(&peer) {
        Class::Background
    } else {
        Class::Interactive
    }
}

pub fn viewer_key(email: &str) -> String {
    format!("email:{}", email.trim().to_lowercase())
}

pub fn user_key(r: &Rules, peer: IpAddr, ids: &Ids) -> String {
    let given = |v: Option<&str>| v.map(str::trim).filter(|v| !v.is_empty()).map(str::to_string);
    if peer == r.webui
        && let Some(e) = given(ids.email)
    {
        return viewer_key(&e);
    }
    if peer == r.api_proxy {
        return format!("api:{}:{}", given(ids.client_cn).unwrap_or_default(), given(ids.key).unwrap_or_default());
    }
    if r.trusted.contains(&peer)
        && let Some(u) = given(ids.queue_user)
    {
        return format!("client:{u}");
    }
    format!("peer:{peer}")
}

/// Hop-by-hop headers, identity headers and our own control headers stay with the queue.
pub fn dropped_header(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.starts_with("x-openwebui-")
        || n.starts_with("x-queue-")
        || n.starts_with("x-authentik-")
        || matches!(n.as_str(), "connection" | "keep-alive" | "proxy-connection" | "transfer-encoding" | "te" | "trailer" | "upgrade" | "host")
}
