import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore
import os

/// **What a tap on an album means, in one place.**
///
/// A single (the core says `trackCount == 1`) has no page: the tap plays it at once, the way Spotify does. An album
/// with more tracks, or one whose count the server did not tell (`nil`), opens its page as always. Every screen that
/// shows an album calls `open(id:trackCount:push:)`; the "Album öffnen" entry of a long-press menu calls
/// `openPage(id:push:)`, so a single can still be reached.
///
/// Playing a single without its page: the album model is made and loaded like the page would, and as soon as it holds
/// the track it plays it. Should the load fail or take too long, the page opens instead (it shows the error and the
/// retry button), so a tap never ends in nothing.
@MainActor
enum AlbumOpen {
    private static let log = Logger(subsystem: "de.paulherter.swiftly.music", category: "open")
    /// How long a single may take to load before the page is opened instead.
    private static let giveUp: Duration = .seconds(8)   // token-lint: allow load timeout, not a visual value
    private static var running: [String: Task<Void, Never>] = [:]

    /// Drops every single that is still loading: the user went to another tab or started something else, so neither the
    /// single nor the page may come after it.
    static func cancelAll() {
        for task in running.values { task.cancel() }
        running = [:]
        SingleLoading.shared.id = nil
    }

    /// Songs on their way into the queue from a long-press menu. Apart from `running`: they open and start nothing, so going
    /// elsewhere meanwhile must not drop what the user asked for.
    private static var queueing: [String: Task<Void, Never>] = [:]

    /// What is asked to play without its page and still loads: an artist from a long-press menu, a list from its tile on the Mac.
    /// Like the core's own wishes it survives going elsewhere and ends with a newer play.
    private static var wish: (key: String, task: Task<Void, Never>)?

    private static func cancelWish() {
        wish?.task.cancel()
        wish = nil
    }

    /// A newer play replaces every one that still loads: the last tap wins, however late an older answer comes. A collection
    /// handed to the core right after replaces the older ones there by itself.
    static func newestPlay(core: Bool = true) {
        cancelAll()
        cancelWish()
        if core { AppCore.shared.session.collectionPlayModel().cancelPlays() }
    }

    /// Runs `work` as the newest play; a second tap on the same while it loads changes nothing.
    static func playWish(_ key: String, work: @escaping @MainActor () async -> String?) {
        guard wish?.key != key else { return }
        newestPlay()
        wish = (key, Task { @MainActor in
            let problem = await work()
            guard !Task.isCancelled else { return }
            wish = nil
            if let problem { AppCore.shared.session.playlistEditModel().show(problem) }
        })
    }

    /// Everything still loading belongs to the old account.
    static func accountChanged() {
        cancelAll()
        cancelWish()
        for task in queueing.values { task.cancel() }
        queueing = [:]
    }

    /// Runs `work` once per `key` at a time; the problem it returns shows as the app's short note.
    static func queueUp(_ key: String, work: @escaping @MainActor () async -> String?) {
        guard queueing[key] == nil else { return }   // a second tap while it loads changes nothing
        queueing[key] = Task { @MainActor in
            let problem = await work()
            guard !Task.isCancelled else { return }
            queueing[key] = nil
            if let problem { AppCore.shared.session.playlistEditModel().show(problem) }
        }
    }

    /// A tap on an album tile or row.
    static func open(id: String, trackCount: UInt32?, push: @escaping @MainActor (MusicRoute) -> Void) {
        guard trackCount == 1 else {
            push(.album(id: id))
            return
        }
        playNow(id: id, push: push)
    }

    /// The page, whatever the track count ("Album öffnen").
    static func openPage(id: String, push: @MainActor (MusicRoute) -> Void) { push(.album(id: id)) }

