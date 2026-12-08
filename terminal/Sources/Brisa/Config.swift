import AppKit
import SwiftTerm

struct Config {
    var fontFamily = "DM Mono"
    var fontSize: CGFloat = 13
    var background = Config.hexColor("#12161b") ?? .black
    var foreground = Config.hexColor("#d6dde6") ?? .white
    var cursor = Config.hexColor("#8fd0ea") ?? .white
    var selection = Config.hexColor("#26384a") ?? .gray
    var ansiHex = Config.defaultAnsiHex
    var padding: CGFloat = 8
    var backgroundOpacity: CGFloat = 0.78
    var scrollback = 10_000
    var restoreSession = true
    var notifyAfterSeconds = 10
    var clickMovesCursor = true
    var completionMenu = true
    var tabPosition = "top"
    var alwaysShowTabBar = false
    var tabSidebarWidth = 200.0
    var cursorShape = "bar"
    var cursorBlinks = true
    var confirmClose = true
    var confirmRiskyPaste = true
    var quickTerminalEnabled = true
    var quickTerminalHotkey = "ctrl+opt+space"
    var language = Language.system
    var clipboardRead = false
    var secureKeyboardEntry = false
    var editor = "auto"
    var followSystemAppearance = false
    var lightTheme = "Papel"
    var darkTheme = "Bruma"
    var optionAsMeta = "off"
    var bell = "sound"
    var programNotifications = true
    var copyOnSelect = false
    var restoreScrollback = true
    var quickTerminalPosition = "top"
    var quickTerminalSize: CGFloat = 0.45
    var quickTerminalScreen = "main"
    var quickTerminalAutohide = false
    var quickTerminalAnimates = true
    var gpuRendering = false
    var shell = ""
    var checkForUpdates = true
    var snippets: [Snippet] = []
    var profiles: [Profile] = []
    var bindings: [String: KeyAction] = [:]
    var bindingTexts: [String: String] = [:]

    var ansiColors: [SwiftTerm.Color] {
        ansiHex.compactMap { Config.hexColor($0) }.map(Config.terminalColor)
    }

    static let cursorShapes = ["bar", "block", "underline"]
    static let tabPositions = ["top", "side"]
    static let optionAsMetaChoices = ["off", "left", "right", "both"]
    static let bellChoices = ["none", "sound", "visual", "both"]
    static let quickTerminalPositions = ["top", "bottom", "left", "right"]
    static let quickTerminalScreens = ["main", "mouse"]
    static let editors = ["auto", "code", "cursor", "zed", "subl", "xcode"]

    struct Snippet: Equatable, Identifiable {
        var id = UUID()
        var name: String
        var command: String
        var runs = true

        var dictionary: [String: Any] { ["name": name, "command": command, "run": runs] }

        static func == (left: Snippet, right: Snippet) -> Bool {
            left.name == right.name && left.command == right.command && left.runs == right.runs
        }
    }

    struct Profile: Equatable {
        var name: String
        var theme: String?
        var fontFamily: String?
        var fontSize: CGFloat?
        var command: String?
        var directory: String?
        var matchDirectory: String?
        var tabColor: String?

        var dictionary: [String: Any] {
            var result: [String: Any] = ["name": name]
            result["theme"] = theme
            result["font_family"] = fontFamily
            result["font_size"] = fontSize.map(Double.init)
            result["command"] = command
            result["directory"] = directory
            result["match_directory"] = matchDirectory
            result["tab_color"] = tabColor
            return result
        }

        init?(_ value: Any) {
            guard let fields = value as? [String: Any], let name = fields["name"] as? String, !name.isEmpty else { return nil }
            self.name = name
            theme = fields["theme"] as? String
            fontFamily = fields["font_family"] as? String
            if let size = fields["font_size"] as? Double, size >= 6, size <= 72 { fontSize = CGFloat(size) }
            command = fields["command"] as? String
            directory = fields["directory"] as? String
            matchDirectory = fields["match_directory"] as? String
            tabColor = fields["tab_color"] as? String
        }
    }

    func profile(named name: String?) -> Profile? {
        guard let name else { return nil }
        return profiles.first { $0.name == name }
    }

