//! What every request of the core passes before it goes out: the user's own headers of its server. The Player's core has a
//! file of the same name that holds its Seerr sessions back instead; the shared `transport.rs` asks whichever it is compiled
//! with.

use swiftly_net::{ErrorKind, HttpRequest};

/// Holds nothing back. Braces, not a unit struct: the shared `transport.rs` makes it with `default()`, as the Player's needs.
#[derive(Clone, Copy, Default)]
pub(crate) struct RequestGate {}

impl RequestGate {
    /// Adds the own headers of the request's server, before the first address is asked. On the way to another server
    /// `swiftly_net::follow` takes them off again.
    pub(crate) fn dress(request: &mut HttpRequest) {
        swiftly_music_vm::own_headers::apply(request);
    }

    /// Always `Ok`.
    // Async and fallible like the Player's: the shared transport awaits it.
    #[allow(clippy::unused_async, clippy::unnecessary_wraps)]
    pub(crate) async fn settle(self, _request: &mut HttpRequest) -> Result<(), ErrorKind> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use swiftly_jellyfin::{OwnHeader, OwnHeaders};
    use swiftly_net::{HttpRequest, HttpTransport, Method, Url};

    use crate::transport::{
        ForeignTransport, HttpClient, HttpFailure, NetHeader, NetRequest, NetResponse,
    };

    /// Leads on from each address to the next one. Notes the own header `X-Gate` of every request.
    struct Way(Vec<&'static str>, Mutex<Vec<Option<String>>>);

    #[async_trait::async_trait]
    impl HttpClient for Way {
        async fn send(&self, request: NetRequest) -> Result<NetResponse, HttpFailure> {
            let gate = request.headers.iter().find(|h| h.name == "X-Gate");
            let at = {
                let mut seen = self.1.lock().unwrap();
                seen.push(gate.map(|h| h.value.clone()));
                seen.len()
            };
            let next = self.0.get(at).map(|to| NetHeader {
                name: "Location".into(),
                value: (*to).into(),
            });
            Ok(NetResponse {
                status: if next.is_some() { 301 } else { 200 },
                headers: next.into_iter().collect(),
                body: vec![],
                url: Some(request.url),
            })
        }
    }

    fn went_out(way: &[&'static str]) -> Vec<Option<String>> {
        let first = Url::parse(way[0]).unwrap();
        // The table is the whole process's: every test has a server of its own.
        OwnHeaders::set_down(
            &[OwnHeader::new("X-Gate", "made-up")],
            &first.join("/").unwrap(),
        );
        let host = Arc::new(Way(way.to_vec(), Mutex::default()));
        let transport = ForeignTransport(Arc::<Way>::clone(&host));
        let request = HttpRequest::new(Method::Get, first);
        futures_executor::block_on(transport.send(request)).unwrap();
        host.1.lock().unwrap().clone()
    }

    #[test]
    fn the_own_header_goes_along_to_https_of_the_own_server() {
        let own = Some("made-up".to_owned());
        assert_eq!(
            went_out(&["http://gate-m.test/x", "https://gate-m.test/x"]),
            [own.clone(), own]
        );
    }

    #[test]
    fn another_server_never_gets_the_own_header_nor_does_the_way_back() {
        assert_eq!(
            went_out(&[
                "http://gate-n.test/x",
                "https://elsewhere.test/x",
                "http://gate-n.test/y",
            ]),
            [Some("made-up".to_owned()), None, None]
        );
    }
}
