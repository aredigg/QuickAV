// swift-tools-version: 6.4

import PackageDescription

/// QuickAVKit: everything the QuickAV apps share — API models, the API client with session
/// handling, the change-event stream, Bonjour discovery, the capability probe and local
/// storage. The apps themselves only add UI and playback.
let package = Package(
    name: "QuickAVKit",
    platforms: [.macOS(.v27), .iOS(.v27), .tvOS(.v27)],
    products: [
        .library(name: "QuickAVKit", targets: ["QuickAVKit"]),
    ],
    targets: [
        .target(name: "QuickAVKit"),
        .testTarget(name: "QuickAVKitTests", dependencies: ["QuickAVKit"]),
    ]
)
