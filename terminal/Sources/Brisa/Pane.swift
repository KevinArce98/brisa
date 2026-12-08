import AppKit
import SwiftTerm

protocol PaneOwner: AnyObject {
    func paneTitleDidChange(_ pane: Pane)
    func paneDirectoryDidChange(_ pane: Pane)
    func paneProcessDidExit(_ pane: Pane)
    func paneDidRequestFocus(_ pane: Pane)
    func paneCommandDidStart(_ pane: Pane)
    func pane(_ pane: Pane, didFinishCommand command: String, exitStatus: Int, seconds: Int)
    func paneDidRingBell(_ pane: Pane)
    func paneProgressDidChange(_ pane: Pane)
    func pane(_ pane: Pane, didPostNotification title: String, body: String)
    func paneDidPaste(_ pane: Pane)
    func pane(_ pane: Pane, willShowContextMenu menu: NSMenu)
}

enum ShellKind {
    case zsh, bash, fish, other

    init(path: String) {
        switch (path as NSString).lastPathComponent {
        case "zsh": self = .zsh
        case "bash": self = .bash
        case "fish": self = .fish
        default: self = .other
        }
    }
}

struct PaneProgress: Equatable {
    let isError: Bool
    let isPaused: Bool
    let fraction: Double?
}

final class FailureGutterView: NSView {
    weak var terminal: BrisaTerminalView?
    var color = NSColor.systemRed
    var topInset: CGFloat = 0

    override var isFlipped: Bool { true }

    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func draw(_ dirtyRect: NSRect) {
        guard let terminal, let cell = terminal.cellSize else { return }
        color.setFill()
        for range in terminal.failedRowsInViewport() {
            NSRect(
                x: 0,
                y: topInset + CGFloat(range.lowerBound) * cell.height,
                width: bounds.width,
                height: CGFloat(range.count) * cell.height
            ).fill()
        }
    }
}

final class Pane: NSView, LocalProcessTerminalViewDelegate {
    let paneID = UUID().uuidString
    let terminal: BrisaTerminalView
    private let failureGutter = FailureGutterView()
    private var appliedFontFamily: String?
    private var appliedFontSize: CGFloat?
    private var lastColumnCount = 0
    private var findBarWasShown = false
    private var oscObservation: TerminalOscObservation?
    private var programTitle: String?
    private var pendingInitialCommand: String?
    private var progressTimer: Timer?
    private(set) var shellKind = ShellKind.zsh
    private(set) var fontSizeOverride: CGFloat?
    private(set) var progress: PaneProgress? {
        didSet {
            if progress != oldValue { owner?.paneProgressDidChange(self) }
        }
    }
    var isBroadcasting = false {
        didSet {
            updateBroadcastBorder()
            terminal.suppressesCompletionMenu = isBroadcasting
        }
    }
    var hasShellIntegration: Bool { shellKind != .other }

    var runningCommandDescription: String? {
        guard terminal.commandIsRunning else { return nil }
        return terminal.runningCommand.isEmpty ? localized("un comando", "a command") : terminal.runningCommand
    }
    weak var owner: PaneOwner?
    private(set) var currentDirectory: String?
    var title: String {
        if let programTitle, !programTitle.isEmpty, terminal.commandIsRunning || !hasShellIntegration {
            return programTitle
        }
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        guard let directory = currentDirectory, directory != home else { return "~" }
        return directory == "/" ? "/" : (directory as NSString).lastPathComponent
    }
    private var config: Config
    private var processIsRunning = false

    var isDimmed = false {
        didSet { terminal.alphaValue = isDimmed ? 0.55 : 1 }
    }

