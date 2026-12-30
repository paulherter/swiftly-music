import Foundation

// The rules of the download host that need neither `URLSession` nor the core, so they can be tested.

/// What a server's answer means for one song.
enum DownloadStatus {
    /// Whether this status is the last word about the song. Not when the sign-in is refused (401, 403, 407): that would refuse
    /// every song, so the core stops and goes on after a new sign-in or when the app comes to the front. Nor when the server
    /// has no time right now (408, 429).
    static func isFinal(_ status: Int) -> Bool {
        (400..<500).contains(status) && ![401, 403, 407, 408, 429].contains(status)
    }
}

/// What a broken line means for a song on its way.
enum DownloadLine {
    /// Mobile data that is switched off for the app, or not allowed abroad, is no line and no failure of the song: `DownloadWay`
    /// asks again once there is one, as it does without any network. Everything else stays what it is.
    static func asWait(_ error: any Error) -> any Error {
        guard let code = (error as? URLError)?.code, [.dataNotAllowed, .internationalRoamingOff, .callIsActive].contains(code) else { return error }
        return URLError(.notConnectedToInternet)
    }
}

/// **When the app may sleep again after iOS woke it for its downloads**: once the system has told all it had, the core has
/// answered with the next songs and no way is being asked for.
final class DownloadRest: @unchecked Sendable {
    private let lock = NSLock()
    private let heard: Duration
    private let unheard: Duration
    private var ready = false
    private var questions = 0
    private var lastStep: ContinuousClock.Instant
    private var delivered = false

    /// - Parameters:
    ///   - heard: the quiet that is enough once the system has said that it told everything; `unheard`: without that word.
    init(heard: Duration = .seconds(2), unheard: Duration = .seconds(5), since: ContinuousClock.Instant = .now) {
        self.heard = heard
        self.unheard = unheard
        lastStep = since
    }

    /// Something happened: a report of the system, a command of the core.
    func step() { lock.withLock { lastStep = .now } }
    /// The host knows what the system still loads and runs the core's commands.
    func isReady() { lock.withLock { (ready, lastStep) = (true, .now) } }
    func asks() { lock.withLock { questions += 1 } }
    func answered() { lock.withLock { (questions, lastStep) = (questions - 1, .now) } }
    /// The system has told everything it had.
    func allDelivered() { lock.withLock { (delivered, lastStep) = (true, .now) } }

    private var isQuiet: Bool {
        lock.withLock { ready && questions == 0 && .now - lastStep >= (delivered ? heard : unheard) }
    }

    /// Returns when all is quiet, at `end` at the latest, or when the calling task is cancelled.
    func settled(until end: ContinuousClock.Instant) async {
        // The clock runs on while the app sleeps: counted from the last step, a woken app would be quiet at once, before the
        // system has told anything. `delivered` stays: that word may have come before this call.
        step()
        while !Task.isCancelled, .now < end, !isQuiet {
            try? await Task.sleep(for: min(heard / 4, .milliseconds(250)))
        }
        lock.withLock { delivered = false }
    }
}

/// So many at once, the rest waits its turn in order, without holding a thread.
final class Turns: @unchecked Sendable {
    private let lock = NSLock()
    private var free: Int
    private var line: [(id: UUID, go: CheckedContinuation<Bool, Never>)] = []

    init(_ most: Int) { free = most }

    /// Runs `work` in its turn. Throws `CancellationError` when the task is cancelled while it waits.
    func run<Value>(_ work: () async throws -> Value) async throws -> Value {
        guard await take() else { throw CancellationError() }
        defer { give() }
        return try await work()
    }

    private func take() async -> Bool {
        let id = UUID()
        return await withTaskCancellationHandler {
            await withCheckedContinuation { go in
                let now: Bool? = lock.withLock {
                    // A cancel before this line found nobody waiting; it shows here.
                    if Task.isCancelled { return false }
                    if free > 0 {
                        free -= 1
                        return true
                    }
                    line.append((id, go))
                    return nil
                }
                if let now { go.resume(returning: now) }
            }
        } onCancel: {
            let gone = lock.withLock { line.firstIndex { $0.id == id }.map { line.remove(at: $0).go } }
            gone?.resume(returning: false)
        }
    }

    private func give() {
        let next = lock.withLock {
            if line.isEmpty { free += 1 }
            return line.isEmpty ? nil : line.removeFirst().go
        }
        next?.resume(returning: true)
    }
}

/// Keeps the app awake while something holds it, with one request to the system however many hold it: each one blocks a
/// thread, and in the background fifty songs ask for their way at once. The system ends it after its own time; whoever still
/// holds then sleeps with the app and goes on when it wakes.
final class StayAwake: @unchecked Sendable {
    /// The system's `performExpiringActivity`: calls the block with `false`, and with `true` when the time is up.
    typealias Activity = @Sendable (@escaping @Sendable (Bool) -> Void) -> Void

    private let lock = NSLock()
    private let activity: Activity
    private var holders = 0
    private var over: DispatchSemaphore?
    /// The system has ended this stretch. A request made after that gets no word when it is over, and iOS ends an app that
    /// still holds one (seen: 0x2182BAAD, half a minute after the lock, with the songs asked for a second time).
    private var spent = false

    init(activity: @escaping Activity = StayAwake.system) { self.activity = activity }

    private static let system: Activity = { block in
        #if !os(macOS)
        ProcessInfo.processInfo.performExpiringActivity(withReason: "Download", using: block)
        #endif
    }

    func hold() {
        lock.withLock { holders += 1 }
        ask()
    }

    /// The app leaves the screen or iOS has woken it: the system's time counts anew, also for who still holds from before.
    func renew() {
        lock.withLock { spent = false }
        ask()
    }

    private func ask() {
        let end: DispatchSemaphore? = lock.withLock {
            guard holders > 0, over == nil, !spent else { return nil }
            over = DispatchSemaphore(value: 0)
            return over
        }
        guard let end else { return }
        activity { [weak self] expired in
            // Called a second time when the time is up: that ends the wait of the first call.
            guard expired else { return end.wait() }
            self?.lock.withLock {
                self?.spent = true
                if self?.over === end { self?.over = nil }
            }
            end.signal()
        }
    }

    func release() {
        lock.withLock {
            holders -= 1
            guard holders == 0 else { return }
            over?.signal()
            over = nil
        }
    }
}
