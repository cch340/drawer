// swift-tools-version: 6.0
import PackageDescription

// Drawer for Mac: one menu bar app that runs Cropmark (screenshots) and Clipmark (clipboard history).
let package = Package(
    name: "Drawer",
    platforms: [.macOS(.v14)],
    dependencies: [
        // Updates (Updater.swift). An exact version: it replaces the app, so it changes only on purpose.
        .package(url: "https://github.com/sparkle-project/Sparkle", exact: "2.11.1"),
    ],
    targets: [
        .executableTarget(
            name: "Drawer",
            dependencies: [.product(name: "Sparkle", package: "Sparkle")],
            path: "Sources/Drawer",
            linkerSettings: [
                .linkedLibrary("sqlite3"),
                // Where Sparkle.framework is: in the app (build.sh), and beside the harness.
                .unsafeFlags(["-Xlinker", "-rpath", "-Xlinker", "@executable_path/../Frameworks",
                              "-Xlinker", "-rpath", "-Xlinker", "@executable_path"]),
            ]
        )
    ]
)
