// Разделы окна: входы и выходы, графики, сеть, энергия, батарея.

import Charts
import EcoFlowCore
import SwiftUI

/// Точки за последние `hours` часов, не больше `limit` штук.
func ranged(_ pts: [Point], hours: Int, limit: Int = 360) -> [Point] {
    let cutoff = Int(now()) - hours * 3600
    let r = pts.filter { $0.t >= cutoff }
    let stride = max(r.count / limit, 1)
    return r.enumerated().compactMap { $0.offset % stride == 0 || $0.offset == r.count - 1 ? $0.element : nil }
}

/// Переключатель окна графиков: 1, 6 или 24 часа.
struct RangePicker: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        Picker("", selection: Binding(get: { model.config.range }, set: { r in model.edit { $0.range = r } })) {
            Text("1 ч").tag(1)
            Text("6 ч").tag(6)
            Text("24 ч").tag(24)
        }
        .pickerStyle(.segmented)
        .labelsHidden()
        .frame(width: 130)
        .controlSize(.small)
    }
}

/// Карточка раздела: щелчок по заголовку сворачивает её, заголовок можно перетащить выше или ниже.
struct SectionCard<Accessory: View, Content: View>: View {
    @Environment(AppModel.self) private var model
    var section: Panel
    var tint: Color
    @ViewBuilder var accessory: Accessory
    @ViewBuilder var content: Content
    @State private var targeted = false

    var body: some View {
        let collapsed = model.config.collapsed.contains(section)
        Card {
            VStack(alignment: .leading, spacing: 12) {
                HStack(spacing: 10) {
                    Image(systemName: section.symbol)
                        .font(.system(size: 12, weight: .bold))
                        .foregroundStyle(.white)
                        .frame(width: 26, height: 26)
                        .background(tint.gradient, in: RoundedRectangle(cornerRadius: 7, style: .continuous))
                    Text(section.title).font(.headline)
                    Spacer(minLength: 8)
                    if !collapsed { accessory }
                    Image(systemName: "chevron.down")
                        .font(.system(size: 11, weight: .semibold))
                        .foregroundStyle(.secondary)
                        .rotationEffect(.degrees(collapsed ? -90 : 0))
                }
                .contentShape(Rectangle())
                .onTapGesture {
                    withAnimation(.snappy) {
                        model.edit { c in
                            if c.collapsed.contains(section) { c.collapsed.remove(section) } else { c.collapsed.insert(section) }
                        }
                    }
                }
                .draggable(section.rawValue) {
                    Label(section.title, systemImage: section.symbol).padding(8).background(.regularMaterial, in: Capsule())
                }
                if !collapsed { content.transition(.opacity.combined(with: .move(edge: .top))) }
            }
        }
        .overlay(RoundedRectangle(cornerRadius: 18, style: .continuous).strokeBorder(Color.accentColor, lineWidth: targeted ? 2 : 0))
        .dropDestination(for: String.self) { items, _ in
            guard let raw = items.first, let from = Panel(rawValue: raw), from != section else { return false }
            withAnimation(.snappy) {
                model.edit { c in
                    c.order.removeAll { $0 == from }
                    let at = c.order.firstIndex(of: section) ?? c.order.count
                    c.order.insert(from, at: at)
                }
            }
            return true
        } isTargeted: { targeted = $0 }
    }
}

// MARK: - плитки

struct KPIRow: View {
    var view: StationView
    var history: [Point]

    var body: some View {
        let pts = ranged(history, hours: 1, limit: 120)
        let hz = view.gridHz
        let hzBad = hz.map { $0.hz < 49 || $0.hz > 51 } ?? false
        Grid(horizontalSpacing: 10) {
            GridRow {
                tile("Вход", Fmt.n(view.wIn), "Вт", .cIn, pts.map { ($0.date, $0.wIn) })
                tile("Выход", Fmt.n(view.wOut), "Вт", .cOut, pts.map { ($0.date, $0.wOut) })
                tile("Сеть", view.gridV.map { Fmt.n($0) } ?? "нет", view.gridV == nil ? "" : "В", .cGrid, pts.map { ($0.date, $0.vin) },
                     extra: hz.map { "\(Fmt.n($0.hz, $0.hz.rounded() == $0.hz ? 0 : 1)) Гц\($0.real ? "" : " вых.")" }, extraBad: hzBad)
                tile("Солнце", Fmt.n(view.solar.w ?? 0), "Вт", .cSun, pts.map { ($0.date, $0.sun) })
            }
        }
    }