    /// Loads the album and starts it from the first track; the page opens only when that fails (also the proof runs call it).
    static func playNow(id: String, push: @escaping @MainActor (MusicRoute) -> Void) {
        guard running[id] == nil else { return }   // a second tap while it loads changes nothing
        newestPlay()
        SwiftlyHaptics.tap(.light)   // the tap answers at once; the load below can take a while
        let session = AppCore.shared.session
        let model = session.albumModel(albumId: id)
        let before = QueueStand(session.player?.queue.rows)
        running[id] = Task { @MainActor in
            // A slow line: after a blink the tile or row says that it has heard the tap.
            let sign = Task { @MainActor in
                guard (try? await Task.sleep(for: SingleLoading.after)) != nil, !Task.isCancelled, running[id] != nil else { return }
                SingleLoading.shared.id = id
            }
            defer {
                sign.cancel()
                if !Task.isCancelled {
                    running[id] = nil
                    if SingleLoading.shared.id == id { SingleLoading.shared.id = nil }
                }
            }
            let watch = Task { await model.observe() }
            defer { watch.cancel() }
            await model.start()   // the core's load restores from its database: never on the tap's main-thread turn
            let deadline = ContinuousClock.now + giveUp
            var outcome = Outcome.pending
            while outcome == .pending, ContinuousClock.now < deadline, !Task.isCancelled {
                if before.replaced(by: session.player) { cancelAll(); break }
                outcome = Outcome(model.view.screen)
                if outcome == .pending { try? await Task.sleep(for: .milliseconds(40)) }   // token-lint: allow load poll
            }
            if Task.isCancelled {
                log.notice("single dropped, the user went elsewhere id=\(id, privacy: .public)")
                return
            }
            switch outcome {
            case .loaded:
                model.playAll()
                session.recentChanged()
                log.notice("single started without a page id=\(id, privacy: .public)")
                print("[music-ui] single started without a page id=\(id)")
            case .pending, .unplayable:
                log.notice("single not played, page opened instead id=\(id, privacy: .public)")
                print("[music-ui] single not played, page opened instead id=\(id)")
                push(.album(id: id))
            }
        }
    }

    private enum Outcome {
        case pending, loaded, unplayable

        init(_ screen: SwiftlyMusicCore.AlbumScreen) {
            switch screen {
            case .loading: self = .pending
            case .loaded: self = .loaded
            case .empty, .error: self = .unplayable
            }
        }
    }
}

/// **Whether the user started something else while a play was loading.** A new queue brings entries of its own; the song before it
/// running out, a skip or a song put behind it do not.
struct QueueStand {
    private let entries: Set<UInt64>

    init(_ rows: [QueueRow]?) { entries = Set((rows ?? []).map(\.entry)) }

    @MainActor
    func replaced(by player: PlayerModel?) -> Bool { replaced(by: player?.queue.rows, waits: player?.waitsPaused == true) }

    /// A new queue holds none of the old entries; an empty one is nobody's choice, and neither is the last queue that comes
    /// back paused after the launch (`waits`).
    func replaced(by rows: [QueueRow]?, waits: Bool = false) -> Bool {
        guard let rows, !rows.isEmpty, !(entries.isEmpty && waits) else { return false }
        return !rows.contains { entries.contains($0.entry) }
    }
}

/// The single that was tapped and still loads: its tile or row stands dimmed until it plays.
@MainActor
@Observable
final class SingleLoading {
    static let shared = SingleLoading()
    fileprivate(set) var id: String?
    static let after: Duration = .milliseconds(300)   // token-lint: allow a fast answer shows nothing
}

/// Reads `SingleLoading` alone, so a tap redraws no tile's content.
private struct SingleLoadingDim: ViewModifier {
    let id: String?

    func body(content: Content) -> some View {
        let loads = id != nil && SingleLoading.shared.id == id
        content
            .opacity(loads ? 0.5 : 1)   // token-lint: allow while the answer is on its way, as Suche's old hits
            .animation(SwiftlyMotion.animation(.quick, reduceMotion: Theme.motionReduced), value: loads)
    }
}

extension Tile {
    /// A tap: a single plays, everything else opens its page.
    @MainActor func open(push: @escaping @MainActor (MusicRoute) -> Void) {
        if case .collection(let collection) = target, collection.kind == .album {
            AlbumOpen.open(id: collection.id, trackCount: trackCount, push: push)
        } else if let route {
            push(route)
        }
    }
}

extension EntityRow {
    /// A tap on a library or search row that is not a song: a single plays, everything else opens its page.
    @MainActor func open(push: @escaping @MainActor (MusicRoute) -> Void) {
        if kind == .album {
            AlbumOpen.open(id: id, trackCount: trackCount, push: push)
        } else if let route {
            push(route)
        }
    }
}

