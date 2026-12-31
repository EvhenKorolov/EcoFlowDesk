// Сырые ключи станции -> понятные значения для окна, строки меню и оповещений.

import Foundation

public enum Mode: String, Codable, Sendable {
    case charging, discharging, full, idle
}

public struct PowerPort: Equatable, Sendable {
    public var w: Double?
    public var v: Double?
    public var a: Double?
    public var hz: Double?
    public var on: Bool?
    public var xboost: Bool?
    public init(w: Double? = nil, v: Double? = nil, a: Double? = nil, hz: Double? = nil, on: Bool? = nil, xboost: Bool? = nil) {
        (self.w, self.v, self.a, self.hz, self.on, self.xboost) = (w, v, a, hz, on, xboost)
    }
}

public struct Battery: Equatable, Sendable {
    public var v, a, w, temp, mosTemp, cellMinT, cellMaxT, cellMinV, cellMaxV: Double?
    /// напряжения отдельных ячеек, В
    public var cells: [Double] = []
    public var cycles, soh, remainMah, fullMah, designMah: Double?
    /// энергия за всё время работы, Вт·ч
    public var lifeIn, lifeOut: Double?
    public init() {}
}

public struct Temps: Equatable, Sendable {
    public var inv, mppt, bat: Double?
    public init() {}
}

public struct Limits: Equatable, Sendable {
    public var maxSoc, minSoc, acChgW, reserve: Double?
    public init() {}
}

public struct StationError: Equatable, Sendable, Hashable {
    public var unit: String
    public var code: Int
}

public struct StationView: Equatable, Sendable {
    public var soc: Double?
    public var mode: Mode = .idle
    public var minutes: Double?
    public var energyWh: Double?
    public var capacityWh: Double?
    public var wIn: Double = 0
    public var wOut: Double = 0
    public var acIn = PowerPort()
    public var acOut = PowerPort()
    public var solar = PowerPort()
    public var usbA: Double = 0
    public var usbC: Double = 0
    public var car = PowerPort()
    public var battery = Battery()
    public var temps = Temps()
    public var limits = Limits()
    public var fan: Double?
    /// ненулевые коды ошибок
    public var errors: [StationError] = []

    public init() {}

    /// Напряжение сети; ниже 20 В — сети нет.
    public var gridV: Double? { acIn.v.flatMap { $0 > 20 ? $0 : nil } }

    /// Частота при включённой сети: (Гц, настоящая ли). DELTA 3 частоту сети не сообщает, тогда это частота её выхода.
    public var gridHz: (hz: Double, real: Bool)? {
        guard gridV != nil else { return nil }
        if let x = acIn.hz { return (x, true) }
        if acOut.on != false, let x = acOut.hz { return (x, false) }
        return nil
    }

    // MARK: - сборка

    /// Ёмкость по модели: сначала более длинные названия.
    static let capacities: [(String, Double)] = [
        ("DELTA 3 MAX", 2048), ("DELTA 3 ULTRA", 3072), ("DELTA 3 1500", 1536), ("DELTA 3", 1024), ("DELTA 2 MAX", 2048), ("DELTA 2", 1024),
        ("DELTA PRO 3", 4096), ("DELTA PRO ULTRA", 6144), ("DELTA PRO", 3600), ("RIVER 2 MAX", 512), ("RIVER 2 PRO", 768), ("RIVER 2", 256),
        ("RIVER 3 PLUS", 286), ("RIVER 3", 245),
    ]

    public static func capacity(sn: String, name: String) -> Double? {
        // первые символы SN — если станцию переименовали
        if sn.hasPrefix("R331") { return 1024 }
        if sn.hasPrefix("D3M1") { return 2048 }
        let name = name.uppercased()
        return capacities.first { name.contains($0.0) }?.1
    }

