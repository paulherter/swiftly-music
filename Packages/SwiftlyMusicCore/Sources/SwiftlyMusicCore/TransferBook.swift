import Foundation

/// **What the download host knows of its transfers, and what of it the core may hear.** Without `URLSession`, so the rules
/// can be tested: `SmartDownloadHost` tells it what the system did, it answers with reports for the core.
///
/// Everything goes through one lock, the reports too. That is the point: the core gets "these transfers still run" and "these
/// files lie in the folder" as one picture. A song that ends just then is either in the folder and not in the list, or its
/// report comes after both; otherwise the core would wait for a transfer that is long over.
final class TransferBook: @unchecked Sendable {
    struct Live: Equatable, Sendable {
        let transfer: UInt64
        let path: String
    }

    struct File: Equatable, Sendable {
        let name: String
        let size: UInt64
    }

    enum Report: Equatable, Sendable {
        case progress(transfer: UInt64, done: UInt64, total: UInt64?)
        case finished(transfer: UInt64, size: UInt64)
        case failed(transfer: UInt64, permanent: Bool)
        case alive([Live])
        case listed([File])
    }

    private struct Entry {
        let path: String
        /// Ends the question or the transfer behind it; `nil` until there is one.
        var stop: (() -> Void)?
        var reported: Date?
    }

    private let lock = NSLock()
    private let report: @Sendable (Report) -> Void
    private var entries: [UInt64: Entry] = [:]
    /// Transfers the core has heard the end of, or has cancelled itself: nothing more is said about them.
    private var over: Set<UInt64> = []
    /// Nobody is signed in: nothing loads and nothing may land.
    private var closed = false

    /// - Parameter report: called under the lock; it must not call back into the book.
    init(report: @escaping @Sendable (Report) -> Void) { self.report = report }

    /// A transfer the core asked for.
    func open(_ transfer: UInt64, path: String) {
        lock.withLock {
            closed = false
            entries[transfer] = Entry(path: path)
        }
    }

    /// How to end the question for the way of an open transfer. Ends it at once when the transfer is over already, and is not
    /// needed when the transfer itself runs by now.
    func asks(_ transfer: UInt64, stop: @escaping () -> Void) {
        let late = lock.withLock {
            guard let entry = entries[transfer] else { return true }
            if entry.stop == nil { entries[transfer]?.stop = stop }
            return false
        }
        if late { stop() }
    }

    /// The transfer of an open request starts; false when it was cancelled meanwhile: the caller lets it go.
    func goesOn(_ transfer: UInt64, stop: @escaping () -> Void) -> Bool {
        lock.withLock {
            guard entries[transfer] != nil else { return false }
            entries[transfer]?.stop = stop
            return true
        }
    }

    /// A transfer an earlier run of the app left to the system. False: it is over, or nobody is signed in.
    func takeOver(_ transfer: UInt64, path: String, stop: @escaping () -> Void) -> Bool {
        lock.withLock {
            guard !closed, !over.contains(transfer) else { return false }
            entries[transfer] = Entry(path: path, stop: stop)
            return true
        }
    }

    /// The core's cancel: it wants no answer, and a file that comes all the same does not land.
    func cancel(_ transfer: UInt64) {
        let stop = lock.withLock {
            over.insert(transfer)
            return entries.removeValue(forKey: transfer)?.stop
        }
        stop?()
    }

    /// The last account is gone; the core has nobody left to cancel for.
    func close() {
        let stops = lock.withLock {
            closed = true
            over.formUnion(entries.keys)
            defer { entries = [:] }
            return entries.values.compactMap(\.stop)
        }
        stops.forEach { $0() }
    }

    /// Answers the core's look into its folder. No answer when the folder cannot be read.
    func list(_ files: () -> [File]?) {
        lock.withLock {
            closed = false
            guard let files = files() else { return }
            report(.alive(entries.map { Live(transfer: $0.key, path: $0.value.path) }.sorted { $0.transfer < $1.transfer }))
            report(.listed(files))
        }
    }

    /// At most four reports a second per file: the core sees a progress bar, not every packet.
    func progress(_ transfer: UInt64, done: UInt64, total: UInt64?, now: Date = Date()) {
        lock.withLock {
            guard let entry = entries[transfer], entry.reported.map({ now.timeIntervalSince($0) >= 0.25 }) ?? true else { return }
            entries[transfer]?.reported = now
            report(.progress(transfer: transfer, done: done, total: total))
        }
    }

    /// The system has the whole file: `move` puts it to its place and gives its size (`nil`: that did not work).
    func land(_ transfer: UInt64, path: String, move: () -> UInt64?) {
        let stop: (() -> Void)? = lock.withLock {
            guard !closed, !over.contains(transfer) else { return nil }
            over.insert(transfer)
            let known = entries.removeValue(forKey: transfer) != nil
            guard let size = move() else {
                report(.failed(transfer: transfer, permanent: false))
                return nil
            }
            // The file of an earlier run comes after the core has asked for the same song anew: that request is done with it.
            if !known, let twin = entries.first(where: { $0.value.path == path }) {
                entries[twin.key] = nil
                over.insert(twin.key)
                report(.finished(transfer: twin.key, size: size))
                return twin.value.stop
            }
            report(.finished(transfer: transfer, size: size))
            return nil
        }
        stop?()
    }

    /// The transfer ended without a file. Said once, and not for one the core has cancelled.
    func fail(_ transfer: UInt64, permanent: Bool) {
        lock.withLock {
            guard over.insert(transfer).inserted else { return }
            entries[transfer] = nil
            if !closed { report(.failed(transfer: transfer, permanent: permanent)) }
        }
    }
}
