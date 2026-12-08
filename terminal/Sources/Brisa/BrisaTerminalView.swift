import AppKit
import SwiftTerm

final class BrisaTerminalView: LocalProcessTerminalView {
    nonisolated static let shellIntegrationCode = 7770
    nonisolated private static let commandTextLimit = 120
    nonisolated private static let interruptedStatuses: Set<Int> = [130, 146, 147, 148]
    nonisolated private static let screenClearingCommands: Set<String> = ["clear", "reset"]
    private static let tokenSeparators = Set(" \t\"'`<>|;=")
    private static let failedRangeLimit = 200
    nonisolated private static let commandRecordLimit = 500

    private struct ShellState {
        var fullScreenProgramIsRunning = false
        var commandIsRunning = false
        var isAtPrompt = false
        var runningCommand = ""
        var inputStart: (col: Int, row: Int)?
        var clipboardReadIsAllowed = false
        var pendingFullCommand: String?
        var commands: [CommandRecord] = []
    }

    struct CommandRecord {
        let row: Int
        let shownText: String
        let fullText: String?
    }

    struct ViewportSnapshot {
        let topRow: Int
        let trimmedLines: Int
        let rows: Int
        let cols: Int
        let cursor: (x: Int, y: Int)
        let mouseIsReported: Bool
    }

    private let stateLock = NSLock()
    nonisolated(unsafe) private var state = ShellState()
    nonisolated(unsafe) private var terminalReference: Terminal?

    private var failedOutputRanges: [ClosedRange<Int>] = []
    private var lastOutputEnd = -1
    private var lastTrimmedLines = 0

    var clickMovesCursor = true
    var confirmsRiskyPaste = true
    var onCommandStarted: (() -> Void)?
    var onCommandFinished: ((_ command: String, _ exitStatus: Int, _ seconds: Int) -> Void)?
    var onFocusRequest: (() -> Void)?
    var onPrompt: (() -> Void)?
    var onOpenPathRequest: ((String) -> Void)?
    var onViewportChange: (() -> Void)?
    var onDidPaste: (() -> Void)?
    var onContextMenuRequest: ((NSMenu) -> Void)?
    var onOpenLinkRequest: ((String) -> Void)?
    var onRunCommandRequest: ((String) -> Void)?
    var supportsShellCursorMoves = true

    private var accessibleLinesCache: (lines: [String], firstRow: Int, time: TimeInterval)?
    private var accessibilityChangeIsScheduled = false

    nonisolated var clipboardReadIsAllowed: Bool {
        get { withState { $0.clipboardReadIsAllowed } }
        set { withState { $0.clipboardReadIsAllowed = newValue } }
    }

    nonisolated var lastCommand: CommandRecord? { withState { $0.commands.last } }

    private var mouseDownLocation: NSPoint?
    private var mouseDownCell: (col: Int, row: Int)?
    private var wasFocusedOnMouseDown = false
    private(set) var shellRegionIsActive = false
    var usesCompletionMenu = true
    var suppressesCompletionMenu = false
    private(set) var completionMenu: CompletionMenu?
    private var completionToken: String?

    private enum ShellEdit: String {
        case place = "p", range = "r", line = "l", extend = "e"
    }

    nonisolated private func withState<Value>(_ body: (inout ShellState) -> Value) -> Value {
        stateLock.lock()
        defer { stateLock.unlock() }
        return body(&state)
    }

    nonisolated var fullScreenProgramIsRunning: Bool { withState { $0.fullScreenProgramIsRunning } }
    nonisolated var commandIsRunning: Bool { withState { $0.commandIsRunning } }
    nonisolated var runningCommand: String { withState { $0.runningCommand } }
    nonisolated var isAtPrompt: Bool {
        withState { $0.isAtPrompt && !$0.commandIsRunning && !$0.fullScreenProgramIsRunning }
    }

    private func readTerminal<Value>(_ body: (Terminal) -> Value) -> Value? {
        guard let terminal = terminalReference else { return nil }
        return terminal.terminalLock.withLock { body(terminal) }
    }

    func viewportSnapshot() -> ViewportSnapshot? {
        readTerminal { terminal in
            ViewportSnapshot(
                topRow: terminal.buffer.yDisp,
                trimmedLines: terminal.buffer.totalLinesTrimmed,
                rows: terminal.rows,
                cols: terminal.cols,
                cursor: terminal.getCursorLocation(),
                mouseIsReported: terminal.mouseMode != .off
            )
        }
    }

    var cellSize: CGSize? {
        guard let terminal = terminalReference,
              let pixels = cellSizeInPixels(source: terminal),
              let scale = window?.backingScaleFactor,
              pixels.width > 0, pixels.height > 0 else { return nil }
        return CGSize(width: CGFloat(pixels.width) / scale, height: CGFloat(pixels.height) / scale)
    }

