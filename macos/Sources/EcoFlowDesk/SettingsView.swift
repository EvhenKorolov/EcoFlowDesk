// Настройки: аккаунт, строка меню, оповещения, вид окна.

import EcoFlowCore
import SwiftUI

struct SettingsView: View {
    var body: some View {
        TabView {
            AccountTab().tabItem { Label("Аккаунт", systemImage: "person.crop.circle") }
            MenuBarTab().tabItem { Label("Строка меню", systemImage: "menubar.rectangle") }
            NotifyTab().tabItem { Label("Оповещения", systemImage: "bell.badge") }
            LookTab().tabItem { Label("Вид", systemImage: "paintbrush") }
        }
        .frame(width: 520, height: 480)
    }
}

private struct AccountTab: View {
    @Environment(AppModel.self) private var model
    @State private var email = ""
    @State private var password = ""
    @State private var sn = ""
    @State private var host = ""
    @State private var loaded = false

    var body: some View {
        Form {
            TextField("E-mail", text: $email, prompt: Text("как в приложении EcoFlow"))
                .textContentType(.username)
            SecureField("Пароль", text: $password, prompt: Text(model.password.isEmpty ? "" : "сохранён в связке ключей"))
                .textContentType(.password)
            TextField("Серийный номер", text: $sn, prompt: Text("на наклейке станции или в приложении"))
            TextField("Сервер", text: $host, prompt: Text("api.ecoflow.com"))
            HStack {
                Button("Подключиться") {
                    model.saveAccount(email: email, password: password, sn: sn, host: host)
                    password = ""
                }
                .keyboardShortcut(.defaultAction)
                .disabled(email.isEmpty || sn.isEmpty || (password.isEmpty && model.password.isEmpty))
                Spacer()
                Toggle("Демо без станции", isOn: Binding(get: { model.demo }, set: { model.setDemo($0) }))
            }
            Text("Пароль хранится в связке ключей этого Mac и уходит только на сервер EcoFlow. Если станций в аккаунте несколько или с вами поделились станцией, они появятся сами; основная — та, чей номер указан здесь.")
                .font(.caption)
                .foregroundStyle(.secondary)
        }
        .formStyle(.grouped)
        .onAppear {
            guard !loaded else { return }
            loaded = true
            email = model.config.email
            sn = model.config.sn
            host = model.config.apiHost
        }
    }
}

private struct MenuBarTab: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        Form {
            SwiftUI.Section("Показатели") {
                ForEach(MenuItem.allCases) { i in
                    Toggle(i.title, isOn: Binding(
                        get: { model.config.menuItems.contains(i) },
                        set: { on in
                            model.edit { c in
                                c.menuItems.removeAll { $0 == i }
                                if on { c.menuItems = MenuItem.allCases.filter { c.menuItems.contains($0) || $0 == i } }
                            }
                        }))
                }
                Toggle("Значок батареи", isOn: Binding(get: { model.config.menuIcon }, set: { v in model.edit { $0.menuIcon = v } }))
            }
            if model.snapshots.count > 1 {
                SwiftUI.Section {
                    ForEach(model.snapshots) { s in
                        Toggle(s.name + (s.shared ? " · общий доступ" : ""), isOn: Binding(
                            get: { model.config.menuDevices.contains(s.sn) },
                            set: { on in
                                model.edit { c in
                                    c.menuDevices.removeAll { $0 == s.sn }
                                    if on { c.menuDevices.append(s.sn) }
                                }
                            }))
                    }
                } header: {
                    Text("Станции")
                } footer: {
                    Text("До трёх станций. Если ничего не выбрано — основная.").font(.caption).foregroundStyle(.secondary)
                }
            }
            SwiftUI.Section("Программа") {
                Toggle("Открывать при входе в систему", isOn: Binding(get: { _ = model.tick; return model.launchAtLogin }, set: { model.launchAtLogin = $0 }))
                Toggle("Показывать в Dock", isOn: Binding(get: { model.config.showInDock }, set: { v in
                    model.edit { $0.showInDock = v }
                    applyDockPolicy(v)
                }))
            }
        }
        .formStyle(.grouped)
    }
}

private struct NotifyTab: View {
    @Environment(AppModel.self) private var model

    private func flag(_ k: WritableKeyPath<NotifyPrefs, Bool>) -> Binding<Bool> {
        Binding(get: { model.config.notify[keyPath: k] }, set: { v in model.edit { $0.notify[keyPath: k] = v } })
    }

    var body: some View {
        Form {
            SwiftUI.Section {
                row("Свет отключили и появился", flag(\.grid), .gridOff)
                row("Батарея садится (ниже 20 %)", flag(\.low), .low)
                row("Станция заряжена", flag(\.full), .full)
                Toggle("Звук", isOn: flag(\.sound))
            } footer: {
                Text("Пропажа и появление сети засчитываются, только если держатся 5 секунд. Следят за основной станцией.")
                    .font(.caption).foregroundStyle(.secondary)
            }
        }
        .formStyle(.grouped)
        .onAppear { model.askForNotifications() }
    }

    private func row(_ title: String, _ on: Binding<Bool>, _ kind: AlertKind) -> some View {
        HStack {
            Toggle(title, isOn: on)
            Spacer()
            Button("Пример") { model.testNotify(kind) }.controlSize(.small)
        }
    }
}

private struct LookTab: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        Form {
            Picker("Оформление", selection: Binding(get: { model.config.appearance }, set: { v in model.edit { $0.appearance = v } })) {
                ForEach(Appearance.allCases) { Text($0.title).tag($0) }
            }
            Toggle("Анимация воды", isOn: Binding(get: { model.config.animation }, set: { v in model.edit { $0.animation = v } }))
            SwiftUI.Section {
                ForEach(model.config.order) { p in
                    Toggle(isOn: Binding(
                        get: { !model.config.hidden.contains(p) },
                        set: { on in model.edit { c in if on { c.hidden.remove(p) } else { c.hidden.insert(p) } } })) {
                        Label(p.title, systemImage: p.symbol)
                    }
                }
                Button("Вернуть порядок по умолчанию") { model.edit { $0.order = Panel.allCases; $0.collapsed = [] } }
            } header: {
                Text("Разделы окна")
            } footer: {
                Text("Заголовок раздела в окне можно перетащить выше или ниже, щелчок по нему сворачивает раздел.")
                    .font(.caption).foregroundStyle(.secondary)
            }
        }
        .formStyle(.grouped)
    }
}