    func profile(matchingDirectory directory: String?) -> Profile? {
        guard let directory else { return nil }
        let candidates = profiles.filter { profile in
            guard let pattern = profile.matchDirectory, !pattern.isEmpty else { return false }
            let root = (pattern as NSString).expandingTildeInPath
            return directory == root || directory.hasPrefix(root.hasSuffix("/") ? root : root + "/")
        }
        return candidates.max { ($0.matchDirectory?.count ?? 0) < ($1.matchDirectory?.count ?? 0) }
    }

    func applying(_ profile: Profile?) -> Config {
        guard let profile else { return self }
        var result = self
        if let themeName = profile.theme, let theme = Config.theme(named: themeName) {
            result.apply(theme)
        }
        if let family = profile.fontFamily, Config.resolveFont(family: family, size: 12) != nil {
            result.fontFamily = family
        }
        if let size = profile.fontSize {
            result.fontSize = size
        }
        return result
    }

    var optionMetaSide: OptionMetaSide? {
        switch optionAsMeta {
        case "left": return .left
        case "right": return .right
        case "both": return .both
        default: return nil
        }
    }

    var bellStyle: BellStyle {
        switch bell {
        case "none": return BellStyle.none
        case "visual": return .visual
        case "both": return .soundAndVisual
        default: return .sound
        }
    }

    func themeForAppearance(isDark: Bool) -> Theme? {
        Config.theme(named: isDark ? darkTheme : lightTheme)
    }

    var cursorStyle: CursorStyle {
        switch cursorShape {
        case "block": return cursorBlinks ? .blinkBlock : .steadyBlock
        case "underline": return cursorBlinks ? .blinkUnderline : .steadyUnderline
        default: return cursorBlinks ? .blinkBar : .steadyBar
        }
    }

    var usesDarkBackground: Bool {
        let rgb = background.usingColorSpace(.sRGB) ?? background
        return 0.2126 * rgb.redComponent + 0.7152 * rgb.greenComponent + 0.0722 * rgb.blueComponent < 0.5
    }

    mutating func setBinding(chord: String, text: String) {
        let normalized = Chord.normalize(chord)
        guard let action = KeyAction(parsing: text) else { return }
        bindings[normalized] = action
        bindingTexts[normalized] = text
    }

    mutating func removeBinding(chord: String) {
        let normalized = Chord.normalize(chord)
        bindings[normalized] = nil
        bindingTexts[normalized] = nil
    }

    mutating func assign(chord: String, toAction actionName: String) {
        for (existing, text) in bindingTexts where text == actionName {
            removeBinding(chord: existing)
        }
        setBinding(chord: chord, text: actionName)
    }

    mutating func resetBindings() {
        bindings = [:]
        bindingTexts = [:]
        for (chord, action) in Config.defaultKeys {
            setBinding(chord: chord, text: action)
        }
    }

    mutating func apply(_ theme: Theme) {
        background = Config.hexColor(theme.background) ?? background
        foreground = Config.hexColor(theme.foreground) ?? foreground
        cursor = Config.hexColor(theme.cursor) ?? cursor
        selection = Config.hexColor(theme.selection) ?? selection
        ansiHex = theme.ansi
    }

    var matchingThemeName: String? {
        Config.allThemes.first {
            $0.background == Config.hexString(background) && $0.foreground == Config.hexString(foreground)
                && $0.cursor == Config.hexString(cursor) && $0.ansi == ansiHex
        }?.name
    }

