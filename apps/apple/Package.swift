// swift-tools-version: 5.10
import PackageDescription

let package = Package(
    name: "Lumina",
    platforms: [.macOS(.v14)],
    products: [
        .library(name: "LuminaCore", targets: ["LuminaCore"]),
        .executable(name: "LuminaMac", targets: ["LuminaMac"]),
    ],
    targets: [
        .target(name: "LuminaCore"),
        .executableTarget(name: "LuminaMac", dependencies: ["LuminaCore"], resources: [.process("Resources")]),
        .testTarget(name: "LuminaCoreTests", dependencies: ["LuminaCore"]),
        .testTarget(name: "LuminaMacTests", dependencies: ["LuminaMac"]),
    ]
)