    func captureTerminalReference() {
        feed(text: "\u{1b}[?25l\u{1b}[?25h")
    }

    nonisolated private func adopt(_ source: Terminal) {
        guard terminalReference !== source else { return }
        terminalReference = source
        source.registerOscHandler(code: BrisaTerminalView.shellIntegrationCode) { [weak self] payload in
            self?.handleShellIntegration(String(decoding: payload.prefix(BrisaTerminalView.shellIntegrationPayloadLimit), as: UTF8.self))
        }
        source.registerOscHandler(code: 52) { [weak self] payload in
            guard payload.count <= BrisaTerminalView.clipboardPayloadLimit else { return }
            self?.handleClipboardRequest(Array(payload))
        }
    }

    nonisolated private static let clipboardPayloadLimit = 4_000_000
    nonisolated private static let shellIntegrationPayloadLimit = 512 * 1024

    nonisolated private func handleClipboardRequest(_ payload: [UInt8]) {
        guard let separator = payload.firstIndex(of: UInt8(ascii: ";")) else { return }
        let body = payload[(separator + 1)...]
        if body.elementsEqual([UInt8(ascii: "?")]) {
            guard clipboardReadIsAllowed else { return }
            DispatchQueue.main.async { [weak self] in
                guard let self, let text = NSPasteboard.general.string(forType: .string) else { return }
                let encoded = Data(text.utf8).base64EncodedString()
                self.send(Array("\u{1b}]52;c;\(encoded)\u{1b}\\".utf8))
            }
            return
        }
        guard let data = Data(base64Encoded: Data(body), options: .ignoreUnknownCharacters),
              let text = String(data: data, encoding: .utf8) else { return }
        DispatchQueue.main.async {
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(text, forType: .string)
        }
    }

    nonisolated private static func sanitizedFullCommand(_ text: String) -> String? {
        let hasControls = text.unicodeScalars.contains { scalar in
            scalar.value < 0x20 || scalar.value == 0x7f || (0x80...0x9f).contains(scalar.value)
                || (0x202a...0x202e).contains(scalar.value) || (0x2066...0x2069).contains(scalar.value)
        }
        return hasControls || text.isEmpty ? nil : text
    }

    nonisolated private static func sanitized(_ text: String) -> String {
        let cleaned = text.unicodeScalars.filter { scalar in
            scalar.value >= 0x20 && scalar.value != 0x7f
                && !(0x80...0x9f).contains(scalar.value)
                && !(0x202a...0x202e).contains(scalar.value)
                && !(0x2066...0x2069).contains(scalar.value)
        }
        return String(String(String.UnicodeScalarView(cleaned)).prefix(commandTextLimit))
    }

    nonisolated private func handleShellIntegration(_ message: String) {
        let parts = message.split(separator: ";", maxSplits: 2, omittingEmptySubsequences: false)
        guard let kind = parts.first else { return }

        switch kind {
        case "prompt":
            let inputStart = terminalReference.map { terminal in
                let cursor = terminal.getCursorLocation()
                return (cursor.x, terminal.buffer.yDisp + cursor.y + terminal.buffer.totalLinesTrimmed)
            }
            withState { state in
                state.isAtPrompt = true
                state.commandIsRunning = false
                if let inputStart {
                    state.inputStart = inputStart
                }
            }
            Task { @MainActor [weak self] in
                self?.onPrompt?()
            }
        case "command":
            let rawCommand = message.split(separator: ";", maxSplits: 1).dropFirst().first.map(String.init) ?? ""
            let fullCommand = BrisaTerminalView.sanitizedFullCommand(rawCommand)
            withState { $0.pendingFullCommand = fullCommand }
        case "start":
            let rawCommand = message.split(separator: ";", maxSplits: 1).dropFirst().first.map(String.init) ?? ""
            let command = BrisaTerminalView.sanitized(rawCommand)
            let startRow = terminalReference.map { $0.buffer.yDisp + $0.getCursorLocation().y + $0.buffer.totalLinesTrimmed }
            withState { state in
                state.isAtPrompt = false
                state.commandIsRunning = true
                state.runningCommand = command
                if let startRow {
                    state.commands.append(CommandRecord(row: startRow, shownText: command, fullText: state.pendingFullCommand))
                    if state.commands.count > BrisaTerminalView.commandRecordLimit {
                        state.commands.removeFirst(state.commands.count - BrisaTerminalView.commandRecordLimit)
                    }
                }
                state.pendingFullCommand = nil
            }
            let firstWord = command.split(separator: " ").first.map(String.init) ?? ""
            Task { @MainActor [weak self] in
                self?.shellRegionIsActive = false
                if BrisaTerminalView.screenClearingCommands.contains(firstWord) {
                    self?.clearFailureMarks()
                }
                self?.onCommandStarted?()
            }
        case "region":
            let isActive = parts.count > 1 && parts[1] == "1"
            Task { @MainActor [weak self] in
                guard let self else { return }
                self.shellRegionIsActive = isActive
                if isActive { self.selectNone() }
            }
        case "menu":
            guard parts.count == 3 else { return }
            let token = String(parts[1])
            let candidates = CompletionCandidate.parse(parts[2].split(separator: ";", omittingEmptySubsequences: false))
            Task { @MainActor [weak self] in
                self?.presentCompletionMenu(token: token, candidates: candidates)
            }
        case "end":
            guard parts.count == 3, let exitStatus = Int(parts[1]), let seconds = Int(parts[2]) else { return }
            let finished: String? = withState { state in
                guard state.commandIsRunning else { return nil }
                state.commandIsRunning = false
                return state.runningCommand
            }
            guard let command = finished else { return }
            let rowAfterOutput = terminalReference.map { $0.buffer.yDisp + $0.getCursorLocation().y }
            Task { @MainActor [weak self] in
                let failed = exitStatus != 0 && !BrisaTerminalView.interruptedStatuses.contains(exitStatus)
                self?.noteCommandOutput(failed: failed, rowAfterOutput: rowAfterOutput)
                self?.onCommandFinished?(command, exitStatus, max(0, seconds))
            }
        default:
            break
        }
    }