    func save() {
        var keys: [String: String] = bindingTexts
        for (chord, _) in Config.defaultKeys where bindingTexts[Chord.normalize(chord)] == nil {
            keys[Chord.normalize(chord)] = "none"
        }
        let fileManager = FileManager.default
        var root: [String: Any] = [:]
        if Config.fileOnDiskIsUnreadable {
            let backup = Config.fileURL.appendingPathExtension("bak")
            try? fileManager.removeItem(at: backup)
            try? fileManager.copyItem(at: Config.fileURL, to: backup)
            Config.fileOnDiskIsUnreadable = false
        } else if let data = try? Data(contentsOf: Config.fileURL),
                  let existing = try? JSONSerialization.jsonObject(with: data) as? [String: Any] {
            root = existing
        }

        let known: [String: Any] = [
            "font": ["family": fontFamily, "size": Double(fontSize)],
            "theme": [
                "background": Config.hexString(background),
                "foreground": Config.hexString(foreground),
                "cursor": Config.hexString(cursor),
                "selection": Config.hexString(selection),
                "ansi": ansiHex,
            ],
            "padding": Double(padding),
            "background_opacity": (Double(backgroundOpacity) * 100).rounded() / 100,
            "scrollback": scrollback,
            "restore_session": restoreSession,
            "notify_after_seconds": notifyAfterSeconds,
            "click_moves_cursor": clickMovesCursor,
            "completion_menu": completionMenu,
            "tab_position": tabPosition,
            "always_show_tab_bar": alwaysShowTabBar,
            "tab_sidebar_width": tabSidebarWidth,
            "cursor_shape": cursorShape,
            "cursor_blinks": cursorBlinks,
            "confirm_close": confirmClose,
            "confirm_risky_paste": confirmRiskyPaste,
            "quick_terminal": quickTerminalEnabled,
            "quick_terminal_hotkey": quickTerminalHotkey,
            "language": language.rawValue,
            "clipboard_read": clipboardRead,
            "secure_keyboard_entry": secureKeyboardEntry,
            "editor": editor,
            "follow_system_appearance": followSystemAppearance,
            "light_theme": lightTheme,
            "dark_theme": darkTheme,
            "option_as_meta": optionAsMeta,
            "bell": bell,
            "program_notifications": programNotifications,
            "copy_on_select": copyOnSelect,
            "restore_scrollback": restoreScrollback,
            "quick_terminal_position": quickTerminalPosition,
            "quick_terminal_size": (Double(quickTerminalSize) * 100).rounded() / 100,
            "quick_terminal_screen": quickTerminalScreen,
            "quick_terminal_autohide": quickTerminalAutohide,
            "quick_terminal_animates": quickTerminalAnimates,
            "gpu_rendering": gpuRendering,
            "shell": shell,
            "check_for_updates": checkForUpdates,
            "snippets": snippets.map(\.dictionary),
            "profiles": profiles.map(\.dictionary),
            "keys": keys,
        ]
        root.merge(known) { _, new in new }
        guard let data = try? JSONSerialization.data(withJSONObject: root, options: [.prettyPrinted, .sortedKeys]) else { return }
        try? FileManager.default.createDirectory(
            at: Config.fileURL.deletingLastPathComponent(),
            withIntermediateDirectories: true
        )
        try? data.write(to: Config.fileURL, options: .atomic)
    }

    struct Theme {
        let name: String
        let background: String
        let foreground: String
        let cursor: String
        let selection: String
        let ansi: [String]

        var isDark: Bool {
            guard let color = Config.hexColor(background)?.usingColorSpace(.sRGB) else { return true }
            return 0.2126 * color.redComponent + 0.7152 * color.greenComponent + 0.0722 * color.blueComponent < 0.5
        }
    }

    static let themesDirectory = FileManager.default.homeDirectoryForCurrentUser
        .appendingPathComponent(".config/brisa/themes")

    nonisolated(unsafe) static var userThemes: [Theme] = ThemeImporter.loadUserThemes()

    static var allThemes: [Theme] { themes + userThemes }

    static func theme(named name: String) -> Theme? {
        allThemes.first { $0.name == name }
    }

    static func reloadUserThemes() {
        userThemes = ThemeImporter.loadUserThemes()
    }

    static let themes: [Theme] = [
        Theme(name: "Bruma", background: "#12161b", foreground: "#d6dde6", cursor: "#8fd0ea", selection: "#26384a", ansi: defaultAnsiHex),
        Theme(name: "Tinta", background: "#17140f", foreground: "#e8e0d0", cursor: "#e3b061", selection: "#3a3122", ansi: [
            "#221e17", "#d9694f", "#a3b88f", "#e3b061", "#8aa4b8", "#c49ab0", "#dcb26a", "#c9bfa9",
            "#5f574a", "#e58a74", "#b8cba6", "#edc584", "#a5bccd", "#d6b3c5", "#e8c98f", "#f4eee2",
        ]),
        Theme(name: "Grafito", background: "#111111", foreground: "#cfcfcf", cursor: "#ff7a45", selection: "#333333", ansi: [
            "#1c1c1c", "#e5484d", "#ff7a45", "#d4a85a", "#8f8f8f", "#b0b0b0", "#f2f2f2", "#9a9a9a",
            "#555555", "#f2777a", "#ff9a70", "#e3c07f", "#b5b5b5", "#cfcfcf", "#ffffff", "#ffffff",
        ]),
        Theme(name: "Papel", background: "#f5f1e8", foreground: "#2c2a26", cursor: "#b4532a", selection: "#e2d9c5", ansi: [
            "#2c2a26", "#c0392b", "#3d6b5c", "#b8860b", "#36648b", "#8a4f7d", "#b4532a", "#6b655a",
            "#a39b8b", "#d4513f", "#4f8573", "#cf9a1b", "#4a7ba6", "#a3639a", "#c96a3f", "#1a1917",
        ]),
    ]