#if !os(tvOS)
/// The long-press menu of an album, a playlist or an artist: playing first, as on its page, then the entries of the page's "…" in
/// the same order. "Album öffnen" always opens the page, also for a single that a tap plays. Anything else has no menu.
private struct CollectionMenu: ViewModifier {
    let route: MusicRoute?
    /// The shape of the lifted preview in the shared package menu.
    let shape: SwiftlyPressMenuShape
    let place: String
    /// Set where a playlist may be renamed and deleted from its row.
    let editName: String?
    /// Where the download stands; `nil` where the tile does not know it: the menu then has no such row.
    let download: DownloadState?
    /// The heart as the tile knows it; `nil`: it does not, and the menu has no such row (iPad and Mac only).
    let favourite: Bool?
    /// The artist's page, where the tile knows it (iPad and Mac only).
    let artistID: String?
    @Environment(\.musicPush) private var push
    @Environment(\.swiftlyZoomPick) private var pick
    @Environment(\.wide) private var wide

    private var isAlbum: Bool { if case .album = route { true } else { false } }
    private var isPlaylist: Bool { if case .playlist = route { true } else { false } }
    private var isArtist: Bool { if case .artist = route { true } else { false } }
    private var albumID: String? { if case .album(let id) = route { id } else { nil } }

    private var rows: [SwiftlyMenuRowSpec] { wide ? wideRows : phoneRows }

    /// iPad and Mac: what plays it, what is kept of it, what changes it, a line between them.
    private var wideRows: [SwiftlyMenuRowSpec] {
        var rows: [SwiftlyMenuRowSpec] = [.action(id: "play", label: String(localized: "Abspielen"), symbol: "play.fill"),
                                          .action(id: "shuffle", label: String(localized: "Zufall"), symbol: "shuffle")]
        guard !isArtist else { return rows }
        rows += [.action(id: "next", label: String(localized: "Als Nächstes"), symbol: "forward.end"),
                 .action(id: "queue", label: String(localized: "Ans Ende der Warteschlange"), symbol: "music.note.list"),
                 .divider,   // the shared press menu tells rows apart by id: one line at most
                 .action(id: "playlist", label: String(localized: "Zu Playlist hinzufügen"), symbol: "plus")]
        if let favourite, isAlbum { rows.append(.action(id: "heart", label: String(localized: "Merken (Musik)"), symbol: favourite ? "checkmark" : "plus")) }
        if let load = loading { rows.append(.action(id: "download", label: load.label, symbol: load.symbol)) }
        if artistID != nil { rows.append(.action(id: "artist", label: String(localized: "Zum Künstler"), symbol: "person")) }
        // A single's cover plays it: only here is the way to its page.
        if isAlbum { rows.append(.action(id: "open", label: String(localized: "Album öffnen"), symbol: "chevron.right")) }
        if isPlaylist, editName != nil {
            rows += [.action(id: "rename", label: String(localized: "Umbenennen"), symbol: "pencil"),
                     .action(id: "delete", label: String(localized: "Playlist löschen"), symbol: "trash", destructive: true)]
        }
        return rows
    }

    private var phoneRows: [SwiftlyMenuRowSpec] {
        var rows: [SwiftlyMenuRowSpec] = isAlbum ? [.action(id: "open", label: String(localized: "Album öffnen"), symbol: "chevron.right")] : []
        rows += [.action(id: "play", label: String(localized: "Abspielen (Musik)"), symbol: "play.fill"),
                 .action(id: "shuffle", label: String(localized: "Zufällig"), symbol: "shuffle")]
        guard !isArtist else { return rows }
        rows += [.action(id: "playlist", label: String(localized: "Zu Playlist hinzufügen"), symbol: "plus"),
                 .action(id: "next", label: String(localized: "Als Nächstes"), symbol: "forward.end"),
                 .action(id: "queue", label: String(localized: "Ans Ende der Warteschlange"), symbol: "music.note.list")]
        if let load = loading { rows.append(.action(id: "download", label: load.label, symbol: load.symbol)) }
        if isPlaylist, editName != nil {
            rows += [.action(id: "rename", label: String(localized: "Umbenennen"), symbol: "pencil"),
                     .action(id: "delete", label: String(localized: "Playlist löschen"), symbol: "trash", destructive: true)]
        }
        return rows
    }