    private func noteCommandOutput(failed: Bool, rowAfterOutput: Int?) {
        guard let rows = semanticCommandOutputRows() else { return }
        let trimmed: (lastOutputRow: Int, trimmedLines: Int)? = readTerminal { terminal in
            var last = rows.upperBound
            if let rowAfterOutput, rows.contains(rowAfterOutput - 1) {
                last = rowAfterOutput - 1
            }
            while last >= rows.lowerBound, terminal.semanticRowKind(at: last) != nil {
                last -= 1
            }
            return (last, terminal.buffer.totalLinesTrimmed)
        }
        guard let trimmed, trimmed.lastOutputRow >= rows.lowerBound else { return }

        let first = rows.lowerBound + trimmed.trimmedLines
        let last = trimmed.lastOutputRow + trimmed.trimmedLines
        guard first > lastOutputEnd else { return }
        lastOutputEnd = last
        guard failed else { return }

        failedOutputRanges.append(first...last)
        if failedOutputRanges.count > BrisaTerminalView.failedRangeLimit {
            failedOutputRanges.removeFirst(failedOutputRanges.count - BrisaTerminalView.failedRangeLimit)
        }
    }

    func forgetCommandRecords() {
        withState { $0.commands.removeAll() }
    }

    func clearFailureMarks() {
        failedOutputRanges.removeAll()
        lastOutputEnd = -1
        onViewportChange?()
    }

    func failedRowsInViewport() -> [ClosedRange<Int>] {
        guard !failedOutputRanges.isEmpty, !fullScreenProgramIsRunning,
              let viewport = viewportSnapshot() else { return [] }
        if viewport.trimmedLines < lastTrimmedLines {
            failedOutputRanges.removeAll()
            lastOutputEnd = -1
        }
        lastTrimmedLines = viewport.trimmedLines

        let offset = viewport.trimmedLines + viewport.topRow
        return failedOutputRanges.compactMap { range in
            let first = max(range.lowerBound - offset, 0)
            let last = min(range.upperBound - offset, viewport.rows - 1)
            return first <= last ? first...last : nil
        }
    }

    nonisolated override func bufferActivated(source: Terminal) {
        super.bufferActivated(source: source)
        adopt(source)
        let isAlternate = source.isCurrentBufferAlternate
        withState { $0.fullScreenProgramIsRunning = isAlternate }
    }

    nonisolated override func showCursor(source: Terminal) {
        super.showCursor(source: source)
        adopt(source)
    }

    nonisolated override func hideCursor(source: Terminal) {
        super.hideCursor(source: source)
        adopt(source)
    }

    override func scrolled(source: TerminalView, position: Double) {
        super.scrolled(source: source, position: position)
        onViewportChange?()
    }

    override func rangeChanged(source: TerminalView, startY: Int, endY: Int) {
        super.rangeChanged(source: source, startY: startY, endY: endY)
        onViewportChange?()
        noteAccessibleTextChanged()
    }

    func jumpToPrompt(previous: Bool) {
        if let row = previous ? previousSemanticPromptRow() : nextSemanticPromptRow() {
            scrollTo(row: row)
        } else if !previous {
            scroll(toPosition: 1)
        }
        onViewportChange?()
    }

    func copyLastCommandOutput() -> Bool {
        guard selectSemanticCommandOutput() else { return false }
        copy(self)
        return true
    }

