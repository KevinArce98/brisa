import AppKit
import SwiftUI

final class SettingsModel: ObservableObject {
    @Published var config: Config
    @Published var recordingAction: String?
    var onChange: ((Config) -> Void)?

    static var systemFontLabel: String { localized("Sistema (SF Mono)", "System (SF Mono)") }

    let fontFamilies: [String] = {
        let manager = NSFontManager.shared
        let fixedPitch = manager.availableFontFamilies.filter { family in
            manager.font(withFamily: family, traits: [], weight: 5, size: 12)?.isFixedPitch == true
        }
        return Array(Set(fixedPitch + ["DM Mono"])).sorted()
    }()

    static var shortcutActions: [(name: String, label: String)] { [
        ("new_tab", localized("Nueva pestaña", "New Tab")),
        ("new_window", localized("Nueva ventana", "New Window")),
        ("close_pane", localized("Cerrar panel", "Close Pane")),
        ("close_tab", localized("Cerrar pestaña", "Close Tab")),
        ("split_right", localized("Dividir a la derecha", "Split Right")),
        ("split_down", localized("Dividir abajo", "Split Down")),
        ("focus_next_pane", localized("Panel siguiente", "Next Pane")),
        ("focus_previous_pane", localized("Panel anterior", "Previous Pane")),
        ("next_tab", localized("Pestaña siguiente", "Next Tab")),
        ("previous_tab", localized("Pestaña anterior", "Previous Tab")),
        ("find", localized("Buscar", "Find")),
        ("find_next", localized("Buscar siguiente", "Find Next")),
        ("find_previous", localized("Buscar anterior", "Find Previous")),
        ("clear", localized("Limpiar pantalla", "Clear Screen")),
        ("copy", localized("Copiar", "Copy")),
        ("paste", localized("Pegar", "Paste")),
        ("select_all", localized("Seleccionar todo", "Select All")),
        ("font_bigger", localized("Aumentar texto", "Make Text Bigger")),
        ("font_smaller", localized("Reducir texto", "Make Text Smaller")),
        ("font_reset", localized("Tamaño original", "Actual Size")),
        ("toggle_fullscreen", localized("Pantalla completa", "Toggle Full Screen")),
        ("open_config", localized("Abrir ajustes", "Open Settings")),
        ("reload_config", localized("Recargar ajustes", "Reload Settings")),
        ("command_palette", localized("Paleta de comandos", "Command Palette")),
        ("previous_prompt", localized("Ir al comando anterior", "Jump to Previous Command")),
        ("next_prompt", localized("Ir al comando siguiente", "Jump to Next Command")),
        ("copy_last_output", localized("Copiar salida del último comando", "Copy Last Command Output")),
        ("rename_tab", localized("Renombrar pestaña", "Rename Tab")),
        ("zoom_pane", localized("Maximizar panel", "Zoom Pane")),
        ("resize_pane_left", localized("Mover división a la izquierda", "Move Divider Left")),
        ("resize_pane_right", localized("Mover división a la derecha", "Move Divider Right")),
        ("resize_pane_up", localized("Mover división arriba", "Move Divider Up")),
        ("resize_pane_down", localized("Mover división abajo", "Move Divider Down")),
    ] }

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
        guard let chord = config.firstChord(for: actionName) else { return localized("Sin atajo", "No shortcut") }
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
            appearanceTab.tabItem { Label(localized("Apariencia", "Appearance"), systemImage: "paintpalette") }
            behaviorTab.tabItem { Label(localized("Comportamiento", "Behavior"), systemImage: "gearshape") }
            shortcutsTab.tabItem { Label(localized("Atajos", "Shortcuts"), systemImage: "keyboard") }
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
            Section(localized("Tema", "Theme")) {
                Picker(localized("Tema", "Theme"), selection: themeSelection) {
                    ForEach(Config.themes.map(\.name), id: \.self) { Text($0) }
                    if model.config.matchingThemeName == nil {
                        Text(localized("Personalizado", "Custom")).tag("Personalizado")
                    }
                }
                ColorPicker(localized("Fondo", "Background"), selection: model.colorBinding(\.background), supportsOpacity: false)
                ColorPicker(localized("Texto", "Text"), selection: model.colorBinding(\.foreground), supportsOpacity: false)
                ColorPicker("Cursor", selection: model.colorBinding(\.cursor), supportsOpacity: false)
                ColorPicker(localized("Selección", "Selection"), selection: model.colorBinding(\.selection), supportsOpacity: false)
            }
            Section("Cursor") {
                Picker(localized("Forma", "Shape"), selection: model.binding(\.cursorShape)) {
                    Text(localized("Barra", "Bar")).tag("bar")
                    Text(localized("Bloque", "Block")).tag("block")
                    Text(localized("Subrayado", "Underline")).tag("underline")
                }
                Toggle(localized("Parpadea", "Blinks"), isOn: model.binding(\.cursorBlinks))
            }
            Section(localized("Fuente", "Font")) {
                Picker(localized("Familia", "Family"), selection: fontSelection) {
                    Text(SettingsModel.systemFontLabel).tag(SettingsModel.systemFontLabel)
                    ForEach(model.fontFamilies, id: \.self) { Text($0) }
                }
                Stepper(
                    localized("Tamaño: \(Int(model.config.fontSize)) pt", "Size: \(Int(model.config.fontSize)) pt"),
                    value: model.binding(\.fontSize),
                    in: 8...40,
                    step: 1
                )
            }
            Section(localized("Ventana", "Window")) {
                HStack {
                    Text(localized("Opacidad del fondo", "Background opacity"))
                    Slider(value: model.binding(\.backgroundOpacity), in: 0.2...1)
                    Text("\(Int((model.config.backgroundOpacity * 100).rounded())) %")
                        .monospacedDigit()
                        .frame(width: 48, alignment: .trailing)
                }
                Stepper(
                    localized("Margen interior: \(Int(model.config.padding)) pt", "Padding: \(Int(model.config.padding)) pt"),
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
            Section(localized("Idioma", "Language")) {
                Picker(localized("Idioma de la interfaz", "Interface language"), selection: model.binding(\.language)) {
                    Text(localized("Sistema", "System")).tag(Language.system)
                    Text("Español").tag(Language.es)
                    Text("English").tag(Language.en)
                }
            }
            Section(localized("Sesión", "Session")) {
                Toggle(localized("Restaurar pestañas y carpetas al abrir", "Restore tabs and folders on launch"), isOn: model.binding(\.restoreSession))
            }
            Section(localized("Línea de comando", "Command line")) {
                Toggle(localized("Clic mueve el cursor", "Click moves the cursor"), isOn: model.binding(\.clickMovesCursor))
                Toggle(localized("Confirmar al pegar varias líneas, sudo o rm", "Confirm before pasting multiple lines, sudo or rm"), isOn: model.binding(\.confirmRiskyPaste))
            }
            Section(localized("Cierre", "Closing")) {
                Toggle(localized("Confirmar al cerrar con un comando en ejecución", "Confirm before closing while a command is running"), isOn: model.binding(\.confirmClose))
            }
            Section(localized("Terminal rápida", "Quick Terminal")) {
                Toggle(localized("Atajo global \(SettingsModel.display(Chord.normalize(model.config.quickTerminalHotkey)))", "Global shortcut \(SettingsModel.display(Chord.normalize(model.config.quickTerminalHotkey)))"), isOn: model.binding(\.quickTerminalEnabled))
            }
            Section(localized("Notificaciones", "Notifications")) {
                Toggle(localized("Avisar cuando termina un comando largo", "Notify when a long command finishes"), isOn: notificationsEnabled)
                if model.config.notifyAfterSeconds > 0 {
                    Stepper(
                        localized("Después de \(model.config.notifyAfterSeconds) s", "After \(model.config.notifyAfterSeconds) s"),
                        value: model.binding(\.notifyAfterSeconds),
                        in: 5...600,
                        step: 5
                    )
                }
            }
            Section(localized("Historial de pantalla", "Scrollback")) {
                Stepper(
                    localized("Líneas guardadas: \(model.config.scrollback)", "Saved lines: \(model.config.scrollback)"),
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
                            Button(model.recordingAction == action.name ? localized("Presiona teclas…", "Press keys…") : model.chordLabel(for: action.name)) {
                                model.recordingAction = model.recordingAction == action.name ? nil : action.name
                            }
                            .frame(minWidth: 130, alignment: .trailing)
                        }
                    }
                } footer: {
                    Text(localized("Clic en un atajo y presiona la combinación nueva. Esc cancela. Los atajos de edición de texto se cambian en config.json.", "Click a shortcut and press the new combination. Esc cancels. Text editing shortcuts are changed in config.json."))
                }
            }
            .formStyle(.grouped)
            HStack {
                Button(localized("Restablecer atajos", "Reset Shortcuts")) {
                    model.recordingAction = nil
                    model.update { $0.resetBindings() }
                }
                Spacer()
                Button(localized("Abrir config.json", "Open config.json")) {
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
        window.styleMask = [.titled, .closable]
        window.tabbingMode = .disallowed
        window.isReleasedWhenClosed = false
        super.init(window: window)
        updateTitle()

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

    func updateTitle() {
        window?.title = localized("Ajustes", "Settings")
    }

    func replaceConfig(_ config: Config) {
        model.config = config
        updateTitle()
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
