// swift-tools-version: 6.0
import PackageDescription

// Small types the Apple apps share with Swiftly Player: looks, pictures, support. The rules of Swiftly Music live in the Rust core.
let package = Package(
    name: "JellyfinKit",
    defaultLocalization: "en",
    platforms: [.iOS(.v18), .tvOS(.v18), .macOS(.v14)],
    products: [
        .library(name: "JellyfinKit", targets: ["JellyfinKit"])
    ],
    targets: [
        .target(name: "JellyfinKit",
                resources: [.process("Resources")])
    ]
)