    private func tile(_ title: String, _ value: String, _ unit: String, _ c: Color, _ series: [(Date, Double?)],
                      extra: String? = nil, extraBad: Bool = false) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 5) {
                Circle().fill(c).frame(width: 7, height: 7)
                Text(title).font(.caption.weight(.medium)).foregroundStyle(.secondary)
            }
            NumberText(value: value, unit: unit, size: 22, color: c)
            Text(extra ?? " ").font(.caption2.weight(.semibold)).foregroundStyle(extraBad ? Color.cBad : .secondary)
            Chart {
                ForEach(Array(series.enumerated()), id: \.offset) { item in
                    if let v = item.element.1 {
                        AreaMark(x: .value("t", item.element.0), y: .value("v", v))
                            .foregroundStyle(LinearGradient(colors: [c.opacity(0.45), c.opacity(0.02)], startPoint: .top, endPoint: .bottom))
                            .interpolationMethod(.monotone)
                        LineMark(x: .value("t", item.element.0), y: .value("v", v)).foregroundStyle(c).lineStyle(StrokeStyle(lineWidth: 1.2))
                            .interpolationMethod(.monotone)
                    }
                }
            }
            .chartXAxis(.hidden)
            .chartYAxis(.hidden)
            .frame(height: 28)
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(.background.secondary, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 16, style: .continuous).strokeBorder(.separator.opacity(0.5), lineWidth: 0.5))
    }
}

// MARK: - входы и выходы

struct PortsSection: View {
    var view: StationView

    var tag: String {
        var t: [String] = []
        if let on = view.acOut.on { t.append(on ? "AC вкл." : "AC выкл.") }
        if view.acOut.xboost == true { t.append("X-Boost") }
        return t.joined(separator: " · ")
    }

    var body: some View {
        let v = view
        let rows: [(String, String, Double, Color, Bool)] = [
            ("AC вход", detail(v.acIn), v.acIn.w ?? 0, .cIn, true),
            ("Солнце", detail(v.solar), v.solar.w ?? 0, .cSun, true),
            ("AC выход", detail(v.acOut), v.acOut.w ?? 0, .cOut, v.acOut.on != false),
            ("USB-A", "", v.usbA, .cUSB, true),
            ("USB-C", "", v.usbC, .cUSB, true),
            ("12 В авто", "", v.car.w ?? 0, .cCar, v.car.on != false),
        ]
        let top = max(rows.map(\.2).max() ?? 1, 50)
        VStack(spacing: 0) {
            ForEach(Array(rows.enumerated()), id: \.offset) { i, r in
                HStack(spacing: 12) {
                    VStack(alignment: .leading, spacing: 1) {
                        Text(r.0).font(.callout.weight(.medium)).foregroundStyle(r.4 ? .primary : .secondary)
                        if !r.1.isEmpty { Text(r.1).font(.caption).foregroundStyle(.secondary).monospacedDigit() }
                    }
                    .frame(width: 150, alignment: .leading)
                    GeometryReader { g in
                        ZStack(alignment: .leading) {
                            Capsule().fill(.quaternary)
                            Capsule().fill(r.3.gradient).frame(width: max(g.size.width * r.2 / top, r.2 > 0 ? 8 : 0))
                        }
                    }
                    .frame(height: 7)
                    NumberText(value: Fmt.n(r.2), unit: "Вт", size: 15).frame(width: 80, alignment: .trailing)
                }
                .padding(.vertical, 8)
                .animation(.smooth, value: r.2)
                if i < rows.count - 1 { Divider() }
            }
        }
    }

    private func detail(_ p: PowerPort) -> String {
        var t: [String] = []
        if let v = p.v, v > 0 { t.append("\(Fmt.n(v, v < 100 ? 1 : 0)) В") }
        if let a = p.a, a > 0 { t.append("\(Fmt.n(a, 1)) А") }
        if let hz = p.hz { t.append("\(Fmt.n(hz)) Гц") }
        return t.joined(separator: " · ")
    }
}

// MARK: - мощность

struct PowerSection: View {
    var history: [Point]
    var hours: Int
    @State private var selected: Date?

