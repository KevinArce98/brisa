import AppKit
import XCTest
@testable import Brisa

@MainActor
final class MouseEditingTests: XCTestCase {
    private var shell: ShellHarness!

    override func setUp() async throws {
        shell = try ShellHarness(zshrc: """
        _harness_redraw() { zle reset-prompt }
        zle -N _harness_redraw
        bindkey '^[[7798~' _harness_redraw
        """)
    }

    override func tearDown() async throws {
        shell.close()
        shell = nil
    }

    private func enter(_ text: String) -> Int {
        shell.replaceInput(with: text)
        XCTAssertNotNil(shell.waitForState { $0.buffer == text }, "input never reached zsh")
        return shell.cursor.row
    }

    private func selection(_ expected: String) -> LineEditorState? {
        shell.waitForState { $0.selectedText == expected }
    }

    func testDraggingOverInputSelectsItAndTypingReplacesIt() {
        let row = enter("echo hello world")
        shell.drag(from: (7, row), to: (12, row))
        XCTAssertEqual(selection("hello")?.cursor, 10)
        XCTAssertTrue(shell.waitUntil { !self.shell.terminal.selectionActive }, "the terminal highlight should give way to the shell region")

        shell.type("X")
        XCTAssertNotNil(shell.waitForState { $0.buffer == "echo X world" && !$0.regionIsActive })
    }

    func testBackwardDragKeepsTheCaretAtTheStart() {
        let row = enter("echo hello world")
        shell.drag(from: (12, row), to: (7, row))
        let state = selection("hello")
        XCTAssertEqual(state?.cursor, 5)
        XCTAssertEqual(state?.mark, 10)
    }

    func testDragStartingOnThePromptStopsAtTheInput() {
        let row = enter("echo hello")
        shell.drag(from: (0, row), to: (6, row))
        XCTAssertNotNil(selection("echo"))
    }

    func testWrappedInputWithWideCharacters() {
        let filler = String(repeating: "a", count: shell.columns - 7)
        let row = enter("echo " + filler + "漢字 end")
        XCTAssertEqual(row, shell.cursor.row)
        shell.drag(from: (0, row), to: (4, row))
        XCTAssertNotNil(selection("漢字"))

        shell.drag(from: (shell.columns - 3, row - 1), to: (2, row))
        XCTAssertNotNil(selection("aaa漢"))
    }

    func testTabsAndCombiningAccents() {
        var row = enter("a\tb")
        shell.drag(from: (8, row), to: (9, row))
        XCTAssertNotNil(selection("b"))

        row = enter("cafe\u{301} ok")
        shell.drag(from: (2, row), to: (6, row))
        XCTAssertNotNil(selection("cafe\u{301}"))
    }

    func testMultilineInputAndTripleClick() {
        let row = enter("echo alpha\necho beta")
        shell.drag(from: (0, row), to: (4, row))
        XCTAssertNotNil(selection("echo"))

        shell.click((3, row - 1), count: 3)
        XCTAssertNotNil(selection("echo alpha"))

        shell.drag(from: (7, row - 1), to: (4, row))
        XCTAssertNotNil(selection("alpha\necho"))
    }

    func testDoubleClickSelectsAWord() {
        let row = enter("git commit --amend")
        shell.click((8, row), count: 2)
        XCTAssertNotNil(selection("commit"))
        shell.type("log")
        XCTAssertNotNil(shell.waitForState { $0.buffer == "git log --amend" })
    }

    func testClickPlacesTheCaretAfterWideCharacters() {
        let row = enter("echo 漢字 x")
        shell.click((12, row))
        XCTAssertNotNil(shell.waitForState { $0.cursor == 8 && !$0.regionIsActive })
        shell.type("y")
        XCTAssertNotNil(shell.waitForState { $0.buffer == "echo 漢字 yx" })
    }

    func testShiftClickExtendsFromTheCaret() {
        let row = enter("echo hello world")
        shell.click((7, row))
        XCTAssertNotNil(shell.waitForState { $0.cursor == 5 })
        shell.click((12, row), modifiers: .shift)
        XCTAssertNotNil(selection("hello"))
        shell.click((18, row), modifiers: .shift)
        XCTAssertNotNil(selection("hello world"))
    }

    func testSelectingOutputLeavesTheInputAlone() {
        shell.type("print first-output-line\r")
        XCTAssertTrue(shell.waitUntil { self.shell.terminal.isAtPrompt && self.shell.cursor.row >= 2 })
        let row = enter("echo next")
        shell.drag(from: (0, row - 1), to: (10, row - 1))
        shell.settle()
        XCTAssertTrue(shell.terminal.selectionActive)
        XCTAssertEqual(shell.terminal.getSelection(), "first-outp")
        XCTAssertEqual(shell.state()?.regionIsActive, false)
    }

    func testRedrawsBetweenSelectingAndTypingKeepTheSelection() {
        let row = enter("echo hello world")
        shell.drag(from: (7, row), to: (12, row))
        XCTAssertNotNil(selection("hello"))
        shell.type("\u{1b}[7798~")
        shell.type("X")
        XCTAssertNotNil(shell.waitForState { $0.buffer == "echo X world" })
    }

    func testMovingTheCaretCancelsTheReplacement() {
        let row = enter("echo hello world")
        shell.drag(from: (7, row), to: (12, row))
        XCTAssertNotNil(selection("hello"))
        shell.type("\u{5}")
        shell.type("!")
        XCTAssertNotNil(shell.waitForState { $0.buffer == "echo hello world!" })
    }

    func testSelectionSurvivesASlowGitPromptRefresh() throws {
        let repository = shell.home.appendingPathComponent("repository")
        let git = Process()
        git.executableURL = URL(fileURLWithPath: "/usr/bin/git")
        git.arguments = ["init", "-q", repository.path]
        try git.run()
        git.waitUntilExit()
        try "pending".write(to: repository.appendingPathComponent("untracked.txt"), atomically: true, encoding: .utf8)

        let slowGit = shell.home.appendingPathComponent("bin/git")
        try FileManager.default.createDirectory(at: slowGit.deletingLastPathComponent(), withIntermediateDirectories: true)
        try "#!/bin/sh\nsleep 1\nexec /usr/bin/git \"$@\"\n".write(to: slowGit, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: slowGit.path)

        let prompted = try ShellHarness(usesBrisaPrompt: true, directory: repository, zshrc: "path=($HOME/bin $path)")
        defer { prompted.close() }
        prompted.replaceInput(with: "echo hello world")
        XCTAssertNotNil(prompted.waitForState { $0.buffer == "echo hello world" })
        let row = prompted.cursor.row
        let inputColumn = prompted.cursor.col - "echo hello world".count
        prompted.drag(from: (inputColumn + 5, row), to: (inputColumn + 10, row))
        XCTAssertNotNil(prompted.waitForState { $0.selectedText == "hello" })

        prompted.settle(1.5)
        prompted.type("X")
        XCTAssertNotNil(prompted.waitForState { $0.buffer == "echo X world" })
    }
}
