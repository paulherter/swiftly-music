import Foundation
import Observation

/// The `@MainActor @Observable` adapter of `ArtistVm` (Künstler): head, Top-Songs, albums, singles. It follows the
/// player's song like the album page does.
@MainActor
@Observable
public final class ArtistModel {
    public private(set) var view: ArtistView

    @ObservationIgnored private let vm: ArtistVm
    @ObservationIgnored private let player: PlayerVm?
    @ObservationIgnored private let seen: UInt64

    public init(vm: ArtistVm, player: PlayerVm? = nil) {
        self.vm = vm
        self.player = player
        seen = vm.version()
        view = vm.view()
    }

    /// Plugs in the releases the library lacks (a Swiftly Engine); before the first `load`.
    public func setMissingReleases(_ requests: RequestsModel) { vm.setMissingReleases(requests: requests.vm) }
    /// "Album holen": asks the Engine for one missing release (`MissingRelease.key`).
    public func requestMissing(_ key: String) { vm.send(intent: .requestMissing(key: key)) }
    /// "Alle holen": every missing release that was not asked for yet.
    public func getAllMissing() { vm.send(intent: .getAllMissing) }
    public func load() { vm.send(intent: .load) }
    /// The first look, off the main thread: the core's `load` restores from its database inside `send` (a hitch when it
    /// ran in the page's first frame). The view is read again on the main actor afterwards.
    public func start() async {
        let vm = vm
        await Task.detached(priority: .userInitiated) { vm.send(intent: .load) }.value
        view = vm.view()
    }
    public func retry() { vm.send(intent: .retry) }
    /// Plays the Top-Songs.
    public func playTop() { vm.send(intent: .playTop) }
    /// Every song of the artist, shuffled.
    public func shuffle() { vm.send(intent: .shuffle) }
    public func play(from index: Int) { vm.send(intent: .playFrom(index: UInt32(clamping: index))) }
    /// A heart was tapped: the host plans the smart downloads again (favourites are one of their kinds).
    @ObservationIgnored public var onFavouritesChanged: (() -> Void)?
    public func toggleSongHeart(_ index: Int) { vm.send(intent: .toggleSongHeart(index: UInt32(clamping: index))); onFavouritesChanged?() }
    /// One top song (`SongRow.index`): Als Nächstes, Zur Warteschlange, Mix zu diesem Song.
    public func downloadSong(_ index: Int) { vm.send(intent: .downloadSong(index: UInt32(clamping: index))) }
    public func removeSongDownload(_ index: Int) { vm.send(intent: .removeSongDownload(index: UInt32(clamping: index))) }
    public func songPlayNext(_ index: Int) { vm.send(intent: .songPlayNext(index: UInt32(clamping: index))) }
    public func songAddToQueue(_ index: Int) { vm.send(intent: .songAddToQueue(index: UInt32(clamping: index))) }
    public func songMix(_ index: Int) { vm.send(intent: .songMix(index: UInt32(clamping: index))) }
    public func toggleArtistHeart() { vm.send(intent: .toggleArtistHeart) }
    public func dismissNotice() { vm.send(intent: .dismissNotice) }

    @discardableResult
    public func coverSeen(rgba: Data, width: Int, height: Int) -> CoverTint? {
        vm.coverSeen(rgba: rgba, width: UInt32(clamping: width), height: UInt32(clamping: height))
    }

    /// Returns when the calling Task is cancelled.
    public func observe() async {
        async let own: Void = observeView()
        async let playing: Void = followPlaying(player: player) { [vm] id in vm.send(intent: .setPlaying(trackId: id)) }
        _ = await (own, playing)
    }

    private func observeView() async {
        let bit = partPageView()
        await followView(from: seen, part: bit, changed: { [vm] seen in try await vm.changed(seen: seen) }, read: { [vm] in vm.view() }) { view = $0 }
    }
}
