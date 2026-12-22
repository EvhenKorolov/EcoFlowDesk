// Разбор protobuf-сообщений станций семейства DELTA 3.
//
// Берутся только поля, которые показывает программа, поэтому хватает небольшого чтения формата
// без сгенерированных классов. Номера полей — из открытых проектов tolwi/hassio-ecoflow-cloud,
// foxthefox/ioBroker.ecoflow-mqtt и rabits/ha-ef-ble, сверены с живой DELTA 3 Max Plus.
//
// Ключи на выходе: "v3.<поле>" и "v3bms<номер батареи>.<поле>".

import Foundation

public typealias Flat = [String: Double]

public enum Proto {
    public enum Failure: Error, Equatable {
        /// облако ответило за станцию, что её нет на связи
        case offline
        case bad
    }

    enum Kind { case float, int, list }
    typealias Table = [UInt64: (String, Kind)]

    /// cmdFunc 254, cmdId 21
    static let display: Table = [
        3: ("pow_in_sum_w", .float), 4: ("pow_out_sum_w", .float), 7: ("energy_backup_en", .int), 8: ("energy_backup_start_soc", .int),
        9: ("pow_get_qcusb1", .float), 10: ("pow_get_qcusb2", .float),
        11: ("pow_get_typec1", .float), 12: ("pow_get_typec2", .float), 100: ("pow_get_typec3", .float),
        25: ("xboost_en", .int), 30: ("pcs_fan_level", .int), 33: ("flow_info_12v", .int), 37: ("pow_get_12v", .float),
        54: ("pow_get_ac_in", .float), 61: ("plug_in_info_ac_in_flag", .int), 62: ("plug_in_info_ac_in_feq", .int),
        70: ("pow_get_pv2", .float), 140: ("bms_err_code", .int), 158: ("pow_get_bms", .float),
        209: ("plug_in_info_ac_in_chg_pow_max", .int), 211: ("ac_out_freq", .int), 213: ("pd_err_code", .int),
        242: ("bms_batt_soc", .float), 243: ("bms_batt_soh", .float), 248: ("bms_design_cap", .int),
        254: ("bms_dsg_rem_time", .int), 255: ("bms_chg_rem_time", .int), 258: ("bms_min_cell_temp", .int), 259: ("bms_max_cell_temp", .int),
        262: ("cms_batt_soc", .float), 268: ("cms_dsg_rem_time", .int), 269: ("cms_chg_rem_time", .int),
        270: ("cms_max_chg_soc", .int), 271: ("cms_min_dsg_soc", .int),
        361: ("pow_get_pv", .float), 367: ("flow_info_ac_out", .int), 368: ("pow_get_ac_out", .float),
        437: ("dcdc_err_code", .int), 450: ("inv_err_code", .int), 971: ("flow_info_ac2_out", .int),
    ]
    /// cmdFunc 254, cmdId 22
    static let runtime: Table = [
        26: ("temp_pcs_dc", .float), 27: ("temp_pcs_ac", .float), 60: ("plug_in_info_ac_out_freq", .int),
        67: ("plug_in_info_ac_out_vol", .float), 68: ("plug_in_info_ac_in_vol", .float),
        223: ("plug_in_info_ac_in_amp", .float), 224: ("plug_in_info_ac_out_amp", .float),
        244: ("bms_batt_vol", .float), 245: ("bms_batt_amp", .float), 247: ("bms_full_cap", .int), 249: ("bms_remain_cap", .int),
        256: ("bms_min_cell_vol", .int), 257: ("bms_max_cell_vol", .int), 264: ("cms_batt_vol", .float),
        379: ("temp_pv", .float), 380: ("plug_in_info_pv_vol", .float),
    ]
    /// cmdFunc 32, cmdId 50 — сообщение одной батареи
    static let bms: Table = [
        1: ("num", .int), 7: ("vol", .int), 8: ("amp", .int), 9: ("temp", .int), 11: ("design_cap", .int), 12: ("remain_cap", .int),
        13: ("full_cap", .int), 14: ("cycles", .int), 15: ("soh", .int), 16: ("max_cell_vol", .int), 17: ("min_cell_vol", .int),
        18: ("max_cell_temp", .int), 19: ("min_cell_temp", .int), 20: ("max_mos_temp", .int), 25: ("f32_show_soc", .float),
        33: ("cell_vol", .list), 52: ("real_soh", .float), 79: ("accu_chg_energy", .int), 80: ("accu_dsg_energy", .int),
    ]

    enum Val {
        case int(UInt64)
        case f32(Float)
        case bytes(ArraySlice<UInt8>)
        case other
    }

    struct Reader {
        let buf: ArraySlice<UInt8>
        var i: Int