    public static func build(_ d: Flat, sn: String, name: String) -> StationView? {
        if d.isEmpty { return nil }
        let isV3 = d.keys.contains { $0.hasPrefix("v3.") || $0.hasPrefix("v3bms") }
        var v = isV3 ? delta3(d) : delta2(d)
        let g = Get(d)
        v.capacityWh = capacity(sn: sn, name: name)
        if let c = v.capacityWh, let s = v.soc { v.energyWh = (c * s / 100).rounded() }
        v.mode = mode(v)
        var station: Double?
        switch v.mode {
        case .charging: station = v.minutes
        case .discharging:
            station = g.any(["v3.cms_dsg_rem_time", "v3.bms_dsg_rem_time", "bms_emsStatus.dsgRemainTime"]) ?? d["pd.remainTime"].map(abs)
        default: station = nil
        }
        // станция не прислала время или прислала «бесконечность» — считаем по энергии и мощности
        switch v.mode {
        case .charging, .discharging:
            v.minutes = station.flatMap { $0 > 0 && $0 < 5999 ? $0 : nil } ?? estimate(v)
        default:
            v.minutes = nil
        }
        return v
    }

    /// Режим батареи. Когда нагрузка питается от сети, вход и выход почти равны, и разница между ними —
    /// потери, а не заряд, поэтому при небольшой разнице решает ток самой батареи.
    static func mode(_ v: StationView) -> Mode {
        let net = v.wIn - v.wOut
        let top = min(max(v.limits.maxSoc ?? 100, 50), 100)
        let full = (v.soc ?? -1) >= top - 0.5
        let rest: Mode = full ? .full : .idle
        if v.wIn <= 2 { return v.wOut > 0 ? .discharging : rest }
        if net > 15 && net > v.wIn * 0.12 { return (v.soc ?? 0) >= 100 ? .full : .charging }
        if net < -15 && -net > v.wOut * 0.12 { return .discharging }
        let bat = v.battery.w ?? net
        if bat > 6 && !full { return .charging }
        if bat < -6 { return .discharging }
        return rest
    }

    static func estimate(_ v: StationView) -> Double? {
        guard let soc = v.soc, let cap = v.capacityWh else { return nil }
        let net = v.wIn - v.wOut
        if abs(net) <= 5 { return nil }
        switch v.mode {
        case .charging where net > 0: return cap * max((v.limits.maxSoc ?? 100) - soc, 0) / 100 / net * 60
        case .discharging where net < 0: return cap * max(soc - (v.limits.minSoc ?? 0), 0) / 100 / -net * 60
        default: return nil
        }
    }
}

struct Get {
    let d: Flat
    init(_ d: Flat) { self.d = d }
    func one(_ k: String) -> Double? { d[k] }
    func any(_ keys: [String]) -> Double? { keys.lazy.compactMap { d[$0] }.first }
    /// Станция шлёт нули в полях, которых у неё нет, — тогда берём следующий источник.
    func pos(_ keys: [String]) -> Double? { keys.lazy.compactMap { d[$0] }.first { $0 > 0 } }
    func milli(_ k: String) -> Double? { d[k].map { $0 / 1000 } }
    func sum(_ keys: [String]) -> Double { keys.compactMap { d[$0] }.reduce(0) { $0 + abs($1) } }
    func flag(_ keys: [String]) -> Bool? { any(keys).map { $0 != 0 } }
    /// Напряжения ячеек. Облако DELTA 2 порой отдаёт список часовой давности, а крайние значения — свежие,
    /// поэтому список, который с ними не сходится, не показываем.
    func cells(_ prefix: String, lo: Double?, hi: Double?) -> [Double] {
        var c: [Double] = []
        for i in 0..<64 {
            guard let x = d["\(prefix).\(i)"] else { break }
            c.append(x / 1000)
        }
        guard let mn = c.min(), let mx = c.max(), mn > 0 else { return [] }
        func near(_ a: Double, _ b: Double?) -> Bool { b.map { abs(a - $0) <= 0.03 } ?? true }
        return near(mn, lo) && near(mx, hi) ? c : []
    }
    func errors(_ keys: [(String, String)]) -> [StationError] {
        keys.compactMap { n, k in d[k].flatMap { $0 != 0 ? StationError(unit: n, code: Int($0)) : nil } }
    }
}

