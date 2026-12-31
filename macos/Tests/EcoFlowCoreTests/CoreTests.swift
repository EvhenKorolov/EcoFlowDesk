import XCTest
@testable import EcoFlowCore

final class CoreTests: XCTestCase {
    /// Значения живой DELTA 3 Max Plus, питающей нагрузку от сети.
    func live() -> Flat {
        [
            "v3.pow_in_sum_w": 87, "v3.pow_out_sum_w": 85, "v3.pow_get_ac_in": 87, "v3.pow_get_ac_out": -85, "v3.pow_get_bms": 0,
            "v3.cms_batt_soc": 99, "v3.cms_max_chg_soc": 99, "v3.cms_min_dsg_soc": 4, "v3.cms_dsg_rem_time": 7905,
            "v3.bms_batt_soh": 0, "v3.bms_design_cap": 0, "v3.plug_in_info_ac_in_flag": 1, "v3.plug_in_info_ac_in_feq": 0,
            "v3.plug_in_info_ac_in_vol": 221.5, "v3.plug_in_info_ac_in_amp": 0.805, "v3.plug_in_info_pv_vol": 3.96, "v3.pow_get_pv": 0,
            "v3.flow_info_ac_out": 14, "v3.flow_info_12v": 4,
            "v3bms0.vol": 53260, "v3bms0.amp": -66, "v3bms0.soh": 100, "v3bms0.design_cap": 40000, "v3bms0.f32_show_soc": 98.95,
            "v3bms0.cell_vol.0": 3339, "v3bms0.cell_vol.1": 3343,
        ]
    }

    func testFullBatteryIsNotAnError() {
        func errors(_ fault: Double) -> [StationError] {
            let d: Flat = ["pd.soc": 100, "bms_bmsStatus.errCode": 6, "bms_bmsStatus.allErrCode": 8388672, "bms_bmsStatus.bmsFault": fault]
            return StationView.build(d, sn: "R331X", name: "")!.errors
        }
        XCTAssertTrue(errors(0).isEmpty)
        XCTAssertEqual(errors(3), [StationError(unit: "батарея", code: 3)])
    }

    func testDelta3OnGrid() {
        let v = StationView.build(live(), sn: "D3M1X", name: "")!
        XCTAssertEqual(v.mode, .full)
        XCTAssertNil(v.minutes)
        XCTAssertEqual(v.battery.soh, 100)
        XCTAssertEqual(v.battery.designMah, 40000)
        XCTAssertEqual(v.battery.a, -0.066)
        XCTAssertEqual(v.battery.cells.count, 2)
        XCTAssertEqual(v.soc, 98.95)
        XCTAssertEqual(v.acIn.a, 0.805)
        XCTAssertNil(v.acIn.hz)
        XCTAssertNil(v.solar.v)
        XCTAssertEqual(v.acOut.on, true)
        XCTAssertEqual(v.car.on, false)
        XCTAssertNil(v.gridHz)
        var d = live()
        d["v3.plug_in_info_ac_out_freq"] = 50
        let hz = StationView.build(d, sn: "D3M1X", name: "")!.gridHz
        XCTAssertEqual(hz?.hz, 50)
        XCTAssertEqual(hz?.real, false)
        d["v3.plug_in_info_ac_in_vol"] = 0
        XCTAssertNil(StationView.build(d, sn: "D3M1X", name: "")!.gridHz)
    }

    func testDelta3GridLostAndBack() {
        var d = live()
        for (k, x) in [("v3.pow_in_sum_w", 0.0), ("v3.pow_get_ac_in", 0), ("v3.plug_in_info_ac_in_flag", 0)] { d[k] = x }
        var v = StationView.build(d, sn: "D3M1X", name: "")!
        XCTAssertEqual(v.mode, .discharging)
        XCTAssertNil(v.gridV)
        XCTAssertGreaterThan(v.minutes!, 1000)
        for (k, x) in [("v3.pow_in_sum_w", 900.0), ("v3.cms_batt_soc", 60), ("v3bms0.f32_show_soc", 60.2), ("v3.cms_chg_rem_time", 48)] { d[k] = x }
        v = StationView.build(d, sn: "D3M1X", name: "")!
        XCTAssertEqual(v.mode, .charging)
        XCTAssertEqual(v.minutes, 48)
    }

