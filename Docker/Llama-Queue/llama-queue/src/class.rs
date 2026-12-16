//! Who sent a request and how urgent it is. Identities leave this module only as text the caller hashes at once; nothing here is logged.

use crate::sched::Class;
use std::net::IpAddr;

pub struct Rules {
    /// Open WebUI: the only peer whose forwarded user email is trusted.
    pub webui: IpAddr,
    /// Peers whose requests are chats by default (Open WebUI, the TLS proxy = coding API); every other peer is background.
    pub interactive_peers: Vec<IpAddr>,
    /// Models that are always background unless the header says otherwise (planner and evaluation models).
    pub background_models: Vec<String>,
}

#[derive(Default)]
pub struct Ids<'a> {
    /// X-OpenWebUI-User-Email
    pub email: Option<&'a str>,
    /// X-Queue-User
    pub queue_user: Option<&'a str>,
    /// X-Forwarded-For
    pub forwarded_for: Option<&'a str>,
}

pub fn class_of(r: &Rules, peer: IpAddr, instance: &str, header: Option<&str>) -> Class {
    match header.map(|h| h.trim().to_ascii_lowercase()).as_deref() {
        Some("interactive") => return Class::Interactive,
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
    if peer == r.webui
        && let Some(e) = ids.email.filter(|e| !e.trim().is_empty())
    {
        return viewer_key(e);
    }
    if let Some(u) = ids.queue_user.filter(|u| !u.trim().is_empty()) {
        return format!("client:{}", u.trim());
    }
    if let Some(ip) = ids.forwarded_for.and_then(|f| f.split(',').next()).map(str::trim).filter(|f| !f.is_empty()) {
        return format!("ip:{ip}");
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
