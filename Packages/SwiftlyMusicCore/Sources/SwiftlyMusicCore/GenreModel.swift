import Foundation
import Observation

/// The `@MainActor @Observable` adapter of `GenreVm`: the genre's head and its albums, paged.
@MainActor
@Observable
public final class GenreModel {
    public private(set) var view: GenreView

    @ObservationIgnored private let vm: GenreVm
    @ObservationIgnored private let seen: UInt64

    public init(vm: GenreVm) {
        self.vm = vm
        seen = vm.version()
        view = vm.view()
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
    /// Asked for while the list scrolls, so never on the main thread: the core builds its whole view again before it returns
    /// (25 ms of a scrolling list on a library of 2000 songs, release build). Asking twice is harmless, the core loads a page once.
    public func loadMore() {
        let vm = vm
        Task.detached(priority: .userInitiated) { vm.send(intent: .loadMore) }
    }
    /// "Erneut versuchen" at the list end: the page that failed, again.
    public func retryMore() { vm.send(intent: .retryMore) }
    /// Plays the genre mix.
    public func playMix() { vm.send(intent: .playMix) }
    public func dismissNotice() { vm.send(intent: .dismissNotice) }

    @discardableResult
    public func coverSeen(rgba: Data, width: Int, height: Int) -> CoverTint? {
        vm.coverSeen(rgba: rgba, width: UInt32(clamping: width), height: UInt32(clamping: height))
    }

    /// Returns when the calling Task is cancelled.
    public func observe() async {
        let bit = partPageView()
        await followView(from: seen, part: bit, changed: { [vm] seen in try await vm.changed(seen: seen) }, read: { [vm] in vm.view() }) { view = $0 }
    }
}
