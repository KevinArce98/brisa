import AppKit
import Carbon.HIToolbox

enum SecureInput {
    private(set) static var isEnabled = false

    static func set(_ enabled: Bool) {
        guard enabled != isEnabled else { return }
        if enabled {
            EnableSecureEventInput()
        } else {
            DisableSecureEventInput()
        }
        isEnabled = enabled
    }
}

final class DockProgressView: NSView {
    var fraction: Double?
    var isError = false

    override func draw(_ dirtyRect: NSRect) {
        NSApp.applicationIconImage.draw(in: bounds)
        let track = NSRect(x: bounds.width * 0.12, y: bounds.height * 0.1, width: bounds.width * 0.76, height: bounds.height * 0.09)
        let radius = track.height / 2
        NSColor.black.withAlphaComponent(0.55).setFill()
        NSBezierPath(roundedRect: track, xRadius: radius, yRadius: radius).fill()
        var filled = track.insetBy(dx: 1.5, dy: 1.5)
        filled.size.width *= CGFloat(fraction ?? 1)
        (isError ? NSColor.systemRed : (fraction == nil ? NSColor.systemGray : NSColor.white)).setFill()
        NSBezierPath(roundedRect: filled, xRadius: filled.height / 2, yRadius: filled.height / 2).fill()
    }
}

enum DockProgress {
    private static let view = DockProgressView(frame: NSRect(x: 0, y: 0, width: 128, height: 128))

    static func show(_ progress: PaneProgress?) {
        let tile = NSApp.dockTile
        guard let progress else {
            if tile.contentView != nil {
                tile.contentView = nil
                tile.display()
            }
            return
        }
        view.fraction = progress.fraction
        view.isError = progress.isError
        tile.contentView = view
        tile.display()
    }
}

final class ConfigWatcher {
    private var directorySource: DispatchSourceFileSystemObject?
    private var fileSource: DispatchSourceFileSystemObject?
    private var reloadIsScheduled = false
    var lastKnownContents: Data?
    var onChange: (() -> Void)?

    private func makeSource(path: String, events: DispatchSource.FileSystemEvent) -> DispatchSourceFileSystemObject? {
        let descriptor = open(path, O_EVTONLY)
        guard descriptor >= 0 else { return nil }
        let source = DispatchSource.makeFileSystemObjectSource(fileDescriptor: descriptor, eventMask: events, queue: .main)
        source.setCancelHandler {
            close(descriptor)
        }
        return source
    }

    func start() {
        let directory = Config.fileURL.deletingLastPathComponent()
        try? FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        directorySource = makeSource(path: directory.path, events: [.write, .rename])
        directorySource?.setEventHandler { [weak self] in
            self?.watchFile()
            self?.scheduleCheck()
        }
        directorySource?.resume()
        watchFile()
        remember()
    }

    private func watchFile() {
        fileSource?.cancel()
        fileSource = makeSource(path: Config.fileURL.path, events: [.write, .extend, .delete, .rename])
        fileSource?.setEventHandler { [weak self] in
            self?.scheduleCheck()
        }
        fileSource?.resume()
    }

    func remember() {
        lastKnownContents = try? Data(contentsOf: Config.fileURL)
    }

    private func scheduleCheck() {
        guard !reloadIsScheduled else { return }
        reloadIsScheduled = true
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.3) { [weak self] in
            guard let self else { return }
            self.reloadIsScheduled = false
            let contents = try? Data(contentsOf: Config.fileURL)
            guard let contents, contents != self.lastKnownContents else { return }
            self.lastKnownContents = contents
            self.onChange?()
        }
    }
}

enum SSHHosts {
    static func isValidHost(_ host: String) -> Bool {
        let allowed = CharacterSet(charactersIn: "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789._-")
        return !host.isEmpty && host.count <= 253 && !host.hasPrefix("-")
            && host.unicodeScalars.allSatisfy(allowed.contains)
    }

