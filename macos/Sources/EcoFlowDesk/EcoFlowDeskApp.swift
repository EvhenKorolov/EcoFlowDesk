// EcoFlow Desk для macOS: окно со станцией, строка меню и оповещения.

import AppKit
import SwiftUI

@MainActor
func applyDockPolicy(_ show: Bool) {
    NSApp.setActivationPolicy(show ? .regular : .accessory)
    if show { NSApp.activate(ignoringOtherApps: true) }
}

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate {
    let model = AppModel()

    func applicationDidFinishLaunching(_ notification: Notification) {
        if !model.config.showInDock { NSApp.setActivationPolicy(.accessory) }
    }

    /// Закрытое окно не завершает программу: она остаётся в строке меню.
    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { false }

    func applicationWillTerminate(_ notification: Notification) {
        model.saveCache()
    }
}

@main
struct EcoFlowDeskApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) private var delegate
    private var model: AppModel { delegate.model }

    var body: some Scene {
        Window("EcoFlow Desk", id: "main") {
            DashboardView()
                .environment(model)
                .preferredColorScheme(scheme)
                .environment(\.locale, Locale(identifier: "ru_RU"))
        }
        .defaultSize(width: 520, height: 880)
        .windowToolbarStyle(.unifiedCompact)
        .commands {
            CommandGroup(replacing: .newItem) {}
        }

        MenuBarExtra {
            MenuBarPanel()
                .environment(model)
                .preferredColorScheme(scheme)
                .environment(\.locale, Locale(identifier: "ru_RU"))
        } label: {
            MenuBarLabel().environment(model).environment(\.locale, Locale(identifier: "ru_RU"))
        }
        .menuBarExtraStyle(.window)

        Settings {
            SettingsView()
                .environment(model)
                .preferredColorScheme(scheme)
                .environment(\.locale, Locale(identifier: "ru_RU"))
        }
    }

    private var scheme: ColorScheme? {
        switch model.config.appearance {
        case .system: nil
        case .light: .light
        case .dark: .dark
        }
    }
}
