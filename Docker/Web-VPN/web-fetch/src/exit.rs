use std::net::IpAddr;

#[derive(Debug, PartialEq)]
pub enum ExitRefusal {
    ExitUnknown,
    HomeUnknown,
    ExitIsHome,
    NotVpnProvider,
}

#[derive(Debug, Default, PartialEq)]
pub struct PublicIp {
    pub ip: Option<String>,
    pub organization: Option<String>,
}

/// gluetun's `/v1/publicip/ip` answer (looked up by gluetun through the tunnel).
pub fn parse_public_ip(body: &[u8]) -> PublicIp {
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(body) else { return PublicIp::default() };
    let field = |k: &str| v.get(k).and_then(|x| x.as_str()).map(str::trim).filter(|x| !x.is_empty()).map(String::from);
    PublicIp { ip: field("public_ip"), organization: field("organization") }
}

/// `VPN_EXIT_ORGS` (private, `.env`): comma-separated organisations of the VPN provider; empty or missing = every exit refused.
pub fn allowed_orgs(list: &str) -> Vec<String> {
    list.split(',').map(str::trim).filter(|o| !o.is_empty()).map(String::from).collect()
}

fn ip(raw: &str) -> Option<IpAddr> {
    let ip: IpAddr = raw.trim().parse().ok()?;
    Some(match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(ip, IpAddr::V4),
        v4 => v4,
    })
}

// gluetun's lookup service sometimes prefixes the organisation with its ASN ("AS64500 Example VPN AG")
fn strip_asn(org: &str) -> &str {
    match org.split_once(' ') {
        Some((first, rest)) if first.len() > 2 && first[..2].eq_ignore_ascii_case("AS") && first[2..].bytes().all(|b| b.is_ascii_digit()) => rest.trim(),
        _ => org.trim(),
    }
}

/// Web traffic only while the exit is known, belongs to the VPN provider and differs from the known home address; anything else refuses.
pub fn verdict(exit: &PublicIp, home: Option<&str>, orgs: &[String]) -> Result<(), ExitRefusal> {
    let exit_ip = exit.ip.as_deref().and_then(ip).ok_or(ExitRefusal::ExitUnknown)?;
    let home_ip = home.and_then(ip).ok_or(ExitRefusal::HomeUnknown)?;
    if exit_ip == home_ip {
        return Err(ExitRefusal::ExitIsHome);
    }
    let org = strip_asn(exit.organization.as_deref().unwrap_or(""));
    if !orgs.iter().any(|o| o.eq_ignore_ascii_case(org)) {
        return Err(ExitRefusal::NotVpnProvider);
    }
    Ok(())
}

#[derive(Debug, PartialEq)]
pub enum WatchAction {
    Stop(Vec<String>),
    Start(Vec<String>),
}

