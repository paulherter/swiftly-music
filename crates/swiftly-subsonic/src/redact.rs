//! Secrets in addresses. The sign-in stands in the query (`t`, `s`, `p=enc:<hex>`, `apiKey`), and
//! `swiftly_net::redact` does not know those short names, so they are masked here first.

use swiftly_net::Url;
use swiftly_net::redact::{self, MASK};

/// Query names that carry the sign-in.
const SECRET_QUERY: &[&str] = &["t", "s", "p", "apikey"];

/// The query names that identify who asks. They are no secret, but they differ per client and per
/// request, so an image or stream cache must not key on them.
const IDENTITY_QUERY: &[&str] = &["u", "t", "s", "p", "apikey"];

fn is_one_of(list: &[&str], name: &str) -> bool {
    list.iter().any(|n| n.eq_ignore_ascii_case(name))
}

/// The address as it may be printed or logged: sign-in values masked, user info dropped.
pub fn redact_url(url: &Url) -> String {
    let mut masked = url.clone();
    if url.query().is_some() {
        let pairs: Vec<(String, String)> = url
            .query_pairs()
            .map(|(k, v)| {
                let v = if is_one_of(SECRET_QUERY, &k) {
                    MASK.to_owned()
                } else {
                    v.into_owned()
                };
                (k.into_owned(), v)
            })
            .collect();
        masked
            .query_pairs_mut()
            .clear()
            .extend_pairs(pairs.iter().map(|(k, v)| (k.as_str(), v.as_str())));
    }
    redact::url(&masked)
}

/// A key for an image or media cache: the address without the sign-in, so the same cover under a
/// new salt (or after a fallback from token to password) hits the same cache entry.
pub fn media_cache_key(url: &Url) -> String {
    let mut key = url.clone();
    let _ = key.set_username("");
    let _ = key.set_password(None);
    key.set_fragment(None);
    let kept: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(k, _)| !is_one_of(IDENTITY_QUERY, k))
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    if kept.is_empty() {
        key.set_query(None);
    } else {
        key.query_pairs_mut()
            .clear()
            .extend_pairs(kept.iter().map(|(k, v)| (k.as_str(), v.as_str())));
    }
    key.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_in_values_are_masked_and_the_rest_stays() {
        let url = Url::parse(
            "https://m.test/rest/stream.view?u=demo&t=abc123&s=salt99&v=1.16.1&c=Swiftly+Music&id=42&p=enc%3A64&apiKey=KEY",
        )
        .expect("url");
        let text = redact_url(&url);
        for secret in ["abc123", "salt99", "enc", "KEY"] {
            assert!(!text.contains(secret), "{secret} leaked in {text}");
        }
        assert!(text.contains("id=42") && text.contains("u=demo"), "{text}");
    }

    #[test]
    fn cache_key_ignores_the_sign_in() {
        let a = Url::parse(
            "https://m.test/rest/getCoverArt.view?u=demo&t=a&s=1&v=1.16.1&id=al-1&size=300",
        )
        .expect("url");
        let b = Url::parse(
            "https://m.test/rest/getCoverArt.view?u=demo&p=enc%3A64&v=1.16.1&id=al-1&size=300",
        )
        .expect("url");
        assert_eq!(media_cache_key(&a), media_cache_key(&b));
        assert!(media_cache_key(&a).contains("id=al-1"));
    }
}