    /// The collection as the core's download and play intents name it.
    private var collection: (kind: CollectionKind, id: String)? {
        switch route {
        case .album(let id): (.album, id)
        case .playlist(let id): (.playlist, id)
        default: nil
        }
    }

    private var loading: DownloadAction? {
        guard let download, let collection else { return nil }
        let act = AppCore.shared.session.collectionPlayModel()
        return DownloadAction(state: download, load: { act.run(.download, kind: collection.kind, id: collection.id) },
                              remove: { act.run(.removeDownload, kind: collection.kind, id: collection.id) })
    }

    func body(content: Content) -> some View {
        if isAlbum || isPlaylist || isArtist { content.modifier(SingleLoadingDim(id: albumID)).swiftlyPressMenu(shape: shape, rows: { rows }, run: run) } else { content }
    }

    private func run(_ id: String) {
        guard let route else { return }
        let edit = AppCore.shared.session.playlistEditModel()
        switch (id, route) {
        case ("open", _): openPage()
        case ("artist", _): if let artistID { push(.artist(id: artistID)) }
        case ("heart", _):
            guard let collection else { return }
            SwiftlyHaptics.tap(.light)
            AppCore.shared.session.collectionPlayModel().run(favourite == true ? .unfavourite : .favourite, kind: collection.kind, id: collection.id)
        case ("play", .artist(let artist)), ("shuffle", .artist(let artist)):
            SwiftlyHaptics.tap(.light)
            let shuffled = id == "shuffle"
            AlbumOpen.playWish("\(id) \(route)") { await Self.play(artist: artist, shuffled: shuffled) }
        case ("play", _), ("shuffle", _):
            guard let collection else { return }
            SwiftlyHaptics.tap(.light)
            AlbumOpen.newestPlay(core: false)
            AppCore.shared.session.collectionPlayModel().run(id == "play" ? .play : .shuffle, kind: collection.kind, id: collection.id)
        case ("download", _):
            SwiftlyHaptics.tap(.light)
            guard let loading else { return }
            // As on the page: what leaves the device is asked for first.
            switch loading.state {
            case .notLoaded, .failed, .waiting, .loading: loading.run()
            case .loaded:
                edit.confirm(title: String(localized: "Download entfernen?"), message: RemoveDownloadSheet.note(isAlbum ? .album : .playlist),
                             actionLabel: String(localized: "Entfernen")) { loading.run() }
            }
        case ("playlist", .album(let album)): edit.openAdd(.album(id: album))
        case ("playlist", .playlist(let playlist)): edit.openAdd(.playlist(id: playlist))
        case ("next", _), ("queue", _):
            SwiftlyHaptics.tap(.light)
            let next = id == "next"
            AlbumOpen.queueUp("\(id) \(route)") { await Self.enqueue(route, next: next) }
        case ("rename", .playlist(let playlist)):
            edit.ask(title: String(localized: "Umbenennen"), button: String(localized: "Sichern"), initial: editName ?? "") { edit.rename(playlist, name: $0) }
        case ("delete", .playlist(let playlist)): edit.askDelete(playlist, name: editName ?? "")
        default: break
        }
    }

    private func openPage() {
        guard let route else { return }
        pick?.note(route, row: place)
        push(route)
    }