    var body: some View {
        let pts = ranged(history, hours: hours)
        let top = max(pts.map { max($0.wIn ?? 0, $0.wOut ?? 0) }.max() ?? 0, 100) * 1.1
        let sel = selected.flatMap { d in pts.min { abs($0.date.timeIntervalSince(d)) < abs($1.date.timeIntervalSince(d)) } }
        VStack(alignment: .leading, spacing: 8) {
            Chart {
                ForEach(pts, id: \.t) { p in
                    if let v = p.wIn {
                        LineMark(x: .value("Время", p.date), y: .value("Вт", v), series: .value("Ряд", "вход"))
                            .foregroundStyle(Color.cIn).interpolationMethod(.monotone)
                    }
                    if let v = p.wOut {
                        LineMark(x: .value("Время", p.date), y: .value("Вт", v), series: .value("Ряд", "выход"))
                            .foregroundStyle(Color.cOut).interpolationMethod(.monotone)
                    }
                    if let s = p.soc {
                        LineMark(x: .value("Время", p.date), y: .value("Вт", s / 100 * top), series: .value("Ряд", "заряд"))
                            .foregroundStyle(Color.cSun).lineStyle(StrokeStyle(lineWidth: 1.5, dash: [4, 3]))
                    }
                }
                if let sel {
                    RuleMark(x: .value("Время", sel.date))
                        .foregroundStyle(.secondary.opacity(0.5))
                        .annotation(position: .top, overflowResolution: .init(x: .fit(to: .chart), y: .disabled)) {
                            Tip(lines: [Fmt.time(sel.date), "вход \(Fmt.w(sel.wIn))", "выход \(Fmt.w(sel.wOut))", "заряд \(Fmt.n(sel.soc, 1)) %"])
                        }
                }
            }
            .chartYScale(domain: 0...top)
            .chartYAxis {
                AxisMarks(position: .leading)
                AxisMarks(position: .trailing, values: [0, top / 3, top * 2 / 3, top]) { v in
                    AxisValueLabel { Text("\(Int(((v.as(Double.self) ?? 0) / top * 100).rounded())) %") }
                }
            }
            .chartXSelection(value: $selected)
            .frame(height: 170)
            ChartLegend(items: [("вход", .cIn, false), ("выход", .cOut, false), ("заряд, %", .cSun, true)])
        }
    }
}

struct ChartLegend: View {
    var items: [(String, Color, Bool)]
    var body: some View {
        HStack(spacing: 14) {
            ForEach(items, id: \.0) { i in
                HStack(spacing: 5) {
                    if i.2 {
                        Capsule().fill(i.1).frame(width: 12, height: 3)
                    } else {
                        Circle().fill(i.1).frame(width: 7, height: 7)
                    }
                    Text(i.0).font(.caption).foregroundStyle(.secondary)
                }
            }
        }
    }
}

struct Tip: View {
    var lines: [String]
    var body: some View {
        VStack(alignment: .leading, spacing: 1) {
            ForEach(Array(lines.enumerated()), id: \.offset) { i, l in
                Text(l).font(i == 0 ? .caption.weight(.semibold) : .caption2).monospacedDigit()
            }
        }
        .padding(6)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
    }
}

// MARK: - заряд и прогноз

struct ForecastSection: View {
    var view: StationView
    var history: [Point]
    var hours: Int