    static func configured() -> [String] {
        let directory = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".ssh")
        var hosts: [String] = []
        var visited = Set<String>()

        func read(_ file: URL, depth: Int) {
            guard depth < 4, visited.insert(file.path).inserted,
                  let text = try? String(contentsOf: file, encoding: .utf8) else { return }
            for line in text.split(whereSeparator: \.isNewline) {
                let words = line.split(whereSeparator: { $0 == " " || $0 == "\t" || $0 == "=" }).map(String.init)
                guard let keyword = words.first?.lowercased() else { continue }
                if keyword == "host" {
                    hosts.append(contentsOf: words.dropFirst().filter(isValidHost))
                } else if keyword == "include" {
                    for pattern in words.dropFirst() {
                        included(pattern, relativeTo: directory).forEach { read($0, depth: depth + 1) }
                    }
                }
            }
        }

        read(directory.appendingPathComponent("config"), depth: 0)
        var seen = Set<String>()
        return hosts.filter { seen.insert($0).inserted }
    }

    private static func included(_ pattern: String, relativeTo directory: URL) -> [URL] {
        let expanded = (pattern as NSString).expandingTildeInPath
        let path = expanded.hasPrefix("/") ? expanded : directory.appendingPathComponent(expanded).path
        guard path.contains("*") || path.contains("?") else { return [URL(fileURLWithPath: path)] }
        var result = glob_t()
        defer { globfree(&result) }
        guard glob(path, 0, nil, &result) == 0 else { return [] }
        return (0..<Int(result.gl_pathc)).compactMap { index in
            result.gl_pathv[index].map { URL(fileURLWithPath: String(cString: $0)) }
        }
    }
}

enum ShellHistory {
    private static let tailBytes: UInt64 = 300_000
    private static let entryLimit = 300

    static func recent() -> [String] {
        let home = FileManager.default.homeDirectoryForCurrentUser
        let environment = ProcessInfo.processInfo.environment
        let zshDirectory = environment["ZDOTDIR"].map { URL(fileURLWithPath: $0) } ?? home
        let candidates = [
            zshDirectory.appendingPathComponent(".zsh_history"),
            home.appendingPathComponent(".bash_history"),
        ]
        guard let file = candidates.first(where: { FileManager.default.isReadableFile(atPath: $0.path) }),
              let handle = try? FileHandle(forReadingFrom: file) else { return [] }
        defer { try? handle.close() }
        let size = (try? handle.seekToEnd()) ?? 0
        try? handle.seek(toOffset: size > tailBytes ? size - tailBytes : 0)
        guard let data = try? handle.readToEnd() else { return [] }

        let text = String(decoding: unmetafied(data), as: UTF8.self)
        var commands: [String] = []
        var seen = Set<String>()
        for line in text.split(separator: "\n").reversed() {
            var command = String(line)
            if command.hasPrefix(": "), let separator = command.firstIndex(of: ";") {
                command = String(command[command.index(after: separator)...])
            }
            command = command.trimmingCharacters(in: .whitespaces)
            let isUsable = !command.isEmpty && command.count <= 400 && !command.hasSuffix("\\")
                && !command.unicodeScalars.contains { $0.value < 0x20 || $0.value == 0x7f || $0.value == 0xfffd }
            guard isUsable, seen.insert(command).inserted else { continue }
            commands.append(command)
            if commands.count == entryLimit { break }
        }
        return commands
    }

    private static func unmetafied(_ data: Data) -> Data {
        var result = Data(capacity: data.count)
        var flipsNext = false
        for byte in data {
            if flipsNext {
                result.append(byte ^ 32)
                flipsNext = false
            } else if byte == 0x83 {
                flipsNext = true
            } else {
                result.append(byte)
            }
        }
        return result
    }
}

final class UpdateChecker {
    private static let releaseURL = URL(string: "https://api.github.com/repos/KevinArce98/brisa/releases/latest")
    private static let lastCheckKey = "lastUpdateCheck"
    private static let skippedVersionKey = "skippedUpdateVersion"
    private var isChecking = false

