//! Which answers of the network are Sonos speakers, and when one is gone.

use std::collections::HashMap;
use std::net::Ipv4Addr;

use swiftly_music_desktop::speakers::{missing, speaker};
use swiftly_net::Url;

const HOME: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 20);

fn answer(kind: &str, location: &str) -> String {
    format!(
        "HTTP/1.1 200 OK\r\nCACHE-CONTROL: max-age = 1800\r\nEXT:\r\nLocation: {location}\r\nST: {kind}\r\n\r\n"
    )
}

#[test]
fn only_a_speaker_that_speaks_for_itself_counts() {
    let zone = "urn:schemas-upnp-org:device:ZonePlayer:1";
    let own = "http://192.168.1.20:1400/xml/device_description.xml";
    let found = speaker(&answer(zone, own), HOME);
    assert_eq!(
        found.as_ref().map(Url::as_str),
        Some("http://192.168.1.20:1400/")
    );
    // A router, an address of somebody else, and nonsense.
    let router = "urn:schemas-upnp-org:device:InternetGatewayDevice:1";
    assert_eq!(speaker(&answer(router, own), HOME), None);
    let foreign = "http://203.0.113.7:1400/xml/device_description.xml";
    assert_eq!(speaker(&answer(zone, foreign), HOME), None);
    assert_eq!(speaker("", HOME), None);
}

#[test]
fn a_speaker_is_gone_after_two_looks_without_an_answer() -> Result<(), String> {
    let url = |text: &str| Url::parse(text).map_err(|e| e.to_string());
    let kitchen = url("http://192.168.1.20:1400")?;
    let bath = url("http://192.168.1.21:1400")?;
    let mut known = HashMap::new();
    let both = [kitchen.clone(), bath.clone()];
    assert!(missing(&mut known, &both).is_empty());
    let one = [kitchen.clone()];
    assert!(missing(&mut known, &one).is_empty());
    assert_eq!(missing(&mut known, &one), [bath]);
    assert!(missing(&mut known, &both).is_empty());
    assert_eq!(known.len(), 2);
    Ok(())
}
