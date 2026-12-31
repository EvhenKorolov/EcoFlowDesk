// Состояние программы: настройки, станции, история. Им пользуются окно, строка меню и оповещения.

import AppKit
import EcoFlowCore
import Foundation
import Observation
import ServiceManagement
import UserNotifications

/// Станция в файле last.json: последние значения и история видны сразу при запуске.
private struct Cached: Codable {
    var sn = ""
    var name = ""
    var shared = false
    var t: Double = 0
    var data: Flat = [:]
    var history: [Point] = []

    init(sn: String, name: String, shared: Bool, t: Double, data: Flat, history: [Point]) {
        (self.sn, self.name, self.shared, self.t, self.data, self.history) = (sn, name, shared, t, data, history)
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        sn = (try? c.decode(String.self, forKey: .sn)) ?? ""
        name = (try? c.decode(String.self, forKey: .name)) ?? ""
        shared = (try? c.decode(Bool.self, forKey: .shared)) ?? false
        t = (try? c.decode(Double.self, forKey: .t)) ?? 0
        data = (try? c.decode(Flat.self, forKey: .data)) ?? [:]
        history = (try? c.decode([Point].self, forKey: .history)) ?? []
    }
}

private struct CacheFile: Codable {
    var devices: [String: Cached]
}

@MainActor
@Observable
final class AppModel {
    private(set) var config: Config
    private(set) var demo: Bool
    private(set) var snapshots: [Snapshot] = []
    private(set) var histories: [String: History] = [:]
    /// растёт каждую секунду: по нему перерисовываются «обновлено … назад»
    private(set) var tick = 0

    @ObservationIgnored private var cloud: Cloud?
    @ObservationIgnored private var demoStart = now()
    @ObservationIgnored private var alerts = AlertTracker()
    @ObservationIgnored private var loop: Task<Void, Never>?
    @ObservationIgnored private var lastSave = now()
    @ObservationIgnored private var lastHist: Double = 0
    @ObservationIgnored private var askedNotifications = false

