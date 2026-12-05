import AppKit

enum ThemeImporter {
    static func loadUserThemes() -> [Config.Theme] {
        let files = (try? FileManager.default.contentsOfDirectory(
            at: Config.themesDirectory,
            includingPropertiesForKeys: nil
        )) ?? []
        return files
            .filter { $0.pathExtension.lowercased() == "json" }
            .sorted { $0.lastPathComponent < $1.lastPathComponent }
            .compactMap { file in
                guard let data = try? Data(contentsOf: file),
                      let fields = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return nil }
                return theme(fromBrisaFields: fields, fallbackName: file.deletingPathExtension().lastPathComponent)
            }
    }

    static func importTheme(from url: URL) -> Config.Theme? {
        guard let data = try? Data(contentsOf: url), data.count < 2_000_000 else { return nil }
        let name = url.deletingPathExtension().lastPathComponent
        let parsed = parse(data, name: name, fileExtension: url.pathExtension.lowercased())
        guard let theme = parsed, !Config.themes.contains(where: { $0.name == theme.name }) else { return nil }
        save(theme)
        Config.reloadUserThemes()
        return theme
    }

    static func parse(_ data: Data, name: String, fileExtension: String) -> Config.Theme? {
        if fileExtension == "itermcolors" {
            return theme(fromITermColors: data, name: name)
        }
        if fileExtension == "json", let fields = try? JSONSerialization.jsonObject(with: data) as? [String: Any] {
            return theme(fromBrisaFields: fields, fallbackName: name)
        }
        guard let text = String(data: data, encoding: .utf8) else { return nil }
        if fileExtension == "yaml" || fileExtension == "yml" {
            return theme(fromBase16: text, name: name)
        }
        return theme(fromGhostty: text, name: name)
            ?? theme(fromBase16: text, name: name)
            ?? theme(fromITermColors: data, name: name)
    }

    private static func save(_ theme: Config.Theme) {
        let fields: [String: Any] = [
            "name": theme.name,
            "background": theme.background,
            "foreground": theme.foreground,
            "cursor": theme.cursor,
            "selection": theme.selection,
            "ansi": theme.ansi,
        ]
        guard let data = try? JSONSerialization.data(withJSONObject: fields, options: [.prettyPrinted, .sortedKeys]) else { return }
        try? FileManager.default.createDirectory(at: Config.themesDirectory, withIntermediateDirectories: true)
        let safeName = theme.name.replacingOccurrences(of: "/", with: "-").replacingOccurrences(of: ":", with: "-")
        try? data.write(to: Config.themesDirectory.appendingPathComponent(safeName + ".json"), options: .atomic)
    }

    private static func normalizedHex(_ value: Any?) -> String? {
        guard let text = value as? String else { return nil }
        let trimmed = text.trimmingCharacters(in: CharacterSet(charactersIn: " \t\"'"))
        return Config.hexColor(trimmed).map(Config.hexString)
    }

    private static func theme(fromBrisaFields fields: [String: Any], fallbackName: String) -> Config.Theme? {
        guard let background = normalizedHex(fields["background"]),
              let foreground = normalizedHex(fields["foreground"]),
              let ansi = (fields["ansi"] as? [Any])?.compactMap(normalizedHex), ansi.count == 16 else { return nil }
        return Config.Theme(
            name: (fields["name"] as? String).flatMap { $0.isEmpty ? nil : $0 } ?? fallbackName,
            background: background,
            foreground: foreground,
            cursor: normalizedHex(fields["cursor"]) ?? foreground,
            selection: normalizedHex(fields["selection"]) ?? ansi[8],
            ansi: ansi
        )
    }

    private static func theme(fromITermColors data: Data, name: String) -> Config.Theme? {
        guard let root = try? PropertyListSerialization.propertyList(from: data, format: nil) as? [String: Any] else { return nil }
        func hex(_ key: String) -> String? {
            guard let entry = root[key] as? [String: Any],
                  let red = entry["Red Component"] as? Double,
                  let green = entry["Green Component"] as? Double,
                  let blue = entry["Blue Component"] as? Double else { return nil }
            return Config.hexString(NSColor(srgbRed: red, green: green, blue: blue, alpha: 1))
        }
        let ansi = (0..<16).compactMap { hex("Ansi \($0) Color") }
        guard ansi.count == 16, let background = hex("Background Color"), let foreground = hex("Foreground Color") else { return nil }
        return Config.Theme(
            name: name,
            background: background,
            foreground: foreground,
            cursor: hex("Cursor Color") ?? foreground,
            selection: hex("Selection Color") ?? ansi[8],
            ansi: ansi
        )
    }

    private static func theme(fromGhostty text: String, name: String) -> Config.Theme? {
        var values: [String: String] = [:]
        var palette: [Int: String] = [:]
        for line in text.split(whereSeparator: \.isNewline) {
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            guard !trimmed.hasPrefix("#"), let separator = trimmed.firstIndex(of: "=") else { continue }
            let key = trimmed[..<separator].trimmingCharacters(in: .whitespaces)
            let value = trimmed[trimmed.index(after: separator)...].trimmingCharacters(in: .whitespaces)
            if key == "palette" {
                let parts = value.split(separator: "=", maxSplits: 1).map { $0.trimmingCharacters(in: .whitespaces) }
                if parts.count == 2, let index = Int(parts[0]), let hex = normalizedHex(parts[1]) {
                    palette[index] = hex
                }
            } else {
                values[key] = value
            }
        }
        let ansi = (0..<16).compactMap { palette[$0] }
        guard ansi.count == 16, let background = normalizedHex(values["background"]),
              let foreground = normalizedHex(values["foreground"]) else { return nil }
        return Config.Theme(
            name: name,
            background: background,
            foreground: foreground,
            cursor: normalizedHex(values["cursor-color"]) ?? foreground,
            selection: normalizedHex(values["selection-background"]) ?? ansi[8],
            ansi: ansi
        )
    }

    private static func theme(fromBase16 text: String, name: String) -> Config.Theme? {
        var values: [String: String] = [:]
        var scheme: String?
        for line in text.split(whereSeparator: \.isNewline) {
            let raw = String(line)
            guard let separator = raw.firstIndex(of: ":") else { continue }
            let key = raw[..<separator].trimmingCharacters(in: .whitespaces)
            var value = raw[raw.index(after: separator)...].trimmingCharacters(in: .whitespaces)
            if key == "scheme" || key == "name" {
                scheme = value.trimmingCharacters(in: CharacterSet(charactersIn: "\"' "))
                continue
            }
            guard key.lowercased().hasPrefix("base0") else { continue }
            if let quoteEnd = value.dropFirst().firstIndex(where: { $0 == "\"" || $0 == "'" }) {
                value = String(value[...quoteEnd])
            } else if let space = value.firstIndex(of: " ") {
                value = String(value[..<space])
            }
            if let hex = normalizedHex(value) {
                values[key.lowercased()] = hex
            }
        }
        let keys = (0..<16).map { "base0" + String($0, radix: 16) }
        let base = keys.compactMap { values[$0] }
        guard base.count == 16 else { return nil }
        let ansi = [
            base[0], base[8], base[11], base[10], base[13], base[14], base[12], base[5],
            base[3], base[8], base[11], base[10], base[13], base[14], base[12], base[7],
        ]
        return Config.Theme(
            name: scheme.flatMap { $0.isEmpty ? nil : $0 } ?? name,
            background: base[0],
            foreground: base[5],
            cursor: base[5],
            selection: base[2],
            ansi: ansi
        )
    }
}
