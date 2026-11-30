// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "Cropmark",
    platforms: [.macOS(.v14)],
    targets: [
        .executableTarget(
            name: "Cropmark",
            path: "Sources/Cropmark"
        )
    ]
)