    init() {
        demo = CommandLine.arguments.contains("--demo")
        config = Config.load()
        importEnvironment()
        connect()
        loop = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(nanoseconds: 1_000_000_000)
                self?.step()
            }
        }
    }

    // MARK: - настройки

    var password: String { Keychain.password(for: config.email) }
    var configured: Bool { demo || (!config.email.isEmpty && !config.sn.isEmpty && !password.isEmpty) }

    func edit(_ f: (inout Config) -> Void) {
        var c = config
        f(&c)
        guard c != config else { return }
        config = c
        c.save()
    }

    /// Новые данные аккаунта: входим заново.
    func saveAccount(email: String, password: String, sn: String, host: String) {
        saveCache()
        let email = email.trimmingCharacters(in: .whitespaces)
        if !password.isEmpty { Keychain.setPassword(password, for: email) }
        edit {
            $0.email = email
            $0.sn = sn.trimmingCharacters(in: .whitespaces).uppercased()
            $0.apiHost = host.trimmingCharacters(in: .whitespaces).isEmpty ? "api.ecoflow.com" : host.trimmingCharacters(in: .whitespaces)
            $0.device = ""
        }
        demo = false
        connect()
    }

    func setDemo(_ on: Bool) {
        guard on != demo else { return }
        if !on { saveCache() }
        demo = on
        histories = [:]
        connect()
    }

    /// Первый запуск: данные из переменных окружения, как файл .env у версии для Windows.
    private func importEnvironment() {
        let env = ProcessInfo.processInfo.environment
        guard config.email.isEmpty, let e = env["ECOFLOW_USERNAME"], let p = env["ECOFLOW_PASSWORD"], let sn = env["DEVICE_SN"] else { return }
        Keychain.setPassword(p, for: e)
        edit {
            $0.email = e
            $0.sn = sn
        }
    }

    var launchAtLogin: Bool {
        get { SMAppService.mainApp.status == .enabled }
        set {
            do {
                if newValue { try SMAppService.mainApp.register() } else { try SMAppService.mainApp.unregister() }
            } catch {
                NSLog("EcoFlowDesk: автозапуск: %@", error.localizedDescription)
            }
            tick += 1
        }
    }

    // MARK: - станции

    private func connect() {
        cloud?.stop()
        cloud = nil
        if demo {
            demoStart = now()
            let hour = Double(Calendar.current.component(.hour, from: Date())) + Double(Calendar.current.component(.minute, from: Date())) / 60
            histories = [:]
            for sn in [Demo.sn1, Demo.sn2] {
                var h = History()
                h.load(Demo.history(sn: sn, now: now(), localHour: hour))
                histories[sn] = h
            }
        } else if configured {
            var cached = loadCache()
            if !cached.contains(where: { $0.sn == config.sn }) {
                cached = [] // данные другого аккаунта не нужны
                histories = [:]
            }
            let c = Cloud(Account(email: config.email, password: password, sn: config.sn, host: config.apiHost), cached: cached)
            cloud = c
            c.start()
        }
        alerts = AlertTracker()
        refresh()
    }

    private func refresh() {
        if demo {
            let t = now() - demoStart
            func snap(_ sn: String, _ name: String, _ shared: Bool, _ data: Flat) -> Snapshot {
                Snapshot(sn: sn, name: name, shared: shared, data: data, lastUpdate: now() - 1, soc: nil, status: .online, error: "")
            }
            snapshots = [snap(Demo.sn1, "DELTA 2", false, Demo.delta2(t)), snap(Demo.sn2, "DELTA 3 Max Plus", true, Demo.delta3(t))]
        } else {
            snapshots = cloud?.snapshots() ?? []
        }
    }

    /// Раз в секунду: снимок станций; раз в 5 секунд — история; раз в минуту — файл с историей.
    private func step() {
        refresh()
        tick += 1
        let t = now()
        if t - lastHist >= 5 {
            lastHist = t
            for s in snapshots where s.status == .online {
                if let v = s.view { histories[s.sn, default: History()].add(v, now: t) }
            }
        }
        if t - lastSave > 60 {
            lastSave = t
            saveCache()
        }
        if let s = main, s.status == .online, !demo, let v = s.view {
            for a in alerts.check(sn: s.sn, v, t: t) { notify(a) }
        } else {
            alerts.pending = nil
        }
    }

    /// Основная станция: за ней следят строка меню и оповещения.
    var main: Snapshot? { snapshots.first }

    /// Станция, открытая в окне. Если доступ к ней отозван — основная.
    var selected: Snapshot? { snapshots.first { $0.sn == config.device } ?? snapshots.first }

    func select(_ sn: String) {
        edit { $0.device = sn == main?.sn ? "" : sn }
    }

    func history(_ sn: String) -> [Point] { histories[sn]?.points ?? [] }

    /// Станции в строке меню в порядке списка; если ничего не выбрано — основная.
    var menuStations: [Snapshot] {
        let picked = snapshots.filter { config.menuDevices.contains($0.sn) }.prefix(3)
        return picked.isEmpty ? Array(snapshots.prefix(1)) : Array(picked)
    }

    // MARK: - кэш

    private var cacheURL: URL { Config.dir.appendingPathComponent("last.json") }

    private func loadCache() -> [Device] {
        guard let data = try? Data(contentsOf: cacheURL), let file = try? JSONDecoder().decode(CacheFile.self, from: data) else { return [] }
        let cutoff = Int(now() - Double(History.points) * History.step)
        histories = [:]
        return file.devices.compactMap { sn, c in
            guard !sn.isEmpty else { return nil }
            var h = History()
            h.load(c.history.filter { $0.t >= cutoff })
            histories[sn] = h
            return Device(sn: sn, name: c.name, shared: c.shared, data: c.data, lastUpdate: c.t)
        }
    }

    func saveCache() {
        guard !demo else { return }
        var out: [String: Cached] = [:]
        for s in snapshots {
            out[s.sn] = Cached(sn: s.sn, name: s.name, shared: s.shared, t: s.lastUpdate, data: s.data, history: history(s.sn))
        }
        guard out.values.contains(where: { !$0.data.isEmpty }), let data = try? JSONEncoder().encode(CacheFile(devices: out)) else { return }
        try? data.write(to: cacheURL, options: .atomic)
    }

    // MARK: - оповещения

    private var canNotify: Bool { Bundle.main.bundleIdentifier != nil }

    private func notify(_ a: Alert) {
        let n = config.notify
        let wanted = switch a.kind {
        case .gridOn, .gridOff: n.grid
        case .low: n.low
        case .full: n.full
        }
        if wanted { post(a) }
    }

    /// Пример оповещения из настроек.
    func testNotify(_ kind: AlertKind) {
        post(Alert(kind: kind, was: 2 * 3600 + 17 * 60, view: main?.view ?? StationView()))
    }

    private func post(_ a: Alert) {
        guard canNotify else { return NSLog("EcoFlowDesk: %@ — %@", a.title, a.body) }
        let center = UNUserNotificationCenter.current()
        let sound = config.notify.sound
        center.requestAuthorization(options: [.alert, .sound]) { ok, _ in
            guard ok else { return }
            let c = UNMutableNotificationContent()
            c.title = a.title
            c.body = a.body
            if sound { c.sound = .default }
            center.add(UNNotificationRequest(identifier: "\(a.kind.rawValue)-\(Date().timeIntervalSince1970)", content: c, trigger: nil))
        }
    }

    func askForNotifications() {
        guard canNotify, !askedNotifications else { return }
        askedNotifications = true
        UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound]) { _, _ in }
    }
}