    var body: some View {
        let pts = ranged(history, hours: hours)
        let net = view.wIn - view.wOut
        let rate = view.capacityWh.map { net / $0 * 100 } // % в час
        let target: Double? = view.mode == .charging ? (view.limits.maxSoc ?? 100) : view.mode == .discharging ? (view.limits.minSoc ?? 0) : nil
        let eta = view.minutes.map { Date().addingTimeInterval($0 * 60) }
        VStack(alignment: .leading, spacing: 10) {
            Group {
                if let eta, let m = view.minutes, view.mode == .charging {
                    Text("При текущей мощности полная к **\(Fmt.time(eta))** (через \(fmtDur(m * 60)))")
                } else if let eta, let m = view.minutes, view.mode == .discharging {
                    Text("При текущей нагрузке батарея сядет к **\(Fmt.time(eta))** (через \(fmtDur(m * 60)))")
                } else {
                    Text(view.mode == .full ? "Батарея заряжена" : "Заряд не меняется")
                }
            }
            .font(.callout)
            if let rate, abs(rate) >= 0.05 {
                Text("Скорость \(rate > 0 ? "+" : "−")\(Fmt.n(abs(rate), 1)) % в час").font(.caption).foregroundStyle(.secondary)
            }
            Chart {
                ForEach(pts, id: \.t) { p in
                    if let s = p.soc {
                        AreaMark(x: .value("Время", p.date), y: .value("%", s))
                            .foregroundStyle(LinearGradient(colors: [Color.cIn.opacity(0.5), Color.cIn.opacity(0.05)], startPoint: .top, endPoint: .bottom))
                        LineMark(x: .value("Время", p.date), y: .value("%", s)).foregroundStyle(Color.cIn)
                    }
                }
                if let eta, let target, let soc = view.soc, eta.timeIntervalSinceNow < Double(hours) * 3600 {
                    LineMark(x: .value("Время", Date()), y: .value("%", soc), series: .value("Ряд", "прогноз"))
                        .foregroundStyle(.secondary).lineStyle(StrokeStyle(lineWidth: 1.5, dash: [4, 3]))
                    LineMark(x: .value("Время", eta), y: .value("%", target), series: .value("Ряд", "прогноз"))
                        .foregroundStyle(.secondary).lineStyle(StrokeStyle(lineWidth: 1.5, dash: [4, 3]))
                    RuleMark(x: .value("Время", eta)).foregroundStyle(.secondary.opacity(0.4))
                        .annotation(position: .top, alignment: .trailing) { Text(Fmt.time(eta)).font(.caption2) }
                }
            }
            .chartYScale(domain: 0...100)
            .frame(height: 140)
        }
    }
}

// MARK: - сеть за сутки

struct GridSpan: Identifiable {
    var start: Date
    var end: Date
    var on: Bool
    var id: Date { start }
    var duration: Double { end.timeIntervalSince(start) }
}

/// Когда сеть была, а когда нет. Разрывы в истории дольше двух минут не закрашиваются.
func gridSpans(_ pts: [Point]) -> [GridSpan] {
    var out: [GridSpan] = []
    var prev: Point?
    for p in pts {
        guard let v = p.vin else { continue }
        let on = v > 20
        if let pr = prev, p.t - pr.t <= 120, var last = out.popLast() {
            if last.on == on {
                last.end = p.date
                out.append(last)
            } else {
                last.end = p.date
                out.append(last)
                out.append(GridSpan(start: p.date, end: p.date, on: on))
            }
        } else {
            out.append(GridSpan(start: p.date, end: p.date.addingTimeInterval(History.step), on: on))
        }
        prev = p
    }
    return out
}

struct GridSection: View {
    var view: StationView
    var history: [Point]

    var body: some View {
        let pts = ranged(history, hours: 24, limit: 3000)
        let spans = gridSpans(pts)
        let offs = spans.filter { !$0.on }
        let offTime = offs.reduce(0) { $0 + $1.duration }
        let known = spans.reduce(0) { $0 + $1.duration }
        let since = spans.last.map { Date().timeIntervalSince($0.start) }
        VStack(alignment: .leading, spacing: 10) {
            Chart(spans) { s in
                BarMark(xStart: .value("С", s.start), xEnd: .value("По", s.end), y: .value("Сеть", "сеть"), height: .fixed(22))
                    .foregroundStyle(s.on ? Color.cIn : Color.cBad)
                    .cornerRadius(4)
            }
            .chartYAxis(.hidden)
            .chartXScale(domain: Date().addingTimeInterval(-24 * 3600)...Date())
            .frame(height: 50)
            Grid(horizontalSpacing: 8, verticalSpacing: 8) {
                GridRow {
                    Stat(title: "Сейчас\(since.map { " · \(fmtDur($0))" } ?? "")",
                         value: view.gridV.map { Fmt.n($0) } ?? "нет сети", unit: view.gridV == nil ? "" : "В")
                    Stat(title: "Отключений", value: "\(offs.count)")
                }
                GridRow {
                    Stat(title: "Без сети", value: offTime > 0 ? fmtDur(offTime) : "0 мин")
                    Stat(title: "Со светом", value: known > 0 ? Fmt.n((known - offTime) / known * 100) : "—", unit: "%")
                }
            }
            if !offs.isEmpty {
                VStack(spacing: 6) {
                    ForEach(Array(offs.suffix(5).reversed())) { s in
                        HStack {
                            Circle().fill(Color.cBad).frame(width: 7, height: 7)
                            Text("\(Fmt.time(s.start)) – \(Fmt.time(s.end))").monospacedDigit()
                            Spacer()
                            Text(fmtDur(s.duration)).foregroundStyle(.secondary)
                        }
                        .font(.callout)
                    }
                }
            }
        }
    }
}

