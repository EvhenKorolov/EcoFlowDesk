// Настройки в ~/Library/Application Support/EcoFlowDesk/config.json, пароль — в связке ключей.

import Foundation
import Security

enum Panel: String, CaseIterable, Codable, Identifiable {
    case ports, power, forecast, grid, energy, flow, temps, battery
    var id: String { rawValue }
    var title: String {
        switch self {
        case .ports: "Входы и выходы"
        case .power: "Мощность"
        case .forecast: "Заряд и прогноз"
        case .grid: "Сеть за сутки"
        case .energy: "Энергия по часам"
        case .flow: "Куда уходит энергия"
        case .temps: "Температуры"
        case .battery: "Батарея"
        }
    }
    var symbol: String {
        switch self {
        case .ports: "powerplug.fill"
        case .power: "waveform.path.ecg"
        case .forecast: "battery.100percent.bolt"
        case .grid: "bolt.fill"
        case .energy: "chart.bar.fill"
        case .flow: "chart.pie.fill"
        case .temps: "thermometer.medium"
        case .battery: "minus.plus.batteryblock.fill"
        }
    }
}

/// Что можно вывести в строку меню рядом с часами.
enum MenuItem: String, CaseIterable, Codable, Identifiable {
    case soc, wIn, wOut, grid, hz, sun, time, temp
    var id: String { rawValue }
    var title: String {
        switch self {
        case .soc: "Заряд"
        case .wIn: "Вход"
        case .wOut: "Выход"
        case .grid: "Сеть"
        case .hz: "Частота сети"
        case .sun: "Солнце"
        case .time: "Время до зарядки или разряда"
        case .temp: "Температура батареи"
        }
    }
}

enum Appearance: String, CaseIterable, Codable, Identifiable {
    case system, light, dark
    var id: String { rawValue }
    var title: String {
        switch self {
        case .system: "Как в системе"
        case .light: "Светлая"
        case .dark: "Тёмная"
        }
    }
}

struct NotifyPrefs: Codable, Equatable {
    var grid = true
    var sound = true
    var low = true
    var full = false
}

struct Config: Codable, Equatable {
    var email = ""
    var sn = ""
    var apiHost = "api.ecoflow.com"
    /// SN станции, открытой в окне; пусто — основная
    var device = ""
    var onTop = false
    var range = 6
    var order: [Panel] = Panel.allCases
    var collapsed: Set<Panel> = []
    var hidden: Set<Panel> = []
    var notify = NotifyPrefs()
    var menuItems: [MenuItem] = [.soc, .wIn, .wOut]
    /// SN станций в строке меню; пусто — основная
    var menuDevices: [String] = []
    var menuIcon = true
    var showInDock = true
    var appearance: Appearance = .system
    var animation = true

    init() {}

    // Поля, которых нет в старом файле, получают значения по умолчанию.
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let d = Config()
        email = (try? c.decode(String.self, forKey: .email)) ?? d.email
        sn = (try? c.decode(String.self, forKey: .sn)) ?? d.sn
        apiHost = (try? c.decode(String.self, forKey: .apiHost)) ?? d.apiHost
        device = (try? c.decode(String.self, forKey: .device)) ?? d.device
        onTop = (try? c.decode(Bool.self, forKey: .onTop)) ?? d.onTop
        range = (try? c.decode(Int.self, forKey: .range)) ?? d.range
        let saved = (try? c.decode([Panel].self, forKey: .order)) ?? []
        order = saved + Panel.allCases.filter { !saved.contains($0) }
        collapsed = (try? c.decode(Set<Panel>.self, forKey: .collapsed)) ?? d.collapsed
        hidden = (try? c.decode(Set<Panel>.self, forKey: .hidden)) ?? d.hidden
        notify = (try? c.decode(NotifyPrefs.self, forKey: .notify)) ?? d.notify
        menuItems = (try? c.decode([MenuItem].self, forKey: .menuItems)) ?? d.menuItems
        menuDevices = (try? c.decode([String].self, forKey: .menuDevices)) ?? d.menuDevices
        menuIcon = (try? c.decode(Bool.self, forKey: .menuIcon)) ?? d.menuIcon
        showInDock = (try? c.decode(Bool.self, forKey: .showInDock)) ?? d.showInDock
        appearance = (try? c.decode(Appearance.self, forKey: .appearance)) ?? d.appearance
        animation = (try? c.decode(Bool.self, forKey: .animation)) ?? d.animation
    }

    static var dir: URL {
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        let d = base.appendingPathComponent("EcoFlowDesk", isDirectory: true)
        try? FileManager.default.createDirectory(at: d, withIntermediateDirectories: true)
        return d
    }

    static func load() -> Config {
        guard let data = try? Data(contentsOf: dir.appendingPathComponent("config.json")),
              let c = try? JSONDecoder().decode(Config.self, from: data) else { return Config() }
        return c
    }

    func save() {
        let enc = JSONEncoder()
        enc.outputFormatting = [.prettyPrinted, .sortedKeys]
        guard let data = try? enc.encode(self) else { return }
        try? data.write(to: Self.dir.appendingPathComponent("config.json"), options: .atomic)
    }
}

/// Пароль аккаунта EcoFlow в связке ключей macOS.
enum Keychain {
    static let service = "EcoFlowDesk"

    static func password(for account: String) -> String {
        guard !account.isEmpty else { return "" }
        let q: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: service, kSecAttrAccount as String: account,
            kSecReturnData as String: true, kSecMatchLimit as String: kSecMatchLimitOne,
        ]
        var out: AnyObject?
        guard SecItemCopyMatching(q as CFDictionary, &out) == errSecSuccess, let d = out as? Data else { return "" }
        return String(decoding: d, as: UTF8.self)
    }

    static func setPassword(_ password: String, for account: String) {
        guard !account.isEmpty else { return }
        let q: [String: Any] = [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: service, kSecAttrAccount as String: account]
        SecItemDelete(q as CFDictionary)
        guard !password.isEmpty else { return }
        var add = q
        add[kSecValueData as String] = Data(password.utf8)
        SecItemAdd(add as CFDictionary, nil)
    }
}