    override func paste(_ sender: Any) {
        let pasteboard = NSPasteboard.general
        guard confirmsRiskyPaste, !fullScreenProgramIsRunning,
              let text = pasteboard.string(forType: .string),
              let risk = BrisaTerminalView.pasteRisk(in: text),
              let window else {
            super.paste(sender)
            onDidPaste?()
            return
        }

        let shownChangeCount = pasteboard.changeCount
        let alert = NSAlert()
        alert.alertStyle = .warning
        alert.messageText = localized("¿Pegar este texto?", "Paste this text?")
        alert.informativeText = "\(risk)\n\n\(BrisaTerminalView.pastePreview(of: text))"
        alert.addButton(withTitle: localized("Pegar", "Paste"))
        alert.addButton(withTitle: localized("Cancelar", "Cancel"))
        alert.beginSheetModal(for: window) { [weak self] response in
            guard response == .alertFirstButtonReturn else { return }
            guard NSPasteboard.general.changeCount == shownChangeCount else {
                NSSound.beep()
                return
            }
            self?.pasteWithoutConfirmation(sender)
        }
    }

    private func pasteWithoutConfirmation(_ sender: Any) {
        super.paste(sender)
        onDidPaste?()
    }

    func pasteFromBroadcast() {
        super.paste(self)
    }

    private static let lineBreakScalars: Set<UInt32> = [0x0a, 0x0d, 0x0b, 0x0c, 0x85, 0x2028, 0x2029]

    static func lines(of text: String) -> [String] {
        var lines: [String] = []
        var current = String.UnicodeScalarView()
        var previousWasCarriageReturn = false
        for scalar in text.unicodeScalars {
            if lineBreakScalars.contains(scalar.value) {
                if !(scalar.value == 0x0a && previousWasCarriageReturn) {
                    lines.append(String(current))
                    current = String.UnicodeScalarView()
                }
                previousWasCarriageReturn = scalar.value == 0x0d
            } else {
                current.append(scalar)
                previousWasCarriageReturn = false
            }
        }
        lines.append(String(current))
        return lines
    }

    static func pastePreview(of text: String) -> String {
        let shown = lines(of: text).prefix(8).map { line in
            String(String.UnicodeScalarView(line.unicodeScalars.map { scalar in
                let isControl = scalar.value < 0x20 || scalar.value == 0x7f
                    || (0x80...0x9f).contains(scalar.value)
                    || (0x202a...0x202e).contains(scalar.value)
                    || (0x2066...0x2069).contains(scalar.value)
                return isControl ? "·" : scalar
            }))
        }
        let preview = shown.joined(separator: "\n")
        return preview.count > 500 ? String(preview.prefix(500)) + "…" : preview
    }

    static func pasteRisk(in text: String) -> String? {
        var textLines = lines(of: text)
        while textLines.last?.isEmpty == true { textLines.removeLast() }
        let joined = textLines.joined(separator: "\n")

        var reasons: [String] = []
        if textLines.count > 1 {
            reasons.append(localized("Tiene \(textLines.count) líneas; cada salto de línea puede ejecutar un comando.", "It has \(textLines.count) lines; each line break can run a command."))
        }
        if joined.unicodeScalars.contains(where: { $0.value < 0x20 && $0.value != 0x0a && $0.value != 0x09 }) {
            reasons.append(localized("Contiene caracteres de control.", "It contains control characters."))
        }
        if joined.range(of: #"(^|[\s;&|])sudo(\s|$)"#, options: .regularExpression) != nil {
            reasons.append(localized("Contiene sudo.", "It contains sudo."))
        }
        if joined.range(of: #"\brm\s+-[a-zA-Z]*[rf]"#, options: .regularExpression) != nil {
            reasons.append(localized("Contiene un borrado con rm.", "It contains a deletion with rm."))
        }
        return reasons.isEmpty ? nil : reasons.joined(separator: " ")
    }

    func handleCompletionMenuKey(_ event: NSEvent) -> Bool {
        if let completionMenu, completionMenu.isVisible {
            return completionMenu.handle(event) == .handled
        }
        let modifiers = event.modifierFlags.intersection([.command, .control, .option, .shift])
        guard event.keyCode == 48, modifiers.isEmpty, usesCompletionMenu, !suppressesCompletionMenu,
              supportsShellCursorMoves, isAtPrompt, !fullScreenProgramIsRunning else { return false }
        let token = String((0..<8).map { _ in "abcdefghijklmnopqrstuvwxyz0123456789".randomElement()! })
        completionToken = token
        send(Array("\u{1b}[7774~\(token);".utf8))
        return true
    }

