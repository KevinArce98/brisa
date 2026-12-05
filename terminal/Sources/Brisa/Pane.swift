import AppKit
import SwiftTerm

protocol PaneOwner: AnyObject {
    func paneTitleDidChange(_ pane: Pane)
    func paneDirectoryDidChange(_ pane: Pane)
    func paneProcessDidExit(_ pane: Pane)
    func paneDidRequestFocus(_ pane: Pane)
    func paneCommandDidStart(_ pane: Pane)
    func pane(_ pane: Pane, didFinishCommand command: String, exitStatus: Int, seconds: Int)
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

    var runningCommandDescription: String? {
        guard terminal.commandIsRunning else { return nil }
        return terminal.runningCommand.isEmpty ? localized("un comando", "a command") : terminal.runningCommand
    }
    weak var owner: PaneOwner?
    private(set) var currentDirectory: String?
    var title: String {
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        guard let directory = currentDirectory, directory != home else { return "~" }
        return directory == "/" ? "/" : (directory as NSString).lastPathComponent
    }
    private var config: Config
    private var processIsRunning = false

    var isDimmed = false {
        didSet { terminal.alphaValue = isDimmed ? 0.55 : 1 }
    }

    init(directory: String?, config: Config) {
        self.config = config
        currentDirectory = directory
        let frame = NSRect(x: 0, y: 0, width: 600, height: 400)
        terminal = BrisaTerminalView(frame: frame.insetBy(dx: config.padding, dy: config.padding))
        super.init(frame: frame)

        wantsLayer = true
        terminal.autoresizingMask = [.width, .height]
        addSubview(terminal)
        terminal.processDelegate = self
        terminal.optionAsMetaKey = false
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
            self.owner?.paneCommandDidStart(self)
        }

        terminal.onFocusRequest = { [weak self] in
            guard let self else { return }
            self.owner?.paneDidRequestFocus(self)
        }
        terminal.onCommandFinished = { [weak self] command, exitStatus, seconds in
            guard let self else { return }
            self.failureGutter.needsDisplay = true
            self.owner?.pane(self, didFinishCommand: command, exitStatus: exitStatus, seconds: seconds)
        }
        terminal.onPrompt = { [weak self] in
            guard let self else { return }
            self.terminal.setCursorStyle(self.config.cursorStyle)
        }
        terminal.onOpenPathRequest = { [weak self] token in
            self?.openPath(token)
        }

        apply(config)
        startShell(in: directory)
    }

    required init?(coder: NSCoder) { nil }

    func apply(_ newConfig: Config) {
        config = newConfig
        layer?.backgroundColor = config.isTranslucent ? NSColor.clear.cgColor : config.background.cgColor
        terminal.frame = bounds.insetBy(dx: config.padding, dy: config.padding)
        if appliedFontFamily != config.fontFamily || appliedFontSize != config.fontSize {
            appliedFontFamily = config.fontFamily
            appliedFontSize = config.fontSize
            terminal.font = config.font
            terminal.clearFailureMarks()
        }
        terminal.nativeBackgroundColor = config.isTranslucent ? config.background.withAlphaComponent(0) : config.background
        terminal.nativeForegroundColor = config.foreground
        terminal.caretColor = config.cursor
        terminal.selectedTextBackgroundColor = config.selection
        terminal.changeScrollback(config.scrollback)
        terminal.clickMovesCursor = config.clickMovesCursor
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
        for passthrough in ["SSH_AUTH_SOCK", "TMPDIR", "__CF_USER_TEXT_ENCODING"] {
            if let value = hostEnvironment[passthrough] {
                environment.append("\(passthrough)=\(value)")
            }
        }

        let userShell = hostEnvironment["SHELL"] ?? "/bin/zsh"
        let shell = userShell.hasSuffix("/zsh") ? userShell : "/bin/zsh"
        environment.append("SHELL=\(shell)")

        if let resources = Bundle.main.resourcePath {
            let integrationDirectory = resources + "/zsh"
            if FileManager.default.fileExists(atPath: integrationDirectory + "/.zshenv") {
                if let userZdotdir = hostEnvironment["ZDOTDIR"] {
                    environment.append("BRISA_USER_ZDOTDIR=\(userZdotdir)")
                }
                environment.append("BRISA_ZSH=\(integrationDirectory)")
                environment.append("ZDOTDIR=\(integrationDirectory)")
            }
        }

        let home = FileManager.default.homeDirectoryForCurrentUser.path
        var startDirectory = directory ?? home
        var isDirectory: ObjCBool = false
        if !FileManager.default.fileExists(atPath: startDirectory, isDirectory: &isDirectory) || !isDirectory.boolValue {
            startDirectory = home
        }

        terminal.startProcess(
            executable: shell,
            args: [],
            environment: environment,
            execName: "-zsh",
            currentDirectory: startDirectory
        )
        processIsRunning = true
    }

    func terminate() {
        guard processIsRunning else { return }
        processIsRunning = false
        terminal.terminate()
    }

    func changeFontSize(by delta: CGFloat) {
        let size = min(max(terminal.font.pointSize + delta, 6), 72)
        terminal.font = NSFont(descriptor: terminal.font.fontDescriptor, size: size) ?? config.font
    }

    func resetFontSize() {
        terminal.font = config.font
    }

    func clearScreenAndScrollback() {
        terminal.feed(text: "\u{1b}[H\u{1b}[2J\u{1b}[3J")
        terminal.send([0x0c])
        terminal.clearFailureMarks()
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

    func runCommand(_ command: String) {
        let hasControlCharacters = command.unicodeScalars.contains { $0.value < 0x20 || $0.value == 0x7f }
        guard terminal.isAtPrompt, !hasControlCharacters else {
            NSSound.beep()
            return
        }
        terminal.send([0x15] + Array(command.utf8) + [0x0d])
    }

    private func openPath(_ token: String) {
        var candidate = token.trimmingCharacters(in: CharacterSet(charactersIn: "()[]{},.:"))
        if let range = candidate.range(of: #":\d+(:\d+)?$"#, options: .regularExpression) {
            candidate.removeSubrange(range)
        }
        guard !candidate.isEmpty else { return }

        let expanded = (candidate as NSString).expandingTildeInPath
        let base = currentDirectory ?? FileManager.default.homeDirectoryForCurrentUser.path
        let path = expanded.hasPrefix("/") ? expanded : (base as NSString).appendingPathComponent(expanded)
        let url = URL(fileURLWithPath: (path as NSString).standardizingPath).resolvingSymlinksInPath()
        var isDirectory: ObjCBool = false
        guard FileManager.default.fileExists(atPath: url.path, isDirectory: &isDirectory) else { return }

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

    private static func filePath(fromDirectoryReport report: String) -> String? {
        guard report.hasPrefix("file://") else { return nil }
        let withoutScheme = report.dropFirst("file://".count)
        guard let pathStart = withoutScheme.firstIndex(of: "/") else { return nil }

        let host = withoutScheme[..<pathStart].lowercased()
        let localHost = ProcessInfo.processInfo.hostName.lowercased()
        let localShortName = localHost.split(separator: ".").first.map(String.init) ?? localHost
        guard host.isEmpty || host == "localhost" || host == localHost || host == localShortName else { return nil }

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

    func setTerminalTitle(source: LocalProcessTerminalView, title: String) {}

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
