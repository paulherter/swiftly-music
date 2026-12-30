import SwiftlyMusicCore
import SwiftUI

/// **A page gets its songs before it opens** (iPad and Mac). The core answers for what it knows within a few milliseconds,
/// but a page that asks once it stands is built twice: empty, and again with everything in it, just when it should move.
/// So the way to it asks first and opens the page with the answer. An answer that takes longer is not waited for.
@MainActor
final class WideAhead {
    static let shared = WideAhead()

    /// What a tap may wait at most: not felt, and longer than the core needs for a page it knows.
    private static let patience: Duration = .milliseconds(80)   // token-lint: allow waiting time
    /// The page has taken its model long before; a page that never came must not hold it.
    private static let keeps: Duration = .seconds(2)            // token-lint: allow keeping time

    private var made: [MusicRoute: AnyObject] = [:]
    private var turn = 0

    /// The model `route`'s page starts with, if the way to it has asked for it.
    func model<Model: AnyObject>(_ route: MusicRoute, as _: Model.Type = Model.self) -> Model? { made[route] as? Model }

    /// Runs `open` as soon as the page's content is there, at the latest after `patience`. The last tap counts.
    func open(_ route: MusicRoute, _ open: @escaping @MainActor () -> Void) {
        turn += 1
        let mine = turn
        guard let start = start(route) else { return open() }
        let go: @MainActor () -> Void = { [self] in
            guard turn == mine else { return }
            turn += 1
            open()
        }
        Task { await start(); go() }
        Task { try? await Task.sleep(for: Self.patience); go() }
        Task { try? await Task.sleep(for: Self.keeps); made[route] = nil }
    }

    private func start(_ route: MusicRoute) -> (@MainActor () async -> Void)? {
        let session = AppCore.shared.session
        func list(_ model: TrackListModel) -> @MainActor () async -> Void { made[route] = model; return { await model.start() } }
        switch route {
        case .album(let id):
            let model = session.albumModel(albumId: id)
            made[route] = model
            return { await model.start() }
        case .artist(let id):
            let model = session.artistModel(artistId: id)
            made[route] = model
            return { await model.start() }
        case .playlist(let id): return list(session.playlistModel(playlistId: id))
        case .favourites: return list(session.playlistModel(playlistId: nil))
        case .mix(let target): return list(session.mixModel(target: target))
        case .artistTop(let id, let name): return list(session.artistTopModel(artistId: id, name: name))
        default: return nil
        }
    }
}