    private func presentCompletionMenu(token: String, candidates: [CompletionCandidate]) {
        guard token == completionToken, completionMenu == nil, !candidates.isEmpty,
              let window, let caret = caretRectOnScreen() else {
            if isAtPrompt { sendCompletionAnswer("x") }
            return
        }
        let menu = CompletionMenu(candidates: candidates, font: font) { [weak self] outcome in
            self?.completionMenuDidFinish(outcome)
        }
        completionMenu = menu
        menu.show(below: caret, in: window)
    }

    private func completionMenuDidFinish(_ outcome: CompletionMenu.Outcome) {
        completionMenu = nil
        switch outcome {
        case .accept(let index, let drillIntoDirectory):
            if !drillIntoDirectory { completionToken = nil }
            sendCompletionAnswer((drillIntoDirectory ? "d" : "") + "\(index)")
        case .cancel:
            completionToken = nil
            sendCompletionAnswer("x")
        }
    }

    private func sendCompletionAnswer(_ answer: String) {
        send(Array("\u{1b}[7775~\(answer);".utf8))
    }

    private func caretRectOnScreen() -> NSRect? {
        guard let window, let size = cellSize, let viewport = viewportSnapshot() else { return nil }
        let top = CGFloat(viewport.cursor.y) * size.height
        let local = NSRect(
            x: CGFloat(viewport.cursor.x) * size.width,
            y: isFlipped ? top : bounds.height - top - size.height,
            width: size.width,
            height: size.height
        )
        return window.convertToScreen(convert(local, to: nil))
    }

    override func mouseDown(with event: NSEvent) {
        let hadTerminalSelection = selectionActive
        mouseDownLocation = event.locationInWindow
        mouseDownCell = bufferCell(at: event.locationInWindow)
        wasFocusedOnMouseDown = window?.firstResponder === self
        super.mouseDown(with: event)
        onFocusRequest?()

        let modifiers = event.modifierFlags.intersection([.command, .option, .shift, .control])
        switch (event.clickCount, modifiers) {
        case (2, []):
            if let cell = cell(at: event.locationInWindow) { selectToken(at: cell) }
        case (3, []):
            if let target = mouseDownCell { sendShellEdit(.line, from: target, to: target) }
        case (1, [.shift]) where shellRegionIsActive || !hadTerminalSelection:
            if let target = mouseDownCell { sendShellEdit(.extend, from: target, to: target) }
        default:
            break
        }
    }

    override func mouseUp(with event: NSEvent) {
        super.mouseUp(with: event)
        defer {
            mouseDownLocation = nil
            mouseDownCell = nil
        }

        guard event.clickCount == 1, let pressed = mouseDownLocation else { return }
        let released = event.locationInWindow
        let modifiers = event.modifierFlags.intersection([.command, .option, .shift, .control])
        guard hypot(released.x - pressed.x, released.y - pressed.y) < 3 else {
            if modifiers.isEmpty, selectionActive, let anchor = mouseDownCell,
               let target = bufferCell(at: released, clampedToViewport: true) {
                sendShellEdit(.range, from: anchor, to: target)
            }
            return
        }
        guard let cell = cell(at: released) else { return }

        if modifiers == [.command] {
            if let token = token(at: cell)?.text, !token.contains("://") {
                onOpenPathRequest?(token)
            }
        } else if modifiers.isEmpty {
            moveShellCursor(to: cell)
        }
    }

    private func cell(at locationInWindow: NSPoint, clampedToViewport: Bool = false) -> (col: Int, row: Int)? {
        guard let size = cellSize, let viewport = viewportSnapshot() else { return nil }
        let point = convert(locationInWindow, from: nil)
        let distanceFromTop = isFlipped ? point.y : bounds.height - point.y
        var col = Int((point.x / size.width).rounded(.down))
        var row = Int((distanceFromTop / size.height).rounded(.down))
        if clampedToViewport {
            if row < 0 { (row, col) = (0, 0) }
            if row >= viewport.rows { (row, col) = (viewport.rows - 1, viewport.cols) }
            col = min(max(col, 0), viewport.cols)
            return (col, row)
        }
        guard col >= 0, row >= 0, col < viewport.cols, row < viewport.rows else { return nil }
        return (col, row)
    }

    private func bufferCell(at locationInWindow: NSPoint, clampedToViewport: Bool = false) -> (col: Int, row: Int)? {
        guard let cell = cell(at: locationInWindow, clampedToViewport: clampedToViewport),
              let viewport = viewportSnapshot() else { return nil }
        return (cell.col, viewport.trimmedLines + viewport.topRow + cell.row)
    }

    private var shellInputIsEditable: Bool {
        guard supportsShellCursorMoves, isAtPrompt, !canScroll || scrollPosition >= 1,
              let viewport = viewportSnapshot() else { return false }
        return !viewport.mouseIsReported
    }

