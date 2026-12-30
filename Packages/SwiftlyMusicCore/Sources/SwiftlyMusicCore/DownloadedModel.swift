import Foundation
import Observation

/// The `@MainActor @Observable` adapter of `DownloadedVm` (Geladen): the albums and playlists kept on this device,
/// the size they take and the sort. The core words every text; the host formats `usedBytes`.
@MainActor
@Observable
public final class DownloadedModel {
    public private(set) var view: DownloadedView

    @ObservationIgnored private let vm: DownloadedVm
    @ObservationIgnored private let seen: UInt64

    public init(vm: DownloadedVm) {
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
    public func setSort(_ sort: LibrarySort) { vm.send(intent: .setSort(sort: sort)) }
    /// "Entfernen" on a row (swipe or menu): the collection with this `EntityRow.key` leaves the device; the page
    /// reads the directory again by itself once the core has removed it.
    public func remove(key: String) { vm.send(intent: .remove(key: key)) }

    /// Returns when the calling Task is cancelled.
    public func observe() async {
        let bit = partPageView()
        await followView(from: seen, part: bit, changed: { [vm] seen in try await vm.changed(seen: seen) }, read: { [vm] in vm.view() }) { view = $0 }
    }
}
