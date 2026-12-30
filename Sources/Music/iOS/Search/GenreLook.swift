import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// **What a genre tile looks like**: a fixed colour from `tiles` and an icon of the
/// bundled set, both from the genre's name alone, so every device shows the same tile for the same genre. Pure functions,
/// no state: the tile asks once per draw.
enum GenreLook {
    /// **The fixed colours of the genre tiles**: ten calm, saturated tones
    /// that carry white text on the dark app (every one at least 4.5 : 1 against `textPrimary`), as Spotify's browse
    /// categories. A genre takes one by `colorIndex` (a stable hash of its name), so the same genre has the same
    /// colour on every device. Not from the covers: the tiles are buttons, not pictures.
    static let tiles: [Color] = [
        Color(red: 0.608, green: 0.200, blue: 0.200),   // lint-components: allow fixed genre palette #9B3333 brick
        Color(red: 0.741, green: 0.314, blue: 0.129),   // lint-components: allow fixed genre palette #BD5021 rust
        Color(red: 0.549, green: 0.392, blue: 0.063),   // lint-components: allow fixed genre palette #8C6410 ochre
        Color(red: 0.180, green: 0.459, blue: 0.231),   // lint-components: allow fixed genre palette #2E753B moss
        Color(red: 0.090, green: 0.447, blue: 0.459),   // lint-components: allow fixed genre palette #177275 teal
        Color(red: 0.133, green: 0.400, blue: 0.635),   // lint-components: allow fixed genre palette #2266A2 sea
        Color(red: 0.247, green: 0.263, blue: 0.651),   // lint-components: allow fixed genre palette #3F43A6 indigo
        Color(red: 0.427, green: 0.235, blue: 0.616),   // lint-components: allow fixed genre palette #6D3C9D violet
        Color(red: 0.635, green: 0.200, blue: 0.455),   // lint-components: allow fixed genre palette #A23374 plum
        Color(red: 0.329, green: 0.325, blue: 0.345),   // lint-components: allow fixed genre palette #545358 slate
    ]

    /// The tile's colour: the palette entry under a stable hash of the name. `Hasher` is seeded per launch, so it is
    /// FNV-1a over the lowercased name: the same on every device and every launch.
    static func color(for name: String) -> Color {
        tiles[colorIndex(for: name, count: tiles.count)]
    }

    static func colorIndex(for name: String, count: Int) -> Int {
        var hash: UInt32 = 2_166_136_261
        for byte in name.lowercased().utf8 {
            hash ^= UInt32(byte)
            hash = hash &* 16_777_619
        }
        return Int(hash % UInt32(max(count, 1)))
    }

    /// The icon that fits the genre, by keywords in the name (German and English), as a name of the app's icon set
    /// (`Image(icon:)`; only names the set maps, so no SF Symbol slips in next to the Lucide strokes). Anything unknown
    /// gets the plain note list.
    static func icon(for name: String) -> String {
        let key = name.lowercased()
        func has(_ words: String...) -> Bool { words.contains { key.contains($0) } }
        if has("hörbuch", "hoerbuch", "audiobook", "audio book", "lesung") { return "text.book.closed" }
        if has("podcast", "talk", "comedy", "spoken") { return "mic" }
        if has("kinder", "kids", "children", "disney") { return "sparkle" }
        if has("soundtrack", "score", "film", "movie", "musical", "anime", "game") { return "film" }
        if has("weihnacht", "christmas", "holiday", "xmas") { return "gift" }
        if has("hip hop", "hip-hop", "hiphop", "rap", "trap", "grime", "drill") { return "music.mic" }
        if has("electro", "elektro", "dance", "edm", "house", "techno", "trance", "dubstep", "drum and bass", "dnb", "synth") { return "waveform" }
        if has("lo-fi", "lofi", "chill", "ambient", "sleep", "schlaf", "relax", "meditation", "entspann") { return "moon" }
        if has("r&b", "rnb", "soul", "funk", "disco", "love", "liebe", "romantic") { return "heart.fill" }
        if has("jazz", "blues", "swing", "bossa", "lounge", "café", "cafe", "coffee") { return "cup.and.saucer.fill" }
        if has("klassik", "classic", "orchest", "opera", "oper", "baroque", "barock", "symphon", "piano", "klavier") { return "music.note.list" }
        if has("reggae", "latin", "latino", "salsa", "afro", "world", "welt", "k-pop", "kpop", "j-pop", "schlager", "volks") { return "globe" }
        if has("party", "feier", "fiesta", "celebration", "hits") { return "party.popper" }
        if has("pop") { return "sparkles" }
        if has("metal", "rock", "punk", "grunge", "hardcore", "emo") { return "speaker.wave.2" }
        if has("indie", "alternative", "alt ", "folk", "country", "singer", "acoustic", "akustik") { return "star" }
        if has("live", "konzert", "concert") { return "mic" }
        return "music.note.list"
    }
}

/// The ground of a genre without a cover: its colour, with its glyph large and quiet behind the name. One for the phone's card,
/// the wide one and the television's.
struct GenreGround: View {
    let name: String
    var glyph: CGFloat = 72   // token-lint: allow glyph behind the name

    var body: some View {
        GenreLook.color(for: name).overlay(alignment: .topTrailing) {
            Image(icon: GenreLook.icon(for: name), size: glyph)
                .font(.system(size: glyph))
                .foregroundStyle(.white.opacity(0.22))   // token-lint: allow glyph behind the name
                .offset(x: 10, y: -4)   // token-lint: allow glyph runs off the edge
                .accessibilityHidden(true)
        }
    }
}

#if os(iOS)
/// **The right end of a genre tile**: the genre's whole cover, or its glyph in the colour where the server has no picture.
struct GenreFace: View {
    let name: String
    let images: ImageUrls?
    let tintKey: String?

    private static let side: CGFloat = 56    // token-lint: allow template: cover in the genre tile
    private static let inset = SwiftlyTokens.Spacing.sm

    var body: some View {
        if let images {
            GenreLook.color(for: name)
                .overlay(alignment: .trailing) {
                    CoverImage(urls: images, tintKey: tintKey, side: Self.side)
                        .clipShape(RoundedRectangle(cornerRadius: SwiftlyCorner.tileSmall, style: .continuous))
                        .padding(.trailing, Self.inset)
                        .accessibilityHidden(true)
                }
        } else {
            GenreGround(name: name)
        }
    }

    /// What the name keeps clear on the right.
    static func room(_ images: ImageUrls?) -> CGFloat { images == nil ? SwiftlyTokens.Spacing.lg : side + 2 * inset }
}
#endif
