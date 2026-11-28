import AppKit
import SwiftUI

final class SettingsModel: ObservableObject {
    @Published var config: Config
    @Published var recordingAction: String?
    var onChange: ((Config) -> Void)?

    static let systemFontLabel = "Sistema (SF Mono)"

    let fontFamilies: [String] = {
        let manager = NSFontManager.shared
        let fixedPitch = manager.availableFontFamilies.filter { family in
            manager.font(withFamily: family, traits: [], weight: 5, size: 12)?.isFixedPitch == true
        }
        return Array(Set(fixedPitch + ["DM Mono"])).sorted()
    }()

    static let shortcutActions: [(name: String, label: String)] = [
        ("new_tab", "Nueva pestaña"),
        ("new_window", "Nueva ventana"),
        ("close_pane", "Cerrar panel"),
        ("close_tab", "Cerrar pestaña"),
        ("split_right", "Dividir a la derecha"),
        ("split_down", "Dividir abajo"),
        ("focus_next_pane", "Panel siguiente"),
        ("focus_previous_pane", "Panel anterior"),
        ("next_tab", "Pestaña siguiente"),
        ("previous_tab", "Pestaña anterior"),
        ("find", "Buscar"),
        ("find_next", "Buscar siguiente"),
        ("find_previous", "Buscar anterior"),
        ("clear", "Limpiar pantalla"),
        ("copy", "Copiar"),
        ("paste", "Pegar"),
        ("select_all", "Seleccionar todo"),
        ("font_bigger", "Aumentar texto"),
        ("font_smaller", "Reducir texto"),
        ("font_reset", "Tamaño original"),
        ("toggle_fullscreen", "Pantalla completa"),
        ("open_config", "Abrir ajustes"),
        ("reload_config", "Recargar ajustes"),
        ("command_palette", "Paleta de comandos"),
        ("previous_prompt", "Ir al comando anterior"),
        ("next_prompt", "Ir al comando siguiente"),
        ("copy_last_output", "Copiar salida del último comando"),
        ("rename_tab", "Renombrar pestaña"),
        ("zoom_pane", "Maximizar panel"),
        ("resize_pane_left", "Mover división a la izquierda"),
        ("resize_pane_right", "Mover división a la derecha"),
        ("resize_pane_up", "Mover división arriba"),
        ("resize_pane_down", "Mover división abajo"),
    ]

    init(config: Config) {
        self.config = config
    }

    func update(_ change: (inout Config) -> Void) {
        change(&config)
        onChange?(config)
    }

    func binding<Value>(_ keyPath: WritableKeyPath<Config, Value>) -> Binding<Value> {
        Binding(
            get: { self.config[keyPath: keyPath] },
            set: { newValue in self.update { $0[keyPath: keyPath] = newValue } }
        )
    }

    func colorBinding(_ keyPath: WritableKeyPath<Config, NSColor>) -> Binding<Color> {
        Binding(
            get: { Color(nsColor: self.config[keyPath: keyPath]) },
            set: { newValue in
                let converted = NSColor(newValue).usingColorSpace(.sRGB) ?? NSColor(newValue)
                self.update { $0[keyPath: keyPath] = converted.withAlphaComponent(1) }
            }
        )
    }

    func chordLabel(for actionName: String) -> String {
        guard let chord = config.firstChord(for: actionName) else { return "Sin atajo" }
        return SettingsModel.display(chord)
    }

    static func display(_ chord: String) -> String {
        let symbols = [
            "ctrl": "⌃", "opt": "⌥", "shift": "⇧", "cmd": "⌘",
            "left": "←", "right": "→", "up": "↑", "down": "↓",
            "backspace": "⌫", "delete": "⌦", "return": "↩", "tab": "⇥", "escape": "⎋", "space": "␣",
        ]
        var parts = chord.hasSuffix("++")
            ? chord.dropLast(2).split(separator: "+").map(String.init) + ["+"]
            : chord.split(separator: "+").map(String.init)
        guard let key = parts.popLast() else { return chord }
        return parts.map { symbols[$0] ?? $0 }.joined() + (symbols[key] ?? key.uppercased())
    }
}

struct SettingsView: View {
    @ObservedObject var model: SettingsModel

    var body: some View {
        TabView {
            appearanceTab.tabItem { Label("Apariencia", systemImage: "paintpalette") }
            behaviorTab.tabItem { Label("Comportamiento", systemImage: "gearshape") }
            shortcutsTab.tabItem { Label("Atajos", systemImage: "keyboard") }
        }
        .frame(width: 520, height: 500)
        .padding(.top, 8)
    }

    private var themeSelection: Binding<String> {
        Binding(
            get: { model.config.matchingThemeName ?? "Personalizado" },
            set: { name in
                guard let theme = Config.themes.first(where: { $0.name == name }) else { return }
                model.update { $0.apply(theme) }
            }
        )
    }

    private var fontSelection: Binding<String> {
        Binding(
            get: { model.config.fontFamily.isEmpty ? SettingsModel.systemFontLabel : model.config.fontFamily },
            set: { name in
                model.update { $0.fontFamily = name == SettingsModel.systemFontLabel ? "" : name }
            }
        )
    }