    private func sendShellEdit(_ edit: ShellEdit, from anchor: (col: Int, row: Int), to target: (col: Int, row: Int)) {
        guard shellInputIsEditable, let inputStart = withState({ $0.inputStart }) else { return }
        func rowOffset(_ row: Int) -> Int { min(max(row - inputStart.row, -9999), 9999) }
        let fields = [edit.rawValue, "\(inputStart.col)", "\(rowOffset(anchor.row))", "\(anchor.col)",
                      "\(rowOffset(target.row))", "\(target.col)"]
        send(Array(("\u{1b}[7773~" + fields.map { $0 + ";" }.joined()).utf8))
    }

    private func token(at cell: (col: Int, row: Int)) -> (text: String, first: Int, last: Int)? {
        let cells: [(text: String, width: Int)]? = readTerminal { terminal in
            (0..<terminal.cols).map { col in
                guard let data = terminal.getCharData(col: col, row: cell.row) else { return ("", 1) }
                let character = terminal.getCharacter(for: data)
                let text = character == "\u{0}" ? "" : String(character)
                return (text, Int(data.width))
            }
        }
        guard let cells, cell.col < cells.count else { return nil }

        func isPartOfToken(_ col: Int) -> Bool {
            let entry = cells[col]
            if entry.text.isEmpty {
                return entry.width == 0 && col > 0 && cells[col - 1].width == 2
            }
            return !entry.text.contains(where: BrisaTerminalView.tokenSeparators.contains)
        }
        guard isPartOfToken(cell.col) else { return nil }

        var first = cell.col
        var last = cell.col
        while first > 0, isPartOfToken(first - 1) { first -= 1 }
        while last < cells.count - 1, isPartOfToken(last + 1) { last += 1 }
        let text = cells[first...last].map(\.text).joined()
        return text.isEmpty ? nil : (text, first, last)
    }

    private func selectToken(at cell: (col: Int, row: Int)) {
        guard let token = token(at: cell), let viewport = viewportSnapshot() else { return }
        let row = cell.row + viewport.topRow
        setSelectionRange(
            start: Position(col: token.first, row: row),
            end: Position(col: token.last + 1, row: row)
        )
        let bufferRow = viewport.trimmedLines + row
        sendShellEdit(.range, from: (token.first, bufferRow), to: (token.last + 1, bufferRow))
    }

    private func moveShellCursor(to cell: (col: Int, row: Int)) {
        guard clickMovesCursor, wasFocusedOnMouseDown, !selectionActive || shellRegionIsActive,
              let viewport = viewportSnapshot() else { return }
        let target = (cell.col, viewport.trimmedLines + viewport.topRow + cell.row)
        sendShellEdit(.place, from: target, to: target)
    }

    private func commandRecord(atViewportRow row: Int) -> CommandRecord? {
        guard let viewport = viewportSnapshot() else { return nil }
        let absoluteRow = viewport.topRow + row + viewport.trimmedLines
        return withState { state in state.commands.last { $0.row <= absoluteRow } }
    }

    private func outputRows(of record: CommandRecord) -> ClosedRange<Int>? {
        guard let viewport = viewportSnapshot() else { return nil }
        let commandRow = record.row - viewport.trimmedLines
        for distance in 1...8 where commandRow - distance >= 0 {
            if let rows = semanticCommandOutputRows(forPromptAt: commandRow - distance), rows.lowerBound >= commandRow {
                return rows
            }
        }
        return nil
    }

    func selectOutput(of record: CommandRecord) -> Bool {
        guard let viewport = viewportSnapshot() else { return false }
        let commandRow = record.row - viewport.trimmedLines
        for distance in 1...8 where commandRow - distance >= 0 {
            if let rows = semanticCommandOutputRows(forPromptAt: commandRow - distance), rows.lowerBound >= commandRow {
                return selectSemanticCommandOutput(forPromptAt: commandRow - distance)
            }
        }
        return false
    }

    override func requestOpenLink(source: TerminalView, request: TerminalLinkRequest) {
        let isWebLink = request.link.contains("://") || request.link.lowercased().hasPrefix("mailto:")
        guard request.isExplicit || isWebLink else { return }
        super.requestOpenLink(source: source, request: request)
    }