// MARK: - энергия по часам

struct HourEnergy: Identifiable {
    var hour: Date
    var received: Double
    var sun: Double
    var given: Double
    var id: Date { hour }
}

func hourly(_ pts: [Point]) -> [HourEnergy] {
    let cal = Calendar.current
    var buckets: [Date: HourEnergy] = [:]
    for (a, b) in zip(pts, pts.dropFirst()) {
        let dt = Double(min(b.t - a.t, 60)) / 3600
        guard dt > 0 else { continue }
        let h = cal.dateInterval(of: .hour, for: b.date)?.start ?? b.date
        var e = buckets[h] ?? HourEnergy(hour: h, received: 0, sun: 0, given: 0)
        e.received += (b.wIn ?? 0) * dt
        e.sun += min(b.sun ?? 0, b.wIn ?? 0) * dt
        e.given += (b.wOut ?? 0) * dt
        buckets[h] = e
    }
    return Array(buckets.values.sorted { $0.hour < $1.hour }.suffix(24))
}

struct EnergySection: View {
    var history: [Point]
    @State private var selected: Date?

    var body: some View {
        let hours = hourly(ranged(history, hours: 24, limit: 3000))
        let total = hours.reduce((0.0, 0.0, 0.0)) { ($0.0 + $1.received, $0.1 + $1.sun, $0.2 + $1.given) }
        let sel = selected.flatMap { d in hours.first { $0.hour <= d && d < $0.hour.addingTimeInterval(3600) } }
        VStack(alignment: .leading, spacing: 10) {
            Grid(horizontalSpacing: 8) {
                GridRow {
                    Stat(title: "Получено за сутки", value: Fmt.wh(total.0))
                    Stat(title: "Из них от солнца", value: Fmt.wh(total.1))
                    Stat(title: "Отдано", value: Fmt.wh(total.2))
                }
            }
            Chart {
                ForEach(hours) { h in
                    BarMark(x: .value("Час", h.hour, unit: .hour), y: .value("Вт·ч", h.received - h.sun))
                        .foregroundStyle(Color.cIn.opacity(sel == nil || sel?.id == h.id ? 1 : 0.35))
                    BarMark(x: .value("Час", h.hour, unit: .hour), y: .value("Вт·ч", h.sun))
                        .foregroundStyle(Color.cSun.opacity(sel == nil || sel?.id == h.id ? 1 : 0.35))
                    BarMark(x: .value("Час", h.hour, unit: .hour), y: .value("Вт·ч", -h.given))
                        .foregroundStyle(Color.cOut.opacity(sel == nil || sel?.id == h.id ? 1 : 0.35))
                }
                if let sel {
                    RuleMark(x: .value("Час", sel.hour.addingTimeInterval(1800)))
                        .foregroundStyle(.clear)
                        .annotation(position: .top, overflowResolution: .init(x: .fit(to: .chart), y: .disabled)) {
                            Tip(lines: ["\(Fmt.time(sel.hour))–\(Fmt.time(sel.hour.addingTimeInterval(3600)))",
                                        "получено \(Fmt.wh(sel.received))", "солнце \(Fmt.wh(sel.sun))", "отдано \(Fmt.wh(sel.given))"])
                        }
                }
            }
            .chartXSelection(value: $selected)
            .chartYAxis {
                AxisMarks { v in
                    AxisGridLine()
                    AxisValueLabel { Text(Fmt.n(abs(v.as(Double.self) ?? 0))) }
                }
            }
            .frame(height: 160)
            ChartLegend(items: [("от сети", .cIn, false), ("от солнца", .cSun, false), ("отдано", .cOut, false)])
        }
    }
}

// MARK: - куда уходит энергия

struct FlowSlice: Identifiable {
    var name: String
    var value: Double
    var color: Color
    var id: String { name }
}

struct FlowSection: View {
    var view: StationView
    var history: [Point]
    @State private var day = false
    @State private var selected: Double?

