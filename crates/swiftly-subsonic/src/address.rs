//! Addresses: `<server>/rest/<endpoint>.view?<query>`.

use swiftly_net::Url;

/// One query item.
pub(crate) type Param = (String, String);

pub(crate) fn param(name: &str, value: impl ToString) -> Param {
    (name.to_owned(), value.to_string())
}

/// Percent-encodes one query name or value the way `URLComponents.queryItems` does, **with `+`
/// encoded too**: `URLComponents` leaves it standing and servers read it as a space, so a
/// password or a search with "+" would arrive changed. Left as they are: letters, digits and
/// `- . _ ~ ! $ ' ( ) * , / : ; ? @`.
pub(crate) fn encode(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for byte in raw.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~!$'()*,/:;?@".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// The address for an endpoint; the query keeps the order it was given in.
pub(crate) fn build(server: &Url, endpoint: &str, params: &[Param]) -> Option<Url> {
    let mut text = server.as_str().trim_end_matches('/').to_owned();
    if let Some(i) = text.find('?') {
        text.truncate(i);
    }
    text.push_str("/rest/");
    text.push_str(endpoint);
    text.push_str(".view");
    if !params.is_empty() {
        text.push('?');
        text.push_str(&query(params));
    }
    Url::parse(&text).ok()
}

/// The values as they stand in an address, or in the body of a form.
pub(crate) fn query(params: &[Param]) -> String {
    let items: Vec<String> = params
        .iter()
        .map(|(n, v)| format!("{}={}", encode(n), encode(v)))
        .collect();
    items.join("&")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plus_space_and_unicode_are_encoded() {
        assert_eq!(encode("C++ & Ä"), "C%2B%2B%20%26%20%C3%84");
        assert_eq!(encode("enc:64"), "enc:64");
    }

    #[test]
    fn server_under_a_path_with_or_without_slash() {
        for base in ["https://x.test/navidrome", "https://x.test/navidrome/"] {
            let url =
                build(&Url::parse(base).expect("url"), "ping", &[param("a", 1)]).expect("built");
            assert_eq!(url.as_str(), "https://x.test/navidrome/rest/ping.view?a=1");
        }
    }
}
