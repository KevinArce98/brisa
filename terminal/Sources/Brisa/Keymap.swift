import AppKit

enum KeyAction {
    case send([UInt8])
    case sendToShell([UInt8])
    case app(String)
    case snippet(String)

    static let appActionNames: Set<String> = [
        "copy", "paste", "select_all", "clear", "find", "find_next", "find_previous",
        "new_tab", "new_window", "close_pane", "split_right", "split_down",
        "focus_next_pane", "focus_previous_pane", "next_tab", "previous_tab",
        "tab_1", "tab_2", "tab_3", "tab_4", "tab_5", "tab_6", "tab_7", "tab_8", "tab_9",
        "font_bigger", "font_smaller", "font_reset", "open_config", "reload_config",
        "toggle_fullscreen", "previous_prompt", "next_prompt", "copy_last_output",
        "command_palette", "rename_tab", "zoom_pane", "toggle_quick_terminal", "close_tab",
        "resize_pane_left", "resize_pane_right", "resize_pane_up", "resize_pane_down",
        "focus_pane_left", "focus_pane_right", "focus_pane_up", "focus_pane_down",
        "toggle_broadcast", "toggle_secure_input", "rerun_last_command", "copy_last_command",
        "select_last_output", "import_theme", "check_for_updates", "new_ssh_tab",
    ]

    var name: String? {
        if case .app(let name) = self { return name }
        return nil
    }

    init?(parsing text: String) {
        if text.hasPrefix("send:") {
            self = .send(KeyAction.bytes(fromEscaped: String(text.dropFirst(5))))
        } else if text.hasPrefix("shell:") {
            self = .sendToShell(KeyAction.bytes(fromEscaped: String(text.dropFirst(6))))
        } else if text.hasPrefix("snippet:"), text.count > 8 {
            self = .snippet(String(text.dropFirst(8)))
        } else if KeyAction.appActionNames.contains(text) {
            self = .app(text)
        } else {
            return nil
        }
    }

    private static func bytes(fromEscaped text: String) -> [UInt8] {
        var result: [UInt8] = []
        var characters = Array(text)[...]
        while let character = characters.popFirst() {
            guard character == "\\", let escaped = characters.popFirst() else {
                result.append(contentsOf: Array(String(character).utf8))
                continue
            }
            switch escaped {
            case "e": result.append(0x1b)
            case "n": result.append(0x0a)
            case "r": result.append(0x0d)
            case "t": result.append(0x09)
            case "\\": result.append(0x5c)
            case "x":
                let digits = String(characters.prefix(2))
                if digits.count == 2, let value = UInt8(digits, radix: 16) {
                    result.append(value)
                    characters = characters.dropFirst(2)
                }
            default:
                result.append(contentsOf: Array(String(escaped).utf8))
            }
        }
        return result
    }
}

enum Chord {
    private static let specialKeys: [UInt16: String] = [
        123: "left", 124: "right", 125: "down", 126: "up",
        51: "backspace", 117: "delete", 36: "return", 48: "tab", 53: "escape", 49: "space",
    ]

    private static let modifierAliases: [String: String] = [
        "cmd": "cmd", "command": "cmd",
        "opt": "opt", "option": "opt", "alt": "opt",
        "ctrl": "ctrl", "control": "ctrl",
        "shift": "shift",
    ]

    private static let modifierOrder = ["ctrl", "opt", "shift", "cmd"]

    static func normalize(_ chord: String) -> String {
        var text = chord.lowercased().replacingOccurrences(of: " ", with: "")
        var key = ""
        if text.hasSuffix("++") {
            key = "+"
            text.removeLast(2)
        } else if text == "+" {
            return "+"
        }
        var parts = text.split(separator: "+").map(String.init)
        if key.isEmpty, let last = parts.popLast() {
            key = last
        }
        let modifiers = Set(parts.compactMap { modifierAliases[$0] })
        return compose(modifiers: modifiers, key: key)
    }

    static func validated(_ chord: String) -> String? {
        var text = chord.lowercased().replacingOccurrences(of: " ", with: "")
        if text.hasSuffix("++") {
            text.removeLast(2)
            text += "+plus"
        } else if text == "+" {
            return "+"
        }
        var parts = text.split(separator: "+", omittingEmptySubsequences: false).map(String.init)
        guard let key = parts.popLast(), !key.isEmpty,
              parts.allSatisfy({ modifierAliases[$0] != nil }) else { return nil }
        return normalize(chord)
    }

    static func from(_ event: NSEvent) -> String? {
        var modifiers: Set<String> = []
        let flags = event.modifierFlags
        if flags.contains(.control) { modifiers.insert("ctrl") }
        if flags.contains(.option) { modifiers.insert("opt") }
        if flags.contains(.shift) { modifiers.insert("shift") }
        if flags.contains(.command) { modifiers.insert("cmd") }

        let key: String
        if let special = specialKeys[event.keyCode] {
            key = special
        } else if let base = event.characters(byApplyingModifiers: [])?.lowercased(), !base.isEmpty {
            key = base
        } else {
            return nil
        }
        return compose(modifiers: modifiers, key: key)
    }

    private static func compose(modifiers: Set<String>, key: String) -> String {
        (modifierOrder.filter(modifiers.contains) + [key]).joined(separator: "+")
    }

    static func menuEquivalent(for chord: String) -> (key: String, modifiers: NSEvent.ModifierFlags)? {
        var parts = chord.hasSuffix("++")
            ? chord.dropLast(2).split(separator: "+").map(String.init) + ["+"]
            : chord.split(separator: "+").map(String.init)
        guard let key = parts.popLast() else { return nil }

        var flags: NSEvent.ModifierFlags = []
        for part in parts {
            switch part {
            case "cmd": flags.insert(.command)
            case "opt": flags.insert(.option)
            case "ctrl": flags.insert(.control)
            case "shift": flags.insert(.shift)
            default: break
            }
        }

        let functionKeys: [String: Int] = [
            "left": NSLeftArrowFunctionKey, "right": NSRightArrowFunctionKey,
            "up": NSUpArrowFunctionKey, "down": NSDownArrowFunctionKey,
        ]
        if let code = functionKeys[key], let scalar = UnicodeScalar(code) {
            return (String(Character(scalar)), flags)
        }
        switch key {
        case "backspace": return ("\u{8}", flags)
        case "delete": return ("\u{7f}", flags)
        case "return": return ("\r", flags)
        case "tab": return ("\t", flags)
        case "escape": return ("\u{1b}", flags)
        case "space": return (" ", flags)
        default: return (key, flags)
        }
    }

    static let shellCopySequence: [UInt8] = [0x1b] + Array("[33~".utf8)
}