    private var slices: [FlowSlice] {
        if day {
            var ac = 0.0, usb = 0.0, car = 0.0, bat = 0.0, own = 0.0
            let pts = ranged(history, hours: 24, limit: 3000)
            for (a, b) in zip(pts, pts.dropFirst()) {
                let dt = Double(min(b.t - a.t, 60)) / 3600
                let i = b.wIn ?? 0, o = b.wOut ?? 0
                let parts = (b.ac ?? 0) + (b.usb ?? 0) + (b.car ?? 0)
                ac += (b.ac ?? 0) * dt
                usb += (b.usb ?? 0) * dt
                car += (b.car ?? 0) * dt
                bat += max(i - o, 0) * dt
                own += max(o - parts, 0) * dt
            }
            return make(ac, usb, car, bat, own)
        }
        let v = view
        let parts = (v.acOut.w ?? 0) + v.usbA + v.usbC + (v.car.w ?? 0)
        return make(v.acOut.w ?? 0, v.usbA + v.usbC, v.car.w ?? 0, max(v.wIn - v.wOut, 0), max(v.wOut - parts, 0))
    }

    private func make(_ ac: Double, _ usb: Double, _ car: Double, _ bat: Double, _ own: Double) -> [FlowSlice] {
        [
            FlowSlice(name: "Розетки", value: ac, color: .cOut), FlowSlice(name: "USB", value: usb, color: .cUSB),
            FlowSlice(name: "12 В авто", value: car, color: .cCar), FlowSlice(name: "В батарею", value: bat, color: .cIn),
            FlowSlice(name: "Сама станция", value: own, color: .gray),
        ]
    }

    var body: some View {
        let s = slices
        let total = s.reduce(0) { $0 + $1.value }
        let picked: FlowSlice? = selected.flatMap { a in
            var acc = 0.0
            return s.first { acc += $0.value; return a <= acc }
        }
        let unit = day ? "Вт·ч" : "Вт"
        VStack(alignment: .leading, spacing: 10) {
            Picker("", selection: $day) {
                Text("Сейчас").tag(false)
                Text("За 24 ч").tag(true)
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .frame(width: 180)
            HStack(spacing: 20) {
                Chart(s) { x in
                    SectorMark(angle: .value(unit, max(x.value, total * 0.004)), innerRadius: .ratio(0.64), outerRadius: .ratio(picked?.id == x.id ? 1 : 0.9),
                               angularInset: 2)
                        .cornerRadius(5)
                        .foregroundStyle(x.color)
                        .opacity(x.value > 0 ? 1 : 0.25)
                }
                .chartAngleSelection(value: $selected)
                .chartBackground { _ in
                    VStack(spacing: 0) {
                        NumberText(value: Fmt.n(picked?.value ?? total), size: 24)
                        Text(picked?.name ?? "\(unit) всего").font(.caption2).foregroundStyle(.secondary)
                    }
                }
                .frame(width: 170, height: 170)
                .animation(.snappy, value: picked?.id)
                VStack(alignment: .leading, spacing: 7) {
                    ForEach(s) { x in
                        HStack {
                            Circle().fill(x.color).frame(width: 8, height: 8)
                            Text(x.name).font(.callout)
                            Spacer()
                            Text("\(Fmt.n(x.value)) \(unit)").font(.callout.weight(.semibold)).monospacedDigit()
                            Text(total > 0 ? "\(Fmt.n(x.value / total * 100)) %" : "—")
                                .font(.caption).foregroundStyle(.secondary).frame(width: 38, alignment: .trailing)
                        }
                    }
                    if !day {
                        Divider()
                        Text("Откуда").font(.caption).foregroundStyle(.secondary)
                        source("Сеть", view.acIn.w ?? 0, .cGrid)
                        source("Солнце", view.solar.w ?? 0, .cSun)
                        source("Батарея", max(view.wOut - view.wIn, 0), .cWater)
                    }
                }
            }
        }
    }

    private func source(_ n: String, _ w: Double, _ c: Color) -> some View {
        HStack {
            Circle().fill(c).frame(width: 8, height: 8)
            Text(n).font(.callout)
            Spacer()
            Text("\(Fmt.n(w)) Вт").font(.callout.weight(.semibold)).monospacedDigit()
        }
    }
}

// MARK: - температуры

struct TempsSection: View {
    var history: [Point]
    var hours: Int

