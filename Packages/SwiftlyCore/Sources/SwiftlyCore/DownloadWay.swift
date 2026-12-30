import Foundation
#if canImport(JellyfinKit)
// Not in the music core: it links this file and `AddressAccess.swift` itself.
import enum JellyfinKit.AddressAccess
#endif

/// Where a download goes, asked with a small request before the background session gets it. Stops at the first step to
/// another server and gives its address.
///
/// Judged is the question, not the transfer: `willPerformHTTPRedirection` is called for default and ephemeral
/// sessions only; "tasks in background sessions automatically follow redirects" (Apple's documentation of that method).
enum DownloadWay {
    /// The own server has the file itself, or leads to itself.
    case own
    /// It leads to this address on another server.
    case elsewhere(URL)
    /// The own server led nowhere and did not give the file either, but this status.
    case unclear(status: Int)
    case failed(any Error)

    /// The next title of the list often starts while the system has woken the app for a moment: without this the app would be
    /// frozen before the question is answered, and the title would wait until the app is opened. Ends with a signal.
    static func stayAwake() -> DispatchSemaphore {
        let over = DispatchSemaphore(value: 0)
        #if !os(macOS)
        ProcessInfo.processInfo.performExpiringActivity(withReason: "Download") { expired in
            // Called a second time when the time is up: that ends the wait of the first call.
            if expired { over.signal() } else { over.wait() }
        }
        #endif
        return over
    }

    /// Whether `request` carries a sign-in or own headers, in its headers or in the address.
    static func carriesAccess(_ request: URLRequest) -> Bool { headersCarryAccess(request) || AddressAccess.isIn(request.url) }

    /// Whether the headers of `request` hold more than what every request says.
    static func headersCarryAccess(_ request: URLRequest) -> Bool {
        let plain = ["accept", "accept-encoding", "accept-language", "content-type", "if-range", "range", "user-agent"]
        return (request.allHTTPHeaderFields ?? [:]).contains { !plain.contains($0.key.lowercased()) || AddressAccess.isOwnHeader($0.key, $0.value) }
    }

    /// A server that cannot be reached is asked again until it answers or the run is cancelled: the background session would
    /// wait for it, too. `asking` sends one question; a host with many at once lets each wait for its turn there, so the pauses
    /// between two tries take no turn.
    static func find(
        _ request: URLRequest, asking: (URLRequest) async throws -> (goal: URL?, status: Int) = { try await ask($0) }
    ) async -> DownloadWay {
        var question = request
        question.cachePolicy = .reloadIgnoringLocalCacheData
        question.timeoutInterval = 30
        // A converted file starts being made with its first GET, so it is asked for with a HEAD. Not every server knows that one:
        // without a success the GET decides after all.
        let converted = URLComponents(string: request.url?.absoluteString ?? "")?.queryItems?
            .contains { $0.name.lowercased() == "static" && $0.value?.lowercased() == "false" } ?? false
        if converted {
            question.httpMethod = "HEAD"
        } else {
            question.setValue("bytes=0-0", forHTTPHeaderField: "Range")
        }
        var pause = 1
        while true {
            do {
                let (goal, status) = try await asking(question)
                if let goal { return .elsewhere(goal) }
                if (200...299).contains(status) { return .own }
                guard question.httpMethod == "HEAD" else { return .unclear(status: status) }
                question.httpMethod = "GET"
                question.setValue("bytes=0-0", forHTTPHeaderField: "Range")
            } catch {
                let away: [URLError.Code] = [
                    .cannotConnectToHost, .cannotFindHost, .dnsLookupFailed, .networkConnectionLost, .notConnectedToInternet, .timedOut,
                ]
                guard !Task.isCancelled, let code = (error as? URLError)?.code, away.contains(code) else { return .failed(error) }
                try? await Task.sleep(for: .seconds(pause))
                if Task.isCancelled { return .failed(error) }
                pause = min(pause * 2, 60)
            }
        }
    }

    /// Sends `question` and stops at the first step to another server: its address, or the status of the own one.
    static func ask(_ question: URLRequest) async throws -> (goal: URL?, status: Int) {
        let watch = Watch()
        // Only the head of the answer: a server that ignores the range would send the whole file.
        let (bytes, response) = try await URLSession.shared.bytes(for: question, delegate: watch)
        bytes.task.cancel()
        return (watch.goal, (response as? HTTPURLResponse)?.statusCode ?? 0)
    }

    private final class Watch: NSObject, URLSessionTaskDelegate, @unchecked Sendable {
        private let lock = NSLock()
        private var found: URL?
        var goal: URL? { lock.withLock { found } }

        func urlSession(
            _ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse,
            newRequest request: URLRequest
        ) async -> URLRequest? {
            guard let from = response.url, let to = request.url, !RedirectGuard.sameServer(from, to) else {
                return RedirectGuard.next(request, after: response, of: task)
            }
            let clean = AddressAccess.without(to, sentBy: task.originalRequest)
            lock.withLock { found = clean }
            return nil
        }
    }
}
