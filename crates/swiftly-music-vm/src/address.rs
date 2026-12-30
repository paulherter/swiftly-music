//! What the user typed into the address field, as a server address.
//!
//! The rules are the player's (`swiftly_jellyfin::server_url`): trim, add a scheme when there is none
//! (`http` for home-network hosts, `https` otherwise), drop trailing slashes, only http(s), no user
//! info. A server under a path (`https://host/navidrome`) keeps its path.

use swiftly_jellyfin::{normalize_server_url_string, reversed_server_url_string};

/// The address to talk to, or `None` for an empty text or one that is no server address.
pub fn normalize_address(raw: &str) -> Option<String> {
    normalize_server_url_string(raw)
}

/// Whether the user typed a scheme. Without one the `https` guess may be wrong, and the `http`
/// twin is tried when `https` does not connect.
pub fn typed_scheme(raw: &str) -> bool {
    raw.contains("://")
}

/// The same address with `http`, for the second try after `https` failed at the connection;
/// `None` unless the address is `https`.
pub fn http_twin(address: &str) -> Option<String> {
    reversed_server_url_string(address)
}

/// The host of an address, for a server that names itself with nothing better.
pub fn host_of(address: &str) -> String {
    swiftly_net::Url::parse(address)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .unwrap_or_else(|| address.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn a_name_without_scheme_gets_https() {
        assert_eq!(
            normalize_address("musik.example.de").as_deref(),
            Some("https://musik.example.de")
        );
    }

    #[test]
    fn a_home_network_address_gets_http_and_keeps_its_port() {
        assert_eq!(
            normalize_address("192.168.1.5:4533").as_deref(),
            Some("http://192.168.1.5:4533")
        );
        assert_eq!(
            normalize_address("navidrome.local:4533").as_deref(),
            Some("http://navidrome.local:4533")
        );
    }

    #[test]
    fn blanks_case_and_trailing_slashes_go() {
        assert_eq!(
            normalize_address("  HTTPS://Musik.Example.de/// ").as_deref(),
            Some("https://musik.example.de")
        );
    }

    #[test]
    fn a_path_stays() {
        assert_eq!(
            normalize_address("https://host.example/navidrome/").as_deref(),
            Some("https://host.example/navidrome")
        );
    }

    #[test]
    fn user_info_never_stays() {
        assert_eq!(
            normalize_address("https://anna:geheim@host.example").as_deref(),
            Some("https://host.example")
        );
    }

    #[test]
    fn what_is_no_server_address_gives_nothing() {
        for raw in [
            "",
            "   ",
            "ftp://host.example",
            "file:///etc/passwd",
            "https://",
        ] {
            assert_eq!(normalize_address(raw), None, "{raw:?}");
        }
    }

    #[test]
    fn the_http_twin_exists_only_for_https() {
        assert_eq!(
            http_twin("https://host.example:4533").as_deref(),
            Some("http://host.example:4533")
        );
        assert_eq!(http_twin("http://host.example"), None);
    }

    // The case the property test found: dot segments collapsed into a trailing slash.
    #[test]
    fn dot_segments_leave_no_trailing_slash_behind() {
        let once = normalize_address("-//.").expect("an address");
        assert_eq!(once, "http://-");
        assert_eq!(normalize_address(&once), Some(once));
    }

    proptest! {
        // Normalising what was normalised changes nothing, so a stored or re-typed address finds
        // the same account.
        #[test]
        fn normalising_twice_is_normalising_once(raw in "[ a-zA-Z0-9.:/@%\\[\\]-]{0,40}") {
            if let Some(once) = normalize_address(&raw) {
                prop_assert_eq!(normalize_address(&once), Some(once));
            }
        }
    }
}