    /// The songs into the queue without their page: its model loads as the page would, then takes the one intent. Returns
    /// why it did not work, in words; `nil` once they are in.
    private static func enqueue(_ route: MusicRoute, next: Bool) async -> String? {
        let session = AppCore.shared.session
        switch route {
        case .album(let id):
            let model = session.albumModel(albumId: id)
            let watch = Task { await model.observe() }
            defer { watch.cancel() }
            await model.start()
            let problem = await Self.problem(lost: String(localized: "Album nicht geladen")) {
                switch model.view.screen {
                case .loading: .pending
                case .loaded: .loaded
                case .empty(_, let title): .problem(title)
                case .error(let message, _): .problem(message)
                }
            }
            if let problem { return problem }
            if next { model.playNext() } else { model.addToQueue() }
        case .playlist(let id):
            let model = session.playlistModel(playlistId: id)
            let watch = Task { await model.observe() }
            defer { watch.cancel() }
            await model.start()
            let problem = await Self.problem(lost: String(localized: "Playlist nicht geladen")) {
                switch model.view.screen {
                case .loading: .pending
                case .loaded: .loaded
                case .empty(_, let title): .problem(title)
                case .error(let message, _): .problem(message)
                }
            }
            if let problem { return problem }
            if next { model.playAllNext() } else { model.addAllToQueue() }
        default: break
        }
        return nil
    }

    /// An artist plays what their page plays: the top songs, or the albums while nothing was heard yet. The core's own play of an
    /// artist is only the same for the shuffle: it takes ten times the top songs, and refuses an artist nobody heard yet.
    private static func play(artist: String, shuffled: Bool) async -> String? {
        let session = AppCore.shared.session
        let before = QueueStand(session.player?.queue.rows)
        let model = session.artistModel(artistId: artist)
        let watch = Task { await model.observe() }
        defer { watch.cancel() }
        await model.start()
        let problem = await Self.problem(lost: String(localized: "Künstler nicht geladen")) {
            switch model.view.screen {
            case .loading: .pending
            case .loaded: .loaded
            case .error(let message, _): .problem(message)
            }
        }
        // Another queue started while the artist loaded, or a newer tap came: the user chose something else.
        guard !Task.isCancelled, !before.replaced(by: session.player) else { return nil }
        if let problem { return problem }
        if shuffled, model.view.outage == nil, case .loaded(_, _, let albums, let singles, _, _, _) = model.view.screen, !(albums.isEmpty && singles.isEmpty) {
            // All songs load once more: there the core lets a newer play win. What lies on the device, and a guest without an
            // album of their own, only the page's model knows.
            session.collectionPlayModel().run(.shuffle, kind: .artist, id: artist)
            return nil
        }
        if shuffled { model.shuffle() } else { model.playTop() }
        session.recentChanged()
        return nil
    }

    private enum Answer { case pending, loaded, problem(String) }

    /// Waits for the page's answer: `nil` once it is loaded, otherwise the core's words. The core ends every load itself, the
    /// deadline only guards against a lost one (`lost`).
    private static func problem(lost: String, _ state: @MainActor () -> Answer) async -> String? {
        let deadline = ContinuousClock.now + .seconds(25)   // token-lint: allow load timeout, not a visual value
        while ContinuousClock.now < deadline, !Task.isCancelled {
            switch state() {
            case .loaded: return nil
            case .problem(let words): return words
            case .pending: try? await Task.sleep(for: .milliseconds(40))   // token-lint: allow load poll
            }
        }
        return lost
    }
}

extension View {
    /// The long-press menu of an album, playlist or artist tile or row; nothing for any other page. Tiles pass `.tile`, rows
    /// `.small`; `place` is the zoom place of the tile (`musicZoomSource`), `download` what the tile knows about its download.
    func collectionMenu(_ route: MusicRoute?, shape: SwiftlyPressMenuShape, place: String, editName: String? = nil,
                        download: DownloadState? = nil, favourite: Bool? = nil, artistID: String? = nil) -> some View {
        modifier(CollectionMenu(route: route, shape: shape, place: place, editName: editName, download: download, favourite: favourite, artistID: artistID))
    }
}
#endif

extension TileTarget {
    /// The library album a tile points to, if it is one.
    var albumId: String? {
        if case .collection(let collection) = self, collection.kind == .album { collection.id } else { nil }
    }
}

extension PlayerModel {
    /// Another song than `before` was started since. The last queue coming back after the launch waits paused: nobody chose it.
    func startedAnother(than before: String?) -> Bool {
        guard now.trackId != before else { return false }
        return before != nil || !waitsPaused
    }

    /// Nothing plays or is about to: the state in which the last queue comes back.
    var waitsPaused: Bool {
        switch now.state {
        case .paused, .loading(autoplay: false): true
        default: false
        }
    }
}
