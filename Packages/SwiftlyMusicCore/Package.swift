// swift-tools-version: 6.1
import PackageDescription

// The Swiftly Music Rust core. `Sources/SwiftlyMusicCore/Generated.swift` comes from
// `cargo run -p xtask -- swift-bindings --core music --write`; `SwiftlyMusicCoreFFI.xcframework` from
// `SWIFTLY_CORE=music Werkzeuge/apple-core-remote.sh` and is git-ignored. Host classes that are the same
// as the Player's (HTTP client, Keychain store, secret gate, change loop) are symlinks into
// `../SwiftlyCore`, never copies.
let package = Package(
    name: "SwiftlyMusicCore",
    platforms: [.iOS(.v18), .tvOS(.v18), .macOS(.v15)],
    products: [
        .library(name: "SwiftlyMusicCore", targets: ["SwiftlyMusicCore"])
    ],
    targets: [
        .binaryTarget(name: "SwiftlyMusicCoreFFI", path: "SwiftlyMusicCoreFFI.xcframework"),
        .target(
            name: "SwiftlyMusicCore", dependencies: ["SwiftlyMusicCoreFFI"],
            // Security: the Keychain store. HTTP is URLSession (no TLS stack in the core).
            linkerSettings: [.linkedFramework("Security"), .linkedFramework("CoreFoundation")]),
    ],
    swiftLanguageModes: [.v6]
)
