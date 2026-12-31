// swift-tools-version:5.10
import PackageDescription

let package = Package(
    name: "EcoFlowDesk",
    platforms: [.macOS(.v14)],
    products: [
        .executable(name: "EcoFlowDesk", targets: ["EcoFlowDesk"]),
    ],
    targets: [
        // Протокол и расчёты без интерфейса: их проверяют тесты.
        .target(name: "EcoFlowCore"),
        .executableTarget(name: "EcoFlowDesk", dependencies: ["EcoFlowCore"]),
        .testTarget(name: "EcoFlowCoreTests", dependencies: ["EcoFlowCore"]),
    ]
)