/// В разных прошивках напряжение приходит в милливольтах или вольтах.
func volts(_ x: Double?) -> Double? { x.map { abs($0) > 1000 ? $0 / 1000 : $0 } }
func ratio(_ w: Double?, _ v: Double?) -> Double? {
    guard let w, let v, v > 5 else { return nil }
    return w / v
}
/// Напряжение на пустом солнечном входе — наводка в пару вольт, а не панель.
func panel(_ w: Double?, _ v: Double?) -> Double? {
    guard let v else { return nil }
    return v > 8 || (w ?? 0) > 0 ? v : nil
}

extension StationView {
    static func delta3(_ d: Flat) -> StationView {
        let g = Get(d)
        let packs = Set(d.keys.filter { $0.hasPrefix("v3bms") }.compactMap { $0.split(separator: ".", maxSplits: 1).first.map(String.init) }).sorted()
        let main = packs.first ?? "v3bms0"
        func b(_ k: String) -> String { "\(main).\(k)" }
        func total(_ k: String) -> Double? {
            let s = packs.compactMap { d["\($0).\(k)"] }.reduce(0, +)
            return s > 0 ? s : nil
        }

        let wIn = g.one("v3.pow_in_sum_w") ?? 0
        let wOut = abs(g.one("v3.pow_out_sum_w") ?? 0) // мощность выходов приходит со знаком минус
        let usbA = g.sum(["v3.pow_get_qcusb1", "v3.pow_get_qcusb2"])
        let usbC = g.sum(["v3.pow_get_typec1", "v3.pow_get_typec2", "v3.pow_get_typec3"])
        let car = g.sum(["v3.pow_get_12v"])
        let acOut = g.one("v3.pow_get_ac_out").map(abs) ?? max(wOut - usbA - usbC - car, 0)
        func flow(_ k: String) -> Bool? { g.one(k).map { Int($0) & 2 != 0 } }
        let f1 = flow("v3.flow_info_ac_out"), f2 = flow("v3.flow_info_ac2_out")
        let acOn: Bool? = f1 == nil && f2 == nil ? nil : (f1 ?? false) || (f2 ?? false)
        let unplugged = g.one("v3.plug_in_info_ac_in_flag") == 0
        let vIn = unplugged ? 0 : volts(g.one("v3.plug_in_info_ac_in_vol"))
        let vOut = volts(g.one("v3.plug_in_info_ac_out_vol"))
        let wAcIn = g.one("v3.pow_get_ac_in")
        let aIn = g.one("v3.plug_in_info_ac_in_amp").map(abs) ?? ratio(wAcIn, vIn)
        let pv1 = g.one("v3.pow_get_pv"), pv2 = g.one("v3.pow_get_pv2")
        let sun: Double? = pv1 == nil && pv2 == nil ? nil : (pv1 ?? 0) + (pv2 ?? 0)
        let vPv = panel(sun, volts(g.one("v3.plug_in_info_pv_vol")))

        // общий заряд — целые проценты; у батареи есть точное значение, берём его, если батарея одна и они сходятся
        let whole = g.any(["v3.cms_batt_soc", "v3.bms_batt_soc"])
        let fine = g.one(b("f32_show_soc")).flatMap { f in packs.count == 1 && (whole.map { abs($0 - f) <= 1 } ?? true) ? f : nil }
        let vBat = volts(g.pos([b("vol"), "v3.bms_batt_vol", "v3.cms_batt_vol"]))
        // pow_get_bms округляет малые мощности до нуля, поэтому ток — от самой батареи (мА, минус — разряд)
        let amp = (g.one(b("amp")) ?? g.one("v3.bms_batt_amp")).map { $0 / 1000 } ?? ratio(g.one("v3.pow_get_bms"), vBat)
        let temp = g.any([b("temp"), "v3.bms_max_cell_temp"])
        let cellMinV = g.pos([b("min_cell_vol"), "v3.bms_min_cell_vol"]).map { $0 / 1000 }
        let cellMaxV = g.pos([b("max_cell_vol"), "v3.bms_max_cell_vol"]).map { $0 / 1000 }

        var v = StationView()
        v.soc = fine ?? whole
        v.minutes = g.any(["v3.cms_chg_rem_time", "v3.bms_chg_rem_time"])
        v.wIn = wIn
        v.wOut = wOut
        v.acIn = PowerPort(w: wAcIn, v: vIn, a: unplugged ? 0 : aIn, hz: g.pos(["v3.plug_in_info_ac_in_feq"]))
        v.acOut = PowerPort(w: acOut, v: vOut, a: g.one("v3.plug_in_info_ac_out_amp").map(abs) ?? ratio(acOut, vOut),
                       hz: g.pos(["v3.plug_in_info_ac_out_freq", "v3.ac_out_freq"]), on: acOn, xboost: g.flag(["v3.xboost_en"]))
        v.solar = PowerPort(w: sun, v: vPv, a: ratio(g.one("v3.pow_get_pv"), vPv))
        v.usbA = usbA
        v.usbC = usbC
        v.car = PowerPort(w: car, on: flow("v3.flow_info_12v"))
        var bt = Battery()
        bt.v = vBat
        bt.a = amp
        if let a = amp, let u = vBat { bt.w = a * u }
        bt.temp = temp
        bt.mosTemp = g.pos([b("max_mos_temp")])
        bt.cellMinT = g.any([b("min_cell_temp"), "v3.bms_min_cell_temp"])
        bt.cellMaxT = g.any([b("max_cell_temp"), "v3.bms_max_cell_temp"])
        bt.cellMinV = cellMinV
        bt.cellMaxV = cellMaxV
        bt.cells = g.cells(b("cell_vol"), lo: cellMinV, hi: cellMaxV)
        bt.cycles = g.one(b("cycles"))
        bt.soh = g.pos([b("soh"), b("real_soh"), "v3.bms_batt_soh"])
        bt.remainMah = total("remain_cap") ?? g.pos(["v3.bms_remain_cap"])
        bt.fullMah = total("full_cap") ?? g.pos(["v3.bms_full_cap"])
        bt.designMah = total("design_cap") ?? g.pos(["v3.bms_design_cap"])
        bt.lifeIn = total("accu_chg_energy")
        bt.lifeOut = total("accu_dsg_energy")
        v.battery = bt
        v.temps.inv = g.any(["v3.temp_pcs_ac", "v3.temp_pcs_dc"])
        v.temps.mppt = g.one("v3.temp_pv")
        v.temps.bat = temp
        v.limits.maxSoc = g.pos(["v3.cms_max_chg_soc"])
        v.limits.minSoc = g.one("v3.cms_min_dsg_soc")
        v.limits.acChgW = g.pos(["v3.plug_in_info_ac_in_chg_pow_max"])
        v.limits.reserve = g.flag(["v3.energy_backup_en"]) == true ? g.one("v3.energy_backup_start_soc") : nil
        v.fan = g.one("v3.pcs_fan_level")
        v.errors = g.errors([
            ("станция", "v3.pd_err_code"), ("батарея", "v3.bms_err_code"),
            ("инвертор", "v3.inv_err_code"), ("преобразователь", "v3.dcdc_err_code"),
        ])
        return v
    }

