//! The cover of a download stands in while the server is away, and only then.

use std::path::PathBuf;
use std::sync::Arc;

use swiftly_images::{DiskCache, MemoryPlate};
use swiftly_music_desktop::stored_covers::{ServerPictures, StoredCovers};
use swiftly_net::{ErrorKind, HttpRequest, HttpResponse, Method, Url};

fn answer(status: u16) -> Result<HttpResponse, ErrorKind> {
    Ok(HttpResponse {
        status,
        headers: Vec::new(),
        body: b"server".to_vec(),
        url: None,
        elsewhere: false,
    })
}

fn body(answer: Result<HttpResponse, ErrorKind>) -> Option<Vec<u8>> {
    answer.ok().filter(|r| r.status == 200).map(|r| r.body)
}

/// Covers that know one album, whose picture lies in a file of its own.
fn covers(file: &str) -> Result<(StoredCovers, Url, Url), String> {
    let place: PathBuf = std::env::temp_dir().join(format!("{file}-{}", std::process::id()));
    std::fs::write(&place, b"stored").map_err(|e| e.to_string())?;
    let covers = StoredCovers::default();
    covers.found_by(move |address| address.ends_with("id=al1").then(|| place.clone()));
    let url = |id: &str| {
        Url::parse(&format!("http://music.test/rest/getCoverArt?id={id}"))
            .map_err(|e| e.to_string())
    };
    Ok((covers, url("al1")?, url("al2")?))
}

#[test]
fn a_stored_cover_stands_in_while_the_server_is_away() -> Result<(), String> {
    let (covers, stored, other) = covers("swiftly-music-stand-in")?;
    let away = || Err(ErrorKind::Network { code: -1004 });
    let is = |url: &Url, answer| body(covers.or_stored(url, answer));
    assert_eq!(is(&stored, away()), Some(b"stored".to_vec()));
    assert_eq!(is(&stored, answer(502)), Some(b"stored".to_vec()));
    assert_eq!(is(&stored, answer(200)), Some(b"server".to_vec()));
    // The server is there and has none: nothing is invented.
    assert_eq!(is(&stored, answer(404)), None);
    assert_eq!(is(&other, away()), None);
    // Nobody is signed in.
    assert_eq!(
        body(StoredCovers::default().or_stored(&stored, away())),
        None
    );
    Ok(())
}

#[test]
fn only_pictures_are_stood_in_for() -> Result<(), String> {
    let url = Url::parse("http://music.test/rest/ping").map_err(|e| e.to_string())?;
    let mut request = HttpRequest::new(Method::Get, url.clone());
    assert_eq!(StoredCovers::picture(&request), None);
    request.set_header("Accept", "image/*");
    assert_eq!(StoredCovers::picture(&request), Some(url));
    Ok(())
}

#[test]
fn a_stored_cover_is_not_kept_as_the_picture_of_the_server() -> Result<(), String> {
    let (covers, url, _) = covers("swiftly-music-not-kept")?;
    let disk = ServerPictures::new(Arc::new(MemoryPlate::new(1 << 20)), covers.clone());
    let keep = |answer| -> Option<Vec<u8>> {
        let picture = body(covers.or_stored(&url, answer))?;
        disk.note("al1", &url);
        disk.write(&picture, "al1");
        disk.read("al1")
    };
    assert_eq!(keep(Err(ErrorKind::Network { code: -1009 })), None);
    assert_eq!(keep(answer(200)), Some(b"server".to_vec()));
    // Away again: what the server sent stays.
    assert_eq!(keep(answer(503)), Some(b"server".to_vec()));
    Ok(())
}
