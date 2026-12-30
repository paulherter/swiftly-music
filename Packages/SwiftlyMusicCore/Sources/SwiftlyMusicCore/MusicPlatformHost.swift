import Foundation

/// The Apple host of the core's `MusicPlatform`: the device name, a log sink and the folder for the
/// core's files (`cache.sqlite`, queue files).
public final class MusicPlatformHost: MusicPlatform {
    private let name: String
    private let sink: @Sendable (String) -> Void
    private let base: URL?

    /// - Parameters:
    ///   - deviceName: what the server lists this device under.
    ///   - supportBase: replaces the system Application Support directory (tests).
    ///   - log: where the core's log lines go (they never contain secrets); dropped by default.
    public init(
        deviceName: String = ProcessInfo.processInfo.hostName, supportBase: URL? = nil,
        log: @escaping @Sendable (String) -> Void = { _ in }
    ) {
        self.name = deviceName
        self.base = supportBase
        self.sink = log
    }

    /// Apple TV lets an app write into its caches only; the system may empty them, the core then asks the server again.
    #if os(tvOS)
    private static let folder = FileManager.SearchPathDirectory.cachesDirectory
    #else
    private static let folder = FileManager.SearchPathDirectory.applicationSupportDirectory
    #endif

    /// `Application Support/de.paulherter.swiftly.music` (Apple TV: `Caches`), made when asked (the core creates it too).
    public func dataDir() -> String {
        let support =
            base
            ?? (try? FileManager.default.url(
                for: Self.folder, in: .userDomainMask, appropriateFor: nil, create: true))
            ?? URL.temporaryDirectory
        let folder = support.appendingPathComponent("de.paulherter.swiftly.music", isDirectory: true)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        return folder.path
    }

    public func deviceName() -> String { name }
    public func log(line: String) { sink(line) }
}