    nonisolated(unsafe) static var fileOnDiskIsUnreadable = false

    static let fileURL = FileManager.default.homeDirectoryForCurrentUser
        .appendingPathComponent(".config/brisa/config.json")

    static let defaultAnsiHex = [
        "#1b2129", "#ef8a80", "#8fdcc0", "#e6c07a", "#7fb0ea", "#b9a6ec", "#8fd0ea", "#b8c3d1",
        "#556171", "#f5a59d", "#a9e8d1", "#f0d29b", "#9dc4f2", "#ccbdf3", "#abdef2", "#eef2f7",
    ]

    static let defaultKeys: [(chord: String, action: String)] = [
        ("cmd+left", "send:\\x01"),
        ("cmd+right", "send:\\x05"),
        ("cmd+backspace", "send:\\x15"),
        ("cmd+delete", "send:\\x0b"),
        ("cmd+shift+left", "send:\\e[32~"),
        ("cmd+shift+right", "send:\\e[25~"),
        ("opt+left", "send:\\eb"),
        ("opt+right", "send:\\ef"),
        ("opt+backspace", "send:\\e\\x7f"),
        ("opt+delete", "send:\\ed"),
        ("opt+shift+left", "send:\\e[29~"),
        ("opt+shift+right", "send:\\e[31~"),
        ("shift+left", "send:\\e[1;2D"),
        ("shift+right", "send:\\e[1;2C"),
        ("cmd+x", "shell:\\x18\\x17"),
        ("cmd+z", "shell:\\x1f"),
        ("cmd+shift+z", "shell:\\eZ"),
        ("cmd+c", "copy"),
        ("cmd+v", "paste"),
        ("cmd+a", "select_all"),
        ("cmd+k", "clear"),
        ("cmd+f", "find"),
        ("cmd+g", "find_next"),
        ("cmd+shift+g", "find_previous"),
        ("cmd+t", "new_tab"),
        ("cmd+n", "new_window"),
        ("cmd+w", "close_pane"),
        ("cmd+shift+w", "close_tab"),
        ("cmd+d", "split_right"),
        ("cmd+shift+d", "split_down"),
        ("cmd+]", "focus_next_pane"),
        ("cmd+[", "focus_previous_pane"),
        ("cmd+shift+]", "next_tab"),
        ("cmd+shift+[", "previous_tab"),
        ("cmd+1", "tab_1"), ("cmd+2", "tab_2"), ("cmd+3", "tab_3"),
        ("cmd+4", "tab_4"), ("cmd+5", "tab_5"), ("cmd+6", "tab_6"),
        ("cmd+7", "tab_7"), ("cmd+8", "tab_8"), ("cmd+9", "tab_9"),
        ("cmd+=", "font_bigger"),
        ("cmd++", "font_bigger"),
        ("cmd+-", "font_smaller"),
        ("cmd+0", "font_reset"),
        ("cmd+,", "open_config"),
        ("cmd+shift+,", "reload_config"),
        ("ctrl+cmd+f", "toggle_fullscreen"),
        ("cmd+up", "previous_prompt"),
        ("cmd+down", "next_prompt"),
        ("cmd+shift+c", "copy_last_output"),
        ("cmd+shift+p", "command_palette"),
        ("cmd+shift+r", "rename_tab"),
        ("cmd+shift+return", "zoom_pane"),
        ("ctrl+cmd+left", "resize_pane_left"),
        ("ctrl+cmd+right", "resize_pane_right"),
        ("ctrl+cmd+up", "resize_pane_up"),
        ("ctrl+cmd+down", "resize_pane_down"),
        ("opt+cmd+left", "focus_pane_left"),
        ("opt+cmd+right", "focus_pane_right"),
        ("opt+cmd+up", "focus_pane_up"),
        ("opt+cmd+down", "focus_pane_down"),
        ("opt+cmd+i", "toggle_broadcast"),
        ("cmd+shift+e", "rerun_last_command"),
    ]

