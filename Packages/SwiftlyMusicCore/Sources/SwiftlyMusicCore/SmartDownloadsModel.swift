import Foundation
import Observation

/// The `@MainActor @Observable` adapter of `SmartDownloadsVm` and the host of its transfers: the page "Smart Downloads"
/// (state, budget, kinds, "Eigene Downloads") and the loop that runs the core's `DownloadCommand`s
/// (`SmartDownloadHost`). Texts come from the core; the host formats the bytes.
@MainActor
@Observable
public final class SmartDownloadsModel {
    public private(set) var view: SmartDownloadsView

    @ObservationIgnored private let vm: SmartDownloadsVm
    @ObservationIgnored private let now: @Sendable () -> Double
    @ObservationIgnored private let root: URL
    @ObservationIgnored private var host: SmartDownloadHost?
    @ObservationIgnored private var seen: UInt64
    @ObservationIgnored private var wake: Task<Void, Never>?
    @ObservationIgnored private var refreshSoon: Task<Void, Never>?
    /// The last account went before there was a host to tell.
    @ObservationIgnored private var nobody = false
    /// The last network state the host saw: the core takes facts only while an account is active, so they are sent again then.
    @ObservationIgnored private var lastConnection: Connection?

    /// - Parameters:
    ///   - root: the app's data folder (`MusicPlatformHost.dataDir()`), where the core's relative paths point.
    ///   - now: seconds on a steady clock that keeps running in sleep; the core only compares its own values
    ///     (default: seconds since the model was made).
    public init(vm: SmartDownloadsVm, root: URL, now: (@Sendable () -> Double)? = nil) {
        self.vm = vm
        self.root = root
        let origin = ContinuousClock.now
        self.now = now ?? {
            let span = ContinuousClock.now - origin
            return Double(span.components.seconds) + Double(span.components.attoseconds) / 1e18
        }
        seen = vm.version()
        view = vm.view()
    }

    /// Whether "Alles Geladene entfernen" can run: the core's `removeAll` intent deletes every loaded file and stops
    /// the transfers; the host runs the `Delete` commands that follow, so no second writer touches the files.
    public var canRemoveAll: Bool { true }

    /// "Alles Geladene entfernen" after the user confirmed: only ever through the core, whose commands the one host runs.
    public func removeAll() {
        print("[music-core] remove all downloads")
        send(.removeAll)
    }

    /// Plan again: app start, a song was heard, a favourite changed, the user's own downloads changed.
    public func refresh() { send(.refresh) }

    /// **The user's own downloads** (the album and playlist pages send theirs through their own models; these are for
    /// places that only hold a reference, such as library rows): the core asks the server for the tracks, then loads.
    public func downloadCollection(_ reference: CollectionRef) { send(.downloadCollection(reference: reference)) }
    public func downloadSong(id: String) { send(.downloadSong(id: id)) }
    /// `key` is `CollectionRef.key`, e.g. `album:a1` (what `EntityRow.key` carries).
    public func removeCollection(key: String) { send(.removeCollection(key: key)) }
    public func removeSong(id: String) { send(.removeSong(id: id)) }
    /// `view.notice` ("Nicht genug Speicherplatz.") was shown.
    public func dismissNotice() { send(.dismissNotice) }

    /// The name of the background transfer service; the app's scene listens for it so iOS may wake the app (`MusicApp`).
    nonisolated public static var backgroundSessionId: String { SmartDownloadHost.sessionId }

    /// The cover file on this device that stands for the picture at `address` when that did not load (no network);
    /// `nil` when there is none. Call it off the main thread.
    nonisolated public func storedCover(for address: URL) -> URL? {
        vm.storedCover(address: address.absoluteString).map { root.appendingPathComponent($0) }
    }
    /// Everything on the device, own and smart songs together: the storage line of the settings (`view.usedLabel`).
    public var usedBytes: UInt64 { view.usedBytes }

    /// `refresh` a moment later, once however often it is called (a heart tapped three times plans once).
    public func refreshSoon(after delay: Duration = .seconds(3)) {
        refreshSoon?.cancel()
        refreshSoon = Task { [weak self] in
            try? await Task.sleep(for: delay)
            guard !Task.isCancelled else { return }
            self?.refresh()
        }
    }

    public func networkChanged(_ connection: Connection) {
        lastConnection = connection
        let kind: NetworkKind = switch connection {
        case .wifi: .wifi
        case .cellular: .cellular
        case .none: .none
        }
        send(.networkChanged(connection: kind, now: now()))
        #if DEBUG
        smartNote("network \(kind)")
        #endif
    }

    /// The device's free bytes (start, foreground, every minute, after each finished file).
    public func reportFreeSpace() {
        let free = Self.freeBytes(at: root)
        send(.setFreeSpace(bytes: free))
        #if DEBUG
        smartNote("free \(free.map { "\($0 / 1_000_000) MB" } ?? "unknown")")
        #endif
    }

