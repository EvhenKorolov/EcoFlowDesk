// Небольшой клиент MQTT 3.1.1 поверх Network.framework: TLS, вход, подписка, публикация с QoS 0.
// Больше облаку EcoFlow не нужно, а сторонняя библиотека была бы тяжелее всего остального.

import Foundation
import Network

final class MQTTClient: @unchecked Sendable {
    struct Options {
        var host: String
        var port: UInt16
        var clientID: String
        var username: String
        var password: String
        var keepAlive: UInt16 = 60
    }

    /// Все колбэки приходят на собственной очереди клиента.
    var onConnect: (() -> Void)?
    var onMessage: ((String, Data) -> Void)?
    var onClose: ((String) -> Void)?

    private let opts: Options
    private let queue = DispatchQueue(label: "ecoflow.mqtt")
    private var conn: NWConnection?
    private var buffer = Data()
    private var timer: DispatchSourceTimer?
    private var packetID: UInt16 = 0
    private var lastIncoming = Date()
    private var closed = false

    init(_ opts: Options) { self.opts = opts }

    func connect() {
        queue.async { [self] in
            let tls = NWProtocolTLS.Options()
            let params = NWParameters(tls: tls, tcp: NWProtocolTCP.Options())
            let c = NWConnection(host: NWEndpoint.Host(opts.host), port: NWEndpoint.Port(rawValue: opts.port) ?? 8883, using: params)
            conn = c
            c.stateUpdateHandler = { [weak self] state in
                guard let self else { return }
                switch state {
                case .ready:
                    self.send(self.connectPacket())
                    self.receive()
                case let .failed(e):
                    self.finish("нет соединения: \(e.localizedDescription)")
                case let .waiting(e):
                    self.finish("ожидание сети: \(e.localizedDescription)")
                case .cancelled:
                    self.finish("соединение закрыто")
                default:
                    break
                }
            }
            c.start(queue: queue)
        }
    }

    func disconnect() {
        queue.async { [self] in
            guard !closed else { return }
            send(Data([0xe0, 0x00]))
            finish("отключено")
        }
    }

    func subscribe(_ topics: [String]) {
        queue.async { [self] in
            guard !topics.isEmpty else { return }
            var body = Data()
            body.append(u16(nextID()))
            for t in topics {
                body.append(str(t))
                body.append(0) // QoS 0
            }
            send(packet(0x82, body))
        }
    }

    func publish(_ topic: String, _ payload: Data) {
        queue.async { [self] in
            var body = str(topic)
            body.append(payload)
            send(packet(0x30, body))
        }
    }

    // MARK: - внутреннее

    private func finish(_ reason: String) {
        guard !closed else { return }
        closed = true
        timer?.cancel()
        timer = nil
        conn?.cancel()
        conn = nil
        onClose?(reason)
    }

    private func nextID() -> UInt16 {
        packetID = packetID == .max ? 1 : packetID + 1
        return packetID
    }

    private func send(_ d: Data) {
        conn?.send(content: d, completion: .contentProcessed { [weak self] e in
            if let e { self?.queue.async { self?.finish("ошибка отправки: \(e.localizedDescription)") } }
        })
    }

    private func receive() {
        conn?.receive(minimumIncompleteLength: 1, maximumLength: 1 << 16) { [weak self] data, _, done, error in
            guard let self else { return }
            if let data, !data.isEmpty {
                self.lastIncoming = Date()
                self.buffer.append(data)
                self.drain()
            }
            if let error { return self.finish("ошибка чтения: \(error.localizedDescription)") }
            if done { return self.finish("сервер закрыл соединение") }
            if !self.closed { self.receive() }
        }
    }

    private func drain() {
        while true {
            let b = [UInt8](buffer.prefix(5))
            guard b.count >= 2 else { return }
            var len = 0, mul = 1, i = 1
            while true {
                guard i < b.count else {
                    if b.count >= 5 { return finish("неверный пакет") }
                    return // длина ещё не дошла
                }
                let x = Int(b[i])
                len += (x & 0x7f) * mul
                mul *= 128
                i += 1
                if x < 0x80 { break }
                if i > 4 { return finish("неверный пакет") }
            }
            if len > 4 << 20 { return finish("слишком большой пакет") }
            guard buffer.count >= i + len else { return }
            let start = buffer.startIndex
            let body = Data(buffer[(start + i)..<(start + i + len)])
            let head = b[0]
            buffer.removeSubrange(start..<(start + i + len))
            handle(head, body)
            if closed { return }
        }
    }

    private func handle(_ head: UInt8, _ body: Data) {
        let p = [UInt8](body)
        switch head >> 4 {
        case 2: // CONNACK
            guard p.count >= 2, p[1] == 0 else {
                let code = p.count >= 2 ? Int(p[1]) : -1
                return finish(code == 4 || code == 5 ? "облако отклонило вход (код \(code))" : "облако отклонило подключение (код \(code))")
            }
            startPing()
            onConnect?()
        case 3: // PUBLISH
            guard p.count >= 2 else { return }
            let tlen = Int(p[0]) << 8 | Int(p[1])
            guard p.count >= 2 + tlen else { return }
            let topic = String(decoding: p[2..<(2 + tlen)], as: UTF8.self)
            var at = 2 + tlen
            let qos = (head >> 1) & 3
            if qos > 0 {
                guard p.count >= at + 2 else { return }
                send(Data([qos == 1 ? 0x40 : 0x50, 0x02, p[at], p[at + 1]]))
                at += 2
            }
            onMessage?(topic, Data(p[at...]))
        default: // SUBACK, PINGRESP и прочее
            break
        }
    }

    private func startPing() {
        timer?.cancel()
        let t = DispatchSource.makeTimerSource(queue: queue)
        let every = Double(max(opts.keepAlive / 2, 5))
        t.schedule(deadline: .now() + every, repeating: every)
        t.setEventHandler { [weak self] in
            guard let self else { return }
            if Date().timeIntervalSince(self.lastIncoming) > Double(self.opts.keepAlive) * 1.5 {
                return self.finish("облако перестало отвечать")
            }
            self.send(Data([0xc0, 0x00]))
        }
        t.resume()
        timer = t
    }

    private func connectPacket() -> Data {
        var body = str("MQTT")
        body.append(4) // 3.1.1
        body.append(0xc2) // имя, пароль, чистая сессия
        body.append(u16(opts.keepAlive))
        body.append(str(opts.clientID))
        body.append(str(opts.username))
        body.append(str(opts.password))
        return packet(0x10, body)
    }

    private func packet(_ type: UInt8, _ body: Data) -> Data {
        var out = Data([type])
        var n = body.count
        repeat {
            var b = UInt8(n % 128)
            n /= 128
            if n > 0 { b |= 0x80 }
            out.append(b)
        } while n > 0
        out.append(body)
        return out
    }

    private func u16(_ x: UInt16) -> Data { Data([UInt8(x >> 8), UInt8(x & 0xff)]) }
    private func str(_ s: String) -> Data {
        let b = Data(s.utf8)
        return u16(UInt16(b.count)) + b
    }
}