    var isTranslucent: Bool { backgroundOpacity < 1 }

    var font: NSFont {
        Config.resolveFont(family: fontFamily, size: fontSize)
            ?? NSFont.monospacedSystemFont(ofSize: fontSize, weight: .regular)
    }

    static func resolveFont(family: String, size: CGFloat) -> NSFont? {
        guard !family.isEmpty else { return nil }
        return NSFont(name: family, size: size)
            ?? NSFontManager.shared.font(withFamily: family, traits: [], weight: 5, size: size)
    }

    static func registerBundledFonts() {
        guard let resources = Bundle.main.resourceURL else { return }
        let fontsDirectory = resources.appendingPathComponent("fonts")
        let files = (try? FileManager.default.contentsOfDirectory(at: fontsDirectory, includingPropertiesForKeys: nil)) ?? []
        for file in files where ["ttf", "otf"].contains(file.pathExtension.lowercased()) {
            CTFontManagerRegisterFontsForURL(file as CFURL, .process, nil)
        }
    }

    func firstChord(for actionName: String) -> String? {
        for (chord, _) in Config.defaultKeys where bindings[Chord.normalize(chord)]?.name == actionName {
            return Chord.normalize(chord)
        }
        return bindings.filter { $0.value.name == actionName }.keys.sorted().first
    }

