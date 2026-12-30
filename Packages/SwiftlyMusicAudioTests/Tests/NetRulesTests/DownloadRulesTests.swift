import Foundation
import Testing

@testable import NetRules

@Suite struct DownloadStatusTests {
    @Test func onlyTheSongsOwnRefusalIsFinal() {
        for status in [400, 404, 410, 416] { #expect(DownloadStatus.isFinal(status), "\(status)") }
        for status in [401, 403, 407, 408, 429, 500, 502, 503, 504] { #expect(!DownloadStatus.isFinal(status), "\(status)") }
    }
}

/// How long a woken app stays awake (`DownloadRest`).
@Suite struct DownloadRestTests {
    /// Quiet needs 200 ms with the system's word and 600 ms without; the last step lies hours back, as after a sleep.
    private func slept() -> DownloadRest {
        let rest = DownloadRest(heard: .milliseconds(200), unheard: .milliseconds(600), since: .now)
        rest.isReady()
        return rest
    }

    private func time(_ rest: DownloadRest, end: Duration = .seconds(5)) async -> Duration {
        await ContinuousClock().measure { await rest.settled(until: .now + end) }
    }

    /// iOS wakes the sleeping app: before anything is told, the long sleep must not count as quiet.
    @Test func aLongSleepIsNotQuiet() async throws {
        let rest = slept()
        try await Task.sleep(for: .milliseconds(700))   // the sleep: longer than any quiet
        #expect(await time(rest) >= .milliseconds(600))
    }

    /// The system's word came before the wait began: it counts, and so does the time for the core's answer.
    @Test func theWordBeforeTheWaitCounts() async throws {
        let rest = slept()
        rest.allDelivered()
        try await Task.sleep(for: .milliseconds(300))
        let first = await time(rest)
        #expect(first >= .milliseconds(200) && first < .milliseconds(600))
        #expect(await time(rest) >= .milliseconds(600), "the next time counts anew")
    }

    @Test func anOpenQuestionKeepsItAwake() async {
        let rest = slept()
        rest.allDelivered()
        rest.asks()
        async let took = time(rest)
        try? await Task.sleep(for: .milliseconds(700))
        rest.answered()
        #expect(await took >= .milliseconds(900))
    }

    @Test func theEndHolds() async {
        let rest = slept()
        rest.asks()
        #expect(await time(rest, end: .milliseconds(300)) < .seconds(2))
    }
}

/// Not more than so many at once (`Turns`).
@Suite struct TurnsTests {
    private actor Count {
        var now = 0, most = 0, done = 0
        func begin() { now += 1; most = max(most, now) }
        func end() { now -= 1; done += 1 }
    }

    @Test func neverMoreThanAllowedAndAllGetTheirTurn() async {
        let turns = Turns(5), count = Count()
        await withTaskGroup(of: Void.self) { group in
            for _ in 0..<50 {
                group.addTask {
                    try? await turns.run {
                        await count.begin()
                        try? await Task.sleep(for: .milliseconds(5))
                        await count.end()
                    }
                }
            }
        }
        #expect(await count.most == 5)
        #expect(await count.done == 50)
    }

    /// A cancel or the sign-out reaches those who still wait: they end at once, do nothing and take nobody's turn.
    @Test(.timeLimit(.minutes(1))) func aCancelFreesTheWaiting() async {
        let turns = Turns(1), count = Count()
        let first = Task { try await turns.run { try await Task.sleep(for: .seconds(60)) } }
        try? await Task.sleep(for: .milliseconds(50))
        let waiting = (0..<20).map { _ in Task { try await turns.run { await count.begin() } } }
        try? await Task.sleep(for: .milliseconds(50))
        waiting.forEach { $0.cancel() }
        for task in waiting {
            await #expect(throws: CancellationError.self) { try await task.value }
        }
        #expect(await count.most == 0)
        first.cancel()
        _ = await first.result
        // The turn is free again.
        try? await turns.run { await count.begin() }
        #expect(await count.most == 1)
    }

    @Test func aFailureGivesTheTurnBack() async {
        let turns = Turns(1)
        for _ in 0..<3 { await #expect(throws: URLError.self) { try await turns.run { throw URLError(.timedOut) } } }
    }
}

/// One request for time, however many hold it (`StayAwake`).
@Suite struct StayAwakeTests {
    /// The system's side: blocks a thread per request, as `performExpiringActivity` does.
    fileprivate final class System: @unchecked Sendable {
        private let lock = NSLock()
        private var blocks: [@Sendable (Bool) -> Void] = []
        private var blocked = 0
        var asked: Int { lock.withLock { blocks.count } }
        var held: Int { lock.withLock { blocked } }
        var activity: StayAwake.Activity {
            { [self] block in
                lock.withLock { blocks.append(block); blocked += 1 }
                Thread.detachNewThread { block(false); self.lock.withLock { self.blocked -= 1 } }
            }
        }
        func timeIsUp() { lock.withLock { blocks.last }?(true) }
        func isFree() async -> Bool {
            for _ in 0..<200 where held > 0 { try? await Task.sleep(for: .milliseconds(10)) }
            return held == 0
        }
    }

    @Test func fiftyHoldersAskOnce() async {
        let system = System(), awake = StayAwake(activity: system.activity)
        for _ in 0..<50 { awake.hold() }
        #expect(system.asked == 1 && system.held == 1)
        for _ in 0..<49 { awake.release() }
        #expect(system.held == 1)
        awake.release()
        #expect(await system.isFree())
    }

    /// The time is up while questions still wait: the thread is free, and the next time out of sight counts anew for them.
    @Test func theEndOfTheTimeFreesTheThread() async {
        let system = System(), awake = StayAwake(activity: system.activity)
        awake.hold()
        awake.hold()
        system.timeIsUp()
        #expect(await system.isFree())
        awake.renew()
        #expect(system.asked == 2 && system.held == 1)
        awake.renew()
        #expect(system.asked == 2)
        awake.release()
        awake.release()
        #expect(await system.isFree())
        awake.renew()
        #expect(system.asked == 2, "nobody holds any more")
    }
}

extension StayAwakeTests {
    /// The next song asks right after the time is up: it must not get a request the system never ends, or iOS ends the app.
    @Test func afterTheEndNobodyAsksUntilANewStretch() async {
        let system = System(), awake = StayAwake(activity: system.activity)
        awake.hold()
        system.timeIsUp()
        #expect(await system.isFree())
        awake.hold()
        awake.release()
        awake.hold()
        #expect(system.asked == 1 && system.held == 0)
        awake.renew()
        #expect(system.asked == 2, "iOS woke the app or it left the screen again")
        awake.release()
        awake.release()
        #expect(await system.isFree())
    }
}

/// Fifty songs handed over at once while the app is in front: the book and the turns together, as the host uses them.
@Suite struct HandAheadTests {
    private final class Host: @unchecked Sendable {
        private let lock = NSLock()
        private var asking = 0, most = 0
        private var begun: [UInt64] = [], stopped: [UInt64] = []
        private let turns = Turns(5)
        let book = TransferBook { _ in }
        var tasks: [Task<Void, Never>] = []
        var most5: Int { lock.withLock { most } }
        var started: [UInt64] { lock.withLock { begun.sorted() } }
        var ended: [UInt64] { lock.withLock { stopped.sorted() } }

        /// `answer`: how long the server takes for one way.
        func load(_ transfer: UInt64, answer: Duration) {
            book.open(transfer, path: "m/\(transfer)")
            let task = Task { [self] in
                do {
                    try await turns.run {
                        lock.withLock { asking += 1; most = max(most, asking) }
                        defer { lock.withLock { asking -= 1 } }
                        try await Task.sleep(for: answer)
                    }
                } catch { return }
                guard !Task.isCancelled, book.goesOn(transfer, stop: { self.lock.withLock { self.stopped.append(transfer) } }) else { return }
                lock.withLock { begun.append(transfer) }
            }
            tasks.append(task)
            book.asks(transfer) { task.cancel() }
        }

        func done() async { for task in tasks { await task.value } }
    }

    @Test func allFiftyGoOutFiveAtATime() async {
        let host = Host()
        for n in 1...50 { host.load(UInt64(n), answer: .milliseconds(5)) }
        await host.done()
        #expect(host.started == Array(1...50))
        #expect(host.most5 == 5)
    }

    /// The album is removed while most of its songs still wait: the others go on.
    @Test(.timeLimit(.minutes(1))) func aCancelledAlbumLeavesTheRest() async {
        let host = Host()
        for n in 1...30 { host.load(UInt64(n), answer: .seconds(60)) }
        for n in 31...50 { host.load(UInt64(n), answer: .milliseconds(5)) }
        for n in 1...30 { host.book.cancel(UInt64(n)) }
        await host.done()
        #expect(host.started == Array(31...50))
    }

    @Test(.timeLimit(.minutes(1))) func aSignOutEndsAllFifty() async {
        let host = Host()
        for n in 1...3 { host.load(UInt64(n), answer: .zero) }
        await host.done()
        for n in 4...50 { host.load(UInt64(n), answer: .seconds(60)) }
        host.book.close()
        await host.done()
        #expect(host.started == [1, 2, 3])
        #expect(host.ended == [1, 2, 3], "what the system had already is stopped too")
    }

    @Test func noMobileDataIsNoFailure() {
        for code: URLError.Code in [.dataNotAllowed, .internationalRoamingOff, .callIsActive] {
            #expect((DownloadLine.asWait(URLError(code)) as? URLError)?.code == .notConnectedToInternet)
        }
        #expect((DownloadLine.asWait(URLError(.badServerResponse)) as? URLError)?.code == .badServerResponse)
        #expect(DownloadLine.asWait(CancellationError()) is CancellationError)
    }
}
