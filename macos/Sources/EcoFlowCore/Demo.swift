// Две выдуманные станции — посмотреть программу без аккаунта (`--demo`).

import Foundation

public enum Demo {
    public static let sn1 = "R331DEMO00000001"
    public static let sn2 = "D3M1DEMO00000002"

    static func soc(_ t: Double) -> Double { min(63 + t * 0.0075, 100) }

    public static func delta2(_ t: Double) -> Flat {
        let wIn = 420 + 60 * sin(t / 40)
        let wOut = 165 + 25 * sin(t / 17)
        let acin = wIn * 0.7, sun = wIn * 0.3, s = soc(t)
        var d: Flat = [
            "bms_bmsStatus.f32ShowSoc": s, "pd.wattsInSum": wIn.rounded(), "pd.wattsOutSum": wOut.rounded(),
            "inv.inputWatts": acin.rounded(), "inv.outputWatts": (wOut * 0.8).rounded(),
            "inv.acInVol": 228400, "inv.acInAmp": (acin / 0.228).rounded(), "inv.acInFreq": 50,
            "inv.invOutVol": 229900, "inv.invOutAmp": (wOut * 0.8 / 0.23).rounded(), "inv.invOutFreq": 50,
            "pd.acEnabled": 1, "inv.cfgAcXboost": 1,
            "mppt.inWatts": sun.rounded(), "mppt.inVol": 38400, "mppt.inAmp": (sun / 0.0384).rounded(),
            "pd.usb1Watts": 5, "pd.qcUsb1Watts": 8, "pd.typec1Watts": (wOut * 0.12).rounded(), "pd.carWatts": 0, "pd.carState": 0,
            "bms_bmsStatus.vol": 52890, "bms_bmsStatus.amp": ((wIn - wOut) / 0.0529).rounded(),
            "bms_bmsStatus.temp": 29, "bms_bmsStatus.minCellTemp": 27, "bms_bmsStatus.maxCellTemp": 30, "bms_bmsStatus.maxMosTemp": 33,
            "bms_bmsStatus.minCellVol": 3301, "bms_bmsStatus.maxCellVol": 3309,
            "bms_bmsStatus.cycles": 41, "bms_bmsStatus.soh": 100,
            "bms_bmsStatus.remainCap": (200 * s).rounded(), "bms_bmsStatus.fullCap": 20000, "bms_bmsStatus.designCap": 20000,
            "bms_bmsInfo.accuChgEnergy": 45210, "bms_bmsInfo.accuDsgEnergy": 41380,
            "bms_emsStatus.chgRemainTime": ((100 - s) / 100 * 1024 / (wIn - wOut) * 60).rounded(), "bms_emsStatus.dsgRemainTime": 380,
            "bms_emsStatus.maxChargeSoc": 100, "bms_emsStatus.minDsgSoc": 5,
            "mppt.cfgChgWatts": 1200, "inv.outTemp": 41, "mppt.mpptTemp": 33, "bms_emsStatus.fanLevel": 1,
        ]
        for (i, mv) in [5, 4, 3, 1, 3, 7, 4, 5, 6, 4, 5, 8, 6, 7, 5, 4].enumerated() {
            d["bms_bmsStatus.cellVol.\(i)"] = 3300 + Double(mv)
        }
        return d
    }

    public static func delta3(_ t: Double) -> Flat {
        let out = 310 + 40 * sin(t / 19)
        var d: Flat = [
            "v3.cms_batt_soc": 81, "v3.pow_in_sum_w": 96, "v3.pow_out_sum_w": out.rounded(), "v3.pow_get_ac_in": 0, "v3.pow_get_pv": 96,
            "v3.pow_get_ac_out": -(out - 34).rounded(), "v3.pow_get_typec1": -22, "v3.pow_get_qcusb1": -12, "v3.flow_info_ac_out": 14,
            "v3.xboost_en": 1, "v3.plug_in_info_ac_in_flag": 0, "v3.plug_in_info_ac_out_vol": 230, "v3.plug_in_info_ac_out_freq": 50,
            "v3.plug_in_info_pv_vol": 31.4, "v3.temp_pcs_ac": 37, "v3.temp_pv": 34, "v3.pcs_fan_level": 1,
            "v3.cms_max_chg_soc": 100, "v3.cms_min_dsg_soc": 10, "v3.plug_in_info_ac_in_chg_pow_max": 2400,
            "v3bms0.vol": 52600, "v3bms0.amp": ((96 - out) / 0.0526).rounded(), "v3bms0.temp": 26, "v3bms0.soh": 100, "v3bms0.cycles": 15,
            "v3bms0.full_cap": 40000, "v3bms0.remain_cap": 32400, "v3bms0.design_cap": 40000, "v3bms0.f32_show_soc": 81.2,
            "v3bms0.min_cell_vol": 3288, "v3bms0.max_cell_vol": 3293, "v3bms0.min_cell_temp": 24, "v3bms0.max_cell_temp": 26, "v3bms0.max_mos_temp": 31,
            "v3bms0.accu_chg_energy": 34879, "v3bms0.accu_dsg_energy": 31301,
        ]
        for (i, mv) in [0, 1, 1, 2, 3, 2, 4, 3, 5, 4, 3, 2, 2, 3, 1, 2].enumerated() {
            d["v3bms0.cell_vol.\(i)"] = 3288 + Double(mv)
        }
        return d
    }

    /// Сутки правдоподобных данных: отключения света по графику, зарядка от сети и солнца.
    public static func history(sn: String, now: Double, localHour: Double) -> [Point] {
        let second = sn == sn2
        let cap: Double = second ? 2048 : 1024, scale: Double = second ? 2 : 1
        let n = History.points
        var s: Double = 70
        var pts: [Point] = (0..<n).map { i in
            let k = Double(i)
            let back = Double(n - i) * History.step
            var h = (localHour - back / 3600).truncatingRemainder(dividingBy: 24)
            if h < 0 { h += 24 }
            let grid = !((6..<10).contains(h) || (16..<19.5).contains(h) || (1..<2.5).contains(h))
            let sun = (7..<18).contains(h) ? 160 * sin(.pi * (h - 7) / 11) * (0.75 + 0.25 * sin(k / 7)) : 0
            var noise = sin(k * 12.9898) * 43758.5453
            noise = (noise - noise.rounded(.down)) * 2 - 1
            let evening: Double = (18.5..<22).contains(h) ? 180 : 0
            let load = scale * (70 + 35 * sin(k / 23) + evening + 8 * noise)
            var wIn = sun + (grid && s < 99 ? 700 : 0)
            if grid && s >= 99 { wIn = load }
            s = min(max(s + (wIn - load) * History.step / 3600 / cap * 100, 5), 100)
            let v = grid ? r1(228 + 4 * sin(k / 90 * 2 * .pi / 8) + noise) : 0
            return Point(t: Int(now - back), wIn: r1(wIn), wOut: r1(load), soc: r1(s), vin: v, hz: grid ? 50 : 0, sun: r1(sun),
                         ac: r1(load * 0.85), usb: r1(load * 0.12), car: r1(load * 0.03),
                         tb: r1(26 + wIn / 200 + 0.3 * noise), ti: r1(38 + load / 25 + wIn / 100))
        }
        // стыкуем с текущим зарядом
        let shift = (second ? 81 : 63) - (pts.last?.soc ?? 0)
        for i in pts.indices { pts[i].soc = pts[i].soc.map { r1(min(max($0 + shift, 5), 100)) } }
        return pts
    }
}