/// Host watch: a failed check stops every running dependent; a passing one starts again only those the watch stopped.
pub fn watch_plan(ok: bool, running: &[(String, bool)], stopped_by_watch: &[String]) -> Option<WatchAction> {
    let names: Vec<String> = if ok {
        running.iter().filter(|(n, up)| !up && stopped_by_watch.contains(n)).map(|(n, _)| n.clone()).collect()
    } else {
        running.iter().filter(|(_, up)| *up).map(|(n, _)| n.clone()).collect()
    };
    match (names.is_empty(), ok) {
        (true, _) => None,
        (false, true) => Some(WatchAction::Start(names)),
        (false, false) => Some(WatchAction::Stop(names)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: &str = "203.0.113.7";

    fn exit(ip: &str, org: &str) -> PublicIp {
        PublicIp { ip: Some(ip.into()), organization: Some(org.into()) }
    }

    const ORGS: &str = "Example VPN AG";

    fn orgs() -> Vec<String> {
        allowed_orgs(ORGS)
    }

    #[test]
    fn gluetun_answer_is_read() {
        let body = br#"{"public_ip":"198.51.100.9","region":"Example Region","country":"Example Country","organization":"Example VPN AG"}"#;
        assert_eq!(parse_public_ip(body), exit("198.51.100.9", "Example VPN AG"));
        assert_eq!(parse_public_ip(b"{}"), PublicIp::default());
        assert_eq!(parse_public_ip(b"404 page not found"), PublicIp::default());
        assert_eq!(parse_public_ip(br#"{"public_ip":"","organization":""}"#), PublicIp::default());
    }

    #[test]
    fn org_list_is_trimmed_and_skips_empty_entries() {
        assert_eq!(allowed_orgs(" Example VPN AG , Other VPN Ltd,,"), vec!["Example VPN AG".to_string(), "Other VPN Ltd".to_string()]);
        assert!(allowed_orgs("").is_empty());
        assert!(allowed_orgs(" , ").is_empty());
    }

    #[test]
    fn no_allowed_org_refuses_every_exit() {
        assert_eq!(verdict(&exit("198.51.100.9", "Example VPN AG"), Some(HOME), &allowed_orgs("")), Err(ExitRefusal::NotVpnProvider));
    }

    #[test]
    fn vpn_exit_other_than_home_passes() {
        assert_eq!(verdict(&exit("198.51.100.9", "Example VPN AG"), Some(HOME), &orgs()), Ok(()));
        assert_eq!(verdict(&exit("198.51.100.9", "example vpn ag"), Some(HOME), &orgs()), Ok(()));
    }

    #[test]
    fn exit_equal_to_home_is_refused() {
        assert_eq!(verdict(&exit(HOME, "Example VPN AG"), Some(HOME), &orgs()), Err(ExitRefusal::ExitIsHome));
        assert_eq!(verdict(&exit("::ffff:203.0.113.7", "Example VPN AG"), Some(HOME), &orgs()), Err(ExitRefusal::ExitIsHome));
    }

    #[test]
    fn org_with_an_asn_prefix_is_the_same_provider() {
        assert_eq!(verdict(&exit("198.51.100.9", "AS64500 Example VPN AG"), Some(HOME), &orgs()), Ok(()));
        assert_eq!(verdict(&exit("198.51.100.200", "AS64501 Example Telecom AG"), Some(HOME), &orgs()), Err(ExitRefusal::NotVpnProvider));
        assert_eq!(verdict(&exit("198.51.100.200", "AS64500 Not Example VPN AG"), Some(HOME), &orgs()), Err(ExitRefusal::NotVpnProvider));
        assert_eq!(verdict(&exit("198.51.100.200", "ASX Example VPN AG"), Some(HOME), &orgs()), Err(ExitRefusal::NotVpnProvider));
    }

    #[test]
    fn exit_outside_the_vpn_provider_is_refused() {
        assert_eq!(verdict(&exit("198.51.100.200", "Example Telecom AG"), Some(HOME), &orgs()), Err(ExitRefusal::NotVpnProvider));
        assert_eq!(verdict(&exit("198.51.100.200", "Not Example VPN AG"), Some(HOME), &orgs()), Err(ExitRefusal::NotVpnProvider));
        assert_eq!(verdict(&PublicIp { ip: Some("198.51.100.9".into()), organization: None }, Some(HOME), &orgs()), Err(ExitRefusal::NotVpnProvider));
        assert_eq!(verdict(&exit("198.51.100.9", "Example VPN AG"), Some(HOME), &[]), Err(ExitRefusal::NotVpnProvider));
    }

    #[test]
    fn unknown_exit_is_refused() {
        assert_eq!(verdict(&PublicIp::default(), Some(HOME), &orgs()), Err(ExitRefusal::ExitUnknown));
        assert_eq!(verdict(&exit("not-an-ip", "Example VPN AG"), Some(HOME), &orgs()), Err(ExitRefusal::ExitUnknown));
    }

    #[test]
    fn unknown_home_is_refused() {
        assert_eq!(verdict(&exit("198.51.100.9", "Example VPN AG"), None, &orgs()), Err(ExitRefusal::HomeUnknown));
        assert_eq!(verdict(&exit("198.51.100.9", "Example VPN AG"), Some("garbage"), &orgs()), Err(ExitRefusal::HomeUnknown));
    }

    fn names(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn failed_check_stops_running_dependents() {
        let running = vec![("searxng".to_string(), true), ("fetch".to_string(), true), ("yacy".to_string(), false)];
        assert_eq!(watch_plan(false, &running, &[]), Some(WatchAction::Stop(names(&["searxng", "fetch"]))));
        let none_running = vec![("searxng".to_string(), false)];
        assert_eq!(watch_plan(false, &none_running, &names(&["searxng"])), None);
    }

    #[test]
    fn passing_check_starts_only_what_the_watch_stopped() {
        let running = vec![("searxng".to_string(), false), ("fetch".to_string(), false), ("yacy".to_string(), false)];
        assert_eq!(watch_plan(true, &running, &names(&["searxng", "fetch"])), Some(WatchAction::Start(names(&["searxng", "fetch"]))));
        assert_eq!(watch_plan(true, &running, &[]), None);
    }
}
