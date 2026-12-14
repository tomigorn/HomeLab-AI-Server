use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use url::{Host, Url};

#[derive(Debug, PartialEq)]
pub enum Reject {
    Invalid,
    Scheme,
    Credentials,
    LocalName,
    PrivateAddress,
}

const MAX_URL_LEN: usize = 2048;
const LOCAL_SUFFIXES: [&str; 7] = [".localhost", ".local", ".lan", ".home.arpa", ".homelab", ".internal", ".localdomain"];

fn v4_public(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    !(ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_multicast()
        || ip.is_documentation()
        || o[0] == 0
        || (o[0] == 100 && (o[1] & 0xc0) == 64)
        || (o[0] == 192 && o[1] == 0 && o[2] == 0)
        || (o[0] == 198 && (o[1] & 0xfe) == 18)
        || o[0] >= 240)
}

fn v6_public(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return v4_public(v4);
    }
    let s = ip.segments();
    // 6to4, Teredo and documentation sit inside 2000::/3 but carry or mean no global host
    let embedded_or_doc = s[0] == 0x2002 || (s[0] == 0x2001 && (s[1] == 0 || s[1] == 0xdb8));
    (s[0] & 0xe000) == 0x2000 && !embedded_or_doc
}

pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4_public(v4),
        IpAddr::V6(v6) => v6_public(v6),
    }
}

pub fn check_url(raw: &str) -> Result<Url, Reject> {
    if raw.len() > MAX_URL_LEN {
        return Err(Reject::Invalid);
    }
    let url = Url::parse(raw).map_err(|_| Reject::Invalid)?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(Reject::Scheme);
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(Reject::Credentials);
    }
    match url.host() {
        Some(Host::Ipv4(ip)) if !v4_public(ip) => Err(Reject::PrivateAddress),
        Some(Host::Ipv6(ip)) if !v6_public(ip) => Err(Reject::PrivateAddress),
        Some(Host::Domain(d)) => {
            let name = d.trim_end_matches('.').to_ascii_lowercase();
            if !name.contains('.') || LOCAL_SUFFIXES.iter().any(|s| name.ends_with(s)) {
                Err(Reject::LocalName)
            } else {
                Ok(url)
            }
        }
        Some(_) => Ok(url),
        None => Err(Reject::Invalid),
    }
}

pub fn public_only(addrs: Vec<SocketAddr>) -> Result<Vec<SocketAddr>, Reject> {
    if addrs.is_empty() {
        return Err(Reject::Invalid);
    }
    if addrs.iter().any(|a| !is_public(a.ip())) {
        return Err(Reject::PrivateAddress);
    }
    Ok(addrs)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v4(s: &str) -> IpAddr {
        IpAddr::V4(s.parse::<Ipv4Addr>().unwrap())
    }
    fn v6(s: &str) -> IpAddr {
        IpAddr::V6(s.parse::<Ipv6Addr>().unwrap())
    }

    #[test]
    fn public_addresses_pass() {
        for ip in [v4("1.1.1.1"), v4("185.159.157.1"), v6("2606:4700::1111")] {
            assert!(is_public(ip), "{ip}");
        }
    }

    #[test]
    fn lan_loopback_and_special_addresses_are_refused() {
        for s in [
            "127.0.0.1", "10.0.0.1", "172.16.0.1", "172.30.10.11", "192.168.1.2", "169.254.169.254", "100.64.0.1",
            "0.0.0.0", "255.255.255.255", "224.0.0.1", "192.0.2.1", "198.18.0.1", "240.0.0.1",
        ] {
            assert!(!is_public(v4(s)), "{s}");
        }
        for s in ["::1", "::", "fe80::1", "fd00::1", "ff02::1", "2001:db8::1", "::ffff:192.168.1.2", "64:ff9b::a00:1", "2002:c0a8:102::1"] {
            assert!(!is_public(v6(s)), "{s}");
        }
    }

    #[test]
    fn http_and_https_urls_pass() {
        assert_eq!(check_url("https://example.org/a?b=1").unwrap().host_str(), Some("example.org"));
        assert!(check_url("http://1.1.1.1/").is_ok());
    }

    #[test]
    fn other_schemes_are_refused() {
        for u in ["file:///etc/passwd", "ftp://example.org/", "gopher://example.org/", "javascript:alert(1)", "data:text/plain,hi"] {
            assert_eq!(check_url(u), Err(Reject::Scheme), "{u}");
        }
    }

    #[test]
    fn garbage_is_invalid() {
        assert_eq!(check_url("not a url"), Err(Reject::Invalid));
        assert_eq!(check_url(&format!("https://example.org/{}", "a".repeat(3000))), Err(Reject::Invalid));
    }

    #[test]
    fn credentials_in_url_are_refused() {
        assert_eq!(check_url("https://user:pw@example.org/"), Err(Reject::Credentials));
    }

    #[test]
    fn literal_lan_and_loopback_targets_are_refused() {
        for u in [
            "http://127.0.0.1:8080/",
            "http://192.168.1.2/",
            "http://[::1]/",
            "http://[::ffff:127.0.0.1]/",
            "http://2130706433/",
            "http://0x7f.1/",
            "http://169.254.169.254/latest/meta-data/",
        ] {
            assert_eq!(check_url(u), Err(Reject::PrivateAddress), "{u}");
        }
    }

    #[test]
    fn local_names_are_refused() {
        for u in ["http://localhost/", "http://LOCALHOST./", "http://fastpi.homelab/", "http://nas.local/", "http://router.lan/", "http://x.home.arpa/", "http://llama-server:8080/"] {
            assert_eq!(check_url(u), Err(Reject::LocalName), "{u}");
        }
    }

    #[test]
    fn resolved_addresses_must_all_be_public() {
        let public: SocketAddr = "1.1.1.1:443".parse().unwrap();
        let lan: SocketAddr = "192.168.1.2:443".parse().unwrap();
        assert_eq!(public_only(vec![public]).unwrap(), vec![public]);
        assert_eq!(public_only(vec![public, lan]), Err(Reject::PrivateAddress));
        assert_eq!(public_only(vec![]), Err(Reject::Invalid));
    }
}