    /// The active account changed (or the first one signed in): the core knows nothing of the network and the disk yet.
    public func accountChanged() {
        nobody = false
        if let lastConnection { networkChanged(lastConnection) }
        reportFreeSpace()
        refresh()
    }

    /// The app went to the background (`true`) or came back. In the background the core hands over many songs at once: iOS loads
    /// them while the app sleeps, and wakes it for new ones more and more rarely.
    /// An app on the Mac does not sleep and says nothing.
    public func background(_ on: Bool) {
        #if !os(macOS) && !targetEnvironment(macCatalyst)
        send(.background(on: on))
        if on { host?.leaves() }
        #endif
    }

    /// Nobody is signed in: what still loads ends, also what an earlier run of the app left to the system.
    public func nobodySignedIn() {
        nobody = true
        host?.close()
    }

    /// iOS woke the app for its transfers: returns once the finished songs are told and the next ones are handed over. iOS allows
    /// about half a minute.
    public func settled() async {
        let end = ContinuousClock.now + .seconds(25)
        // iOS started the app anew: the host is made in a moment (`observe`).
        while host == nil, !Task.isCancelled, .now < end { try? await Task.sleep(for: .milliseconds(100)) }
        await host?.settled(until: end)
    }

    /// The app came to the front: free space, a fresh plan.
    public func foreground() {
        reportFreeSpace()
        refresh()
    }

    /// Returns when the calling Task is cancelled. Runs the core's commands after every change of its version.
    public func observe() async {
        let vm = self.vm
        let root = self.root
        #if os(iOS) && !targetEnvironment(macCatalyst)
        // Before the first command runs, so before the core hears of its folder: iOS loads for the app, and what begins only in
        // the background it may put off. So the user's own songs go out together while the app is still in front.
        vm.send(intent: .handAhead(on: true))
        #endif
        let host = SmartDownloadHost(root: root) { intent in
            #if DEBUG
            switch intent {
            case .transferFinished, .transferFailed: smartNote("report \(intent)")
            default: break
            }
            #endif
            vm.send(intent: intent)
            if case .transferFinished = intent { vm.send(intent: .setFreeSpace(bytes: Self.freeBytes(at: root))) }
        }
        self.host = host
        if nobody { host.close() }
        reportFreeSpace()
        runCommands()
        let minute = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(60))
                self?.reportFreeSpace()
            }
        }
        defer { minute.cancel(); wake?.cancel() }
        let bit = partSmartDownloads()
        await observeChanges(from: seen, changed: { [vm] seen in try await vm.changed(seen: seen) }) { change in
            if change.parts & bit != 0 { view = vm.view() }
            #if DEBUG
            smartNote("state \(vm.view().state) \(vm.view().songsDone)/\(vm.view().songsTotal) notice=\(vm.view().notice ?? "-")")
            #endif
            runCommands()
        }
    }

    /// Every intent of the host goes out here: what the core asks for in return is fetched at once.
    private func send(_ intent: SmartDownloadsIntent) {
        vm.send(intent: intent)
        runCommands()
    }

    /// Fetches the commands that wait in the core and runs them. The core rings whenever some wait, also when its view stayed
    /// the same; after an own intent they are fetched without waiting for the bell.
    private func runCommands() {
        guard host != nil else { return }   // `observe` fetches what came before it
        for command in vm.takeCommands() {
            #if DEBUG
            switch command {
            case .download(let transfer, _, let path, _), .downloadCover(let transfer, _, let path, _): smartNote("command load \(transfer) to \(path)")
            default: smartNote("command \(command)")
            }
            #endif
            if case .wakeAt(let at) = command {
                schedule(at: at)
            } else {
                host?.run(command)
            }
        }
    }

    /// `Tick` at `at` on the steady clock (a later wish replaces the earlier timer: the core asks for the next one itself).
    private func schedule(at: Double) {
        wake?.cancel()
        let wait = max(at - now(), 0)
        wake = Task { [weak self, now] in
            try? await Task.sleep(for: .seconds(wait))
            guard !Task.isCancelled else { return }
            self?.send(.tick(now: now()))
        }
    }

    nonisolated private static func freeBytes(at url: URL) -> UInt64? {
        #if os(tvOS)
        // Apple TV has no figure of what it could clear itself.
        let values = try? url.resourceValues(forKeys: [.volumeAvailableCapacityKey])
        return values?.volumeAvailableCapacity.map { UInt64(max($0, 0)) }
        #else
        // The figure the system gives for what the user's own data may take (counts what it can clear itself).
        let values = try? url.resourceValues(forKeys: [.volumeAvailableCapacityForImportantUsageKey])
        return values?.volumeAvailableCapacityForImportantUsage.map { UInt64(max($0, 0)) }
        #endif
    }
}
