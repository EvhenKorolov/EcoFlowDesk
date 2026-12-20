// Строка меню рядом с часами (вместо полоски на панели задач и значка в трее версии для Windows)
// и панель, которая открывается щелчком по ней.

import AppKit
import EcoFlowCore
import SwiftUI

/// Надпись в строке меню: выбранные показатели станций, через тонкий разделитель.
struct MenuBarLabel: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        let stations = model.menuStations
        if !model.configured {
            Image(systemName: "bolt.batteryblock")
        } else if stations.isEmpty {
            Image(systemName: "bolt.batteryblock")
        } else {
            HStack(spacing: 4) {
                if model.config.menuIcon, let s = stations.first {
                    Image(systemName: icon(s))
                }
                Text(stations.map(text).joined(separator: "  ┃  ")).monospacedDigit()
            }
        }
    }

    private func icon(_ s: Snapshot) -> String {
        guard s.status == .online, let v = s.view else { return "bolt.batteryblock" }
        if v.mode == .charging { return "battery.100percent.bolt" }
        let soc = v.soc ?? 0
        return soc > 87 ? "battery.100percent" : soc > 62 ? "battery.75percent" : soc > 37 ? "battery.50percent" : soc > 12 ? "battery.25percent" : "battery.0percent"
    }

    private func text(_ s: Snapshot) -> String {
        guard let v = s.view else { return s.status == .connecting ? "…" : "нет связи" }
        let items = model.config.menuItems
        var parts: [String] = []
        for i in items {
            switch i {
            case .soc: parts.append("\(Fmt.n(v.soc))%")
            case .wIn: parts.append("↓\(Fmt.n(v.wIn))")
            case .wOut: parts.append("↑\(Fmt.n(v.wOut))")
            case .grid: parts.append(v.gridV.map { "\(Fmt.n($0)) В" } ?? "сети нет")
            case .hz: if let h = v.gridHz { parts.append("\(Fmt.n(h.hz)) Гц") }
            case .sun: if let w = v.solar.w, w > 0 { parts.append("☀\(Fmt.n(w))") }
            case .time: if let m = v.minutes { parts.append(fmtDur(m * 60)) }
            case .temp: if let t = v.battery.temp { parts.append("\(Fmt.n(t))°") }
            }
        }
        if s.status != .online { parts.append("·нет связи") }
        let prefix = model.menuStations.count > 1 ? "\(short(s.name)) " : ""
        return prefix + parts.joined(separator: " ")
    }

    private func short(_ name: String) -> String {
        String(name.replacingOccurrences(of: "DELTA ", with: "D").prefix(10))
    }
}

/// Панель под строкой меню: все станции коротко и кнопки.
struct MenuBarPanel: View {
    @Environment(AppModel.self) private var model
    @Environment(\.openWindow) private var openWindow
    @Environment(\.openSettings) private var openSettings

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            if !model.configured {
                Text("EcoFlow Desk не настроен").font(.headline)
                Text("Откройте настройки и введите данные аккаунта EcoFlow.").foregroundStyle(.secondary)
            }
            ForEach(model.snapshots) { s in
                Button {
                    model.select(s.sn)
                    show()
                } label: {
                    row(s)
                }
                .buttonStyle(.plain)
            }
            Divider()
            HStack {
                Button("Открыть окно") { show() }
                Spacer()
                Button {
                    NSApp.activate(ignoringOtherApps: true)
                    openSettings()
                } label: {
                    Image(systemName: "gearshape")
                }
                .help("Настройки")
                Button {
                    model.saveCache()
                    NSApp.terminate(nil)
                } label: {
                    Image(systemName: "power")
                }
                .help("Выйти")
            }
            .buttonStyle(.borderless)
        }
        .padding(14)
        .frame(width: 320)
    }

    private func show() {
        openWindow(id: "main")
        NSApp.activate(ignoringOtherApps: true)
    }

    private func row(_ s: Snapshot) -> some View {
        let v = s.view
        let soc = v?.soc ?? s.soc
        return HStack(spacing: 12) {
            ZStack {
                Circle().stroke(.quaternary, lineWidth: 5)
                Circle().trim(from: 0, to: (soc ?? 0) / 100)
                    .stroke((v?.mode ?? .idle).color.gradient, style: StrokeStyle(lineWidth: 5, lineCap: .round))
                    .rotationEffect(.degrees(-90))
                Text(Fmt.n(soc)).font(.system(size: 13, weight: .bold, design: .rounded)).monospacedDigit()
            }
            .frame(width: 44, height: 44)
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 5) {
                    Text(s.name).font(.headline).lineLimit(1)
                    Circle().fill(s.status.color).frame(width: 6, height: 6)
                }
                if let v {
                    Text(s.status == .online ? v.mode.title + (v.minutes.map { " · \(fmtDur($0 * 60))" } ?? "") : s.status.title)
                        .font(.caption).foregroundStyle(.secondary)
                    HStack(spacing: 10) {
                        Label(Fmt.w(v.wIn), systemImage: "arrow.down").foregroundStyle(Color.cIn)
                        Label(Fmt.w(v.wOut), systemImage: "arrow.up").foregroundStyle(Color.cOut)
                        Label(v.gridV.map { "\(Fmt.n($0)) В" } ?? "сети нет", systemImage: "bolt.fill").foregroundStyle(v.gridV == nil ? Color.cBad : Color.cGrid)
                    }
                    .font(.caption.weight(.medium))
                    .labelStyle(.titleAndIcon)
                } else {
                    Text(s.status.title).font(.caption).foregroundStyle(.secondary)
                }
            }
            Spacer(minLength: 0)
        }
        .padding(8)
        .background(.quaternary.opacity(0.4), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
        .contentShape(Rectangle())
    }
}
