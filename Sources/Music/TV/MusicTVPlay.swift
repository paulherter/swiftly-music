import Observation
import SwiftUI
import SwiftlyMusicCore

/// **What a press on a tile does, and the remote's play button on it.**
///
/// Play starts what the tile stands for at once, without its page: the model is made and loaded as the page would, then takes
/// the one play intent. A press opens the page.
///
/// What the library lacks has neither: a press asks whether to request it (`asking`).
@MainActor
@Observable
final class MusicTVPlay {
    static let shared = MusicTVPlay()
    /// Why nothing plays, in the core's words; the root shows it as the package's toast.
    var problem: String?
    @ObservationIgnored private var running: Task<Void, Never>?
    /// How long a load may take before it counts as lost (the core ends its own loads earlier).
    private static let patience: Duration = .seconds(25)   // token-lint: allow load timeout, not a visual value

    /// A thing outside the library whose request panel is open; the root shows it.
    struct Asking {
        let key: String
        let title: String
        let send: @MainActor () -> Void
    }
    private(set) var asking: Asking?
    /// Whether the panel is open; what it asks for stays until the next one, so it does not empty while it closes.
    var asks = false

    /// The routes with a page on Apple TV (`MusicTVHome.page(_:)`).
    static func hasPage(_ route: MusicRoute) -> Bool {
        switch route {
        case .album, .playlist, .favourites, .mix, .artist, .genre, .rail, .artistTop, .artistAlbums, .outsideAlbum, .outsideArtist, .fetching: true
        default: false
        }
    }

    func press(_ entry: MusicTVEntry, push: @escaping @MainActor (MusicRoute) -> Void) {
        if let key = entry.outsideKey {
            // An album and an artist have a page with the button; a song is asked for in the panel.
            guard let page = HolenRoute.route(for: key) else { return ask(entry) }
            running?.cancel()
            AlbumOpen.cancelAll()
            return push(page)
        }
        guard let route = entry.target.route, Self.hasPage(route) else { return play(entry.target, push: push) }
        running?.cancel()
        if case .album(let id) = route {
            AlbumOpen.open(id: id, trackCount: entry.trackCount, push: push)
        } else {
            AlbumOpen.cancelAll()
            push(route)
        }
    }

    /// The panel "Anfragen" for a song the library lacks.
    func ask(_ entry: MusicTVEntry) {
        guard let key = entry.outsideKey else { return }
        asking = Asking(key: key, title: entry.title, send: { AppCore.shared.session.requests.request(key) })
        asks = true
    }

    /// The tile's menu starts something: a tile that still loads must not come in before it.
    func cancel() { running?.cancel() }

    func play(_ target: TileTarget, push: @escaping @MainActor (MusicRoute) -> Void) {
        running?.cancel()
        AlbumOpen.newestPlay()
        problem = nil
        let session = AppCore.shared.session
        switch target {
        case .collection(let collection):
            switch collection.kind {
            case .album: AlbumOpen.playNow(id: collection.id, push: push)
            case .artist: start(session.artistModel(artistId: collection.id))
            case .playlist: start(session.playlistModel(playlistId: collection.id))
            case .audiobook: break
            }
        case .favourites: start(session.playlistModel(playlistId: nil))
        case .mix(let mix): start(session.mixModel(target: mix))
        case .genre(let name): start(session.genreModel(genre: name))
        case .outside: break
        }
    }

    private enum Answer { case pending, ready, problem(String) }

    private func start(_ model: TrackListModel) {
        run(load: { await model.start() }, observe: { await model.observe() }, answer: {
            switch model.view.screen {
            case .loading: .pending
            case .loaded: .ready
            case .empty(_, let title): .problem(title)
            case .error(let message, _): .problem(message)
            }
        }, notice: { model.view.notice }, play: { model.playAll() })
    }

    private func start(_ model: ArtistModel) {
        run(load: { await model.start() }, observe: { await model.observe() }, answer: {
            switch model.view.screen {
            case .loading: .pending
            case .loaded: .ready
            case .error(let message, _): .problem(message)
            }
        }, notice: { model.view.notice }, play: {
            // Without top songs "play top" has nothing to start; the shuffle takes everything the artist has.
            if case .loaded(_, let top, _, _, _, _, _) = model.view.screen, top.isEmpty { model.shuffle() } else { model.playTop() }
        })
    }

    private func start(_ model: GenreModel) {
        run(load: { await model.start() }, observe: { await model.observe() }, answer: {
            switch model.view.screen {
            case .loading: .pending
            case .loaded: .ready
            case .empty(_, let title): .problem(title)
            case .error(let message, _): .problem(message)
            }
        }, notice: { model.view.notice }, play: { model.playMix() })
    }

    private func run(load: @escaping @MainActor () async -> Void, observe: @escaping @MainActor () async -> Void,
                     answer: @escaping @MainActor () -> Answer, notice: @escaping @MainActor () -> String?,
                     play: @escaping @MainActor () -> Void) {
        let session = AppCore.shared.session
        // Another song starting while this loads means the user chose something else.
        let playing = session.player?.now.trackId
        running = Task { @MainActor in
            let watch = Task { @MainActor in await observe() }
            defer { watch.cancel() }
            await load()
            var asked = false
            let deadline = ContinuousClock.now + Self.patience
            // Until the music is there: an artist's shuffle and a genre's mix fetch their songs after the intent, and say in
            // the notice when that fails. The model lives until then.
            while !Task.isCancelled, ContinuousClock.now < deadline, session.player?.startedAnother(than: playing) != true {
                if asked {
                    if let words = notice() { problem = words; return }
                } else {
                    switch answer() {
                    case .pending: break
                    case .problem(let words): problem = words; return
                    case .ready: asked = true; play()
                    }
                }
                try? await Task.sleep(for: .milliseconds(40))   // token-lint: allow load poll
            }
            if asked, !Task.isCancelled { session.recentChanged() }
        }
    }
}

/// **What the remote's play key does where the focus stands.** Of several `onPlayPauseCommand` above one another tvOS 27 runs
/// the outermost, so the app has one, at its root, and a place that wants the key for itself leaves its action here.
@MainActor
final class MusicTVPlayKey {
    static let shared = MusicTVPlayKey()
    private var owner: UUID?
    private(set) var action: (() -> Void)?

    fileprivate func take(_ id: UUID, _ action: @escaping () -> Void) {
        owner = id
        self.action = action
    }

    /// The next place may have taken it already: only the owner gives it back.
    fileprivate func leave(_ id: UUID) {
        guard owner == id else { return }
        owner = nil
        action = nil
    }
}

private struct MusicTVPlayKeyTaker: ViewModifier {
    let active: Bool
    let action: () -> Void
    @State private var id = UUID()

    func body(content: Content) -> some View {
        content
            .onChange(of: active, initial: true) { _, active in
                if active { MusicTVPlayKey.shared.take(id, action) } else { MusicTVPlayKey.shared.leave(id) }
            }
            .onDisappear { MusicTVPlayKey.shared.leave(id) }
    }
}

extension View {
    /// The remote's play key does this while `active` (the focus stands here), instead of pausing the song.
    func musicTVPlayKey(_ active: Bool, perform action: @escaping () -> Void) -> some View {
        modifier(MusicTVPlayKeyTaker(active: active, action: action))
    }
}