    static var currentVersion: String? {
        Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String
    }

    static func isNewer(_ candidate: String, than current: String) -> Bool {
        func numbers(_ version: String) -> [Int] {
            version.split(separator: ".").map { Int($0.prefix { $0.isNumber }) ?? 0 }
        }
        let left = numbers(candidate)
        let right = numbers(current)
        for index in 0..<max(left.count, right.count) {
            let a = index < left.count ? left[index] : 0
            let b = index < right.count ? right[index] : 0
            if a != b { return a > b }
        }
        return false
    }

    func checkAutomatically() {
        let lastCheck = UserDefaults.standard.double(forKey: UpdateChecker.lastCheckKey)
        guard Date().timeIntervalSince1970 - lastCheck > 86_400 else { return }
        check(reportsWhenCurrent: false)
    }

    func check(reportsWhenCurrent: Bool) {
        guard !isChecking, let url = UpdateChecker.releaseURL, let current = UpdateChecker.currentVersion else {
            if reportsWhenCurrent {
                UpdateChecker.report(localized("Esta compilación no tiene versión.", "This build has no version."))
            }
            return
        }
        isChecking = true
        var request = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 15)
        request.setValue("application/vnd.github+json", forHTTPHeaderField: "Accept")
        request.setValue("Brisa", forHTTPHeaderField: "User-Agent")
        URLSession(configuration: .ephemeral).dataTask(with: request) { [weak self] data, _, _ in
            let fields = data.flatMap { try? JSONSerialization.jsonObject(with: $0) as? [String: Any] }
            let tag = (fields?["tag_name"] as? String).map { $0.hasPrefix("v") ? String($0.dropFirst()) : $0 }
            let page = (fields?["html_url"] as? String).flatMap(URL.init(string:))
            DispatchQueue.main.async {
                self?.isChecking = false
                guard let tag, tag.count <= 20, tag.allSatisfy({ $0.isNumber || $0 == "." }) else {
                    if reportsWhenCurrent {
                        UpdateChecker.report(localized("No se pudo consultar la última versión.", "Could not check the latest version."))
                    }
                    return
                }
                UserDefaults.standard.set(Date().timeIntervalSince1970, forKey: UpdateChecker.lastCheckKey)
                guard UpdateChecker.isNewer(tag, than: current) else {
                    if reportsWhenCurrent {
                        UpdateChecker.report(localized("Brisa \(current) es la última versión.", "Brisa \(current) is the latest version."))
                    }
                    return
                }
                let skipped = UserDefaults.standard.string(forKey: UpdateChecker.skippedVersionKey)
                guard reportsWhenCurrent || skipped != tag else { return }
                UpdateChecker.offer(version: tag, current: current, page: page)
            }
        }.resume()
    }

    private static func report(_ message: String) {
        let alert = NSAlert()
        alert.messageText = localized("Actualizaciones", "Updates")
        alert.informativeText = message
        alert.runModal()
    }

    private static func offer(version: String, current: String, page: URL?) {
        let alert = NSAlert()
        alert.messageText = localized("Brisa \(version) está disponible", "Brisa \(version) is available")
        alert.informativeText = localized("Tienes la versión \(current).", "You have version \(current).")
        alert.addButton(withTitle: localized("Ver descarga", "View Download"))
        alert.addButton(withTitle: localized("Más tarde", "Later"))
        alert.addButton(withTitle: localized("Omitir esta versión", "Skip This Version"))
        switch alert.runModal() {
        case .alertFirstButtonReturn:
            let fallback = URL(string: "https://github.com/KevinArce98/brisa/releases/latest")
            let trusted = page.flatMap { $0.scheme == "https" && $0.host == "github.com" ? $0 : nil }
            if let destination = trusted ?? fallback {
                NSWorkspace.shared.open(destination)
            }
        case .alertThirdButtonReturn:
            UserDefaults.standard.set(version, forKey: skippedVersionKey)
        default:
            break
        }
    }
}