    static func load() -> (config: Config, problem: String?) {
        var config = Config()
        config.resetBindings()

        guard FileManager.default.fileExists(atPath: fileURL.path) else {
            writeDefaultFile()
            return (config, nil)
        }

        let root: [String: Any]
        do {
            let data = try Data(contentsOf: fileURL)
            guard let parsed = try JSONSerialization.jsonObject(with: data) as? [String: Any] else {
                fileOnDiskIsUnreadable = true
                return (config, localized("El archivo debe contener un objeto JSON.", "The file must contain a JSON object."))
            }
            root = parsed
            fileOnDiskIsUnreadable = false
        } catch {
            fileOnDiskIsUnreadable = true
            return (config, error.localizedDescription)
        }

        var problems: [String] = []

        let languageName = root["language"] as? String
        config.language = languageName.flatMap(Language.init(rawValue:)) ?? .system
        Localization.language = config.language
        if let languageName, Language(rawValue: languageName) == nil {
            problems.append(localized("language debe ser system, es o en.", "language must be system, es or en."))
        }

        if let font = root["font"] as? [String: Any] {
            if let family = font["family"] as? String { config.fontFamily = family }
            if let size = font["size"] as? Double, size >= 6, size <= 72 { config.fontSize = CGFloat(size) }
            if !config.fontFamily.isEmpty, resolveFont(family: config.fontFamily, size: 12) == nil {
                problems.append(localized("Fuente no encontrada: \(config.fontFamily)", "Font not found: \(config.fontFamily)"))
            }
        }
        if let theme = root["theme"] as? [String: Any] {
            if let color = hexColor(theme["background"]) { config.background = color }
            if let color = hexColor(theme["foreground"]) { config.foreground = color }
            if let color = hexColor(theme["cursor"]) { config.cursor = color }
            if let color = hexColor(theme["selection"]) { config.selection = color }
            if let ansi = theme["ansi"] as? [Any], !ansi.isEmpty {
                let colors = ansi.compactMap { hexColor($0) }
                if colors.count == 16 {
                    config.ansiHex = colors.map(hexString)
                } else {
                    problems.append(localized("theme.ansi necesita 16 colores hexadecimales.", "theme.ansi needs 16 hexadecimal colors."))
                }
            }
        }
        if let padding = root["padding"] as? Double, padding >= 0, padding <= 64 { config.padding = CGFloat(padding) }
        if let opacity = root["background_opacity"] as? Double, opacity >= 0.2, opacity <= 1 {
            config.backgroundOpacity = CGFloat(opacity)
        }
        if let scrollback = root["scrollback"] as? Int, scrollback >= 0 { config.scrollback = scrollback }
        if let restore = root["restore_session"] as? Bool { config.restoreSession = restore }
        if let seconds = root["notify_after_seconds"] as? Int { config.notifyAfterSeconds = seconds }
        if let clickMoves = root["click_moves_cursor"] as? Bool { config.clickMovesCursor = clickMoves }
        if let completionMenu = root["completion_menu"] as? Bool { config.completionMenu = completionMenu }
        if let position = root["tab_position"] as? String {
            if Config.tabPositions.contains(position) {
                config.tabPosition = position
            } else {
                problems.append(localized("tab_position debe ser top o side.", "tab_position must be top or side."))
            }
        }
        if let always = root["always_show_tab_bar"] as? Bool { config.alwaysShowTabBar = always }
        if let width = root["tab_sidebar_width"] as? Double {
            config.tabSidebarWidth = min(max(width, Double(TabStripView.sidebarWidthRange.lowerBound)), Double(TabStripView.sidebarWidthRange.upperBound))
        }
        if let shape = root["cursor_shape"] as? String {
            if cursorShapes.contains(shape) {
                config.cursorShape = shape
            } else {
                problems.append(localized("cursor_shape debe ser bar, block o underline.", "cursor_shape must be bar, block or underline."))
            }
        }
        if let blinks = root["cursor_blinks"] as? Bool { config.cursorBlinks = blinks }
        if let confirm = root["confirm_close"] as? Bool { config.confirmClose = confirm }
        if let confirm = root["confirm_risky_paste"] as? Bool { config.confirmRiskyPaste = confirm }
        if let quick = root["quick_terminal"] as? Bool { config.quickTerminalEnabled = quick }
        if let hotkey = root["quick_terminal_hotkey"] as? String, !hotkey.isEmpty { config.quickTerminalHotkey = hotkey }
        if let allowed = root["clipboard_read"] as? Bool { config.clipboardRead = allowed }
        if let secure = root["secure_keyboard_entry"] as? Bool { config.secureKeyboardEntry = secure }
        if let editor = root["editor"] as? String, !editor.isEmpty { config.editor = editor }
        if let follows = root["follow_system_appearance"] as? Bool { config.followSystemAppearance = follows }
        if let name = root["light_theme"] as? String { config.lightTheme = name }
        if let name = root["dark_theme"] as? String { config.darkTheme = name }
        func choice(_ key: String, among allowed: [String], into keyPath: WritableKeyPath<Config, String>) {
            guard let value = root[key] as? String else { return }
            if allowed.contains(value) {
                config[keyPath: keyPath] = value
            } else {
                let list = allowed.joined(separator: ", ")
                problems.append(localized("\(key) debe ser uno de: \(list).", "\(key) must be one of: \(list)."))
            }
        }
        choice("option_as_meta", among: optionAsMetaChoices, into: \.optionAsMeta)
        choice("bell", among: bellChoices, into: \.bell)
        choice("quick_terminal_position", among: quickTerminalPositions, into: \.quickTerminalPosition)
        choice("quick_terminal_screen", among: quickTerminalScreens, into: \.quickTerminalScreen)
        if let notifies = root["program_notifications"] as? Bool { config.programNotifications = notifies }
        if let copies = root["copy_on_select"] as? Bool { config.copyOnSelect = copies }
        if let restores = root["restore_scrollback"] as? Bool { config.restoreScrollback = restores }
        if let size = root["quick_terminal_size"] as? Double, size >= 0.2, size <= 1 { config.quickTerminalSize = CGFloat(size) }
        if let hides = root["quick_terminal_autohide"] as? Bool { config.quickTerminalAutohide = hides }
        if let animates = root["quick_terminal_animates"] as? Bool { config.quickTerminalAnimates = animates }
        if let gpu = root["gpu_rendering"] as? Bool { config.gpuRendering = gpu }
        if let shell = root["shell"] as? String {
            if shell.isEmpty || FileManager.default.isExecutableFile(atPath: shell) {
                config.shell = shell
            } else {
                problems.append(localized("shell no es un ejecutable: \(shell)", "shell is not an executable: \(shell)"))
            }
        }
        if let checks = root["check_for_updates"] as? Bool { config.checkForUpdates = checks }
        if let snippets = root["snippets"] as? [[String: Any]] {
            config.snippets = snippets.compactMap { fields in
                guard let name = fields["name"] as? String, let command = fields["command"] as? String,
                      !name.isEmpty else { return nil }
                return Snippet(name: name, command: command, runs: fields["run"] as? Bool ?? true)
            }
        }
        if let profiles = root["profiles"] as? [Any] {
            config.profiles = profiles.compactMap(Profile.init)
        }

        if let keys = root["keys"] as? [String: Any] {
            for (chord, value) in keys {
                guard let normalized = Chord.validated(chord) else {
                    problems.append(localized("Atajo \(chord): combinación no reconocida.", "Shortcut \(chord): unrecognized combination."))
                    continue
                }
                guard let text = value as? String else {
                    problems.append(localized("Atajo \(chord): el valor debe ser texto.", "Shortcut \(chord): the value must be text."))
                    continue
                }
                if text == "none" {
                    config.removeBinding(chord: normalized)
                } else if KeyAction(parsing: text) != nil {
                    config.setBinding(chord: normalized, text: text)
                } else {
                    problems.append(localized("Atajo \(chord): acción desconocida \"\(text)\".", "Shortcut \(chord): unknown action \"\(text)\"."))
                }
            }
        }

        return (config, problems.isEmpty ? nil : problems.joined(separator: "\n"))
    }