        init(_ buf: ArraySlice<UInt8>) {
            self.buf = buf
            i = buf.startIndex
        }

        var atEnd: Bool { i >= buf.endIndex }

        mutating func varint() throws -> UInt64 {
            var val: UInt64 = 0
            var shift: UInt64 = 0
            while true {
                guard i < buf.endIndex else { throw Failure.bad }
                let b = buf[i]
                i += 1
                val |= UInt64(b & 0x7f) << shift
                if b < 0x80 { return val }
                shift += 7
                if shift > 63 { throw Failure.bad }
            }
        }

        mutating func take(_ n: UInt64) throws -> ArraySlice<UInt8> {
            guard n <= UInt64(buf.endIndex - i) else { throw Failure.bad }
            let end = i + Int(n)
            defer { i = end }
            return buf[i..<end]
        }

        /// Следующее поле: (номер, значение); nil — сообщение кончилось.
        mutating func field() throws -> (UInt64, Val)? {
            if atEnd { return nil }
            let tag = try varint()
            let val: Val
            switch tag & 7 {
            case 0: val = .int(try varint())
            case 1: _ = try take(8); val = .other
            case 2: val = .bytes(try take(try varint()))
            case 5:
                let b = try take(4)
                let bits = b.enumerated().reduce(UInt32(0)) { $0 | UInt32($1.element) << (8 * UInt32($1.offset)) }
                val = .f32(Float(bitPattern: bits))
            default: throw Failure.bad
            }
            return (tag >> 3, val)
        }
    }

    static func round3(_ x: Float) -> Double { (Double(x) * 1000).rounded() / 1000 }

    static func parse(_ buf: [UInt8], _ table: Table) throws -> [(String, Double)] {
        var r = Reader(buf[...])
        var out: [(String, Double)] = []
        while let (no, val) = try r.field() {
            guard let (name, kind) = table[no] else { continue }
            switch (kind, val) {
            case let (.float, .f32(x)) where x.isFinite:
                out.append((name, round3(x)))
            case let (.int, .int(x)):
                // отрицательные числа приходят как 64 бита
                out.append((name, Double(Int64(bitPattern: x))))
            case let (.list, .bytes(b)):
                var l = Reader(b)
                var n = 0
                while !l.atEnd && n < 64 {
                    out.append(("\(name).\(n)", Double(try l.varint())))
                    n += 1
                }
            default: break
            }
        }
        return out
    }

    /// Сообщение MQTT -> плоский набор значений.
    public static func decode(_ payload: [UInt8]) throws -> Flat {
        var flat = Flat()
        var r = Reader(payload[...])
        while let (no, val) = try r.field() {
            guard no == 1, case let .bytes(head) = val else { continue }
            var h = Reader(head)
            var pdata: ArraySlice<UInt8>?
            var src: UInt64 = 0, enc: UInt64 = 0, fn: UInt64 = 0, id: UInt64 = 0, seq: UInt64 = 0
            while let f = try h.field() {
                switch f {
                case let (1, .bytes(b)): pdata = b
                case let (2, .int(x)): src = x
                case let (6, .int(x)): enc = x
                case let (8, .int(x)): fn = x
                case let (9, .int(x)): id = x
                case let (14, .int(x)): seq = x
                case let (22, .bytes(b)) where Array(b) == Array("-2".utf8): throw Failure.offline
                default: break
                }
            }
            let table: Table
            switch (fn, id) {
            case (254, 21): table = display
            case (254, 22): table = runtime
            case (32, 50): table = bms
            default: continue
            }
            guard let pdata else { continue }
            let key: UInt8 = enc == 1 && src != 32 ? UInt8(truncatingIfNeeded: seq) : 0
            let vals = try parse(pdata.map { $0 ^ key }, table)
            let prefix = id == 50 ? "v3bms\(Int(vals.first { $0.0 == "num" }?.1 ?? 0))." : "v3."
            for (k, v) in vals where k != "num" {
                flat[prefix + k] = v
            }
        }
        return flat
    }

    static func enc(_ n: UInt64, _ out: inout [UInt8]) {
        var n = n
        while n > 0x7f {
            out.append(UInt8(n & 0x7f) | 0x80)
            n >>= 7
        }
        out.append(UInt8(n))
    }

    /// Запрос «пришли всё», как у мобильного приложения: заголовок без данных.
    public static func getAllRequest(nowMs: UInt64) -> [UInt8] {
        var head: [UInt8] = [0x10, 0x20, 0x18, 0x20, 0x70]
        enc(nowMs & 0x7fff_ffff, &head)
        head += [0xba, 0x01, 0x07] + Array("Android".utf8)
        var out: [UInt8] = [0x0a]
        enc(UInt64(head.count), &out)
        return out + head
    }
}
