import SwiftlyMusicCore

/// Where a push on a place's stack goes: every page the core has a model for.
enum MusicRoute: Hashable {
    case album(id: String)
    case rail(RailKind)
    /// Einstellungen: no page on a stack but the place sheet over the app (`MusicRoot`).
    case settings
    case playlist(id: String)
    case artist(id: String)
    case genre(name: String)
    case favourites
    case mix(MixSuggestionTarget)
    case downloaded
    /// "Alle" next to an artist's Top-Songs, and next to its Alben.
    case artistTop(id: String, name: String)
    case artistAlbums(id: String)
    /// The page of an album or single that is not in the library (`album:<mbid>`), with "Album holen".
    case outsideAlbum(key: String)
    /// The page of an artist that is not in the library (`artist:<mbid>`).
    case outsideArtist(key: String)
    /// "Meine Anfragen": what the account asked the Engine for.
    case fetching
    /// "Verwaltung": the requests of others that wait for a yes.
    case approvals
    /// Hörbücher: the list of books, and one book (`audiobook:<id>` node of the core's browse tree).
    case audiobooks
    case audiobook(node: String)
}

import SwiftUI
import SwiftlyDesign

private struct MusicPushKey: EnvironmentKey {
    static let defaultValue: @MainActor @Sendable (MusicRoute) -> Void = { _ in }
}

private struct MusicSignInAgainKey: EnvironmentKey {
    static let defaultValue: @MainActor @Sendable () -> Void = {}
}

private struct MusicSearchForKey: EnvironmentKey {
    static let defaultValue: @MainActor @Sendable (String) -> Void = { _ in }
}

private struct MusicSearchFocusKey: EnvironmentKey {
    static let defaultValue = 0
}

extension EnvironmentValues {
    /// Counts the hardware shortcut ⌘F; the search page puts the cursor in its field when it changes.
    var musicSearchFocusTick: Int {
        get { self[MusicSearchFocusKey.self] }
        set { self[MusicSearchFocusKey.self] = newValue }
    }

    /// Brings the search page with this term typed in ("Album suchen" at a request).
    var musicSearchFor: @MainActor @Sendable (String) -> Void {
        get { self[MusicSearchForKey.self] }
        set { self[MusicSearchForKey.self] = newValue }
    }

    /// Opens the sign-in over the app (the active account's sign-in has expired).
    var musicSignInAgain: @MainActor @Sendable () -> Void {
        get { self[MusicSignInAgainKey.self] }
        set { self[MusicSignInAgainKey.self] = newValue }
    }

    /// Opens a page on the stack of the place the view stands in (a tile tap).
    var musicPush: @MainActor @Sendable (MusicRoute) -> Void {
        get { self[MusicPushKey.self] }
        set { self[MusicPushKey.self] = newValue }
    }
}

/// A short list of choices (sort order) that the root draws as the Player's own `SelectionSheet`, above the tab bar and
/// the mini player, instead of the system's glass `Menu`.
struct SelectionRequest {
    struct Entry: Identifiable {
        let id: Int
        let label: String
        let selected: Bool
    }

    let title: String
    let entries: [Entry]
    /// Called with the chosen entry's `id`.
    let select: @MainActor (Int) -> Void
}

private struct MusicSelectKey: EnvironmentKey {
    static let defaultValue: @MainActor @Sendable (SelectionRequest) -> Void = { _ in }
}

extension EnvironmentValues {
    /// Opens the Player's own selection sheet for a list of choices.
    var musicSelect: @MainActor @Sendable (SelectionRequest) -> Void {
        get { self[MusicSelectKey.self] }
        set { self[MusicSelectKey.self] = newValue }
    }
}

extension View {
    /// The ways of a stack (`musicPush`, `musicSelect`) in the environment, as the same closures for as long as the view stands.
    /// A closure written into `environment` is a new value every time the view around it is drawn, and every tile on every
    /// page reads the ways: opening one page then drew all tiles of the pages behind it again before anything moved.
    func musicWays(push: @escaping @MainActor @Sendable (MusicRoute) -> Void,
                   select: (@MainActor @Sendable (SelectionRequest) -> Void)? = nil) -> some View {
        modifier(MusicWays(push: push, select: select))
    }
}

private struct MusicWays: ViewModifier {
    let push: @MainActor @Sendable (MusicRoute) -> Void
    let select: (@MainActor @Sendable (SelectionRequest) -> Void)?
    @State private var standing = Standing()

    /// What the ways lead to right now; not observed, nothing is drawn again for it.
    @MainActor
    private final class Latest {
        var push: @MainActor @Sendable (MusicRoute) -> Void = { _ in }
        var select: (@MainActor @Sendable (SelectionRequest) -> Void)?
    }

    @MainActor
    private final class Standing {
        let latest: Latest
        let push: @MainActor @Sendable (MusicRoute) -> Void
        let select: @MainActor @Sendable (SelectionRequest) -> Void
        init() {
            let latest = Latest()
            self.latest = latest
            push = { latest.push($0) }
            select = { latest.select?($0) }
        }
    }

    func body(content: Content) -> some View {
        let _ = standing.latest.push = push
        let _ = standing.latest.select = select
        if select == nil {
            content.environment(\.musicPush, standing.push)
        } else {
            content.environment(\.musicPush, standing.push).environment(\.musicSelect, standing.select)
        }
    }
}

extension MusicRoute {
    /// The pages that open by zooming out of their tile and back into it: every page a tile or row with a picture opens
    /// (album, playlist, Lieblingssongs, mix, artist, genre, an album outside the library, an audiobook). The list pages
    /// ("Alle ›", Wird geholt, Hörbücher, settings) are pushed: nothing on the page is their picture.
    var zooms: Bool {
        switch self {
        case .album, .playlist, .artist, .favourites, .mix, .outsideAlbum, .outsideArtist, .audiobook, .genre: true
        default: false
        }
    }
}

#if !os(tvOS)
extension View {
    /// The tile a page zooms out of; nothing for a route without a zoom (or none). `row` names the place on the page: one
    /// album shows on Start in the grid and in a rail, and the zoom must start from the one under the finger. `corner` is the
    /// rounding the cover is drawn with there, so the corner does not jump when the zoom starts or lands.
    @ViewBuilder
    func musicZoomSource(_ route: MusicRoute?, row: String = "", corner: CGFloat = Theme.cornerTile) -> some View {
        // The shared source no longer clips (it rounded the Player's captions); Music marks the cover alone, so it clips
        // the cover in its drawn rounding here and the zoom starts and lands in that corner.
        // iPad and Mac fade every page: nothing to mark there, only the clip stays. A mark reports upwards from every tile, and
        // each opening page had all lists of the pages behind it asked for theirs.
        if SwiftlyMacZoom.pages, let route, route.zooms {
            clipShape(RoundedRectangle(cornerRadius: corner, style: .continuous))
        } else if let route, route.zooms {
            clipShape(RoundedRectangle(cornerRadius: corner, style: .continuous)).swiftlyZoomSource(id: route, row: row, notesTap: false)
        } else { self }
    }

    /// A pushed page that zooms out of its tile.
    @ViewBuilder
    func musicZoomDestination(_ route: MusicRoute) -> some View {
        if route.zooms { swiftlyZoomDestination(id: route) } else { self }
    }
}

extension SwiftlyZoomPick {
    /// The tile's own button tells the scope which of its places opened `route` (one album sits in the Start grid and in
    /// a rail). Never a tap gesture on the cover: inside the button's label it took the tap and nothing opened.
    func note(_ route: MusicRoute?, row: String) {
        if let route, route.zooms { note(row: row, id: route) }
    }
}
#endif
