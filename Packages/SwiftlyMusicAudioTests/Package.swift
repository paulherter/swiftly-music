// swift-tools-version: 6.1
import PackageDescription

// Host tests (`swift test`) for the pure parts of Swiftly Music's Apple audio sink. The sources are
// symlinks to the app's own files (`Sources/Music/Shared/Audio`), never copies.
let package = Package(
    name: "SwiftlyMusicAudioTests",
    platforms: [.macOS(.v15), .iOS(.v18)],
    targets: [
        .target(name: "PcmAudio"),
        .testTarget(name: "PcmAudioTests", dependencies: ["PcmAudio"]),
        // The network rules of `SwiftlyMusicCore` that need no type of the core.
        .target(name: "NetRules"),
        .testTarget(name: "NetRulesTests", dependencies: ["NetRules"]),
    ],
    swiftLanguageModes: [.v6]
)
