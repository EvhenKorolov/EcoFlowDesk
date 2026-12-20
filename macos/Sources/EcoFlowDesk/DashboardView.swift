// Главное окно: станция, резервуар заряда, плитки и разделы.

import AppKit
import EcoFlowCore
import SwiftUI

struct DashboardView: View {
    @Environment(AppModel.self) private var model
    @Environment(\.openSettings) private var openSettings

    var body: some View {
        Group {
            if !model.configured {
                WelcomeView()
            } else if let s = model.selected {
                station(s)
            } else {
                ProgressView("Подключение к облаку EcoFlow…").frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .frame(minWidth: 460, idealWidth: 520, minHeight: 520, idealHeight: 860)
        .background(WindowLevel(onTop: model.config.onTop))
        .toolbar { toolbar }
        .navigationTitle(model.selected?.name ?? "EcoFlow Desk")
        .navigationSubtitle(model.selected.map { $0.status.title } ?? "")
    }

    @ToolbarContentBuilder
    private var toolbar: some ToolbarContent {
        ToolbarItem(placement: .navigation) {
            if model.snapshots.count > 1 {
                Menu {
                    ForEach(model.snapshots) { s in
                        Button {
                            model.select(s.sn)
                        } label: {
                            Text("\(s.name)\(s.shared ? " · общий доступ" : "") — \(Fmt.n(s.view?.soc ?? s.soc)) %")
                        }
                    }
                } label: {
                    Label("Станция", systemImage: "rectangle.stack")
                }
                .help("Выбрать станцию")
            }
        }
        ToolbarItemGroup(placement: .primaryAction) {
            Toggle(isOn: Binding(get: { model.config.onTop }, set: { v in model.edit { $0.onTop = v } })) {
                Label("Поверх всех окон", systemImage: model.config.onTop ? "pin.fill" : "pin")
            }
            .help("Поверх всех окон")
            Button {
                openSettings()
            } label: {
                Label("Настройки", systemImage: "gearshape")
            }
            .help("Настройки")
        }
    }

    @ViewBuilder
    private func station(_ s: Snapshot) -> some View {
        let history = model.history(s.sn)
        ScrollView {
            VStack(spacing: 12) {
                if s.status == .error, !s.error.isEmpty {
                    Banner(text: s.error, color: .cBad)
                }
                if let v = s.view {
                    ForEach(v.errors, id: \.self) { e in
                        Banner(text: "Станция сообщает об ошибке: \(e.unit), код \(e.code)", color: .cWarn)
                    }
                    HeroView(snap: s, view: v, history: history, animate: model.config.animation)
                    KPIRow(view: v, history: history)
                    ForEach(model.config.order.filter { !model.config.hidden.contains($0) }) { p in
                        panel(p, v, history)
                    }
                } else {
                    Card {
                        VStack(alignment: .leading, spacing: 6) {
                            Text(s.status == .offline ? "Станция не на связи" : "Ждём данные от станции").font(.headline)
                            Text(s.status == .offline
                                ? "Облако EcoFlow не получает от неё данных. Проверьте, что станция включена и подключена к Wi-Fi."
                                : "Обычно данные приходят через несколько секунд после подключения.")
                                .foregroundStyle(.secondary)
                        }
                    }
                }
                footer(s)
            }
            .padding(14)
            .animation(.smooth, value: model.config.order)
        }
    }

    @ViewBuilder
    private func panel(_ p: Panel, _ v: StationView, _ h: [Point]) -> some View {
        let r = model.config.range
        switch p {
        case .ports:
            PortsCard(v: v)
        case .power:
            SectionCard(section: p, tint: .cIn) { RangePicker() } content: { PowerSection(history: h, hours: r) }
        case .forecast:
            SectionCard(section: p, tint: .cIn) { RangePicker() } content: { ForecastSection(view: v, history: h, hours: r) }
        case .grid:
            SectionCard(section: p, tint: .cGrid) { Text("отключения света").font(.caption).foregroundStyle(.secondary) } content: {
                GridSection(view: v, history: h)
            }
        case .energy:
            SectionCard(section: p, tint: .cSun) { EmptyView() } content: { EnergySection(history: h) }
        case .flow:
            SectionCard(section: p, tint: .cOut) { EmptyView() } content: { FlowSection(view: v, history: h) }
        case .temps:
            SectionCard(section: p, tint: .cWarn) { RangePicker() } content: { TempsSection(history: h, hours: r) }
        case .battery:
            SectionCard(section: p, tint: .cIn) {
                Text("здоровье \(Fmt.n(v.battery.soh)) %").font(.caption).foregroundStyle(.secondary)
            } content: {
                BatterySection(view: v)
            }
        }
    }

    private func footer(_ s: Snapshot) -> some View {
        HStack {
            let _ = model.tick
            Text(s.lastUpdate > 0 ? "Обновлено \(Fmt.ago(now() - s.lastUpdate))" : "Данных ещё не было")
            Spacer()
            if model.demo { Text("демо") }
            Text(s.sn).textSelection(.enabled)
        }
        .font(.caption)
        .foregroundStyle(.secondary)
        .padding(.horizontal, 4)
    }
}

private struct PortsCard: View {
    var v: StationView
    var body: some View {
        let ports = PortsSection(view: v)
        SectionCard(section: .ports, tint: .cOut) { Text(ports.tag).font(.caption).foregroundStyle(.secondary) } content: { ports }
    }
}

struct Banner: View {
    var text: String
    var color: Color
    var body: some View {
        Label(text, systemImage: "exclamationmark.triangle.fill")
            .font(.callout)
            .padding(10)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(color.opacity(0.15), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
            .foregroundStyle(color)
    }
}

struct WelcomeView: View {
    @Environment(AppModel.self) private var model
    @Environment(\.openSettings) private var openSettings

    var body: some View {
        VStack(spacing: 16) {
            Image(systemName: "bolt.batteryblock.fill")
                .font(.system(size: 56))
                .foregroundStyle(Color.cIn.gradient)
            Text("EcoFlow Desk").font(.largeTitle.bold())
            Text("Введите e-mail и пароль от приложения EcoFlow и серийный номер станции. Данные придут прямо из облака EcoFlow, телефон для этого не нужен.")
                .multilineTextAlignment(.center)
                .foregroundStyle(.secondary)
                .frame(maxWidth: 360)
            Button("Настроить подключение") { openSettings() }
                .buttonStyle(.borderedProminent)
                .controlSize(.large)
            Button("Посмотреть демо") { model.setDemo(true) }
                .buttonStyle(.link)
        }
        .padding(40)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

/// Держит окно поверх остальных, когда это включено.
struct WindowLevel: NSViewRepresentable {
    var onTop: Bool
    func makeNSView(context: Context) -> NSView { NSView() }
    func updateNSView(_ v: NSView, context: Context) {
        DispatchQueue.main.async { v.window?.level = onTop ? .floating : .normal }
    }
}
