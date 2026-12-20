// swift-tools-version: 6.0
import PackageDescription

// Drawer for Mac: one menu bar app that runs Cropmark (screenshots) and Clipmark (clipboard history).
let package = Package(
    name: "Drawer",
    platforms: [.macOS(.v14)],
    targets: [
        .executableTarget(
            name: "Drawer",
            path: "Sources/Drawer",
            linkerSettings: [.linkedLibrary("sqlite3")]
        )
    ]
)
