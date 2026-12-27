// swift-tools-version: 6.2
import PackageDescription

let onMain: [SwiftSetting] = [.defaultIsolation(MainActor.self)]

let package = Package(
    name: "ad150",
    platforms: [.macOS(.v26)],
    targets: [
        // What needs no window, so that it can be tested without one.
        .target(name: "Ad150Kit"),
        // The windows, menus and state that both versions share.
        .target(name: "Ad150App", dependencies: ["Ad150Kit"], swiftSettings: onMain),
        // The full version, whose blocker runs in a network extension.
        .executableTarget(name: "ad150", dependencies: ["Ad150App", "Ad150Kit"], swiftSettings: onMain),
        // ad150 Lite, for the App Store, where Safari does the blocking. The blocker's Rust code is
        // in the app itself, so build that first: build.sh does.
        .target(name: "CAd150"),
        .executableTarget(
            name: "ad150Lite", dependencies: ["Ad150App", "Ad150Kit", "CAd150"], swiftSettings: onMain,
            linkerSettings: [
                .unsafeFlags(["-L\(Context.packageDirectory)/../app/target/lite/release"]),
                .linkedLibrary("ad150"), .linkedFramework("Security"),
                .linkedFramework("SystemConfiguration"),
            ]),
        .testTarget(name: "Ad150KitTests", dependencies: ["Ad150Kit"]),
    ]
)