    override func menu(for event: NSEvent) -> NSMenu? {
        let menu = NSMenu()
        let cell = cell(at: event.locationInWindow)
        let clickedToken = cell.flatMap { token(at: $0)?.text }

        func add(_ title: String, enabled: Bool = true, _ handler: @escaping () -> Void) {
            let item = ClosureMenuItem(title: title, handler: handler)
            item.isEnabled = enabled
            menu.addItem(item)
        }

        add(localized("Copiar", "Copy"), enabled: selectionActive) { [weak self] in
            guard let self else { return }
            self.copy(self)
        }
        add(localized("Pegar", "Paste")) { [weak self] in
            guard let self else { return }
            self.paste(self)
        }
        add(localized("Seleccionar todo", "Select All")) { [weak self] in
            self?.selectAll(nil)
        }

        if let clickedToken {
            menu.addItem(.separator())
            if clickedToken.contains("://") {
                add(localized("Abrir enlace", "Open Link")) { [weak self] in
                    self?.onOpenLinkRequest?(clickedToken)
                }
                add(localized("Copiar enlace", "Copy Link")) {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(clickedToken, forType: .string)
                }
            } else {
                add(localized("Abrir ruta", "Open Path")) { [weak self] in
                    self?.onOpenPathRequest?(clickedToken)
                }
            }
        }

        if !fullScreenProgramIsRunning, let cell, let record = commandRecord(atViewportRow: cell.row) {
            menu.addItem(.separator())
            let shown = record.shownText.count > 40 ? String(record.shownText.prefix(40)) + "…" : record.shownText
            let header = NSMenuItem(title: shown, action: nil, keyEquivalent: "")
            header.isEnabled = false
            menu.addItem(header)
            add(localized("Copiar comando", "Copy Command"), enabled: record.fullText != nil) {
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(record.fullText ?? "", forType: .string)
            }
            add(localized("Volver a ejecutar", "Run Again"), enabled: record.fullText != nil && isAtPrompt) { [weak self] in
                self?.onRunCommandRequest?(record.fullText ?? "")
            }
            let hasOutput = outputRows(of: record) != nil
            add(localized("Copiar salida", "Copy Output"), enabled: hasOutput) { [weak self] in
                guard let self, self.selectOutput(of: record) else { return }
                self.copy(self)
            }
            add(localized("Seleccionar salida", "Select Output"), enabled: hasOutput) { [weak self] in
                _ = self?.selectOutput(of: record)
            }
        }

        menu.addItem(.separator())
        onContextMenuRequest?(menu)
        menu.autoenablesItems = false
        return menu
    }

    static func shellQuoted(_ path: String) -> String {
        let safe = CharacterSet(charactersIn: "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789/._-+,:@%")
        var result = ""
        for scalar in path.unicodeScalars {
            if scalar.value < 0x20 || scalar.value == 0x7f { continue }
            if scalar.isASCII && !safe.contains(scalar) {
                result.append("\\")
            }
            result.unicodeScalars.append(scalar)
        }
        return result
    }

    private func droppedFileURLs(_ sender: NSDraggingInfo) -> [URL] {
        let options: [NSPasteboard.ReadingOptionKey: Any] = [.urlReadingFileURLsOnly: true]
        return sender.draggingPasteboard.readObjects(forClasses: [NSURL.self], options: options) as? [URL] ?? []
    }

    override func draggingEntered(_ sender: NSDraggingInfo) -> NSDragOperation {
        droppedFileURLs(sender).isEmpty ? [] : .copy
    }

    override func performDragOperation(_ sender: NSDraggingInfo) -> Bool {
        let paths = droppedFileURLs(sender).map { BrisaTerminalView.shellQuoted($0.path) }.filter { !$0.isEmpty }
        guard !paths.isEmpty else { return false }
        window?.makeKeyAndOrderFront(nil)
        onFocusRequest?()
        window?.makeFirstResponder(self)
        send(txt: paths.joined(separator: " ") + " ")
        return true
    }

    private static let accessibleLineLimit = 2000

    private var accessibleLines: [String] { accessibleSnapshot.lines }

    private var accessibleSnapshot: (lines: [String], firstRow: Int) {
        let now = ProcessInfo.processInfo.systemUptime
        if let cached = accessibleLinesCache, now - cached.time < 0.3 { return (cached.lines, cached.firstRow) }
        let text = String(decoding: getBufferAsData(), as: UTF8.self)
        var lines = text.split(separator: "\n", omittingEmptySubsequences: false).map(String.init)
        while lines.count > 1, lines.last?.trimmingCharacters(in: .whitespaces).isEmpty == true {
            lines.removeLast()
        }
        var firstRow = 0
        if lines.count > BrisaTerminalView.accessibleLineLimit {
            firstRow = lines.count - BrisaTerminalView.accessibleLineLimit
            lines.removeFirst(firstRow)
        }
        accessibleLinesCache = (lines, firstRow, now)
        return (lines, firstRow)
    }

    private var accessibleText: String { accessibleLines.joined(separator: "\n") }

    private func noteAccessibleTextChanged() {
        accessibleLinesCache = nil
        guard NSWorkspace.shared.isVoiceOverEnabled, !accessibilityChangeIsScheduled else { return }
        accessibilityChangeIsScheduled = true
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { [weak self] in
            guard let self else { return }
            self.accessibilityChangeIsScheduled = false
            NSAccessibility.post(element: self, notification: .valueChanged)
        }
    }

