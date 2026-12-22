// Облако EcoFlow: свои станции аккаунта и те, к которым открыли доступ.
//
// Вход в API приложения EcoFlow, MQTT-сертификат, подписка и запрос «пришли всё». Станция отправляет
// данные в облако, только пока её об этом просят: запрос latestQuotas в .../thing/property/get (его же
// шлёт приложение на телефоне) возвращает полный набор в get_reply и будит поток обновлений в
// /app/device/property/<sn>.

import EcoFlowCore
import Foundation

enum Conn: String {
    case connecting, online, offline, error
}

private let userAgent = "EcoFlow/5.1.0 (Android; 10)"
private let onlineTimeout: Double = 90 // секунд без данных — станция не на связи
private let quotaInterval: Double = 30 // между полными запросами, пока данные идут
private let wakeInterval: Double = 5 // и пока станция молчит
private let quietAfter: Double = 15
private let listInterval: Double = 120 // обновление списка станций

func now() -> Double { Date().timeIntervalSince1970 }

/// Одна станция: последние значения и состояние связи.
struct Device {
    var sn: String
    var name: String
    var shared: Bool
    var data: Flat
    var lastUpdate: Double
    /// заряд из списка станций, пока данных нет
    var soc: Double?
    var live = false // данные приходили в этом запуске
    var listed: Bool? // отметка «на связи» из списка станций
    var cloudOffline = false // облако ответило, что станция не подключена
    var nextRequest: Double = 0
    var born = now()

    init(sn: String, name: String = "", shared: Bool = false, data: Flat = [:], lastUpdate: Double = 0) {
        self.sn = sn
        self.name = name.isEmpty ? sn : name
        self.shared = shared
        self.data = data
        self.lastUpdate = lastUpdate
    }

    func status(_ conn: Conn) -> Conn {
        let fresh = live && now() - lastUpdate <= onlineTimeout
        if conn == .error || (conn == .connecting && !fresh) { return conn }
        if fresh && !cloudOffline { return .online }
        let waiting = !live && now() - born < onlineTimeout
        return waiting && !cloudOffline && listed != false ? .connecting : .offline
    }
}

/// То, что видят окно и меню.
struct Snapshot: Identifiable {
    var sn: String
    var name: String
    var shared: Bool
    var data: Flat
    var lastUpdate: Double
    var soc: Double?
    var status: Conn
    var error: String
    var id: String { sn }
    var view: StationView? { StationView.build(data, sn: sn, name: name) }
}

struct Account {
    var email: String
    var password: String
    var sn: String
    var host: String
}

struct CloudError: LocalizedError {
    var message: String
    var errorDescription: String? { message }
    init(_ m: String) { message = m }
}

private struct Session {
    var token: String
    var userID: String
    var httpHost: String
    var mqttHost: String
    var mqttPort: UInt16
    var mqttUser: String
    var mqttPass: String
}

@MainActor
final class Cloud {
    private let acc: Account
    private(set) var devices: [Device]
    private var conn: Conn = .connecting
    private var error = ""
    private var mqtt: MQTTClient?
    private var mqttUp = false
    private var mqttPause: Double = 1
    private var task: Task<Void, Never>?

    init(_ acc: Account, cached: [Device]) {
        self.acc = acc
        devices = cached
        if !devices.contains(where: { $0.sn == acc.sn }) { devices.append(Device(sn: acc.sn)) }
    }

    func start() {
        task = Task { [weak self] in await self?.run() }
    }

    func stop() {
        task?.cancel()
        task = nil
        dropMQTT()
    }

    /// Основная станция первой, затем остальные свои, затем с общим доступом.
    func snapshots() -> [Snapshot] {
        devices.map {
            Snapshot(sn: $0.sn, name: $0.name, shared: $0.shared, data: $0.data, lastUpdate: $0.lastUpdate, soc: $0.soc,
                     status: $0.status(conn), error: error)
        }
        .sorted { a, b in
            let ka = (a.sn == acc.sn ? 0 : 1, a.shared ? 1 : 0, a.name), kb = (b.sn == acc.sn ? 0 : 1, b.shared ? 1 : 0, b.name)
            return ka < kb
        }
    }

    private func dropMQTT() {
        mqtt?.onClose = nil
        mqtt?.onMessage = nil
        mqtt?.onConnect = nil
        mqtt?.disconnect()
        mqtt = nil
        mqttUp = false
    }

    private func sleep(_ sec: Double) async {
        try? await Task.sleep(nanoseconds: UInt64(sec * 1e9))
    }

    private func run() async {
        var backoff: Double = 5
        while !Task.isCancelled {
            do {
                try await session()
                backoff = 5
            } catch {
                let msg = (error as? CloudError)?.message ?? "Нет связи с облаком EcoFlow: \(error.localizedDescription)"
                NSLog("EcoFlowDesk: %@", msg)
                conn = .error
                self.error = msg
                await sleep(backoff)
                backoff = min(backoff * 2, 120)
            }
            dropMQTT()
        }
    }

