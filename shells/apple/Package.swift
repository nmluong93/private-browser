// swift-tools-version: 6.0
import PackageDescription

// The core's library and bindings are made by scripts/build-apple-core.sh,
// which must run before anything here builds.
let package = Package(
    name: "PrivateBrowser",
    defaultLocalization: "en",
    platforms: [.macOS(.v14)],
    targets: [
        .systemLibrary(name: "pb_ffiFFI", path: "Generated/pb_ffiFFI"),
        .target(
            name: "CoreBindings",
            dependencies: ["pb_ffiFFI"],
            path: "Generated/CoreBindings",
            linkerSettings: [.unsafeFlags(["-L\(Context.packageDirectory)/Generated/lib"])]
        ),
        .target(name: "Adapters", dependencies: ["CoreBindings"]),
        .executableTarget(name: "PrivateBrowser", dependencies: ["Adapters", "CoreBindings"]),
        .testTarget(name: "PrivateBrowserTests", dependencies: ["PrivateBrowser", "Adapters", "CoreBindings"]),
    ],
    // UniFFI's generated code is not ready for Swift 6 mode.
    swiftLanguageModes: [.v5]
)
