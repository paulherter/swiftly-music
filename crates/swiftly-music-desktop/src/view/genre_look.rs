//! What a genre without a picture looks like: a fixed colour and a glyph, both from its name alone, so every device shows the
//! same card for the same genre (`Sources/Music/Shared/GenreLook.swift`, whose palette this is).

use swiftly_render::Color;

/// Ten calm tones that carry white text: brick, rust, ochre, moss, teal, sea, indigo, violet, plum, slate.
const PALETTE: [u32; 10] = [
    0x9B_3333, 0xBD_5021, 0x8C_6410, 0x2E_753B, 0x17_7275, 0x22_66A2, 0x3F_43A6, 0x6D_3C9D,
    0xA2_3374, 0x54_5358,
];

/// The colour of a genre as `0xRRGGBB`: the palette under a hash (FNV-1a) that is the same on every device.
pub(crate) fn tone(name: &str) -> u32 {
    let hash = name.to_lowercase().bytes().fold(2_166_136_261_u32, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(16_777_619)
    });
    PALETTE[hash as usize % PALETTE.len()]
}

/// [`tone`] as a surface.
pub(crate) fn ground(name: &str) -> Color {
    let [_, r, g, b] = tone(name).to_be_bytes();
    super::kit::rgb([r, g, b], 1.0)
}

/// The glyph that fits the genre, by words in its name; a list of songs for anything unknown. The first line that matches
/// wins.
const GLYPHS: [(&[&str], &str); 17] = [
    (
        &["hörbuch", "hoerbuch", "audiobook", "audio book", "lesung"],
        "book",
    ),
    (&["podcast", "talk", "comedy", "spoken"], "microphone"),
    (&["kinder", "kids", "children", "disney"], "sparkle"),
    (
        &[
            "soundtrack",
            "score",
            "film",
            "movie",
            "musical",
            "anime",
            "game",
        ],
        "film-strip",
    ),
    (&["weihnacht", "christmas", "holiday", "xmas"], "gift"),
    (
        &[
            "hip hop", "hip-hop", "hiphop", "rap", "trap", "grime", "drill",
        ],
        "mic-vocal",
    ),
    (
        &[
            "electro",
            "elektro",
            "dance",
            "edm",
            "house",
            "techno",
            "trance",
            "dubstep",
            "drum and bass",
            "dnb",
            "synth",
        ],
        "audio-lines",
    ),
    (
        &[
            "lo-fi",
            "lofi",
            "chill",
            "ambient",
            "sleep",
            "schlaf",
            "relax",
            "meditation",
            "entspann",
        ],
        "moon",
    ),
    (
        &[
            "r&b", "rnb", "soul", "funk", "disco", "love", "liebe", "romantic",
        ],
        "heart.fill",
    ),
    (
        &[
            "jazz", "blues", "swing", "bossa", "lounge", "café", "cafe", "coffee",
        ],
        "coffee.fill",
    ),
    (
        &[
            "klassik", "classic", "orchest", "opera", "oper", "baroque", "barock", "symphon",
            "piano", "klavier",
        ],
        "list-music",
    ),
    (
        &[
            "reggae", "latin", "latino", "salsa", "afro", "world", "welt", "k-pop", "kpop",
            "j-pop", "schlager", "volks",
        ],
        "globe",
    ),
    (
        &["party", "feier", "fiesta", "celebration", "hits"],
        "confetti",
    ),
    (&["pop"], "sparkle"),
    (
        &["metal", "rock", "punk", "grunge", "hardcore", "emo"],
        "speaker-high",
    ),
    (
        &[
            "indie",
            "alternative",
            "alt ",
            "folk",
            "country",
            "singer",
            "acoustic",
            "akustik",
        ],
        "star",
    ),
    (&["live", "konzert", "concert"], "microphone"),
];

/// See [`GLYPHS`].
pub(crate) fn icon(name: &str) -> &'static str {
    let name = name.to_lowercase();
    GLYPHS
        .iter()
        .find(|(words, _)| words.iter().any(|w| name.contains(w)))
        .map_or("list-music", |(_, glyph)| glyph)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_word_that_fits_gives_the_glyph() {
        assert_eq!(icon("Hip-Hop"), "mic-vocal");
        assert_eq!(icon("K-Pop"), "globe");
        assert_eq!(icon("Synthpop"), "audio-lines");
        assert_eq!(icon("Zydeco"), "list-music");
    }

    #[test]
    fn a_genre_has_one_colour_however_it_is_written() {
        assert_eq!(tone("Rock"), tone("ROCK"));
    }
}
