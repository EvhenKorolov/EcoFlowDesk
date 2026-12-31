// Главная карточка: стеклянный резервуар, уровень воды равен заряду.
// При зарядке в воду падают капли света, при разрядке искры поднимаются и тают; чем больше ватт, тем чаще.
// Вода откликается на мышь: у поверхности идёт волна, щелчок роняет камешек.
// Под водой кривая заряда за сутки; проведите по ней мышью, и вода встанет на уровень того времени.

import EcoFlowCore
import SwiftUI

private struct Ripple {
    var x: CGFloat
    var t: Double
    var power: CGFloat
}

struct HeroView: View {
    var snap: Snapshot
    var view: StationView
    var history: [Point]
    var animate: Bool

    @State private var ripples: [Ripple] = []
    @State private var hoverCurve: Int?
    @State private var lastHoverRipple: Double = 0
    @State private var shownLevel: Double = 0

    private let curveBand: CGFloat = 64

    private var curve: [Point] {
        let cutoff = Int(now()) - 24 * 3600
        let pts = history.filter { $0.t >= cutoff && $0.soc != nil }
        let stride = max(pts.count / 240, 1)
        return pts.enumerated().compactMap { $0.offset % stride == 0 || $0.offset == pts.count - 1 ? $0.element : nil }
    }

    var body: some View {
        let level = hoverCurve.flatMap { curve.indices.contains($0) ? curve[$0].soc : nil } ?? view.soc ?? 0
        GeometryReader { geo in
            ZStack(alignment: .topLeading) {
                TimelineView(.animation(minimumInterval: 1 / 60, paused: !animate)) { tl in
                    Canvas { ctx, size in
                        draw(ctx: &ctx, size: size, t: tl.date.timeIntervalSinceReferenceDate, level: shownLevel)
                    }
                }
                .onAppear { shownLevel = level }
                .onChange(of: level) { _, new in
                    withAnimation(.spring(duration: 0.8)) { shownLevel = new }
                }
                overlay
                curveLayer(size: geo.size)
            }
            .contentShape(Rectangle())
            .onContinuousHover { phase in
                guard case let .active(p) = phase else { return }
                let surface = geo.size.height * (1 - shownLevel / 100)
                let t = Date().timeIntervalSinceReferenceDate
                if abs(p.y - surface) < 26, t - lastHoverRipple > 0.12 {
                    lastHoverRipple = t
                    addRipple(Ripple(x: p.x, t: t, power: 5))
                }
            }
            .onTapGesture { p in
                addRipple(Ripple(x: p.x, t: Date().timeIntervalSinceReferenceDate, power: 16))
            }
        }
        .frame(height: 260)
        .environment(\.colorScheme, .dark)
        .clipShape(RoundedRectangle(cornerRadius: 22, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 22, style: .continuous).strokeBorder(.white.opacity(0.12), lineWidth: 1))
    }

    private func addRipple(_ r: Ripple) {
        ripples.append(r)
        ripples.removeAll { r.t - $0.t > 4 }
    }

    // MARK: - текст поверх воды

    private var overlay: some View {
        HStack(alignment: .top) {
            VStack(alignment: .leading, spacing: 2) {
                Label(snap.status == .online ? view.mode.title : snap.status.title.capitalized, systemImage: view.mode.symbol)
                    .font(.system(size: 12, weight: .semibold))
                    .padding(.horizontal, 9)
                    .padding(.vertical, 4)
                    .background(.ultraThinMaterial, in: Capsule())
                HStack(alignment: .firstTextBaseline, spacing: 0) {
                    Text(Fmt.n(view.soc)).font(.system(size: 64, weight: .bold, design: .rounded)).monospacedDigit()
                    Text("%").font(.system(size: 28, weight: .semibold, design: .rounded)).foregroundStyle(.secondary)
                }
                .contentTransition(.numericText())
                if let m = view.minutes {
                    Text(fmtDur(m * 60)).font(.system(size: 17, weight: .semibold, design: .rounded))
                    Text(view.mode == .charging ? "до полной зарядки" : "до разряда")
                        .font(.caption).foregroundStyle(.secondary)
                } else if let i = hoverCurve, curve.indices.contains(i) {
                    Text("в \(Fmt.time(curve[i].date))").font(.system(size: 15, weight: .semibold, design: .rounded))
                    Text("заряд в то время").font(.caption).foregroundStyle(.secondary)
                }
            }
            Spacer()
            VStack(alignment: .trailing, spacing: 8) {
                flow(Fmt.n(view.wIn), "Вт", "bolt.fill", .cIn, "Вход")
                flow(Fmt.n(view.wOut), "Вт", "powerplug.fill", .cOut, "Нагрузка")
                flow(Fmt.n(view.energyWh), "Вт·ч", "battery.75percent", .cWater, "Запас энергии")
            }
        }
        .padding(16)
        .shadow(color: .black.opacity(0.25), radius: 6)
    }

