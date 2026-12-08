import AppKit
import XCTest
@testable import Brisa

@MainActor
final class CompletionMenuTests: XCTestCase {
    private var shell: ShellHarness!

    override func setUp() async throws {
        let project = FileManager.default.temporaryDirectory
            .appendingPathComponent("brisa-menu-\(UUID().uuidString)", isDirectory: true)
        let manager = FileManager.default
        try manager.createDirectory(at: project.appendingPathComponent("alpine"), withIntermediateDirectories: true)
        for file in ["alpha.txt", "beta.md", "space name.txt", "alpine/inner-one", "alpine/inner-two"] {
            try "x".write(to: project.appendingPathComponent(file), atomically: true, encoding: .utf8)
        }
        shell = try ShellHarness(directory: project, zshrc: """
        _harness_fruit() {
          local -a fruits=('apple:red fruit' 'apricot:orange fruit' 'banana:yellow fruit')
          _describe fruit fruits
        }
        _harness_register() {
          compdef _harness_fruit fruit
          precmd_functions=(${precmd_functions:#_harness_register})
        }
        precmd_functions+=(_harness_register)
        """)
        shell.type("\r")
        XCTAssertTrue(shell.waitUntil { self.shell.terminal.isAtPrompt })
    }

    override func tearDown() async throws {
        shell.close()
        shell = nil
    }

    private func key(_ keyCode: UInt16, _ characters: String, modifiers: NSEvent.ModifierFlags = []) -> Bool {
        let event = NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: modifiers,
            timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: shell.window.windowNumber,
            context: nil, characters: characters, charactersIgnoringModifiers: characters,
            isARepeat: false, keyCode: keyCode
        )!
        return shell.terminal.handleCompletionMenuKey(event)
    }

    private func tab() { XCTAssertTrue(key(48, "\t")) }
    private func enter() { XCTAssertTrue(key(36, "\r")) }

    private func menuItems() -> [String]? {
        guard shell.waitUntil({ self.shell.terminal.completionMenu?.isVisible == true }),
              let menu = shell.terminal.completionMenu else { return nil }
        return menu.model.filtered.map(\.text)
    }

    private func buffer(_ expected: String) -> Bool {
        shell.waitForState { $0.buffer == expected } != nil
    }

    func testAmbiguousFilesOpenTheMenuAfterTheCommonPrefix() {
        shell.type("cat al")
        XCTAssertTrue(buffer("cat al"))
        tab()
        XCTAssertTrue(buffer("cat alp"))
        XCTAssertNil(shell.terminal.completionMenu)

        tab()
        XCTAssertEqual(menuItems(), ["alpha.txt", "alpine/"])
        XCTAssertTrue(key(125, ""))
        enter()
        XCTAssertTrue(buffer("cat alpine/"))
        XCTAssertNil(shell.terminal.completionMenu)
    }

    func testTypingFiltersAndInsertionIsQuoted() {
        shell.type("cat ")
        XCTAssertTrue(buffer("cat "))
        tab()
        XCTAssertEqual(menuItems()?.count, 4)
        for character in "spc" { XCTAssertTrue(key(0, String(character))) }
        XCTAssertEqual(shell.terminal.completionMenu?.model.filtered.map(\.text), ["space name.txt"])
        enter()
        XCTAssertTrue(buffer("cat space\\ name.txt "))
    }

    func testTabOnADirectoryOpensItsContents() {
        shell.type("cat alp")
        XCTAssertTrue(buffer("cat alp"))
        tab()
        XCTAssertEqual(menuItems(), ["alpha.txt", "alpine/"])
        XCTAssertTrue(key(125, ""))
        tab()
        XCTAssertTrue(shell.waitUntil { self.shell.terminal.completionMenu?.model.candidates.map(\.text) == ["inner-one", "inner-two"] })
        XCTAssertTrue(key(125, ""))
        enter()
        XCTAssertTrue(buffer("cat alpine/inner-two "))
    }

    func testDescriptionsAreShownBesideTheChoices() {
        shell.type("fruit ap")
        XCTAssertTrue(buffer("fruit ap"))
        tab()
        XCTAssertEqual(menuItems(), ["apple", "apricot"])
        XCTAssertEqual(shell.terminal.completionMenu?.model.candidates.map(\.detail), ["red fruit", "orange fruit"])
        enter()
        XCTAssertTrue(buffer("fruit apple "))
    }

    func testEscapeLeavesTheInputAndTheShellResponsive() {
        shell.type("cat ")
        XCTAssertTrue(buffer("cat "))
        tab()
        XCTAssertNotNil(menuItems())
        XCTAssertTrue(key(53, "\u{1b}"))
        XCTAssertNil(shell.terminal.completionMenu)
        shell.type("x")
        XCTAssertTrue(buffer("cat x"))
    }

    func testBackspaceOnAnEmptyFilterClosesTheMenuAndReachesTheShell() {
        shell.type("cat ")
        XCTAssertTrue(buffer("cat "))
        tab()
        XCTAssertNotNil(menuItems())
        XCTAssertFalse(key(51, "\u{7f}"))
        XCTAssertNil(shell.terminal.completionMenu)
        shell.type("\u{7f}")
        XCTAssertTrue(buffer("cat"))
    }

    func testASingleMatchCompletesWithoutTheMenu() {
        shell.type("cat be")
        XCTAssertTrue(buffer("cat be"))
        tab()
        XCTAssertTrue(buffer("cat beta.md "))
        XCTAssertNil(shell.terminal.completionMenu)
    }

    func testMenuMessagesWithoutTheCurrentTokenAreIgnored() {
        shell.terminal.feed(text: "\u{1b}]7770;menu;forged00;capple;capricot\u{7}")
        shell.settle(0.3)
        XCTAssertNil(shell.terminal.completionMenu)
        shell.type("echo ok")
        XCTAssertTrue(buffer("echo ok"))
    }

    func testCandidateParsing() {
        let candidates = CompletionCandidate.parse(["dsrc/", "cmain  -- entry point", "f50%25 off%3Bnow", "xbad"])
        XCTAssertEqual(candidates.map(\.kind), [.directory, .other, .file])
        XCTAssertEqual(candidates.map(\.text), ["src/", "main", "50% off;now"])
        XCTAssertEqual(candidates[1].detail, "entry point")
    }

    func testGitSubcommandsUseTheMenu() {
        shell.type("git sta")
        XCTAssertTrue(buffer("git sta"))
        tab()
        let items = menuItems() ?? []
        XCTAssertTrue(items.contains("status") && items.contains("stash"), "\(items)")
        for character in "tus" { XCTAssertTrue(key(0, String(character))) }
        XCTAssertEqual(shell.terminal.completionMenu?.model.selected?.text, "status")
        enter()
        XCTAssertTrue(buffer("git status "))
    }

    func testTheHistorySuggestionFollowsTheInsertedChoice() {
        shell.type(" print -s 'git status -sb'\r")
        XCTAssertNotNil(shell.waitForState { $0.buffer.isEmpty })
        shell.type("git sta")
        shell.settle(0.3)
        XCTAssertNotNil(shell.waitForState { $0.buffer == "git sta" && $0.suggestion == "tus -sb" })
        tab()
        XCTAssertNotNil(menuItems())
        for character in "tus" { XCTAssertTrue(key(0, String(character))) }
        enter()
        shell.settle(0.3)
        XCTAssertNotNil(shell.waitForState { $0.buffer == "git status " && $0.suggestion == "-sb" })
    }
}
