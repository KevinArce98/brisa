import AppKit
import XCTest
@testable import Brisa

struct LineEditorState: Equatable {
    var buffer: String
    var cursor: Int
    var mark: Int
    var regionIsActive: Bool
    var suggestion = ""

    var selectedText: String? {
        guard regionIsActive else { return nil }
        let scalars = Array(buffer.unicodeScalars)
        let bounds = (min(mark, cursor), max(mark, cursor))
        guard bounds.1 <= scalars.count else { return nil }
        return String(String.UnicodeScalarView(scalars[bounds.0..<bounds.1]))
    }
}

@MainActor
final class ShellHarness {
    static let resources = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent()
        .appendingPathComponent("../../Resources")
        .standardizedFileURL

    let window: NSWindow
    let terminal: BrisaTerminalView
    let home: URL
    private let stateFile: URL

    init(size: NSSize = NSSize(width: 520, height: 260), usesBrisaPrompt: Bool = false,
         directory: URL? = nil, zshrc: String = "") throws {
        home = FileManager.default.temporaryDirectory
            .appendingPathComponent("brisa-shell-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: home, withIntermediateDirectories: true)
        stateFile = home.appendingPathComponent("line-editor-state")

        let startup = """
        \(usesBrisaPrompt ? "" : "BRISA_PROMPT=0\nPROMPT='$ '")
        HISTFILE=/dev/null
        HISTSIZE=100
        orig-harness-report-state() {
          print -rn -- "$REGION_ACTIVE"$'\\0'"$MARK"$'\\0'"$CURSOR"$'\\0'"$POSTDISPLAY"$'\\0'"$BUFFER" >| \(stateFile.path)
        }
        zle -N orig-harness-report-state
        bindkey '^[[7799~' orig-harness-report-state
        \(zshrc)
        """
        try startup.write(to: home.appendingPathComponent(".zshrc"), atomically: true, encoding: .utf8)

        terminal = BrisaTerminalView(frame: NSRect(origin: .zero, size: size))
        _ = NSApplication.shared
        window = NSWindow(contentRect: terminal.frame, styleMask: [.titled], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = terminal
        window.makeFirstResponder(terminal)
        terminal.captureTerminalReference()

        let integration = ShellHarness.resources.appendingPathComponent("zsh").path
        terminal.startProcess(
            executable: "/bin/zsh",
            args: [],
            environment: [
                "TERM=xterm-256color", "LANG=en_US.UTF-8", "PATH=/usr/bin:/bin:/usr/sbin:/sbin",
                "HOME=\(home.path)", "ZDOTDIR=\(integration)", "BRISA_ZSH=\(integration)",
                "BRISA_USER_ZDOTDIR=\(home.path)", "BRISA_LANGUAGE=en"
            ],
            execName: "-zsh",
            currentDirectory: (directory ?? home).path
        )
        guard waitUntil({ self.terminal.isAtPrompt }) else {
            throw XCTSkip("zsh did not reach its prompt")
        }
    }

    func close() {
        terminal.terminate()
        window.close()
        try? FileManager.default.removeItem(at: home)
    }

    var columns: Int { terminal.viewportSnapshot()?.cols ?? 0 }

    var cursor: (col: Int, row: Int) {
        guard let cursor = terminal.viewportSnapshot()?.cursor else { return (0, 0) }
        return (cursor.x, cursor.y)
    }

    @discardableResult
    func waitUntil(timeout: TimeInterval = 5, _ condition: () -> Bool) -> Bool {
        let deadline = Date().addingTimeInterval(timeout)
        while Date() < deadline {
            if condition() { return true }
            RunLoop.main.run(until: Date().addingTimeInterval(0.02))
        }
        return condition()
    }

    func settle(_ seconds: TimeInterval = 0.15) {
        RunLoop.main.run(until: Date().addingTimeInterval(seconds))
    }

    func type(_ text: String) {
        terminal.send(txt: text)
    }

    func replaceInput(with text: String) {
        terminal.send(txt: "\u{15}\u{1b}[200~" + text + "\u{1b}[201~")
    }

    func state() -> LineEditorState? {
        try? FileManager.default.removeItem(at: stateFile)
        terminal.send(txt: "\u{1b}[7799~")
        var parts: [Substring] = []
        waitUntil {
            guard let data = try? Data(contentsOf: stateFile) else { return false }
            parts = String(decoding: data, as: UTF8.self).split(separator: "\0", maxSplits: 4, omittingEmptySubsequences: false)
            return parts.count == 5
        }
        guard parts.count == 5, let mark = Int(parts[1]), let cursor = Int(parts[2]) else { return nil }
        return LineEditorState(buffer: String(parts[4]), cursor: cursor, mark: mark, regionIsActive: parts[0] == "1",
                               suggestion: String(parts[3]))
    }

    func waitForState(_ matches: (LineEditorState) -> Bool) -> LineEditorState? {
        var latest: LineEditorState?
        let matched = waitUntil {
            latest = state()
            return latest.map(matches) ?? false
        }
        if !matched { print("last line editor state:", latest as Any) }
        return matched ? latest : nil
    }

    func event(_ type: NSEvent.EventType, col: Int, row: Int, clicks: Int,
               modifiers: NSEvent.ModifierFlags = []) -> NSEvent {
        let size = terminal.cellSize ?? CGSize(width: 8, height: 16)
        let local = NSPoint(
            x: (CGFloat(col) + 0.5) * size.width,
            y: terminal.bounds.height - (CGFloat(row) + 0.5) * size.height
        )
        return NSEvent.mouseEvent(
            with: type,
            location: terminal.convert(local, to: nil),
            modifierFlags: modifiers,
            timestamp: ProcessInfo.processInfo.systemUptime,
            windowNumber: window.windowNumber,
            context: nil,
            eventNumber: 0,
            clickCount: clicks,
            pressure: type == .leftMouseUp ? 0 : 1
        )!
    }

    func drag(from start: (col: Int, row: Int), to end: (col: Int, row: Int)) {
        terminal.mouseDown(with: event(.leftMouseDown, col: start.col, row: start.row, clicks: 1))
        terminal.mouseDragged(with: event(.leftMouseDragged, col: end.col, row: end.row, clicks: 1))
        terminal.mouseUp(with: event(.leftMouseUp, col: end.col, row: end.row, clicks: 1))
    }

    func click(_ cell: (col: Int, row: Int), count: Int = 1, modifiers: NSEvent.ModifierFlags = []) {
        for clicks in 1...count {
            terminal.mouseDown(with: event(.leftMouseDown, col: cell.col, row: cell.row, clicks: clicks, modifiers: modifiers))
            terminal.mouseUp(with: event(.leftMouseUp, col: cell.col, row: cell.row, clicks: clicks, modifiers: modifiers))
        }
    }
}