    private static func writeDefaultFile() {
        let defaults = Config()
        let keyLines = defaultKeys
            .map { "    \"\($0.chord)\": \"\($0.action.replacingOccurrences(of: "\\", with: "\\\\"))\"" }
            .joined(separator: ",\n")
        let text = """
        {
          "font": { "family": "\(defaults.fontFamily)", "size": \(Int(defaults.fontSize)) },
          "theme": {
            "background": "\(hexString(defaults.background))",
            "foreground": "\(hexString(defaults.foreground))",
            "cursor": "\(hexString(defaults.cursor))",
            "selection": "\(hexString(defaults.selection))",
            "ansi": [\(defaultAnsiHex.map { "\"\($0)\"" }.joined(separator: ", "))]
          },
          "padding": \(Int(defaults.padding)),
          "background_opacity": \(defaults.backgroundOpacity),
          "scrollback": \(defaults.scrollback),
          "restore_session": true,
          "notify_after_seconds": \(defaults.notifyAfterSeconds),
          "click_moves_cursor": true,
          "completion_menu": true,
          "tab_position": "top",
          "always_show_tab_bar": false,
          "cursor_shape": "\(defaults.cursorShape)",
          "cursor_blinks": true,
          "language": "system",
          "keys": {
        \(keyLines)
          }
        }

        """
        try? FileManager.default.createDirectory(
            at: fileURL.deletingLastPathComponent(),
            withIntermediateDirectories: true
        )
        try? text.write(to: fileURL, atomically: true, encoding: .utf8)
    }

    static func hexColor(_ value: Any?) -> NSColor? {
        guard var text = value as? String else { return nil }
        if text.hasPrefix("#") { text.removeFirst() }
        guard text.count == 6, let number = UInt32(text, radix: 16) else { return nil }
        return NSColor(
            srgbRed: CGFloat((number >> 16) & 0xff) / 255,
            green: CGFloat((number >> 8) & 0xff) / 255,
            blue: CGFloat(number & 0xff) / 255,
            alpha: 1
        )
    }

    static func hexString(_ color: NSColor) -> String {
        let rgb = color.usingColorSpace(.sRGB) ?? color
        return String(
            format: "#%02x%02x%02x",
            Int((rgb.redComponent * 255).rounded()),
            Int((rgb.greenComponent * 255).rounded()),
            Int((rgb.blueComponent * 255).rounded())
        )
    }

    private static func terminalColor(_ color: NSColor) -> SwiftTerm.Color {
        let rgb = color.usingColorSpace(.sRGB) ?? color
        return SwiftTerm.Color(
            red8: UInt16((rgb.redComponent * 255).rounded()),
            green8: UInt16((rgb.greenComponent * 255).rounded()),
            blue8: UInt16((rgb.blueComponent * 255).rounded())
        )
    }
}
