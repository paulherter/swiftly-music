import Foundation
import Network
#if canImport(UIKit)
import UIKit
#endif

/// **What a call means that cannot connect while the sign-in asks for a server.** `URLSessionHttpClient` gives up after its grace
/// time; for the address that was just typed this says what then holds:
///
///  - The system put its question over the app ("… möchte Geräte in deinem lokalen Netzwerk finden"): nothing could connect
///    yet. It waits for the answer, and the address is asked once more.
///  - There is a network: the server is not there. A name that cannot be reached, never "refused": after a refusal the core tries
///    the same name over plain http, and the password would follow there.
///  - There is none: no connection.
///
/// Every other call keeps the client's own answer.
public final class SignInWait: @unchecked Sendable {
    public static let shared = SignInWait()

    private let lock = NSLock()
    private var host: String?
    /// The system's question stands over the app now / stood over it since the address was sent.
    private var covered = false
    private var wasCovered = false
    private var online = true
    private var monitor: NWPathMonitor?
    private var watching = false
    /// A question nobody answers ends the wait; the core's own deadline ends it sooner.
    private let patience: Duration

    init(patience: Duration = .seconds(60)) { self.patience = patience }

    /// The address goes to the server now.
    public func begin(_ address: String) {
        locked {
            host = Self.host(of: address)
            wasCovered = false
        }
        watch()
    }

    /// The server answered, or the address was left.
    public func end() { locked { host = nil } }

    /// Something of the system stands over the app (`true`), or is gone again.
    func cover(_ on: Bool) {
        locked {
            covered = on
            if on { wasCovered = true }
        }
    }

    func network(_ there: Bool) { locked { online = there } }

    /// The call to `url` found no connection within the grace time: the code it fails with, `nil`: ask once more.
    public func overdue(_ url: URL) async -> URLError.Code? {
        let asked = locked { () -> Bool? in
            guard let host, host == Self.bare(url.host) else { return nil }
            defer { wasCovered = false }
            return wasCovered
        }
        guard let asked else { return .notConnectedToInternet }
        guard asked else { return locked { online } ? .cannotFindHost : .notConnectedToInternet }
        let end = ContinuousClock.now + patience
        while locked({ covered }) {
            guard ContinuousClock.now < end, (try? await Task.sleep(for: .milliseconds(100))) != nil else { return .notConnectedToInternet }
        }
        return nil
    }

    /// The host of an address as it was typed, with or without a scheme.
    static func host(of address: String) -> String? {
        let text = address.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return nil }
        return bare(URL(string: text.contains("://") ? text : "https://" + text)?.host)
    }

    private static func bare(_ host: String?) -> String? {
        host?.trimmingCharacters(in: CharacterSet(charactersIn: "[].")).lowercased()
    }

    private func locked<T>(_ work: () -> T) -> T {
        lock.lock()
        defer { lock.unlock() }
        return work()
    }

    /// Once, with the first address: the network, and the system's questions (the app is not active while one stands).
    private func watch() {
        let first = locked { () -> Bool in
            defer { watching = true }
            return !watching
        }
        guard first else { return }
        let monitor = NWPathMonitor()
        monitor.pathUpdateHandler = { [weak self] path in self?.network(path.status == .satisfied) }
        monitor.start(queue: DispatchQueue(label: "de.paulherter.swiftly.music.sign-in"))
        locked { self.monitor = monitor }
        #if canImport(UIKit)
        let center = NotificationCenter.default
        center.addObserver(forName: UIApplication.willResignActiveNotification, object: nil, queue: nil) { [weak self] _ in self?.cover(true) }
        center.addObserver(forName: UIApplication.didBecomeActiveNotification, object: nil, queue: nil) { [weak self] _ in self?.cover(false) }
        #endif
    }
}