    /// Один вход в аккаунт; возврат без ошибки — пора войти заново.
    private func session() async throws {
        conn = .connecting
        error = ""
        let s = try await authorize()
        await refreshDevices(s)
        connect(s)
        let start = now()
        var lastList = start
        var mqttRetry: Double = 0
        while !Task.isCancelled {
            let t = now()
            // MQTT оборвался — подключаемся снова с растущей паузой
            if mqtt == nil {
                if mqttRetry == 0 {
                    mqttRetry = t + mqttPause
                    mqttPause = min(mqttPause * 2, 60)
                } else if t >= mqttRetry {
                    mqttRetry = 0
                    connect(s)
                }
            }
            requestDue(s, t)
            if t - lastList > listInterval {
                lastList = t
                await refreshDevices(s)
            }
            // сертификат со временем устаревает: входим заново раз в 6 часов или после долгой тишины
            let last = devices.map(\.lastUpdate).reduce(start, max)
            if t - start > 6 * 3600 || t - last > 300 {
                NSLog("EcoFlowDesk: повторный вход")
                return
            }
            await sleep(1)
        }
    }

    private func request(_ url: String, query: [String: String] = [:], token: String? = nil, json: [String: Any]? = nil) async throws -> [String: Any] {
        guard var comps = URLComponents(string: url) else { throw CloudError("Неверный адрес сервера: \(url)") }
        if !query.isEmpty { comps.queryItems = query.map { URLQueryItem(name: $0.key, value: $0.value) } }
        var r = URLRequest(url: comps.url!, timeoutInterval: 15)
        r.setValue("en_US", forHTTPHeaderField: "lang")
        r.setValue(userAgent, forHTTPHeaderField: "User-Agent")
        if let token { r.setValue("Bearer \(token)", forHTTPHeaderField: "authorization") }
        if let json {
            r.httpMethod = "POST"
            r.setValue("application/json", forHTTPHeaderField: "Content-Type")
            r.httpBody = try JSONSerialization.data(withJSONObject: json)
        }
        let data: Data, resp: URLResponse
        do {
            (data, resp) = try await URLSession.shared.data(for: r)
        } catch {
            throw CloudError("Нет связи с облаком EcoFlow: \(error.localizedDescription)")
        }
        if let h = resp as? HTTPURLResponse, h.statusCode != 200 {
            throw CloudError("Облако EcoFlow ответило ошибкой \(h.statusCode)")
        }
        guard let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            throw CloudError("Непонятный ответ облака")
        }
        return obj
    }

    private func authorize() async throws -> Session {
        let host = acc.host
        let login: [String: Any] = [
            "email": acc.email, "password": Data(acc.password.utf8).base64EncodedString(), "scene": "IOT_APP", "userType": "ECOFLOW",
        ]
        let r = try await request("https://\(host)/auth/login", json: login)
        let code = text(r["code"])
        let data = r["data"] as? [String: Any]
        let token = data?["token"] as? String
        let userID = text((data?["user"] as? [String: Any])?["userId"])
        guard let token, code == "0" || code.isEmpty, !userID.isEmpty else {
            throw CloudError("Вход не выполнен: \(r["message"] as? String ?? "неизвестный ответ сервера")")
        }
        let c = try await request("https://\(host)/iot-auth/app/certification", query: ["userId": userID], token: token)
        let cert = c["data"] as? [String: Any] ?? [:]
        let mqttHost = text(cert["url"])
        if mqttHost.isEmpty { throw CloudError("Облако не выдало доступ к данным станций") }
        return Session(
            token: token, userID: userID,
            httpHost: mqttHost.contains("-e.ecoflow") ? "api-e.ecoflow.com" : host,
            mqttHost: mqttHost, mqttPort: UInt16(text(cert["port"])) ?? 8883,
            mqttUser: text(cert["certificateAccount"]), mqttPass: text(cert["certificatePassword"])
        )
    }

    /// Свои ("bound") и общие ("share") станции. При ошибке остаётся прежний список.
    private func refreshDevices(_ s: Session) async {
        let found: [String: Any]
        do {
            let r = try await request("https://\(s.httpHost)/iot-service/user/device", query: ["userId": s.userID], token: s.token)
            guard let d = r["data"] as? [String: Any] else { return NSLog("EcoFlowDesk: список станций: пустой ответ") }
            found = d
        } catch {
            return NSLog("EcoFlowDesk: список станций: %@", error.localizedDescription)
        }
        var listed: [(String, Bool, [String: Any])] = []
        for (group, shared) in [("bound", false), ("share", true)] {
            for (sn, info) in (found[group] as? [String: Any] ?? [:]).sorted(by: { $0.key < $1.key }) where !listed.contains(where: { $0.0 == sn }) {
                listed.append((sn, shared, info as? [String: Any] ?? [:]))
            }
        }
        var new: [String] = []
        for (sn, shared, info) in listed {
            if !devices.contains(where: { $0.sn == sn }) {
                devices.append(Device(sn: sn, shared: shared))
                new.append(sn)
            }
            guard let i = devices.firstIndex(where: { $0.sn == sn }) else { continue }
            if let n = info["deviceName"] as? String, !n.isEmpty { devices[i].name = n }
            devices[i].shared = shared
            if let o = info["online"] as? NSNumber { devices[i].listed = o.intValue != 0 }
            devices[i].soc = (info["soc"] as? NSNumber)?.doubleValue
        }
        devices.removeAll { d in d.sn != acc.sn && !listed.contains { $0.0 == d.sn } } // доступ отозван
        if mqttUp, let m = mqtt { new.forEach { subscribe(m, s.userID, $0) } }
    }

    private func connect(_ s: Session) {
        dropMQTT()
        let m = MQTTClient(.init(host: s.mqttHost, port: s.mqttPort, clientID: "ANDROID_\(UUID().uuidString)_\(s.userID)",
                                 username: s.mqttUser, password: s.mqttPass))
        m.onConnect = { [weak self, weak m] in
            Task { @MainActor in
                guard let self, let m, m === self.mqtt else { return }
                NSLog("EcoFlowDesk: MQTT подключён")
                self.mqttUp = true
                self.mqttPause = 1
                self.conn = .online
                self.error = ""
                for i in self.devices.indices { self.devices[i].nextRequest = 0 }
                self.devices.forEach { self.subscribe(m, s.userID, $0.sn) }
            }
        }
        m.onMessage = { [weak self] topic, payload in
            Task { @MainActor in self?.onMessage(topic, payload) }
        }
        m.onClose = { [weak self, weak m] reason in
            Task { @MainActor in
                guard let self, let m, m === self.mqtt else { return }
                NSLog("EcoFlowDesk: MQTT: %@", reason)
                self.mqtt = nil
                self.mqttUp = false
                if reason.contains("отклонило") {
                    self.conn = .error
                    self.error = "Облако \(reason.replacingOccurrences(of: "облако ", with: ""))"
                }
            }
        }
        mqtt = m
        m.connect()
    }

    private func subscribe(_ m: MQTTClient, _ uid: String, _ sn: String) {
        m.subscribe(["/app/device/property/\(sn)", "/app/\(uid)/\(sn)/thing/property/get_reply", "/app/\(uid)/\(sn)/thing/property/set_reply"])
    }

    private func requestDue(_ s: Session, _ t: Double) {
        guard mqttUp, let m = mqtt else { return }
        for i in devices.indices where t >= devices[i].nextRequest {
            let d = devices[i]
            let asleep = d.cloudOffline || d.listed == false
            let quiet = t - d.lastUpdate > quietAfter
            devices[i].nextRequest = t + (quiet && !asleep ? wakeInterval : quotaInterval)
            let topic = "/app/\(s.userID)/\(d.sn)/thing/property/get"
            // DELTA 2 понимает JSON, DELTA 3 — только protobuf; пока станция не ответила, шлём оба запроса
            let v3 = d.data.keys.contains { $0.hasPrefix("v3") }
            let ms = UInt64(t * 1000)
            if !v3 {
                let q: [String: Any] = ["from": "Android", "id": "\(ms)\(100 + ms % 900)", "moduleType": 0,
                                        "operateType": "latestQuotas", "params": [String: Any](), "version": "1.1"]
                if let body = try? JSONSerialization.data(withJSONObject: q) { m.publish(topic, body) }
            }
            if v3 || (d.data.isEmpty && !d.sn.hasPrefix("R")) {
                m.publish(topic, Data(Proto.getAllRequest(nowMs: ms)))
            }
        }
    }

    private func onMessage(_ topic: String, _ payload: Data) {
        guard let i = devices.firstIndex(where: { topic.contains($0.sn) }) else { return }
        let flat: Flat
        if let f = FlatJSON.decode(payload) {
            flat = f
        } else {
            do {
                flat = try Proto.decode([UInt8](payload))
            } catch Proto.Failure.offline {
                devices[i].cloudOffline = true
                return
            } catch {
                return
            }
        }
        guard !flat.isEmpty else { return }
        devices[i].data.merge(flat) { $1 }
        devices[i].lastUpdate = now()
        devices[i].live = true
        devices[i].cloudOffline = false
    }
}

private func text(_ v: Any?) -> String {
    switch v {
    case let s as String: return s
    case let n as NSNumber: return n.stringValue
    default: return ""
    }
}
