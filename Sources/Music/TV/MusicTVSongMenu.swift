import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// **What can be done with one song, on a long press, on every page.** The page's model knows how; an entry without a way is
/// not there. The menu is the one the Player opens on a long press on Apple TV (`swiftlyPressMenu`): the system keeps the focus
/// in it and gives it back to the row.
@MainActor
struct MusicTVSongActions {
    let song: MusicTVSong
    let next: () -> Void
    let queue: () -> Void
    let mix: () -> Void
    /// `nil` where the server does not tell the heart.
    var heart: (() -> Void)?
    /// The page is the song's album already.
    var onAlbum = false

    private static let artist = "artist:"

    fileprivate var rows: [SwiftlyMenuRowSpec] {
        var rows: [SwiftlyMenuRowSpec] = [
            .action(id: "next", label: String(localized: "Als Nächstes"), symbol: "forward.end"),
            .action(id: "queue", label: String(localized: "Ans Ende der Warteschlange"), symbol: "music.note.list"),
            .action(id: "playlist", label: String(localized: "Zu Playlist hinzufügen"), symbol: "plus"),
            .action(id: "mix", label: String(localized: "Mix zu diesem Song"), symbol: "shuffle"),
        ]
        if heart != nil {
            rows.append(.action(id: "heart", label: String(localized: "Lieblingssongs"), symbol: song.favourite ? "checkmark" : "plus"))
        }
        if !onAlbum, song.albumId != nil { rows.append(.action(id: "album", label: String(localized: "Zum Album"), symbol: "square.stack")) }
        return rows + Self.artists(song.artists, first: song.artistId)
    }

    fileprivate func run(_ id: String, push: @MainActor (MusicRoute) -> Void) {
        switch id {
        case "next": next()
        case "queue": queue()
        case "mix": mix()
        case "heart": heart?()
        case "playlist": AppCore.shared.session.playlistEditModel().openAdd(.songs(ids: [song.track]))
        case "album": if let album = song.albumId { push(.album(id: album)) }
        default: Self.open(id, push: push)
        }
    }

    /// One way for each artist with a page.
    fileprivate static func artists(_ artists: [ArtistRef], first: String?) -> [SwiftlyMenuRowSpec] {
        let known = artists.compactMap { one in one.id.map { (id: $0, name: one.name) } }
        if known.isEmpty, let first { return [.action(id: artist + first, label: String(localized: "Zum Künstler"), symbol: "person")] }
        return known.map { .action(id: artist + $0.id, label: String(localized: "Zu \($0.name)"), symbol: "person") }
    }

    fileprivate static func open(_ id: String, push: @MainActor (MusicRoute) -> Void) {
        if id.hasPrefix(artist) { push(.artist(id: String(id.dropFirst(artist.count)))) }
    }
}

/// **An album, a playlist or an artist on a long press**, without its page: the core reads the songs itself
/// (`CollectionPlayModel`). Anything else has no menu.
@MainActor
private enum MusicTVTileActions {
    static func rows(_ entry: MusicTVEntry) -> [SwiftlyMenuRowSpec] {
        var rows: [SwiftlyMenuRowSpec] = [
            .action(id: "play", label: String(localized: "Abspielen"), symbol: "play.fill"),
            .action(id: "shuffle", label: String(localized: "Zufall"), symbol: "shuffle"),
        ]
        if entry.isArtist { return rows }
        rows += [
            .action(id: "next", label: String(localized: "Als Nächstes"), symbol: "forward.end"),
            .action(id: "queue", label: String(localized: "Ans Ende der Warteschlange"), symbol: "music.note.list"),
            .action(id: "playlist", label: String(localized: "Zu Playlist hinzufügen"), symbol: "plus"),
        ]
        if let heart = entry.favourite, case .collection(let collection) = entry.target, collection.kind == .album {
            rows.append(.action(id: heart ? "unheart" : "heart", label: String(localized: "Merken (Musik)"), symbol: heart ? "checkmark" : "plus"))
        }
        return rows + MusicTVSongActions.artists(entry.artists, first: entry.artistId)
    }

    static func run(_ id: String, _ kind: CollectionKind, _ key: String, push: @MainActor (MusicRoute) -> Void) {
        let session = AppCore.shared.session
        func act(_ action: CollectionAction) {
            AlbumOpen.cancelAll()   // a newer press replaces a single that is still loading
            session.collectionPlayModel().run(action, kind: kind, id: key)
        }
        func start(_ action: CollectionAction) {
            MusicTVPlay.shared.cancel()
            act(action)
        }
        switch id {
        case "play": start(.play)
        case "shuffle": start(.shuffle)
        case "next": act(.playNext)
        case "queue": act(.addToQueue)
        case "heart", "unheart": session.collectionPlayModel().run(id == "heart" ? .favourite : .unfavourite, kind: kind, id: key)
        case "playlist": session.playlistEditModel().openAdd(kind == .album ? .album(id: key) : .playlist(id: key))
        default: MusicTVSongActions.open(id, push: push)
        }
    }
}

private struct MusicTVSongMenu: ViewModifier {
    let actions: MusicTVSongActions?
    @Environment(\.musicPush) private var push

    func body(content: Content) -> some View {
        if let actions {
            content.swiftlyPressMenu(shape: .small, rows: { actions.rows }, run: { actions.run($0, push: push) })
        } else {
            content
        }
    }
}

private struct MusicTVTileMenu: ViewModifier {
    let entry: MusicTVEntry
    @Environment(\.musicPush) private var push

    func body(content: Content) -> some View {
        if case .collection(let collection) = entry.target, collection.kind != .audiobook {
            content.swiftlyPressMenu(rows: { MusicTVTileActions.rows(entry) },
                                     run: { MusicTVTileActions.run($0, collection.kind, collection.id, push: push) })
        } else {
            content
        }
    }
}

extension View {
    /// The long-press menu of a song's row; none without `actions`.
    func musicTVSongMenu(_ actions: MusicTVSongActions?) -> some View { modifier(MusicTVSongMenu(actions: actions)) }
    /// The long-press menu of a tile.
    func musicTVTileMenu(_ entry: MusicTVEntry) -> some View { modifier(MusicTVTileMenu(entry: entry)) }
}