    private func flow(_ v: String, _ unit: String, _ icon: String, _ c: Color, _ help: String) -> some View {
        HStack(spacing: 7) {
            NumberText(value: v, unit: unit, size: 16)
            Image(systemName: icon)
                .font(.system(size: 11, weight: .bold))
                .foregroundStyle(.white)
                .frame(width: 24, height: 24)
                .background(c.gradient, in: Circle())
        }
        .help(help)
    }

    // MARK: - кривая заряда

    @ViewBuilder
    private func curveLayer(size: CGSize) -> some View {
        let pts = curve
        if pts.count > 2 {
            let t0 = Double(pts.first!.t), t1 = Double(max(pts.last!.t, pts.first!.t + 1))
            let x = { (p: Point) in CGFloat((Double(p.t) - t0) / (t1 - t0)) * (size.width - 32) + 16 }
            let y = { (p: Point) in size.height - 22 - CGFloat((p.soc ?? 0) / 100) * (curveBand - 10) }
            ZStack(alignment: .topLeading) {
                Path { path in
                    for (i, p) in pts.enumerated() {
                        if i == 0 { path.move(to: CGPoint(x: x(p), y: y(p))) } else { path.addLine(to: CGPoint(x: x(p), y: y(p))) }
                    }
                }
                .stroke(.white.opacity(0.85), style: StrokeStyle(lineWidth: 2, lineCap: .round, lineJoin: .round))
                .shadow(color: .white.opacity(0.4), radius: 3)
                if let i = hoverCurve, pts.indices.contains(i) {
                    let p = pts[i]
                    Rectangle().fill(.white.opacity(0.5)).frame(width: 1, height: curveBand)
                        .offset(x: x(p), y: size.height - curveBand - 12)
                    Circle().fill(.white).frame(width: 8, height: 8).offset(x: x(p) - 4, y: y(p) - 4)
                    Text("\(Fmt.time(p.date)) · \(Fmt.n(p.soc)) %")
                        .font(.caption2.weight(.semibold)).monospacedDigit()
                        .padding(.horizontal, 6).padding(.vertical, 2)
                        .background(.ultraThinMaterial, in: Capsule())
                        .offset(x: min(max(x(p) - 40, 8), size.width - 96), y: size.height - curveBand - 32)
                }
                HStack {
                    ForEach(0..<4) { k in
                        let t = t0 + (t1 - t0) * Double(k) / 3
                        Text(Fmt.time(Date(timeIntervalSince1970: t))).font(.system(size: 9)).foregroundStyle(.white.opacity(0.7))
                        if k < 3 { Spacer() }
                    }
                }
                .padding(.horizontal, 14)
                .frame(width: size.width)
                .offset(y: size.height - 16)
                Color.clear
                    .frame(width: size.width, height: curveBand + 10)
                    .contentShape(Rectangle())
                    .offset(y: size.height - curveBand - 14)
                    .onContinuousHover { phase in
                        switch phase {
                        case let .active(loc):
                            let rel = Double((loc.x - 16) / (size.width - 32))
                            let target = t0 + min(max(rel, 0), 1) * (t1 - t0)
                            hoverCurve = pts.indices.min { abs(Double(pts[$0].t) - target) < abs(Double(pts[$1].t) - target) }
                        case .ended:
                            hoverCurve = nil
                        }
                    }
            }
            .allowsHitTesting(true)
        }
    }

    // MARK: - вода

