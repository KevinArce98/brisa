import AppKit

enum EditorLauncher {
    private static let bundleIdentifiers: [(name: String, identifier: String)] = [
        ("code", "com.microsoft.VSCode"),
        ("cursor", "com.todesktop.230313mzl4w4u92"),
        ("zed", "dev.zed.Zed"),
        ("subl", "com.sublimetext.4"),
        ("xcode", "com.apple.dt.Xcode"),
    ]

    private static func isInstalled(_ name: String) -> Bool {
        guard let identifier = bundleIdentifiers.first(where: { $0.name == name })?.identifier else { return false }
        return NSWorkspace.shared.urlForApplication(withBundleIdentifier: identifier) != nil
    }

    static func resolvedEditor(_ setting: String) -> String? {
        if setting == "auto" {
            return bundleIdentifiers.map(\.name).first(where: isInstalled)
        }
        return isInstalled(setting) ? setting : nil
    }

    static func open(_ file: URL, line: Int, column: Int?, editor setting: String) -> Bool {
        guard let editor = resolvedEditor(setting) else { return false }
        let encodedPath = file.path.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed) ?? file.path
        let position = ":\(line)" + (column.map { ":\($0)" } ?? "")

        switch editor {
        case "code", "cursor", "zed":
            let scheme = editor == "code" ? "vscode" : editor
            guard let url = URL(string: "\(scheme)://file\(encodedPath)\(position)") else { return false }
            return NSWorkspace.shared.open(url)
        case "subl":
            var components = URLComponents()
            components.scheme = "subl"
            components.host = "open"
            components.queryItems = [
                URLQueryItem(name: "url", value: "file://" + encodedPath),
                URLQueryItem(name: "line", value: String(line)),
                URLQueryItem(name: "column", value: String(column ?? 1)),
            ]
            guard let url = components.url else { return false }
            return NSWorkspace.shared.open(url)
        case "xcode":
            let process = Process()
            process.executableURL = URL(fileURLWithPath: "/usr/bin/xed")
            process.arguments = ["--line", String(line), file.path]
            return (try? process.run()) != nil
        default:
            return false
        }
    }
}