    static func delta2(_ d: Flat) -> StationView {
        let g = Get(d)
        let vIn = g.milli("inv.acInVol")
        let sun = g.any(["mppt.inWatts", "pd.chgSunPower"])
        let vBat = g.milli("bms_bmsStatus.vol"), amp = g.milli("bms_bmsStatus.amp"), temp = g.one("bms_bmsStatus.temp")
        let cellMinV = g.milli("bms_bmsStatus.minCellVol"), cellMaxV = g.milli("bms_bmsStatus.maxCellVol")

        var v = StationView()
        v.soc = g.any(["bms_bmsStatus.f32ShowSoc", "pd.soc", "bms_emsStatus.f32LcdShowSoc", "bms_bmsStatus.soc"])
        v.minutes = g.one("bms_emsStatus.chgRemainTime") ?? g.one("pd.remainTime").map(abs)
        v.wIn = g.any(["pd.wattsInSum", "inv.inputWatts"]) ?? 0
        v.wOut = g.any(["pd.wattsOutSum", "inv.outputWatts"]) ?? 0
        // без сети датчик тока показывает наводку
        v.acIn = PowerPort(w: g.one("inv.inputWatts"), v: vIn, a: g.milli("inv.acInAmp").map { (vIn ?? 0) > 20 ? $0 : 0 }, hz: g.pos(["inv.acInFreq"]))
        v.acOut = PowerPort(w: g.one("inv.outputWatts"), v: g.milli("inv.invOutVol"), a: g.milli("inv.invOutAmp"), hz: g.pos(["inv.invOutFreq"]),
                       on: g.flag(["pd.acEnabled", "inv.cfgAcEnabled"]), xboost: g.flag(["inv.cfgAcXboost"]))
        v.solar = PowerPort(w: sun, v: panel(sun, g.milli("mppt.inVol")), a: g.milli("mppt.inAmp"))
        v.usbA = g.sum(["pd.usb1Watts", "pd.usb2Watts", "pd.qcUsb1Watts", "pd.qcUsb2Watts"])
        v.usbC = g.sum(["pd.typec1Watts", "pd.typec2Watts"])
        v.car = PowerPort(w: abs(g.any(["pd.carWatts", "mppt.carOutWatts"]) ?? 0), on: g.flag(["pd.carState", "mppt.carState"]))
        var bt = Battery()
        bt.v = vBat
        bt.a = amp
        if let a = amp, let u = vBat { bt.w = a * u }
        bt.temp = temp
        bt.mosTemp = g.pos(["bms_bmsStatus.maxMosTemp"])
        bt.cellMinT = g.one("bms_bmsStatus.minCellTemp")
        bt.cellMaxT = g.one("bms_bmsStatus.maxCellTemp")
        bt.cellMinV = cellMinV
        bt.cellMaxV = cellMaxV
        bt.cells = g.cells("bms_bmsStatus.cellVol", lo: cellMinV, hi: cellMaxV)
        bt.cycles = g.any(["bms_bmsStatus.cycles", "bms_bmsInfo.bsmCycles"])
        bt.soh = g.pos(["bms_bmsStatus.soh", "bms_bmsInfo.soh"])
        bt.remainMah = g.one("bms_bmsStatus.remainCap")
        bt.fullMah = g.one("bms_bmsStatus.fullCap")
        bt.designMah = g.one("bms_bmsStatus.designCap")
        bt.lifeIn = g.pos(["bms_bmsInfo.accuChgEnergy"])
        bt.lifeOut = g.pos(["bms_bmsInfo.accuDsgEnergy"])
        v.battery = bt
        v.temps.inv = g.one("inv.outTemp")
        v.temps.mppt = g.one("mppt.mpptTemp")
        v.temps.bat = temp
        v.limits.maxSoc = g.pos(["bms_emsStatus.maxChargeSoc"])
        v.limits.minSoc = g.one("bms_emsStatus.minDsgSoc")
        v.limits.acChgW = g.pos(["mppt.cfgChgWatts"])
        v.limits.reserve = g.flag(["pd.watchIsConfig"]) == true ? g.one("pd.bpPowerSoc") : nil
        v.fan = g.any(["bms_emsStatus.fanLevel", "inv.fanState"])
        v.errors = g.errors([
            ("станция", "pd.errCode"),
            ("батарея", "bms_bmsStatus.bmsFault"), // errCode — код состояния: у исправной полной батареи он равен 6
            ("инвертор", "inv.errCode"), ("MPPT", "mppt.faultCode"),
        ])
        return v
    }
}

public func fmtDur(_ sec: Double) -> String {
    let m = Int((sec / 60).rounded())
    if m < 60 { return "\(max(m, 1)) мин" }
    let h = m / 60, mm = m % 60
    if h >= 24 { return "\(h / 24) д \(h % 24) ч" }
    return mm > 0 ? "\(h) ч \(mm) мин" : "\(h) ч"
}
