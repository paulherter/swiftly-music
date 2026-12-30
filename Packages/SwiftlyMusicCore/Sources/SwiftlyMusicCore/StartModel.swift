import Foundation
import Observation

/// The `@MainActor @Observable` adapter of `StartVm`: a loop over `changed(seen:)` re-reads only the
/// parts whose bit is set, so SwiftUI invalidates only what changed. Views read `status` and `rails`
/// and call the intent helpers; titles, labels and hints come ready from the core.
///
/// Run `observe()` from a `.task` on the view. Cancelling it drops the Rust future; the load belongs
/// to the core and goes on.
@MainActor
@Observable
public final class StartModel {
    /// Where the page stands: signed out, loading, content, empty, offline, failed.
    public private(set) var status: StartStatus
    /// The rails and their tiles.
    public private(set) var rails: RailsPart

    @ObservationIgnored private let vm: StartVm
    @ObservationIgnored private var seen: UInt64
    @ObservationIgnored private var timeout: Task<Void, Never>?
    @ObservationIgnored private var leftAt: ContinuousClock.Instant?

    /// How long a first load may stay in `loading` before the core is told (it then shows offline or an error).
    public static let loadTimeout: Duration = .seconds(12)
    /// A refresh on return to the foreground only after this long away.
    public static let staleAfter: Duration = .seconds(30)

    /// Wraps a view model; the parts are read once so the first frame has data.
    public init(vm: StartVm) {
        self.vm = vm
        // The version first: a change between the two reads is then seen by the first `changed`.
        self.seen = vm.version()
        self.status = vm.status()
        self.rails = vm.rails()
        armTimeout()
    }

    /// First appearance or a new account: stored preview, then the server.
    /// The core restores the stored rails inside `send`, so they are read here at once: a load before the first
    /// frame draws the rails in that frame (no placeholder pass, no full rebuild a moment after launch).
    public func load() {
        vm.send(intent: .load)
        let now = vm.version()
        guard now != seen else { return }
        seen = now
        status = vm.status()
        rails = vm.rails()
        armTimeout()
    }
    /// Pull to refresh.
    public func refresh() { vm.send(intent: .refresh) }
    /// The retry button of the offline and error states.
    public func retry() { vm.send(intent: .retry) }
    /// The network came or went.
    public func setOnline(_ online: Bool) { vm.send(intent: .setOnline(online: online)) }
    /// Plugs in the new releases outside the library (a Swiftly Engine); before the first `load`.
    public func setOutsideNewReleases(_ requests: RequestsModel) { vm.setOutsideNewReleases(requests: requests.vm) }
    /// Asking an Engine became possible or went away: the new releases are read again.
    public func outsideChanged() { vm.send(intent: .outsideChanged) }
    /// The recent list changed (an album was played): the rails re-read it, off the main thread (the core reads the
    /// recent order from sqlite); the rails are read again on the main actor afterwards, like `LibraryModel.start`.
    public func recentChanged() async {
        let vm = vm
        await Task.detached(priority: .userInitiated) { vm.send(intent: .recentChanged) }.value
        rails = vm.rails()
    }

    /// Scene phase: remember when the app left the foreground and refresh on return after 30 s.
    public func sceneDidLeaveForeground() { leftAt = .now }
    public func sceneDidEnterForeground() {
        defer { leftAt = nil }
        guard let leftAt, ContinuousClock.now - leftAt >= Self.staleAfter else { return }
        refresh()
    }

    /// The core's change counter (for tests and logs).
    public var version: UInt64 { vm.version() }

    /// Returns when the calling Task is cancelled.
    public func observe() async {
        let railsBit = partStartRails()
        let statusBit = partStartStatus()
        await observeChanges(from: seen, changed: { [vm] seen in try await vm.changed(seen: seen) }) { change in
            if change.parts & railsBit != 0 { rails = vm.rails() }
            if change.parts & statusBit != 0 {
                status = vm.status()
                armTimeout()
            }
        }
    }

    /// While the status is `loading` a 12 s timer runs; when it fires the core gets `timeoutPassed`.
    private func armTimeout() {
        timeout?.cancel()
        timeout = nil
        guard case .loading = status else { return }
        timeout = Task { [vm] in
            try? await Task.sleep(for: Self.loadTimeout)
            if !Task.isCancelled { vm.send(intent: .timeoutPassed) }
        }
    }
}
