// О чём сообщать: сеть пропала или появилась, батарея садится, батарея заряжена.

import Foundation

public enum AlertKind: String, Sendable, CaseIterable {
    case gridOff, gridOn, low, full
}

public struct Alert: Sendable {
    public var kind: AlertKind
    /// сколько длилось прежнее состояние сети, с
    public var was: Double?
    public var view: StationView

    public init(kind: AlertKind, was: Double?, view: StationView) {
        (self.kind, self.was, self.view) = (kind, was, view)
    }

    public var title: String {
        switch kind {
        case .gridOn: "Свет появился"
        case .gridOff: "Свет отключили"
        case .low: "Батарея садится"
        case .full: "Станция заряжена"
        }
    }

    public var body: String {
        let v = view
        var chips: [String] = []
        if let s = v.soc { chips.append("заряд \(Int(s.rounded())) %") }
        let left: String? = {
            guard let s = v.soc, let cap = v.capacityWh, v.wOut > 5 else { return nil }
            let floor = v.limits.minSoc ?? 0
            return fmtDur(max(s - floor, 0) / 100 * cap / v.wOut * 3600)
        }()
        let load = "нагрузка \(Int(v.wOut.rounded())) Вт"
        switch kind {
        case .gridOn:
            let head = was.map { "Сети не было \(fmtDur($0))" } ?? "Станция снова питается от сети"
            if let u = v.gridV { chips.append("сеть \(Int(u.rounded())) В") }
            if let h = v.acIn.hz { chips.append("\(Int(h.rounded())) Гц") }
            if v.mode == .charging { chips.append("идёт зарядка") }
            return ([head] + [chips.joined(separator: " · ")]).filter { !$0.isEmpty }.joined(separator: "\n")
        case .gridOff:
            let w = was.flatMap { $0 < 7 * 86400 ? " · сеть была \(fmtDur($0))" : nil } ?? ""
            if let left { chips.append("хватит на \(left)") }
            chips.append(load)
            return "Станция перешла на батарею\(w)\n" + chips.joined(separator: " · ")
        case .low:
            if let left { chips.append("хватит на \(left)") }
            chips.append(load)
            return "Подключите станцию к сети или уменьшите нагрузку\n" + chips.joined(separator: " · ")
        case .full:
            chips.append(load)
            return "Батарея набрала заданный заряд\n" + chips.joined(separator: " · ")
        }
    }
}

/// Замечает переходы состояния основной станции.
public struct AlertTracker: Sendable {
    var sn = ""
    var grid: Bool?
    var since: Double = 0
    public var pending: Double?
    var low = false
    var full: Bool?

    public init() {}

    public mutating func check(sn: String, _ v: StationView, t: Double) -> [Alert] {
        if self.sn != sn { self = AlertTracker(); self.sn = sn }
        var out: [Alert] = []
        let g = v.gridV != nil
        if let cur = grid {
            if cur == g {
                pending = nil
            } else if let p = pending {
                // ждём 5 секунд, чтобы не сообщать о коротком скачке
                if t - p >= 5 {
                    let was = t - since
                    (grid, since, pending) = (g, t, nil)
                    out.append(Alert(kind: g ? .gridOn : .gridOff, was: was, view: v))
                }
            } else {
                pending = t
            }
        } else {
            (grid, since) = (g, t)
        }
        if let soc = v.soc {
            if soc < 20 && v.mode == .discharging && !low {
                low = true
                out.append(Alert(kind: .low, was: nil, view: v))
            } else if soc > 25 {
                low = false
            }
            let isFull = v.mode == .full
            if isFull && full == false { out.append(Alert(kind: .full, was: nil, view: v)) }
            // заряд чуть просел и набрался снова — не повод сообщать второй раз
            if isFull || full == nil || soc < (v.limits.maxSoc ?? 100) - 5 { full = isFull }
        }
        return out
    }
}