    init(
        directory: String?,
        config: Config,
        fontSize: CGFloat? = nil,
        scrollbackID: String? = nil,
        initialCommand: String? = nil
    ) {
        self.config = config
        currentDirectory = directory
        fontSizeOverride = fontSize
        pendingInitialCommand = initialCommand
        let frame = NSRect(x: 0, y: 0, width: 600, height: 400)
        terminal = BrisaTerminalView(frame: frame.insetBy(dx: config.padding, dy: config.padding))
        super.init(frame: frame)

        wantsLayer = true
        terminal.autoresizingMask = [.width, .height]
        addSubview(terminal)
        terminal.processDelegate = self
        terminal.registerForDraggedTypes([.fileURL])
        terminal.semanticPromptClickBehavior = .disabled
        terminal.captureTerminalReference()

        failureGutter.terminal = terminal
        failureGutter.autoresizingMask = [.height]
        addSubview(failureGutter)
        terminal.onViewportChange = { [weak self] in
            self?.failureGutter.needsDisplay = true
        }
        terminal.onCommandStarted = { [weak self] in
            guard let self else { return }
            self.programTitle = nil
            self.owner?.paneCommandDidStart(self)
            self.owner?.paneTitleDidChange(self)
        }
        terminal.onDidPaste = { [weak self] in
            guard let self else { return }
            self.owner?.paneDidPaste(self)
        }
        terminal.onContextMenuRequest = { [weak self] menu in
            guard let self else { return }
            self.owner?.pane(self, willShowContextMenu: menu)
        }
        terminal.onOpenLinkRequest = { link in
            guard let url = URL(string: link), let scheme = url.scheme?.lowercased(),
                  ["http", "https", "mailto", "ftp"].contains(scheme) else {
                NSSound.beep()
                return
            }
            NSWorkspace.shared.open(url)
        }
        terminal.onRunCommandRequest = { [weak self] command in
            self?.runCommand(command)
        }
        oscObservation = terminal.observeOscEvents(codes: [9, 777]) { [weak self] event in
            let text = String(decoding: event.payload.prefix(1024), as: UTF8.self)
            DispatchQueue.main.async {
                self?.handleProgramReport(code: event.code, text: text)
            }
        }

        terminal.onFocusRequest = { [weak self] in
            guard let self else { return }
            self.owner?.paneDidRequestFocus(self)
        }
        terminal.onCommandFinished = { [weak self] command, exitStatus, seconds in
            guard let self else { return }
            self.failureGutter.needsDisplay = true
            self.progress = nil
            self.announceCommandResult(exitStatus: exitStatus)
            self.owner?.pane(self, didFinishCommand: command, exitStatus: exitStatus, seconds: seconds)
        }
        terminal.onPrompt = { [weak self] in
            guard let self else { return }
            self.terminal.setCursorStyle(self.config.cursorStyle)
            if self.programTitle != nil {
                self.programTitle = nil
                self.owner?.paneTitleDidChange(self)
            }
            if let command = self.pendingInitialCommand {
                self.pendingInitialCommand = nil
                self.runCommand(command)
            }
        }
        terminal.onOpenPathRequest = { [weak self] token in
            self?.openPath(token)
        }

        apply(config)
        if let scrollbackID {
            restoreScrollback(id: scrollbackID)
        }
        startShell(in: directory)
        if !hasShellIntegration, let command = pendingInitialCommand {
            pendingInitialCommand = nil
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.6) { [weak self] in
                self?.runCommand(command)
            }
        }
    }

    private static func cleaned(_ text: String, limit: Int) -> String {
        let scalars = text.unicodeScalars.filter { scalar in
            scalar.value >= 0x20 && scalar.value != 0x7f && !(0x80...0x9f).contains(scalar.value)
                && !(0x202a...0x202e).contains(scalar.value) && !(0x2066...0x2069).contains(scalar.value)
        }
        return String(String(String.UnicodeScalarView(scalars)).prefix(limit))
    }

    private func handleProgramReport(code: Int, text: String) {
        if code == 777 {
            let parts = text.split(separator: ";", maxSplits: 2, omittingEmptySubsequences: false).map(String.init)
            guard parts.count == 3, parts[0] == "notify" else { return }
            postNotification(title: parts[1], body: parts[2])
            return
        }
        let parts = text.split(separator: ";", omittingEmptySubsequences: false).map(String.init)
        if parts.first == "4" {
            guard parts.count >= 2, let state = Int(parts[1]) else { return }
            let percent = parts.count >= 3 ? Int(parts[2]) : nil
            setProgress(state: state, percent: percent)
        } else if let first = parts.first, Int(first) == nil {
            postNotification(title: "", body: text)
        }
    }

    private func setProgress(state: Int, percent: Int?) {
        progressTimer?.invalidate()
        progressTimer = nil
        guard (1...4).contains(state) else {
            progress = nil
            return
        }
        let fraction = state == 3 ? nil : percent.map { Double(min(max($0, 0), 100)) / 100 }
        progress = PaneProgress(isError: state == 2, isPaused: state == 4, fraction: fraction)
        progressTimer = Timer.scheduledTimer(withTimeInterval: 15, repeats: false) { [weak self] _ in
            DispatchQueue.main.async { self?.progress = nil }
        }
    }

    private func postNotification(title: String, body: String) {
        let cleanBody = Pane.cleaned(body, limit: 240)
        guard !cleanBody.isEmpty else { return }
        owner?.pane(self, didPostNotification: Pane.cleaned(title, limit: 80), body: cleanBody)
    }

    private func announceCommandResult(exitStatus: Int) {
        guard NSWorkspace.shared.isVoiceOverEnabled else { return }
        let status = exitStatus == 0
            ? localized("Comando terminado", "Command finished")
            : localized("Comando falló, código \(exitStatus)", "Command failed, code \(exitStatus)")
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.2) { [weak self] in
            guard let self else { return }
            let lastLine = self.terminal.lastAccessibleLine.map { ". " + $0 } ?? ""
            self.terminal.announce(status + lastLine)
        }
    }

    private func updateBroadcastBorder() {
        layer?.borderWidth = isBroadcasting ? 2 : 0
        layer?.borderColor = (Config.hexColor(config.ansiHex.count > 3 ? config.ansiHex[3] : nil) ?? .systemYellow).cgColor
    }

    required init?(coder: NSCoder) { nil }

    func apply(_ newConfig: Config) {
        config = newConfig
        layer?.backgroundColor = config.isTranslucent ? NSColor.clear.cgColor : config.background.cgColor
        terminal.frame = bounds.insetBy(dx: config.padding, dy: config.padding)
        if appliedFontFamily != config.fontFamily || appliedFontSize != config.fontSize {
            appliedFontFamily = config.fontFamily
            appliedFontSize = config.fontSize
            terminal.font = fontSizeOverride.flatMap { NSFont(descriptor: config.font.fontDescriptor, size: $0) } ?? config.font
            terminal.clearFailureMarks()
        }
        if let side = config.optionMetaSide {
            terminal.optionAsMetaKey = true
            terminal.optionAsMetaSide = side
        } else {
            terminal.optionAsMetaKey = false
        }
        terminal.bellStyle = config.bellStyle
        terminal.copyOnSelect = config.copyOnSelect ? .clipboard : .off
        terminal.clipboardReadIsAllowed = config.clipboardRead
        if terminal.isUsingMetalRenderer != config.gpuRendering {
            try? terminal.setUseMetal(config.gpuRendering)
        }
        updateBroadcastBorder()
        terminal.nativeBackgroundColor = config.isTranslucent ? config.background.withAlphaComponent(0) : config.background
        terminal.nativeForegroundColor = config.foreground
        terminal.caretColor = config.cursor
        terminal.selectedTextBackgroundColor = config.selection
        terminal.changeScrollback(config.scrollback)
        terminal.clickMovesCursor = config.clickMovesCursor
        terminal.usesCompletionMenu = config.completionMenu
        terminal.confirmsRiskyPaste = config.confirmRiskyPaste
        failureGutter.frame = NSRect(x: max(config.padding - 5, 1), y: 0, width: 2, height: bounds.height)
        failureGutter.topInset = config.padding
        failureGutter.color = Config.hexColor(config.ansiHex.count > 1 ? config.ansiHex[1] : nil) ?? .systemRed
        failureGutter.needsDisplay = true
        terminal.setCursorStyle(config.cursorStyle)
        if config.ansiColors.count == 16 {
            terminal.installColors(config.ansiColors)
        }
    }

    private func startShell(in directory: String?) {
        let hostEnvironment = ProcessInfo.processInfo.environment
        var environment = Terminal.getEnvironmentVariables(termName: "xterm-256color")
        environment.append("TERM_PROGRAM=Brisa")
        environment.append("BRISA_LANGUAGE=\(config.language.resolved.rawValue)")
        for passthrough in ["SSH_AUTH_SOCK", "TMPDIR", "__CF_USER_TEXT_ENCODING"] {
            if let value = hostEnvironment[passthrough] {
                environment.append("\(passthrough)=\(value)")
            }
        }

        var shell = config.shell.isEmpty ? (hostEnvironment["SHELL"] ?? "/bin/zsh") : config.shell
        if !FileManager.default.isExecutableFile(atPath: shell) {
            shell = "/bin/zsh"
        }
        shellKind = ShellKind(path: shell)
        environment.append("SHELL=\(shell)")

        var arguments: [String] = []
        var executableName = "-" + (shell as NSString).lastPathComponent
        let resources = Bundle.main.resourcePath ?? ""
        if FileManager.default.fileExists(atPath: resources + "/bin/brisa") {
            environment.append("BRISA_BIN=\(resources)/bin")
        }

        switch shellKind {
        case .zsh:
            let integrationDirectory = resources + "/zsh"
            if FileManager.default.fileExists(atPath: integrationDirectory + "/.zshenv") {
                if let userZdotdir = hostEnvironment["ZDOTDIR"] {
                    environment.append("BRISA_USER_ZDOTDIR=\(userZdotdir)")
                }
                environment.append("BRISA_ZSH=\(integrationDirectory)")
                environment.append("ZDOTDIR=\(integrationDirectory)")
            }
        case .bash:
            let script = resources + "/shell/brisa.bash"
            if FileManager.default.fileExists(atPath: script) {
                arguments = ["--rcfile", script, "-i"]
                executableName = "bash"
            } else {
                shellKind = .other
            }
        case .fish:
            let script = resources + "/shell/brisa.fish"
            if FileManager.default.fileExists(atPath: script) {
                environment.append("BRISA_FISH=\(script)")
                arguments = ["--login", "--init-command", "source \"$BRISA_FISH\""]
                executableName = "fish"
            } else {
                shellKind = .other
            }
        case .other:
            break
        }
        terminal.supportsShellCursorMoves = shellKind == .zsh

        let home = FileManager.default.homeDirectoryForCurrentUser.path
        var startDirectory = directory ?? home
        var isDirectory: ObjCBool = false
        if !FileManager.default.fileExists(atPath: startDirectory, isDirectory: &isDirectory) || !isDirectory.boolValue {
            startDirectory = home
        }

        terminal.startProcess(
            executable: shell,
            args: arguments,
            environment: environment,
            execName: executableName,
            currentDirectory: startDirectory
        )
        processIsRunning = true
    }

    static let scrollbackDirectory = FileManager.default.homeDirectoryForCurrentUser
        .appendingPathComponent("Library/Application Support/Brisa/scrollback")
    private static let savedScrollbackLines = 3000

    private func restoreScrollback(id: String) {
        guard id.allSatisfy({ $0.isHexDigit || $0 == "-" }) else { return }
        let file = Pane.scrollbackDirectory.appendingPathComponent(id + ".txt")
        guard let text = try? String(contentsOf: file, encoding: .utf8), !text.isEmpty else { return }
        let safe = String(String.UnicodeScalarView(text.unicodeScalars.filter { scalar in
            scalar.value == 0x0a || (scalar.value >= 0x20 && scalar.value != 0x7f && !(0x80...0x9f).contains(scalar.value))
        }))
        let note = localized("sesión restaurada", "session restored")
        terminal.feed(text: safe.replacingOccurrences(of: "\n", with: "\r\n"))
        terminal.feed(text: "\r\n\u{1b}[2m── \(note) ──\u{1b}[0m\r\n")
    }

    func saveScrollback() {
        guard !terminal.fullScreenProgramIsRunning else { return }
        let text = String(decoding: terminal.getBufferAsData(), as: UTF8.self)
        var lines = text.split(separator: "\n", omittingEmptySubsequences: false)
        while let last = lines.last, last.allSatisfy({ $0 == " " || $0 == "\r" }) {
            lines.removeLast()
        }
        guard !lines.isEmpty else { return }
        if lines.count > Pane.savedScrollbackLines {
            lines.removeFirst(lines.count - Pane.savedScrollbackLines)
        }
        let directory = Pane.scrollbackDirectory
        try? FileManager.default.createDirectory(
            at: directory,
            withIntermediateDirectories: true,
            attributes: [.posixPermissions: 0o700]
        )
        let file = directory.appendingPathComponent(paneID + ".txt")
        FileManager.default.createFile(
            atPath: file.path,
            contents: Data(lines.joined(separator: "\n").utf8),
            attributes: [.posixPermissions: 0o600]
        )
    }

    func terminate() {
        guard processIsRunning else { return }
        processIsRunning = false
        terminal.terminate()
    }

    func changeFontSize(by delta: CGFloat) {
        let size = min(max(terminal.font.pointSize + delta, 6), 72)
        fontSizeOverride = size == config.fontSize ? nil : size
        terminal.font = NSFont(descriptor: terminal.font.fontDescriptor, size: size) ?? config.font
    }

    func resetFontSize() {
        fontSizeOverride = nil
        terminal.font = config.font
    }

    func clearScreenAndScrollback() {
        terminal.feed(text: "\u{1b}[H\u{1b}[2J\u{1b}[3J")
        terminal.send([0x0c])
        terminal.clearFailureMarks()
        terminal.forgetCommandRecords()
    }

    func find(_ action: NSFindPanelAction) {
        let item = NSMenuItem()
        item.tag = Int(action.rawValue)
        terminal.performFindPanelAction(item)
        findBarWasShown = true
    }

    private var findBarIsVisible: Bool {
        terminal.subviews.contains { $0.className.contains("FindBar") && !$0.isHidden }
    }

    func clearSearchHighlightIfFindClosed() {
        guard findBarWasShown, !findBarIsVisible else { return }
        findBarWasShown = false
        terminal.selectNone()
    }

    func jumpToPrompt(previous: Bool) {
        terminal.jumpToPrompt(previous: previous)
    }

    func copyLastCommandOutput() {
        if !terminal.copyLastCommandOutput() {
            NSSound.beep()
        }
    }

    func insertText(_ text: String) {
        let hasControlCharacters = text.unicodeScalars.contains { $0.value < 0x20 || $0.value == 0x7f }
        guard !hasControlCharacters else {
            NSSound.beep()
            return
        }
        terminal.send(Array(text.utf8))
    }

    func rerunLastCommand() {
        guard terminal.isAtPrompt else {
            NSSound.beep()
            return
        }
        if let command = terminal.lastCommand?.fullText {
            runCommand(command)
        } else if shellKind == .zsh || shellKind == .bash {
            runCommand(shellKind == .zsh ? "fc -e -" : "fc -s")
        } else {
            NSSound.beep()
        }
    }

    func copyLastCommand() {
        guard let command = terminal.lastCommand?.fullText else {
            NSSound.beep()
            return
        }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(command, forType: .string)
    }

    func selectLastCommandOutput() {
        if !terminal.selectSemanticCommandOutput() {
            NSSound.beep()
        }
    }

    func runCommand(_ command: String) {
        let hasControlCharacters = command.unicodeScalars.contains { $0.value < 0x20 || $0.value == 0x7f }
        guard terminal.isAtPrompt || !hasShellIntegration, !hasControlCharacters else {
            NSSound.beep()
            return
        }
        let lineClearing: [UInt8] = shellKind == .bash ? [0x01, 0x0b] : [0x15]
        terminal.send(lineClearing + Array(command.utf8) + [0x0d])
    }

    private func openPath(_ token: String) {
        var candidate = token.trimmingCharacters(in: CharacterSet(charactersIn: "()[]{},.:"))
        var line: Int?
        var column: Int?
        if let range = candidate.range(of: #":\d+(:\d+)?$"#, options: .regularExpression) {
            let numbers = candidate[range].split(separator: ":").compactMap { Int($0) }
            line = numbers.first
            column = numbers.count > 1 ? numbers[1] : nil
            candidate.removeSubrange(range)
        }
        guard !candidate.isEmpty else { return }

        let expanded = (candidate as NSString).expandingTildeInPath
        let base = currentDirectory ?? FileManager.default.homeDirectoryForCurrentUser.path
        let path = expanded.hasPrefix("/") ? expanded : (base as NSString).appendingPathComponent(expanded)
        let url = URL(fileURLWithPath: (path as NSString).standardizingPath).resolvingSymlinksInPath()
        var isDirectory: ObjCBool = false
        guard FileManager.default.fileExists(atPath: url.path, isDirectory: &isDirectory) else { return }

        if let line, !isDirectory.boolValue, EditorLauncher.open(url, line: line, column: column, editor: config.editor) {
            return
        }
        if Pane.isSafeToOpen(url, isDirectory: isDirectory.boolValue) {
            NSWorkspace.shared.open(url)
        } else {
            NSWorkspace.shared.activateFileViewerSelecting([url])
        }
    }

    private static let launchableExtensions: Set<String> = [
        "app", "command", "terminal", "tool", "workflow", "action", "pkg", "mpkg", "dmg", "scpt", "scptd",
        "applescript", "sh", "zsh", "bash", "fish", "py", "rb", "pl", "php", "js", "jar", "prefpane",
        "inetloc", "webloc", "url", "fileloc", "service", "qlgenerator", "saver", "osax", "bundle", "plugin",
        "kext", "dylib", "shortcut", "mobileconfig", "configprofile",
    ]

    private static func isSafeToOpen(_ url: URL, isDirectory: Bool) -> Bool {
        if launchableExtensions.contains(url.pathExtension.lowercased()) { return false }
        if isDirectory {
            return !NSWorkspace.shared.isFilePackage(atPath: url.path)
        }
        return !FileManager.default.isExecutableFile(atPath: url.path)
    }

    static func localHostNames() -> Set<String> {
        var buffer = [CChar](repeating: 0, count: 256)
        let kernelName = gethostname(&buffer, buffer.count) == 0 ? String(cString: buffer) : ""
        var names: Set<String> = ["localhost"]
        for name in [kernelName, ProcessInfo.processInfo.hostName] where !name.isEmpty {
            let lowercased = name.lowercased()
            names.insert(lowercased)
            names.insert(String(lowercased.prefix { $0 != "." }))
        }
        return names
    }

    static func filePath(fromDirectoryReport report: String) -> String? {
        guard report.hasPrefix("file://") else { return nil }
        let withoutScheme = report.dropFirst("file://".count)
        guard let pathStart = withoutScheme.firstIndex(of: "/") else { return nil }

        let host = withoutScheme[..<pathStart].lowercased()
        guard host.isEmpty || localHostNames().contains(host) else { return nil }

        let path = String(withoutScheme[pathStart...])
        let decoded = path.removingPercentEncoding ?? path
        guard !decoded.unicodeScalars.contains(where: { $0.value < 0x20 || $0.value == 0x7f }) else { return nil }
        var isDirectory: ObjCBool = false
        guard FileManager.default.fileExists(atPath: decoded, isDirectory: &isDirectory), isDirectory.boolValue else {
            return nil
        }
        return decoded
    }

    func sizeChanged(source: LocalProcessTerminalView, newCols: Int, newRows: Int) {
        DispatchQueue.main.async { [weak self] in
            guard let self, self.lastColumnCount != newCols else { return }
            self.lastColumnCount = newCols
            self.terminal.clearFailureMarks()
        }
    }

    func setTerminalTitle(source: LocalProcessTerminalView, title: String) {
        let cleaned = Pane.cleaned(title, limit: 80)
        guard cleaned != programTitle else { return }
        programTitle = cleaned
        owner?.paneTitleDidChange(self)
    }

    func bellRang(source: LocalProcessTerminalView, style: BellStyle) {
        if style.playsSound {
            terminal.playDefaultBell()
        }
        owner?.paneDidRingBell(self)
    }

    func hostCurrentDirectoryUpdate(source: TerminalView, directory: String?) {
        guard let directory, let path = Pane.filePath(fromDirectoryReport: directory) else { return }
        DispatchQueue.main.async { [weak self] in
            guard let self, self.currentDirectory != path else { return }
            self.currentDirectory = path
            self.owner?.paneTitleDidChange(self)
            self.owner?.paneDirectoryDidChange(self)
        }
    }

    func processTerminated(source: TerminalView, exitCode: Int32?) {
        DispatchQueue.main.async { [weak self] in
            guard let self, self.processIsRunning else { return }
            self.processIsRunning = false
            self.owner?.paneProcessDidExit(self)
        }
    }
}
