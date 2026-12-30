import SwiftlyDesign
import SwiftlyMusicCore
import SwiftUI

/// **Names are ways** (Mac): an artist's or an album's name in a song row or under a cover opens its page, wherever it stands.
///
/// The row or tile stays one button. Each name only tells where it stands (`SwiftlyWordKey`); the buttons over the names exist
/// while the pointer is on the row, so a list at rest or in motion carries none.
struct WideLinks: ViewModifier {
    /// The pointer is on the row or tile.
    let on: Bool
    /// What a name opens; the frame is where it stands, for the menu of several artists. A name without a way stays a word.
    let ways: [SwiftlyWord: (CGRect) -> Void]

    func body(content: Content) -> some View {
        if WideMetric.desktop, !ways.isEmpty {
            content.overlayPreferenceValue(SwiftlyWordKey.self) { places in
                if on { WideLinkFields(ways: ways, places: places) }
            }
        } else {
            content
        }
    }
}

/// The buttons over the names, where these stand.
struct WideLinkFields: View {
    let ways: [SwiftlyWord: (CGRect) -> Void]
    let places: [SwiftlyWord: Anchor<CGRect>]

    var body: some View {
        GeometryReader { box in
            ForEach(SwiftlyWord.allCases, id: \.self) { word in
                if let way = ways[word], let place = places[word] {
                    let frame = box[place]
                    WideLink { global in way(global) }
                        .frame(width: frame.width, height: frame.height)
                        .offset(x: frame.minX, y: frame.minY)
                }
            }
        }
    }
}

/// The button over one name: a line under the word while the pointer is on it.
private struct WideLink: View {
    let open: (CGRect) -> Void
    @State private var over = false
    @State private var place = WideMenuPlace()

    var body: some View {
        Button { open(place.frame) } label: {
            Color.clear
                .overlay(alignment: .bottom) {
                    Theme.fontQuiet.frame(height: 1).opacity(over ? 1 : 0)   // token-lint: allow the line under a link
                }
                .contentShape(Rectangle().inset(by: -SwiftlyTokens.Spacing.xs))
        }
        .buttonStyle(Theme.PressButton())
        .modifier(WideHover(on: $over))
        .wideMenuPlace(place)
        .accessibilityHidden(true)   // the row's menu and spoken actions have the same ways
    }
}

extension SongActions {
    /// The ways of a song row's names. `line`: what its second line says (some lists show the album there).
    @MainActor func wordWays(line: String?, album name: String?) -> [SwiftlyWord: (CGRect) -> Void] {
        var ways: [SwiftlyWord: (CGRect) -> Void] = [:]
        if let album { ways[.album] = { _ in album() } }
        if let line, line == name {
            ways[.line] = ways[.album]
        } else if let openArtist, !ArtistPick.reachable(artists).isEmpty {
            ways[.line] = { WideMenus.artists(artists, at: $0) { openArtist($0) } }
        } else if let artist {
            ways[.line] = { _ in artist() }
        }
        return ways
    }
}

extension Tile {
    /// The artist an album tile names under its title.
    var albumArtist: String? {
        guard case .collection(let collection) = target, collection.kind == .album else { return nil }
        return artistId
    }
}
