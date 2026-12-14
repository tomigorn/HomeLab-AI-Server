use std::collections::BTreeMap;

pub const MAX_RESTARTS: usize = 2;
pub const WINDOW_SECS: u64 = 600;

#[derive(Debug, Clone)]
pub struct Container {
    pub name: String,
    pub running: bool,
    pub healthy: bool,
    pub netns: Option<String>,
}

#[derive(Debug, PartialEq)]
pub enum Action {
    Restart(String),
    GiveUp(String),
}

pub type History = BTreeMap<String, Vec<u64>>;

pub fn plan(gluetun: &Container, deps: &[Container], history: &History, now: u64) -> Vec<Action> {
    let Some(ns) = gluetun.netns.as_ref().filter(|_| gluetun.running && gluetun.healthy) else { return Vec::new() };
    deps.iter()
        .filter(|d| d.running && d.netns.as_ref().is_some_and(|n| n != ns))
        .map(|d| {
            let recent = history.get(&d.name).map_or(0, |ts| ts.iter().filter(|&&t| t + WINDOW_SECS > now).count());
            if recent >= MAX_RESTARTS { Action::GiveUp(d.name.clone()) } else { Action::Restart(d.name.clone()) }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(name: &str, running: bool, healthy: bool, ns: &str) -> Container {
        Container { name: name.into(), running, healthy, netns: Some(ns.into()) }
    }

    #[test]
    fn nothing_while_gluetun_is_down_or_unhealthy() {
        let deps = [c("fetch", true, true, "net:[2]")];
        assert!(plan(&c("gluetun", false, false, "net:[1]"), &deps, &History::new(), 1000).is_empty());
        assert!(plan(&c("gluetun", true, false, "net:[1]"), &deps, &History::new(), 1000).is_empty());
    }

    #[test]
    fn container_in_old_netns_is_restarted() {
        let deps = [c("fetch", true, true, "net:[2]"), c("searxng", true, true, "net:[1]")];
        assert_eq!(plan(&c("gluetun", true, true, "net:[1]"), &deps, &History::new(), 1000), vec![Action::Restart("fetch".into())]);
    }

    #[test]
    fn stopped_containers_are_left_alone() {
        let deps = [c("fetch", false, false, "net:[2]")];
        assert!(plan(&c("gluetun", true, true, "net:[1]"), &deps, &History::new(), 1000).is_empty());
    }

    #[test]
    fn gives_up_after_two_restarts_in_ten_minutes() {
        let deps = [c("fetch", true, true, "net:[2]")];
        let g = c("gluetun", true, true, "net:[1]");
        let mut h = History::new();
        h.insert("fetch".into(), vec![500, 900]);
        assert_eq!(plan(&g, &deps, &h, 1000), vec![Action::GiveUp("fetch".into())]);
        h.insert("fetch".into(), vec![100, 900]);
        assert_eq!(plan(&g, &deps, &h, 1000), vec![Action::Restart("fetch".into())]);
    }
}
