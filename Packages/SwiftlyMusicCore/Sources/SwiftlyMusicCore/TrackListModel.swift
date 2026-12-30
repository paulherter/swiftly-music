import Foundation
import Observation

/// The `@MainActor @Observable` adapter of `PlaylistVm` (a playlist, or Lieblingssongs) and of `MixVm` (an artist or
/// genre mix): both run one engine in the core and speak the same `TrackListView` and `TrackListIntent`.
/// It follows the player's song and forwards the playing track id, so the row of the song that plays is marked.
@MainActor
@Observable
public final class TrackListModel {
    public private(set) var view: TrackListView

    @ObservationIgnored private let sendIntent: @Sendable (TrackListIntent) -> Void
    @ObservationIgnored private let read: @Sendable () -> TrackListView
    @ObservationIgnored private let wait: @Sendable (UInt64) async throws -> Change
    @ObservationIgnored private let feed: @Sendable (Data, UInt32, UInt32) -> CoverTint?
    @ObservationIgnored private let player: PlayerVm?
    @ObservationIgnored private let seen: UInt64

    public init(playlist vm: PlaylistVm, player: PlayerVm? = nil) {
        sendIntent = { vm.send(intent: $0) }
        read = { vm.view() }
        wait = { try await vm.changed(seen: $0) }
        feed = { vm.coverSeen(rgba: $0, width: $1, height: $2) }
        self.player = player
        seen = vm.version()
        view = vm.view()
    }

    public init(mix vm: MixVm, player: PlayerVm? = nil) {
        sendIntent = { vm.send(intent: $0) }
        read = { vm.view() }
        wait = { try await vm.changed(seen: $0) }
        feed = { vm.coverSeen(rgba: $0, width: $1, height: $2) }
        self.player = player
        seen = vm.version()
        view = vm.view()
    }

    public func load() { sendIntent(.load) }
    /// The first look, off the main thread (see `AlbumModel.start`).
    public func start() async {
        let send = sendIntent, read = read
        let first = await Task.detached(priority: .userInitiated) { send(.load); return read() }.value
        view = first
    }
    public func retry() { sendIntent(.retry) }
    public func playAll() { sendIntent(.playAll) }
    public func shuffle() { sendIntent(.shuffle) }
    public func play(from index: Int) { sendIntent(.playFrom(index: UInt32(clamping: index))) }
    /// Swipe action: the song at this row goes right behind the running one.
    public func playNext(at index: Int) { sendIntent(.playNext(index: UInt32(clamping: index))) }
    /// Swipe action: the song at this row goes to the end of the queue.
    public func addToQueue(at index: Int) { sendIntent(.addToQueue(index: UInt32(clamping: index))) }
    /// The whole list right behind the running song, or at the end of the queue.
    public func playAllNext() { sendIntent(.playAllNext) }
    public func addAllToQueue() { sendIntent(.addAllToQueue) }
    /// A heart was tapped: the host plans the smart downloads again (favourites are one of their kinds).
    @ObservationIgnored public var onFavouritesChanged: (() -> Void)?
    public func toggleSongHeart(_ index: Int) { sendIntent(.toggleSongHeart(index: UInt32(clamping: index))); onFavouritesChanged?() }
    public func songMix(at index: Int) { sendIntent(.songMix(index: UInt32(clamping: index))) }
    /// The heart of the playlist itself (only where the head carries one).
    public func togglePlaylistHeart() { sendIntent(.togglePlaylistHeart) }
    public func dismissNotice() { sendIntent(.dismissNotice) }
    /// The download button of a playlist (only where `view.head.download` is not nil): "Laden" puts the whole list on
    /// the device, "Download entfernen" takes it off. The core answers through the head's `download` state.
    public func download() { sendIntent(.download) }
    public func removeDownload() { sendIntent(.removeDownload) }
    /// "Laden" / "Download entfernen" in one row's menu (`SongRow.index`, state in `SongRow.download`).
    public func downloadSong(at index: Int) { sendIntent(.downloadSong(index: UInt32(clamping: index))) }
    public func removeSongDownload(at index: Int) { sendIntent(.removeSongDownload(index: UInt32(clamping: index))) }
    /// Playlist editing (only where `view.controls` is set): optimistic in the core, the old state returns with a notice on refusal.
    public func renamePlaylist(_ name: String) { sendIntent(.renamePlaylist(name: name)) }
    public func deletePlaylist() { sendIntent(.deletePlaylist) }
    public func removeSong(at index: Int) { sendIntent(.removeSong(index: UInt32(clamping: index))) }
    /// The exact undo of `removeSong`: the song (`SongRow.id`) goes back to the index it was removed from.
    public func restoreSong(at index: Int, trackId: String) {
        sendIntent(.restoreSong(index: UInt32(clamping: index), trackId: trackId))
    }
    /// `to` is the row after the move (the new order).
    public func moveSong(from: Int, to: Int) { sendIntent(.moveSong(from: UInt32(clamping: from), to: UInt32(clamping: to))) }
    public func setOnline(_ online: Bool) { sendIntent(.setOnline(online: online)) }

    /// The tint feeder: the decoded cover of the head (the core takes the key from the head).
    @discardableResult
    public func coverSeen(rgba: Data, width: Int, height: Int) -> CoverTint? {
        feed(rgba, UInt32(clamping: width), UInt32(clamping: height))
    }

    /// Runs the view loop and the loop that forwards the playing track. Returns when the Task is cancelled.
    public func observe() async {
        async let own: Void = observeView()
        async let playing: Void = followPlaying(player: player) { [sendIntent] id in sendIntent(.setPlaying(trackId: id)) }
        _ = await (own, playing)
    }

    private func observeView() async {
        let bit = partPageView()
        await followView(from: seen, part: bit, changed: wait, read: read) { view = $0 }
    }
}
