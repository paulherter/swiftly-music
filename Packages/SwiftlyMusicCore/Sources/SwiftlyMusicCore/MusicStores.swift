import CryptoKit
import Foundation

/// `KeyValueStore` over `UserDefaults` for the music core: `Data` under `<prefix><key>`.
///
/// Writes must not block the caller. The core calls `set` while it holds its own lock, and
/// `UserDefaults.set` posts a notification that waits for the main thread; so writes land in a small
/// cache at once and reach `UserDefaults` from a background queue, in order (the same rule as the
/// Player's store).
///
/// On the Apple TV long values go into files. The core keeps the details of every song of the queue under one key, and
/// tvOS ends an app whose `UserDefaults` hold 1 MB (NSUserDefaults.h). The files lie in the caches, beside the
/// queue itself; when the system empties those, the app starts without a queue. The other systems have no such limit,
/// there everything stays in `UserDefaults`.
/// Once a key has a file, the file is what counts, also for a short value: there is never a second truth.
public final class MusicKeyValueStore: KeyValueStore {
    /// From this size on a value gets a file. Small, because tvOS counts all values together.
    #if os(tvOS)
    public static let fileLimit = 16 * 1024
    #else
    public static let fileLimit = Int.max
    #endif

    // `UserDefaults` is documented thread-safe but not marked `Sendable` in the SDK.
    private nonisolated(unsafe) let defaults: UserDefaults
    private let prefix: String
    private let folder: URL
    private let limit: Int
    private let lock = NSLock()
    private nonisolated(unsafe) var pending: [String: Data?] = [:]
    /// Names of the files that exist (behind `lock`).
    private nonisolated(unsafe) var files: Set<String>
    /// Keys whose last write failed, a full disk for example: they stay in `pending` and are tried again with
    /// the next write (behind `lock`).
    private nonisolated(unsafe) var failed: Set<String> = []
    private let queue = DispatchQueue(label: "de.paulherter.swiftly.music.core-store")

    /// - Parameters:
    ///   - folder: where long values lie; `values` in the core's data folder by default.
    ///   - limit: from how many bytes on a value gets a file; `Int.max` for never.
    public init(defaults: UserDefaults = .standard, prefix: String = "musik.core.", folder: URL? = nil, limit: Int = fileLimit) {
        self.defaults = defaults
        self.prefix = prefix
        // With a name of its own: the default asks the network for this device's name, and the app's start waited for it.
        let folder = folder ?? URL(fileURLWithPath: MusicPlatformHost(deviceName: "").dataDir(), isDirectory: true).appendingPathComponent("values", isDirectory: true)
        self.folder = folder
        self.limit = limit
        files = limit == .max ? [] : Set((try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? [])
        if limit < .max { queue.async { [self] in moveLongValues() } }
    }

    public func get(key: String) -> Data? {
        lock.lock()
        let hit = pending[key]
        lock.unlock()
        if let hit { return hit }
        if !hasFile(key) {
            if let value = defaults.data(forKey: prefix + key) { return value }
            // It may just have moved into its file, between the look above and here.
            guard hasFile(key) else { return nil }
        }
        return try? Data(contentsOf: file(key))
    }

    public func set(key: String, value: Data) { write(key, value) }
    public func remove(key: String) { write(key, nil) }

    /// Waits until every write has reached the disk's side (tests, app suspension).
    public func flush() { queue.sync {} }

    private func write(_ key: String, _ value: Data?) {
        lock.lock()
        pending[key] = .some(value)
        lock.unlock()
        queue.async { [self] in
            lock.lock()
            let again = failed.subtracting([key]).compactMap { k in pending[k].map { (k, $0) } }
            lock.unlock()
            for (k, v) in again { settle(k, v) }
            settle(key, value)
        }
    }

    /// One write, on `queue`.
    private func settle(_ key: String, _ value: Data?) {
        let done = save(key, value)
        lock.lock()
        defer { lock.unlock() }
        guard done else {
            failed.insert(key)
            return
        }
        failed.remove(key)
        // A newer write to the same key stays pending until its own turn.
        if pending[key] == .some(value) { pending[key] = nil }
    }

    private func save(_ key: String, _ value: Data?) -> Bool {
        let filed = hasFile(key)
        guard let value else {
            if filed {
                try? FileManager.default.removeItem(at: file(key))
                guard !FileManager.default.fileExists(atPath: file(key).path) else { return false }
                lock.lock()
                files.remove(name(key))
                lock.unlock()
            }
            defaults.removeObject(forKey: prefix + key)
            return true
        }
        guard filed || value.count >= limit else {
            defaults.set(value, forKey: prefix + key)
            return true
        }
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            try value.write(to: file(key), options: .atomic)
        } catch { return false }
        // The old value goes only once the file is proven to hold the new one.
        let old = defaults.object(forKey: prefix + key) != nil
        if old, (try? Data(contentsOf: file(key))) != value {
            try? FileManager.default.removeItem(at: file(key))
            return false
        }
        lock.lock()
        files.insert(name(key))
        lock.unlock()
        if old { defaults.removeObject(forKey: prefix + key) }
        return true
    }

    /// Long values an earlier version left in `UserDefaults`, once per launch and before every other write.
    private func moveLongValues() {
        for (full, value) in defaults.dictionaryRepresentation() where full.hasPrefix(prefix) {
            guard let value = value as? Data, value.count >= limit else { continue }
            let key = String(full.dropFirst(prefix.count))
            // A file beside it is newer: the app ended between the two steps of `save`.
            if hasFile(key) { defaults.removeObject(forKey: full) } else { _ = save(key, value) }
        }
    }

    private func hasFile(_ key: String) -> Bool {
        guard limit < .max else { return false }
        lock.lock()
        defer { lock.unlock() }
        return files.contains(name(key))
    }

    /// Keys hold account names of any kind and length, a file name must not.
    private func name(_ key: String) -> String {
        SHA256.hash(data: Data((prefix + key).utf8)).map { String(format: "%02x", $0) }.joined()
    }
    private func file(_ key: String) -> URL { folder.appendingPathComponent(name(key)) }
}
