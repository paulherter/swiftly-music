import Foundation

/// **The log on the local network, for `TVLogLink`**: the secret in the path and what a request gets back. The twin of
/// `crates/swiftly-support/src/log_link.rs`, rule for rule, because the Music core does not export it; once it does, this file goes.
final class LogLinkModel: @unchecked Sendable {   // `lock` guards the only thing that changes
    struct Answer {
        /// The complete HTTP response, head and body.
        let bytes: Data
        /// The file was sent.
        let served: Bool
    }

    /// 32 signs without the ones that look alike, so five bits of a byte pick one evenly.
    private static let alphabet = Array("23456789ABCDEFGHJKMNPQRSTUVWXYZ_")
    private static let tokenLength = 12
    /// A phone asks once, some twice; after that the address is dead.
    private static let maxServes = 3
    private static let fileName = "Swiftly-Protokoll.txt"

    private let token: String
    private let body: Data
    private let lock = NSLock()
    private var serves = 0

    /// `random` comes from the system's secure source and holds at least twelve bytes.
    init(random: Data, body: String) {
        token = String(random.prefix(Self.tokenLength).map { Self.alphabet[Int($0 & 31)] })
        self.body = Data(body.utf8)
    }

    func maxRequest() -> UInt32 { 8192 }

    func url(host: String, port: UInt16) -> String {
        let name = host.contains(":") && !host.hasPrefix("[") ? "[\(host)]" : host
        return "http://\(name):\(port)/\(token)/\(Self.fileName)"
    }

    /// The answer to one request head (everything up to the empty line).
    func answer(request: Data) -> Answer {
        guard let text = String(data: request, encoding: .utf8) else { return Self.plain(400, "Bad Request") }
        let parts = text.prefix { !$0.isNewline }.split(separator: " ", omittingEmptySubsequences: false)
        guard parts.count == 3, parts[2].hasPrefix("HTTP/1.") else { return Self.plain(400, "Bad Request") }
        guard parts[0] == "GET" else { return Self.plain(405, "Method Not Allowed") }
        let path = parts[1].prefix { $0 != "?" && $0 != "#" }
        guard Self.same(Array(path.utf8), Array("/\(token)/\(Self.fileName)".utf8)), takeServe() else {
            return Self.plain(404, "Not Found")
        }
        let head = "HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\n"
            + "Content-Disposition: attachment; filename=\"\(Self.fileName)\"\r\nContent-Length: \(body.count)\r\n"
            + "Cache-Control: no-store\r\nConnection: close\r\n\r\n"
        return Answer(bytes: Data(head.utf8) + body, served: true)
    }

    private func takeServe() -> Bool {
        lock.withLock {
            guard serves < Self.maxServes else { return false }
            serves += 1
            return true
        }
    }

    private static func plain(_ status: Int, _ reason: String) -> Answer {
        Answer(bytes: Data("HTTP/1.1 \(status) \(reason)\r\nContent-Length: 0\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n".utf8),
               served: false)
    }

    /// Compares without stopping at the first difference.
    private static func same(_ a: [UInt8], _ b: [UInt8]) -> Bool {
        a.count == b.count && zip(a, b).reduce(UInt8(0)) { $0 | ($1.0 ^ $1.1) } == 0
    }
}
