// swift-tools-version: 6.2
import PackageDescription

let package = Package(
    name: "ad150",
    platforms: [.macOS(.v26)],
    targets: [
        // What needs no window, so that it can be tested without one.
        .target(name: "Ad150Kit"),
        .executableTarget(
            name: "ad150",
            dependencies: ["Ad150Kit"],
            swiftSettings: [.defaultIsolation(MainActor.self)]
        ),
        .testTarget(name: "Ad150KitTests", dependencies: ["Ad150Kit"]),
    ]
)