    private func draw(ctx: inout GraphicsContext, size: CGSize, t: Double, level: Double) {
        let w = size.width, h = size.height
        // стекло
        ctx.fill(Path(CGRect(origin: .zero, size: size)), with: .linearGradient(
            Gradient(colors: [Color(red: 0.05, green: 0.10, blue: 0.16), Color(red: 0.02, green: 0.05, blue: 0.09)]),
            startPoint: .zero, endPoint: CGPoint(x: 0, y: h)))

        let base = h * (1 - CGFloat(level) / 100)
        let watts = view.mode == .charging ? view.wIn : view.mode == .discharging ? view.wOut : 0
        let calm = animate ? 1.0 : 0.0
        func surface(_ x: CGFloat) -> CGFloat {
            var y = base
            y += CGFloat(sin(Double(x) / 38 + t * 1.6)) * 3 * calm
            y += CGFloat(sin(Double(x) / 17 - t * 2.3)) * 1.4 * calm
            for r in ripples {
                let age = t - r.t
                guard age >= 0, age < 4 else { continue }
                let d = abs(x - r.x) - CGFloat(age) * 140
                let env = exp(-Double(d * d) / 900) * exp(-age * 1.1)
                y += CGFloat(sin(Double(d) / 9) * env) * r.power
            }
            return y
        }

        var water = Path()
        water.move(to: CGPoint(x: 0, y: h))
        var x: CGFloat = 0
        while x <= w {
            water.addLine(to: CGPoint(x: x, y: surface(x)))
            x += 4
        }
        water.addLine(to: CGPoint(x: w, y: h))
        water.closeSubpath()
        let deep = view.mode == .discharging ? Color(red: 0.05, green: 0.30, blue: 0.55) : Color(red: 0.05, green: 0.42, blue: 0.36)
        ctx.fill(water, with: .linearGradient(
            Gradient(colors: [Color.cWater.opacity(0.95), deep.opacity(0.9), Color(red: 0.02, green: 0.10, blue: 0.14)]),
            startPoint: CGPoint(x: 0, y: base), endPoint: CGPoint(x: 0, y: h)))

        // блики на поверхности
        var line = Path()
        x = 0
        line.move(to: CGPoint(x: 0, y: surface(0)))
        while x <= w {
            line.addLine(to: CGPoint(x: x, y: surface(x)))
            x += 4
        }
        ctx.stroke(line, with: .color(.white.opacity(0.55)), lineWidth: 1.5)

        // каустика под водой
        var c = ctx
        c.clip(to: water)
        for i in 0..<5 {
            let cx = (Double(i) * 0.23 + sin(t * 0.2 + Double(i)) * 0.08 + 0.05) * Double(w)
            let rect = CGRect(x: cx - 70, y: Double(base) + 20 + Double(i % 3) * 30, width: 140, height: 50)
            c.fill(Path(ellipseIn: rect), with: .radialGradient(
                Gradient(colors: [.white.opacity(0.08), .clear]), center: CGPoint(x: rect.midX, y: rect.midY), startRadius: 0, endRadius: 70))
        }

        guard animate, watts > 1 else { return }
        // капли и искры: чем больше ватт, тем больше частиц
        let count = Int(min(4 + watts / 40, 36))
        for i in 0..<count {
            let seed = Double(i) * 12.9898
            let rx = (sin(seed) * 43758.5453).truncatingRemainder(dividingBy: 1)
            let fx = CGFloat(abs(rx)) * w
            let speed = 0.35 + abs(sin(seed * 3)) * 0.4
            let phase = (t * speed + abs(cos(seed)) * 7).truncatingRemainder(dividingBy: 1)
            if view.mode == .charging {
                let y = CGFloat(phase) * (surface(fx) + 10) - 10
                let r: CGFloat = 1.6 + CGFloat(abs(sin(seed * 5))) * 1.6
                ctx.fill(Path(ellipseIn: CGRect(x: fx - r, y: y - r * 2.4, width: r * 2, height: r * 4.8)),
                         with: .color(.white.opacity(0.75 * (1 - phase * 0.4))))
                ctx.fill(Path(ellipseIn: CGRect(x: fx - r * 3, y: y - r * 3, width: r * 6, height: r * 6)),
                         with: .radialGradient(Gradient(colors: [Color.cIn.opacity(0.35), .clear]), center: CGPoint(x: fx, y: y), startRadius: 0, endRadius: r * 3))
            } else {
                let top = surface(fx)
                let y = top - CGFloat(phase) * min(top, 90)
                let r: CGFloat = 1.2 + CGFloat(abs(sin(seed * 5))) * 1.4
                let alpha = (1 - phase) * 0.9
                ctx.fill(Path(ellipseIn: CGRect(x: fx - r, y: y - r, width: r * 2, height: r * 2)), with: .color(Color.cSun.opacity(alpha)))
                ctx.fill(Path(ellipseIn: CGRect(x: fx - r * 4, y: y - r * 4, width: r * 8, height: r * 8)),
                         with: .radialGradient(Gradient(colors: [Color.cWarn.opacity(0.3 * alpha), .clear]), center: CGPoint(x: fx, y: y), startRadius: 0, endRadius: r * 4))
            }
        }
    }
}
