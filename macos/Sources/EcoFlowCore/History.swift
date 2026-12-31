// Точки за сутки одной станции, шаг 30 секунд.

import Foundation

public struct Point: Codable, Equatable, Sendable {
    public var t: Int
    public var wIn, wOut, soc, vin, hz, sun, ac, usb, car, tb, ti: Double?

    enum CodingKeys: String, CodingKey {
        case t, wIn = "in", wOut = "out", soc, vin, hz, sun, ac, usb, car, tb, ti
    }

    public init(t: Int, wIn: Double? = nil, wOut: Double? = nil, soc: Double? = nil, vin: Double? = nil, hz: Double? = nil, sun: Double? = nil,
                ac: Double? = nil, usb: Double? = nil, car: Double? = nil, tb: Double? = nil, ti: Double? = nil) {
        (self.t, self.wIn, self.wOut, self.soc, self.vin, self.hz, self.sun) = (t, wIn, wOut, soc, vin, hz, sun)
        (self.ac, self.usb, self.car, self.tb, self.ti) = (ac, usb, car, tb, ti)
    }

    public var date: Date { Date(timeIntervalSince1970: TimeInterval(t)) }
}

public func r1(_ x: Double) -> Double { (x * 10).rounded() / 10 }

public struct History: Sendable {
    public static let step: Double = 30
    public static let points = 2880

    public private(set) var points: [Point] = []
    public private(set) var rev = 0
    private var acc: [StationView] = []
    private var t: Double = 0

    public init() {}

    public mutating func load<S: Sequence>(_ pts: S) where S.Element == Point {
        points.append(contentsOf: pts)
        if points.count > Self.points { points.removeFirst(points.count - Self.points) }
        rev += 1
    }

    /// Средние мощности за шаг и последние значения состояния.
    public mutating func add(_ view: StationView, now: Double) {
        acc.append(view)
        if now - t < Self.step { return }
        let a = acc
        acc = []
        func avg(_ f: (StationView) -> Double?) -> Double? {
            let x = a.compactMap(f)
            return x.isEmpty ? nil : r1(x.reduce(0, +) / Double(x.count))
        }
        let last = a[a.count - 1]
        let p = Point(
            t: Int(now),
            wIn: avg { $0.wIn }, wOut: avg { $0.wOut },
            soc: last.soc.map { ($0 * 100).rounded() / 100 },
            vin: avg { $0.acIn.v }, hz: avg { $0.acIn.hz }, sun: avg { $0.solar.w },
            ac: avg { $0.acOut.w }, usb: avg { $0.usbA + $0.usbC }, car: avg { $0.car.w },
            tb: last.battery.temp, ti: last.temps.inv.map(r1)
        )
        load([p])
        t = now
    }
}