    private var appearanceTab: some View {
        Form {
            Section("Tema") {
                Picker("Tema", selection: themeSelection) {
                    ForEach(Config.themes.map(\.name), id: \.self) { Text($0) }
                    if model.config.matchingThemeName == nil {
                        Text("Personalizado").tag("Personalizado")
                    }
                }
                ColorPicker("Fondo", selection: model.colorBinding(\.background), supportsOpacity: false)
                ColorPicker("Texto", selection: model.colorBinding(\.foreground), supportsOpacity: false)
                ColorPicker("Cursor", selection: model.colorBinding(\.cursor), supportsOpacity: false)
                ColorPicker("Selección", selection: model.colorBinding(\.selection), supportsOpacity: false)
            }
            Section("Cursor") {
                Picker("Forma", selection: model.binding(\.cursorShape)) {
                    Text("Barra").tag("bar")
                    Text("Bloque").tag("block")
                    Text("Subrayado").tag("underline")
                }
                Toggle("Parpadea", isOn: model.binding(\.cursorBlinks))
            }
            Section("Fuente") {
                Picker("Familia", selection: fontSelection) {
                    Text(SettingsModel.systemFontLabel).tag(SettingsModel.systemFontLabel)
                    ForEach(model.fontFamilies, id: \.self) { Text($0) }
                }
                Stepper(
                    "Tamaño: \(Int(model.config.fontSize)) pt",
                    value: model.binding(\.fontSize),
                    in: 8...40,
                    step: 1
                )
            }
            Section("Ventana") {
                HStack {
                    Text("Opacidad del fondo")
                    Slider(value: model.binding(\.backgroundOpacity), in: 0.2...1)
                    Text("\(Int((model.config.backgroundOpacity * 100).rounded())) %")
                        .monospacedDigit()
                        .frame(width: 48, alignment: .trailing)
                }
                Stepper(
                    "Margen interior: \(Int(model.config.padding)) pt",
                    value: model.binding(\.padding),
                    in: 0...32,
                    step: 1
                )
            }
        }
        .formStyle(.grouped)
    }

    private var notificationsEnabled: Binding<Bool> {
        Binding(
            get: { model.config.notifyAfterSeconds > 0 },
            set: { enabled in model.update { $0.notifyAfterSeconds = enabled ? 10 : 0 } }
        )
    }

    private var behaviorTab: some View {
        Form {
            Section("Sesión") {
                Toggle("Restaurar pestañas y carpetas al abrir", isOn: model.binding(\.restoreSession))
            }
            Section("Línea de comando") {
                Toggle("Clic mueve el cursor", isOn: model.binding(\.clickMovesCursor))
                Toggle("Confirmar al pegar varias líneas, sudo o rm", isOn: model.binding(\.confirmRiskyPaste))
            }
            Section("Cierre") {
                Toggle("Confirmar al cerrar con un comando en ejecución", isOn: model.binding(\.confirmClose))
            }
            Section("Terminal rápida") {
                Toggle("Atajo global \(SettingsModel.display(Chord.normalize(model.config.quickTerminalHotkey)))", isOn: model.binding(\.quickTerminalEnabled))
            }
            Section("Notificaciones") {
                Toggle("Avisar cuando termina un comando largo", isOn: notificationsEnabled)
                if model.config.notifyAfterSeconds > 0 {
                    Stepper(
                        "Después de \(model.config.notifyAfterSeconds) s",
                        value: model.binding(\.notifyAfterSeconds),
                        in: 5...600,
                        step: 5
                    )
                }
            }
            Section("Historial de pantalla") {
                Stepper(
                    "Líneas guardadas: \(model.config.scrollback)",
                    value: model.binding(\.scrollback),
                    in: 1000...100_000,
                    step: 1000
                )
            }
        }
        .formStyle(.grouped)
    }

    private var shortcutsTab: some View {
        VStack(spacing: 0) {
            Form {
                Section {
                    ForEach(SettingsModel.shortcutActions, id: \.name) { action in
                        HStack {
                            Text(action.label)
                            Spacer()
                            Button(model.recordingAction == action.name ? "Presiona teclas…" : model.chordLabel(for: action.name)) {
                                model.recordingAction = model.recordingAction == action.name ? nil : action.name
                            }
                            .frame(minWidth: 130, alignment: .trailing)
                        }
                    }
                } footer: {
                    Text("Clic en un atajo y presiona la combinación nueva. Esc cancela. Los atajos de edición de texto se cambian en config.json.")
                }
            }
            .formStyle(.grouped)
            HStack {
                Button("Restablecer atajos") {
                    model.recordingAction = nil
                    model.update { $0.resetBindings() }
                }
                Spacer()
                Button("Abrir config.json") {
                    NSWorkspace.shared.open(Config.fileURL)
                }
            }
            .padding(12)
        }
    }
}

final class SettingsWindowController: NSWindowController {
    private let model: SettingsModel
    private var keyMonitor: Any?

    var onChange: ((Config) -> Void)? {
        get { model.onChange }
        set { model.onChange = newValue }
    }

    init(config: Config) {
        model = SettingsModel(config: config)
        let hosting = NSHostingController(rootView: SettingsView(model: model))
        let window = NSWindow(contentViewController: hosting)
        window.title = "Ajustes"
        window.styleMask = [.titled, .closable]
        window.tabbingMode = .disallowed
        window.isReleasedWhenClosed = false
        super.init(window: window)

        keyMonitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in
            guard let self else { return event }
            return self.captureShortcut(from: event) ? nil : event
        }
    }

    required init?(coder: NSCoder) { nil }

    private func captureShortcut(from event: NSEvent) -> Bool {
        guard event.window === window, let actionName = model.recordingAction else { return false }
        if event.keyCode == 53 {
            model.recordingAction = nil
            return true
        }
        let modifiers = event.modifierFlags.intersection([.command, .option, .control])
        guard !modifiers.isEmpty, let chord = Chord.from(event) else { return true }
        model.update { $0.assign(chord: chord, toAction: actionName) }
        model.recordingAction = nil
        return true
    }

    func replaceConfig(_ config: Config) {
        model.config = config
    }

    func show(config: Config) {
        model.config = config
        if window?.isVisible != true {
            window?.center()
        }
        window?.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
    }
}