    func testDelta2OnBattery() {
        let d: Flat = [
            "bms_bmsStatus.f32ShowSoc": 76.29, "pd.wattsInSum": 0, "pd.wattsOutSum": 61, "inv.acInVol": 0, "inv.acInAmp": 239,
            "bms_emsStatus.chgRemainTime": 5939, "bms_emsStatus.dsgRemainTime": 562, "pd.remainTime": -562, "bms_bmsStatus.vol": 52662,
            "bms_bmsStatus.amp": -1010, "mppt.inVol": 1994, "mppt.inWatts": 0,
        ]
        let v = StationView.build(d, sn: "R331X", name: "")!
        XCTAssertEqual(v.mode, .discharging)
        XCTAssertEqual(v.minutes, 562)
        XCTAssertEqual(v.energyWh, 781)
        XCTAssertEqual(v.acIn.a, 0)
        XCTAssertNil(v.solar.v)
        XCTAssertEqual(v.battery.a, -1.01)
    }

    func testStaleCellsAreHidden() {
        var d = live()
        XCTAssertEqual(StationView.build(d, sn: "D3M1X", name: "")!.battery.cells, [3.339, 3.343])
        d["v3bms0.min_cell_vol"] = 3374
        XCTAssertTrue(StationView.build(d, sn: "D3M1X", name: "")!.battery.cells.isEmpty)
    }

    // MARK: - JSON

    func json(_ s: String) -> Flat { FlatJSON.decode(Data(s.utf8))! }

