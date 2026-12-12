//! Rules for every request DJINN sends to a site on the internet (artist
//! photos, covers, lyrics, releases): redirects only go on to other public
//! HTTPS sites, never to this computer or the home network, and answers are
//! read only as far as a real one goes.

use reqwest::Url;

/// Redirects followed: a few, and only to public HTTPS addresses.
pub fn redirects() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() >= 5 {
            attempt.error("too many redirects")
        } else if public_https(attempt.url()) {
            attempt.follow()
        } else {
            attempt.stop()
        }
    })
}

/// An HTTPS address that names a site, not this computer or an address on
/// the home network.
pub fn public_https(url: &Url) -> bool {
    if url.scheme() != "https" {
        return false;
    }
    match url.host() {
        Some(url::Host::Domain(name)) => {
            let name = name.trim_end_matches('.').to_ascii_lowercase();
            name != "localhost" && !name.ends_with(".localhost") && !name.ends_with(".local")
        }
        Some(url::Host::Ipv4(ip)) => {
            !(ip.is_private()
                || ip.is_loopback()
                || ip.is_link_local()
                || ip.is_unspecified()
                || ip.is_broadcast()
                || ip.is_multicast()
                || ip.octets()[0] == 100 && (64..128).contains(&ip.octets()[1]))
        }
        Some(url::Host::Ipv6(ip)) => {
            let first = ip.segments()[0];
            !(ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_multicast()
                || (first & 0xfe00) == 0xfc00
                || (first & 0xffc0) == 0xfe80
                || ip.to_ipv4_mapped().is_some())
        }
        None => false,
    }
}

/// An HTTPS address on `host` or one of its own names (`.dzcdn.net` for
/// "dzcdn.net").
pub fn on_host(url: &str, host: &str) -> bool {
    Url::parse(url).is_ok_and(|url| {
        url.scheme() == "https"
            && url.host_str().is_some_and(|name| {
                name == host
                    || name
                        .strip_suffix(host)
                        .is_some_and(|rest| rest.ends_with('.'))
            })
    })
}

/// The answer's body, up to `max` bytes; more is an error.
pub async fn body(mut response: reqwest::Response, max: usize) -> Result<Vec<u8>, String> {
    if response.content_length().is_some_and(|n| n > max as u64) {
        return Err("the answer is too big".into());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
        bytes.extend_from_slice(&chunk);
        if bytes.len() > max {
            return Err("the answer is too big".into());
        }
    }
    Ok(bytes)
}

/// A MusicBrainz id: 8-4-4-4-12 hex digits.
pub fn is_mbid(text: &str) -> bool {
    let parts: Vec<&str> = text.split('-').collect();
    parts.len() == 5
        && parts
            .iter()
            .zip([8, 4, 4, 4, 12])
            .all(|(part, len)| part.len() == len && part.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// The most a picture download may be.
pub const MAX_IMAGE: usize = 20 * 1024 * 1024;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_public_https_sites() {
        let ok = |u: &str| public_https(&Url::parse(u).unwrap());
        assert!(ok("https://archive.org/download/x.jpg"));
        assert!(ok("https://8.8.8.8/x"));
        assert!(!ok("http://archive.org/x"), "plain http");
        assert!(!ok("https://127.0.0.1:8066/api"));
        assert!(!ok("https://localhost/x"));
        assert!(!ok("https://192.168.1.1/x"));
        assert!(!ok("https://169.254.169.254/latest"));
        assert!(!ok("https://100.100.1.1/x"), "Tailscale");
        assert!(!ok("https://[::1]/x"));
        assert!(!ok("https://[fd00::1]/x"));
        assert!(!ok("https://[::ffff:127.0.0.1]/x"));
        assert!(!ok("https://router.local/x"));
    }

    #[test]
    fn hosts_and_ids() {
        assert!(on_host(
            "https://e-cdns-images.dzcdn.net/a.jpg",
            "dzcdn.net"
        ));
        assert!(on_host(
            "https://upload.wikimedia.org/a.jpg",
            "upload.wikimedia.org"
        ));
        assert!(!on_host("https://evildzcdn.net/a.jpg", "dzcdn.net"));
        assert!(!on_host(
            "http://upload.wikimedia.org/a.jpg",
            "upload.wikimedia.org"
        ));
        assert!(is_mbid("5b11f4ce-a62d-471e-81fc-a69a8278c7da"));
        assert!(!is_mbid("5b11f4ce-a62d-471e-81fc-a69a8278c7da/../x"));
        assert!(!is_mbid("not-an-id"));
    }
}
