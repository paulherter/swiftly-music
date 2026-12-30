import Foundation
import Observation

/// The `@MainActor @Observable` adapter of `LibraryVm` (Bibliothek): capsules, pinned rows, sort and the list.
/// The core words every text; the host sends `load` when the place first stands and on an account change,
/// `setOnline` from the network path and `recentChanged` / `downloadsChanged` after a play or a download.
@MainActor
@Observable
public final class LibraryModel {
    public private(set) var view: LibraryView

    @ObservationIgnored private let vm: LibraryVm
    @ObservationIgnored private var seen: UInt64
    /// The capsule the core stands on. `view` follows a moment later, and not at all while no page observes: whoever decides by
    /// `view.selected` chooses against an old state.
    @ObservationIgnored public private(set) var chosen: LibraryCapsule?

    public init(vm: LibraryVm) {
        self.vm = vm
        self.seen = vm.version()
        let view = vm.view()
        self.view = view
        self.chosen = view.selected
    }

    public func load() { vm.send(intent: .load) }

    /// The first look of the place, off the main thread: `load` restores the list from the core's database and writes to
    /// it (about 200 ms on a big library, a whole dropped-frames stretch when it ran inside the place's first frame).
    /// "Zuletzt" (added and played, mixed) replaces "Zuletzt gehört" as the first look. The view is read again on the
    /// main actor afterwards, so the place shows it even before its observe loop picks the change up.
    public func start() async {
        let vm = vm
        await Task.detached(priority: .userInitiated) {
            vm.send(intent: .load)
            if vm.view().sort == .recentlyPlayed { vm.send(intent: .setSort(sort: .recent)) }
        }.value
        view = vm.view()
    }
    public func refresh() { vm.send(intent: .refresh) }
    /// "Nur Heruntergeladenes" changed in the settings: the lists show the device's own, or the server's, at once.
    public func downloadedOnlyChanged() { vm.send(intent: .downloadedOnlyChanged) }
    public func retry() { vm.send(intent: .retry) }
    public func setOnline(_ online: Bool) { vm.send(intent: .setOnline(online: online)) }
    /// A capsule; the same one again clears it.
    public func toggle(_ capsule: LibraryCapsule) {
        chosen = chosen == capsule ? nil : capsule
        vm.send(intent: .toggleCapsule(capsule: capsule))
    }
    /// This capsule, whatever was chosen before; the one that stands stays.
    public func choose(_ capsule: LibraryCapsule) { if chosen != capsule { toggle(capsule) } }
    public func setSort(_ sort: LibrarySort) { vm.send(intent: .setSort(sort: sort)) }
    /// One music library of the server (`LibraryChoice.id`, `nil` = "Alle") for start page, library and search. Off the
    /// main thread: both pages paint from the core's database at once.
    public func selectLibrary(id: String?) async {
        let vm = vm
        await Task.detached(priority: .userInitiated) { vm.send(intent: .selectLibrary(id: id)) }.value
        view = vm.view()
    }
    /// `view.shuffleLabel`: everything in random order, however big the library is; only what is on the device without a
    /// network. `view.shuffling` while the songs are on their way, `view.notice` when nothing can play.
    public func shuffleAll() { vm.send(intent: .shuffleAll) }
    public func dismissNotice() { vm.send(intent: .dismissNotice) }
    /// Asked for while the list scrolls, so never on the main thread: the core builds its whole view again before it returns
    /// (25 ms of a scrolling list on a library of 2000 songs, release build). Asking twice is harmless, the core loads a page once.
    public func loadMore() {
        let vm = vm
        Task.detached(priority: .userInitiated) { vm.send(intent: .loadMore) }
    }
    /// "Erneut versuchen" at the list end: the page that failed, again.
    public func retryMore() { vm.send(intent: .retryMore) }
    public func playSong(id: String) { vm.send(intent: .playSong(id: id)) }
    /// One song of the Songs capsule (its id): Als Nächstes, Zur Warteschlange, Mix zu diesem Song.
    public func songPlayNext(id: String) { vm.send(intent: .songPlayNext(id: id)) }
    public func songAddToQueue(id: String) { vm.send(intent: .songAddToQueue(id: id)) }
    public func songMix(id: String) { vm.send(intent: .songMix(id: id)) }
    /// The heart of one song row (its id); the offline manager re-reads the favourites afterwards.
    @ObservationIgnored public var onFavouritesChanged: (() -> Void)?
    public func toggleFavourite(id: String) { vm.send(intent: .toggleFavourite(id: id)); onFavouritesChanged?() }
    /// "Laden" / "Download entfernen" in one song's menu (its id).
    public func downloadSong(id: String) { vm.send(intent: .downloadSong(id: id)) }
    public func removeSongDownload(id: String) { vm.send(intent: .removeSongDownload(id: id)) }
    /// A play changed the recent order: re-read off the main thread (sqlite), the view read again after, as in `start`.
    public func recentChanged() async {
        let vm = vm
        await Task.detached(priority: .userInitiated) { vm.send(intent: .recentChanged) }.value
        view = vm.view()
    }
    public func downloadsChanged() { vm.send(intent: .downloadsChanged) }

    /// Returns when the calling Task is cancelled.
    public func observe() async {
        let bit = partPageView()
        await followView(from: seen, part: bit, changed: { [vm] seen in try await vm.changed(seen: seen) }, read: { [vm] in vm.view() }) { view = $0 }
    }
}