    func testJSONShapes() {
        var f = json(#"{"data": {"quotaMap": {"pd.soc": 76, "bms_bmsStatus.cellVol": [3299, 3297], "inv": {"fanOn": true}}}}"#)
        XCTAssertEqual(f["pd.soc"], 76)
        XCTAssertEqual(f["bms_bmsStatus.cellVol.1"], 3297)
        XCTAssertEqual(f["inv.fanOn"], 1)
        f = json(#"{"typeCode": "bmsStatus", "params": {"soc": 5, "cellVol": [3300, 3301]}}"#)
        XCTAssertEqual(f["bms_bmsStatus.soc"], 5)
        XCTAssertEqual(f["bms_bmsStatus.cellVol.0"], 3300)
        f = json(#"{"params": {"bms_bmsStatus.cellVol": [0, 0], "bms_bmsStatus.vol": 52000}, "moduleType": 2}"#)
        XCTAssertEqual(f.count, 1)
        XCTAssertNil(FlatJSON.decode(Data([0x0a, 0x05])))
    }

    // MARK: - protobuf

    func enc(_ n: UInt64, _ out: inout [UInt8]) { Proto.enc(n, &out) }

    func msg(_ fn: UInt64, _ id: UInt64, _ seq: UInt64, _ encrypted: Bool, _ body: [UInt8]) -> [UInt8] {
        var h: [UInt8] = [0x0a]
        enc(UInt64(body.count), &h)
        h += body.map { encrypted ? $0 ^ UInt8(truncatingIfNeeded: seq) : $0 }
        for (tag, v) in [(UInt64(2), UInt64(2)), (6, encrypted ? 1 : 0), (8, fn), (9, id), (14, seq)] {
            enc(tag << 3, &h)
            enc(v, &h)
        }
        var out: [UInt8] = [0x0a]
        enc(UInt64(h.count), &out)
        return out + h
    }

    func testBmsNegativeCurrentAndCells() throws {
        var body: [UInt8] = [8, 0, 8 << 3]
        enc(UInt64(bitPattern: -66), &body)
        body += [0x8a, 0x02, 4] // поле 33, список
        enc(3339, &body)
        enc(3338, &body)
        for e in [false, true] {
            let f = try Proto.decode(msg(32, 50, 0x1234, e, body))
            XCTAssertEqual(f["v3bms0.amp"], -66)
            XCTAssertEqual(f["v3bms0.cell_vol.0"], 3339)
            XCTAssertEqual(f["v3bms0.cell_vol.1"], 3338)
        }
    }

    func testBrokenInputIsAnErrorNotACrash() throws {
        let good = msg(254, 21, 7, true, [0x1d, 0, 0, 0xae, 0x42])
        XCTAssertEqual(try Proto.decode(good)["v3.pow_in_sum_w"], 87)
        for n in 1..<good.count { _ = try? Proto.decode(Array(good[..<n])) }
        XCTAssertThrowsError(try Proto.decode([0x0a, 5, 0xb2, 0x01, 2, UInt8(ascii: "-"), UInt8(ascii: "2")])) {
            XCTAssertEqual($0 as? Proto.Failure, .offline)
        }
        _ = try? Proto.decode([UInt8](repeating: 0xff, count: 40))
        _ = try? Proto.decode([0x0a, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x7f])
    }

    func testGetAllRequestIsAHeaderOnly() throws {
        let r = Proto.getAllRequest(nowMs: 1_700_000_000_123)
        XCTAssertEqual(r.first, 0x0a)
        XCTAssertTrue(try Proto.decode(r).isEmpty)
    }

    // MARK: - оповещения

    func v(_ grid: Double, _ soc: Double, _ mode: Mode) -> StationView {
        var v = StationView()
        v.soc = soc
        v.mode = mode
        v.wOut = 100
        v.capacityWh = 1024
        v.acIn.v = grid
        return v
    }

    func testAlerts() {
        var a = AlertTracker()
        func kinds(_ x: [Alert]) -> [AlertKind] { x.map(\.kind) }
        XCTAssertTrue(a.check(sn: "x", v(220, 90, .charging), t: 0).isEmpty)
        XCTAssertTrue(a.check(sn: "x", v(0, 90, .discharging), t: 10).isEmpty)
        XCTAssertTrue(a.check(sn: "x", v(220, 90, .charging), t: 12).isEmpty) // скачок
        _ = a.check(sn: "x", v(0, 90, .discharging), t: 20)
        XCTAssertEqual(kinds(a.check(sn: "x", v(0, 90, .discharging), t: 25)), [.gridOff])
        XCTAssertEqual(kinds(a.check(sn: "x", v(0, 19.5, .discharging), t: 30)), [.low])
        XCTAssertTrue(a.check(sn: "x", v(0, 19, .discharging), t: 40).isEmpty)
        _ = a.check(sn: "x", v(220, 30, .charging), t: 50)
        XCTAssertEqual(kinds(a.check(sn: "x", v(220, 99.9, .full), t: 55)), [.gridOn, .full])
        XCTAssertTrue(a.check(sn: "x", v(220, 99, .charging), t: 60).isEmpty)
        XCTAssertTrue(a.check(sn: "x", v(220, 100, .full), t: 65).isEmpty)
    }

    func testHistoryAveragesAStep() {
        var h = History()
        var x = StationView()
        x.wIn = 100
        h.add(x, now: 1000)
        XCTAssertEqual(h.points.count, 1)
        x.wIn = 200
        h.add(x, now: 1010)
        x.wIn = 300
        h.add(x, now: 1030)
        XCTAssertEqual(h.points.last?.wIn, 250)
    }

    func testDemoHistory() {
        let p = Demo.history(sn: Demo.sn1, now: 1_700_000_000, localHour: 12)
        XCTAssertEqual(p.count, History.points)
        XCTAssertEqual(p.last?.soc, 63)
        XCTAssertNotNil(StationView.build(Demo.delta3(5), sn: Demo.sn2, name: "DELTA 3 Max Plus"))
    }
}
