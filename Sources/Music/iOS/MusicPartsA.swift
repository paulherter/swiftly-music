import SwiftUI
import SwiftlyDesign

/// What Music adds to the package's chip, status, skeleton and download-row parts (family A): its typeface and its
/// accent. No view of its own; every chip, status page and placeholder is a package part.
@MainActor
enum MusicPartsA {
    static let typeface = SwiftlyTypeface(font: { Font.app(size: $0.size, weight: $0.weight.fontWeight) },
                                          tracking: { AppFont.onest ? $0.tracking : 0 })

    static var statusLook: SwiftlyStatusLook {
        var look = SwiftlyStatusLook.tokens
        look.typeface = typeface
        return look
    }

    static var toastLook: SwiftlyToastLook {
        SwiftlyToastLook(typeface: typeface, warning: { Theme.accent }, icon: { name, size in Image(icon: name, size: size) })
    }

    /// The row's colours and icons of Music (typeface, accent, quiet lines).
    static var rowLook: SwiftlyRowLook {
        SwiftlyRowLook(title: Theme.font, value: Theme.fontVeryQuiet, under: Theme.fontQuiet, accent: Theme.accent,
                       typeface: typeface, glyph: { Image(icon: $0, size: 17) })
    }
}

/// The waves beside the song that plays, in its row's colour: they move while music is heard and rest while it pauses. Reads the
/// player in a body of its own, so a pause redraws the waves and not the row.
struct MusicPlayingBars: View {
    let size: CGFloat

    var body: some View {
        SwiftlyPlayingBars(playing: AppCore.shared.nowPlaying.sounds, size: size)
    }
}

extension View {
    /// The part follows Music's typeface.
    func musicParts() -> some View { environment(\.swiftlyTypeface, MusicPartsA.typeface) }
}
