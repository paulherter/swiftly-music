import Foundation
import Observation

/// The `@MainActor @Observable` adapter of `AlbumVm`. Besides its own view it follows the player's
/// song and forwards the playing track id (`.setPlaying`), so the row of the song that plays is marked.
@MainActor
@Observable
public final class AlbumModel {
    public private(set) var view: AlbumView

    @ObservationIgnored private let vm: AlbumVm
    @ObservationIgnored private let player: PlayerVm?
    @ObservationIgnored private var seen: UInt64

    public init(vm: AlbumVm, player: PlayerVm? = nil) {
        self.vm = vm
        self.player = player
        self.seen = vm.version()
        self.view = vm.view()
    }

    public func load() { vm.send(intent: .load) }
    /// The first look, off the main thread: the core's `load` restores from its database inside `send` (a hitch when it
    /// ran in the page's first frame). The view is read again on the main actor afterwards.
    public func start() async {
        let vm = vm
        await Task.detached(priority: .userInitiated) { vm.send(intent: .load) }.value
        view = vm.view()
    }
    public func retry() { vm.send(intent: .retry) }
    public func playAll() { vm.send(intent: .playAll) }
    public func shuffle() { vm.send(intent: .shuffle) }
    /// "Als Nächstes" / "Zur Warteschlange" of the page menu.
    public func playNext() { vm.send(intent: .playNext) }
    public func addToQueue() { vm.send(intent: .addToQueue) }
    public func play(from index: Int) { vm.send(intent: .playFrom(index: UInt32(clamping: index))) }
    /// A heart was tapped: the host plans the smart downloads again (favourites are one of their kinds).
    @ObservationIgnored public var onFavouritesChanged: (() -> Void)?
    public func toggleFavourite(_ heart: Heart) { vm.send(intent: .toggleFavourite(heart: heart)); onFavouritesChanged?() }
    /// One track (`TrackRow.index`): Als Nächstes, Zur Warteschlange, Mix zu diesem Song.
    public func songPlayNext(_ index: Int) { vm.send(intent: .songPlayNext(index: UInt32(clamping: index))) }
    public func songAddToQueue(_ index: Int) { vm.send(intent: .songAddToQueue(index: UInt32(clamping: index))) }
    public func songMix(_ index: Int) { vm.send(intent: .songMix(index: UInt32(clamping: index))) }
    public func dismissNotice() { vm.send(intent: .dismissNotice) }
    /// The download button of the head (`view.head.download`): "Laden" puts the whole album on the device (also the
    /// retry after `.failed`), "Download entfernen" takes it off. The core answers through the head's `download` state.
    public func download() { vm.send(intent: .download) }
    public func removeDownload() { vm.send(intent: .removeDownload) }
    /// "Laden" / "Download entfernen" in one row's menu (`TrackRow.index`, state in `TrackRow.download`).
    public func downloadSong(_ index: Int) { vm.send(intent: .downloadSong(index: UInt32(clamping: index))) }
    public func removeSongDownload(_ index: Int) { vm.send(intent: .removeSongDownload(index: UInt32(clamping: index))) }

    /// The tint feeder: the decoded cover of this album (the core takes the tint key from the head).
    @discardableResult
    public func coverSeen(rgba: Data, width: Int, height: Int) -> CoverTint? {
        vm.coverSeen(rgba: rgba, width: UInt32(clamping: width), height: UInt32(clamping: height))
    }

    /// Runs the view loop and, when a player is set, the loop that forwards the playing track.
    /// Returns when the calling Task is cancelled.
    public func observe() async {
        async let own: Void = observeView()
        async let playing: Void = followPlayer()
        _ = await (own, playing)
    }

    private func observeView() async {
        let viewBit = partAlbumView()
        await followView(from: seen, part: viewBit, changed: { [vm] seen in try await vm.changed(seen: seen) }, read: { [vm] in vm.view() }) { view = $0 }
    }

    private func followPlayer() async {
        await followPlaying(player: player) { [vm] id in vm.send(intent: .setPlaying(trackId: id)) }
    }
}