    var body: some View {
        let pts = ranged(history, hours: hours)
        let mb = pts.compactMap(\.tb).max(), mi = pts.compactMap(\.ti).max()
        VStack(alignment: .leading, spacing: 8) {
            Text("Максимум: батарея \(Fmt.n(mb))°, инвертор \(Fmt.n(mi))°").font(.callout).foregroundStyle(.secondary)
            Chart {
                ForEach(pts, id: \.t) { p in
                    if let v = p.tb {
                        LineMark(x: .value("Время", p.date), y: .value("°C", v), series: .value("Ряд", "батарея")).foregroundStyle(Color.cWarn)
                    }
                    if let v = p.ti {
                        LineMark(x: .value("Время", p.date), y: .value("°C", v), series: .value("Ряд", "инвертор"))
                            .foregroundStyle(Color.cBad).lineStyle(StrokeStyle(lineWidth: 1.5, dash: [5, 3]))
                    }
                }
            }
            .chartYScale(domain: .automatic(includesZero: false))
            .frame(height: 130)
            ChartLegend(items: [("батарея", .cWarn, false), ("инвертор", .cBad, true)])
        }
    }
}

// MARK: - батарея

struct BatterySection: View {
    var view: StationView

    var body: some View {
        let b = view.battery, l = view.limits, t = view.temps
        let cols = [GridItem(.adaptive(minimum: 130), spacing: 8)]
        VStack(alignment: .leading, spacing: 12) {
            LazyVGrid(columns: cols, spacing: 8) {
                Stat(title: "Напряжение", value: Fmt.n(b.v, 1), unit: "В")
                Stat(title: (b.a ?? 0) < 0 ? "Ток разряда" : "Ток заряда", value: Fmt.n(b.a.map(abs), 1), unit: "А")
                Stat(title: "Точный заряд", value: Fmt.n(view.soc, 2), unit: "%")
                Stat(title: "Ёмкость", value: b.remainMah.map { "\(Fmt.n($0 / 1000, 1)) / \(Fmt.n((b.fullMah ?? 0) / 1000))" } ?? "—", unit: "А·ч")
                Stat(title: "Здоровье", value: Fmt.n(b.soh), unit: "%")
                Stat(title: "Циклы", value: Fmt.n(b.cycles))
                Stat(title: "Заряжено всего", value: Fmt.n(b.lifeIn.map { $0 / 1000 }, 1), unit: "кВт·ч")
                Stat(title: "Отдано всего", value: Fmt.n(b.lifeOut.map { $0 / 1000 }, 1), unit: "кВт·ч")
                Stat(title: "Пределы заряда", value: "\(Fmt.n(l.minSoc ?? 0))–\(Fmt.n(l.maxSoc ?? 100))", unit: "%")
                if let w = l.acChgW { Stat(title: "Лимит AC-заряда", value: Fmt.n(w), unit: "Вт") }
                if let r = l.reserve { Stat(title: "Резерв", value: Fmt.n(r), unit: "%") }
                Stat(title: "Темп. батареи", value: Fmt.n(b.temp), unit: "°C")
                Stat(title: "Темп. инвертора", value: Fmt.n(t.inv), unit: "°C")
                if let m = t.mppt { Stat(title: "Темп. MPPT", value: Fmt.n(m), unit: "°C") }
                if let m = b.mosTemp { Stat(title: "Темп. MOS", value: Fmt.n(m), unit: "°C") }
            }
            if !b.cells.isEmpty { cells(b.cells) }
        }
    }

    private func cells(_ c: [Double]) -> some View {
        let lo = c.min() ?? 0, hi = c.max() ?? 0
        let spread = (hi - lo) * 1000
        return VStack(alignment: .leading, spacing: 6) {
            HStack {
                Text("Ячейки **\(Fmt.n(lo, 3))–\(Fmt.n(hi, 3)) В**").font(.caption)
                Spacer()
                Text("разброс **\(Fmt.n(spread)) мВ**, \(spread <= 30 ? "в норме" : spread <= 80 ? "заметный" : "большой")")
                    .font(.caption).foregroundStyle(spread <= 30 ? Color.secondary : Color.cWarn)
            }
            Chart(Array(c.enumerated()), id: \.offset) { cell in
                BarMark(x: .value("Ячейка", "\(cell.offset + 1)"), yStart: .value("В", lo - 0.004), yEnd: .value("В", cell.element))
                    .foregroundStyle(cell.element == lo ? Color.cSun : cell.element == hi ? Color.cIn : Color.cIn.opacity(0.55))
                    .cornerRadius(3)
            }
            .chartYScale(domain: (lo - 0.004)...(hi + 0.002))
            .chartYAxis(.hidden)
            .chartXAxis(.hidden)
            .frame(height: 60)
        }
    }
}