    func announce(_ message: String) {
        guard NSWorkspace.shared.isVoiceOverEnabled else { return }
        NSAccessibility.post(
            element: NSApp.mainWindow ?? self,
            notification: .announcementRequested,
            userInfo: [.announcement: message, .priority: NSAccessibilityPriorityLevel.medium.rawValue]
        )
    }

    var lastAccessibleLine: String? {
        accessibleLines.last { !$0.trimmingCharacters(in: .whitespaces).isEmpty }
    }

    private func accessibleLineRanges() -> [NSRange] {
        var ranges: [NSRange] = []
        var location = 0
        for line in accessibleLines {
            let length = (line as NSString).length
            ranges.append(NSRange(location: location, length: length))
            location += length + 1
        }
        return ranges
    }

    override func isAccessibilityElement() -> Bool { true }

    override func accessibilityRole() -> NSAccessibility.Role? { .textArea }

    override func accessibilityRoleDescription() -> String? { "terminal" }

    override func accessibilityLabel() -> String? { localized("Terminal", "Terminal") }

    override func accessibilityValue() -> Any? { accessibleText }

    override func accessibilityNumberOfCharacters() -> Int { (accessibleText as NSString).length }

    override func accessibilitySelectedText() -> String? { getSelection() ?? "" }

    override func accessibilitySelectedTextRange() -> NSRange {
        let ranges = accessibleLineRanges()
        let line = accessibilityInsertionPointLineNumber()
        guard ranges.indices.contains(line) else { return NSRange(location: 0, length: 0) }
        let column = min(viewportSnapshot()?.cursor.x ?? 0, ranges[line].length)
        return NSRange(location: ranges[line].location + column, length: 0)
    }

    override func accessibilityInsertionPointLineNumber() -> Int {
        let snapshot = accessibleSnapshot
        guard let viewport = viewportSnapshot(), !snapshot.lines.isEmpty else { return 0 }
        let line = viewport.topRow + viewport.cursor.y - snapshot.firstRow
        return min(max(line, 0), snapshot.lines.count - 1)
    }

    override func accessibilityVisibleCharacterRange() -> NSRange {
        let ranges = accessibleLineRanges()
        let firstRow = accessibleSnapshot.firstRow
        guard let viewport = viewportSnapshot(), !ranges.isEmpty else { return NSRange(location: 0, length: 0) }
        let top = min(max(viewport.topRow - firstRow, 0), ranges.count - 1)
        let bottom = min(max(viewport.topRow + viewport.rows - 1 - firstRow, top), ranges.count - 1)
        return NSRange(location: ranges[top].location, length: ranges[bottom].location + ranges[bottom].length - ranges[top].location)
    }

    override func accessibilityString(for range: NSRange) -> String? {
        let text = accessibleText as NSString
        let clamped = NSIntersectionRange(range, NSRange(location: 0, length: text.length))
        return text.substring(with: clamped)
    }

    override func accessibilityLine(for index: Int) -> Int {
        let ranges = accessibleLineRanges()
        return ranges.firstIndex { index <= $0.location + $0.length } ?? max(ranges.count - 1, 0)
    }

    override func accessibilityRange(forLine line: Int) -> NSRange {
        let ranges = accessibleLineRanges()
        return ranges.indices.contains(line) ? ranges[line] : NSRange(location: 0, length: 0)
    }

    override func accessibilityFrame(for range: NSRange) -> NSRect {
        guard let window, let size = cellSize, let viewport = viewportSnapshot() else { return .zero }
        let ranges = accessibleLineRanges()
        let line = accessibilityLine(for: range.location)
        guard ranges.indices.contains(line) else { return .zero }
        let viewportRow = line + accessibleSnapshot.firstRow - viewport.topRow
        guard viewportRow >= 0, viewportRow < viewport.rows else { return .zero }
        let column = range.location - ranges[line].location
        let local = NSRect(
            x: CGFloat(column) * size.width,
            y: isFlipped ? CGFloat(viewportRow) * size.height : bounds.height - CGFloat(viewportRow + 1) * size.height,
            width: CGFloat(max(range.length, 1)) * size.width,
            height: size.height
        )
        return window.convertToScreen(convert(local, to: nil))
    }
}

final class ClosureMenuItem: NSMenuItem {
    private let handler: () -> Void

    init(title: String, handler: @escaping () -> Void) {
        self.handler = handler
        super.init(title: title, action: #selector(runHandler), keyEquivalent: "")
        target = self
    }

    required init(coder: NSCoder) {
        handler = {}
        super.init(coder: coder)
    }

    @objc private func runHandler() {
        handler()
    }
}
