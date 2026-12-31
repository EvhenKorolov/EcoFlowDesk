// Цвета, числа и общие детали оформления.

import EcoFlowCore
import SwiftUI

extension Color {
    static let cIn = Color(red: 0.20, green: 0.78, blue: 0.35) // вход, зарядка
    static let cOut = Color(red: 0.04, green: 0.52, blue: 1.00) // выход, нагрузка
    static let cGrid = Color(red: 0.69, green: 0.32, blue: 0.87) // сеть
    static let cSun = Color(red: 1.00, green: 0.80, blue: 0.00) // солнце
    static let cWarn = Color(red: 1.00, green: 0.58, blue: 0.00)
    static let cBad = Color(red: 1.00, green: 0.23, blue: 0.19)
    static let cUSB = Color(red: 0.75, green: 0.35, blue: 0.95)
    static let cCar = Color(red: 1.00, green: 0.62, blue: 0.04)
    static let cWater = Color(red: 0.16, green: 0.70, blue: 0.78)
}

enum Fmt {
    static func n(_ x: Double?, _ digits: Int = 0) -> String {
        guard let x, x.isFinite else { return "—" }
        let f = NumberFormatter()
        f.locale = Locale(identifier: "ru_RU")
        f.minimumFractionDigits = digits
        f.maximumFractionDigits = digits
        f.usesGroupingSeparator = abs(x) >= 10000
        return f.string(from: NSNumber(value: x)) ?? "—"
    }

    static func w(_ x: Double?) -> String { x == nil ? "—" : "\(n(x)) Вт" }

    static func wh(_ x: Double?) -> String {
        guard let x else { return "—" }
        return x >= 10000 ? "\(n(x / 1000, 1)) кВт·ч" : "\(n(x)) Вт·ч"
    }

    static func time(_ d: Date) -> String {
        let f = DateFormatter()
        f.locale = Locale(identifier: "ru_RU")
        f.dateFormat = "HH:mm"
        return f.string(from: d)
    }

    static func ago(_ sec: Double) -> String {
        if sec < 15 { return "только что" }
        if sec < 60 { return "\(Int(sec)) с назад" }
        return "\(fmtDur(sec)) назад"
    }
}

extension Mode {
    var title: String {
        switch self {
        case .charging: "Заряжается"
        case .discharging: "Разряжается"
        case .full: "Заряжена"
        case .idle: "Ожидание"
        }
    }
    var symbol: String {
        switch self {
        case .charging: "bolt.fill"
        case .discharging: "arrow.down.right"
        case .full: "checkmark"
        case .idle: "pause.fill"
        }
    }
    var color: Color {
        switch self {
        case .charging, .full: .cIn
        case .discharging: .cOut
        case .idle: .secondary
        }
    }
}

extension Conn {
    var color: Color {
        switch self {
        case .online: .cIn
        case .connecting: .cWarn
        case .offline: .secondary
        case .error: .cBad
        }
    }
    var title: String {
        switch self {
        case .online: "на связи"
        case .connecting: "подключение…"
        case .offline: "нет связи"
        case .error: "ошибка"
        }
    }
}

/// Карточка в стиле macOS: материал, скругление, тонкая граница.
struct Card<Content: View>: View {
    var padding: CGFloat = 14
    @ViewBuilder var content: Content

    var body: some View {
        content
            .padding(padding)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(.background.secondary, in: RoundedRectangle(cornerRadius: 18, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: 18, style: .continuous).strokeBorder(.separator.opacity(0.5), lineWidth: 0.5))
    }
}

/// Число с мелкой единицей: «424 Вт».
struct NumberText: View {
    var value: String
    var unit: String = ""
    var size: CGFloat = 22
    var color: Color = .primary

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 2) {
            Text(value).font(.system(size: size, weight: .semibold, design: .rounded)).monospacedDigit().foregroundStyle(color)
            if !unit.isEmpty {
                Text(unit).font(.system(size: size * 0.55, weight: .medium, design: .rounded)).foregroundStyle(.secondary)
            }
        }
        .contentTransition(.numericText())
    }
}

/// Плитка «название — значение».
struct Stat: View {
    var title: String
    var value: String
    var unit: String = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(title).font(.caption).foregroundStyle(.secondary).lineLimit(1)
            NumberText(value: value, unit: unit, size: 17)
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 8)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(.quaternary.opacity(0.5), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
    }
}
