import XCTest
@testable import Brisa

final class BrisaTests: XCTestCase {
    func testKeyActionParsing() {
        XCTAssertEqual(KeyAction(parsing: "focus_pane_left")?.name, "focus_pane_left")
        XCTAssertNil(KeyAction(parsing: "unknown_action"))
        guard case .snippet(let name)? = KeyAction(parsing: "snippet:Deploy") else { return XCTFail("snippet") }
        XCTAssertEqual(name, "Deploy")
        XCTAssertNil(KeyAction(parsing: "snippet:"))
        XCTAssertEqual(Chord.normalize("cmd+opt+left"), "opt+cmd+left")
    }

    func testDefaultKeysAreValid() {
        var chords = Set<String>()
        for (chord, action) in Config.defaultKeys {
            XCTAssertNotNil(KeyAction(parsing: action), action)
            XCTAssertTrue(chords.insert(Chord.normalize(chord)).inserted, chord)
        }
    }

    func testOldSessionStillDecodes() throws {
        let old = #"{"windows":[{"frame":"{{0, 0}, {900, 600}}","selectedTab":0,"tabs":[{"split":{"sideBySide":true,"children":[{"pane":{"directory":"/tmp"}},{"pane":{}}]}}]}]}"#
        let session = try JSONDecoder().decode(Session.self, from: Data(old.utf8))
        guard case .split(let sideBySide, let children, let ratios) = session.windows[0].tabs[0] else { return XCTFail("split") }
        XCTAssertTrue(sideBySide)
        XCTAssertNil(ratios)
        guard case .pane(let directory, let fontSize, let scrollback) = children[0] else { return XCTFail("pane") }
        XCTAssertEqual(directory, "/tmp")
        XCTAssertNil(fontSize)
        XCTAssertNil(scrollback)
    }

    func testNewSessionRoundTrips() throws {
        let layout = LayoutNode.split(
            sideBySide: false,
            children: [.pane(directory: "/a", fontSize: 15, scrollback: "ABC"), .pane(directory: nil)],
            ratios: [0.3, 0.7]
        )
        let window = SessionWindow(frame: "", tabs: [layout], selectedTab: 0, tabNames: nil, tabColors: nil, tabProfiles: ["Work"])
        let data = try JSONEncoder().encode(Session(windows: [window]))
        let decoded = try JSONDecoder().decode(Session.self, from: data)
        guard case .split(_, let children, let ratios) = decoded.windows[0].tabs[0],
              case .pane(_, let fontSize, let scrollback) = children[0] else { return XCTFail("layout") }
        XCTAssertEqual(ratios, [0.3, 0.7])
        XCTAssertEqual(fontSize, 15)
        XCTAssertEqual(scrollback, "ABC")
        XCTAssertEqual(decoded.windows[0].tabProfiles?.first ?? nil, "Work")
    }

    func testGhosttyTheme() {
        var text = "background = 101010\nforeground = #eeeeee\ncursor-color = #ff0000\nselection-background = 333333\n"
        for index in 0..<16 { text += "palette = \(index)=#0000\(String(format: "%02x", index))\n" }
        let theme = ThemeImporter.parse(Data(text.utf8), name: "Ghost", fileExtension: "")
        XCTAssertEqual(theme?.background, "#101010")
        XCTAssertEqual(theme?.cursor, "#ff0000")
        XCTAssertEqual(theme?.ansi[15], "#00000f")
        XCTAssertEqual(theme?.isDark, true)
    }

    func testBase16Theme() {
        var text = "scheme: \"Sample\"\nauthor: \"x\"\n"
        for index in 0..<16 { text += "base0\(String(index, radix: 16, uppercase: true)): \"f\(String(index, radix: 16))f\(String(index, radix: 16))f\(String(index, radix: 16))\" # note\n" }
        let theme = ThemeImporter.parse(Data(text.utf8), name: "file", fileExtension: "yaml")
        XCTAssertEqual(theme?.name, "Sample")
        XCTAssertEqual(theme?.background, "#f0f0f0")
        XCTAssertEqual(theme?.ansi[1], "#f8f8f8")
        XCTAssertEqual(theme?.isDark, false)
    }

    func testITermTheme() throws {
        var root: [String: Any] = [:]
        func color(_ value: Double) -> [String: Any] {
            ["Red Component": value, "Green Component": 0.0, "Blue Component": 1.0, "Color Space": "sRGB"]
        }
        for index in 0..<16 { root["Ansi \(index) Color"] = color(Double(index) / 15) }
        root["Background Color"] = color(0)
        root["Foreground Color"] = color(1)
        let data = try PropertyListSerialization.data(fromPropertyList: root, format: .xml, options: 0)
        let theme = ThemeImporter.parse(data, name: "Term", fileExtension: "itermcolors")
        XCTAssertEqual(theme?.background, "#0000ff")
        XCTAssertEqual(theme?.foreground, "#ff00ff")
        XCTAssertEqual(theme?.ansi.count, 16)
        XCTAssertNil(ThemeImporter.parse(Data("nonsense".utf8), name: "x", fileExtension: "txt"))
    }

    func testFuzzyScore() {
        func score(_ needle: String, _ haystack: String) -> Int? {
            PaletteModel.score(Array(needle), in: Array(haystack))
        }
        XCTAssertNotNil(score("nwt", "new tab"))
        XCTAssertNil(score("xyz", "new tab"))
        XCTAssertGreaterThan(score("tab", "new tab")!, score("tab", "the amber")!)
        XCTAssertGreaterThan(score("split", "split right")!, score("split", "sample list")!)
    }

    func testPaletteRanksBestMatchFirst() {
        let model = PaletteModel()
        model.items = ["Close Tab", "New Tab", "Theme: Tinta"].map { PaletteItem(title: $0, detail: "", symbol: "", run: {}) }
        model.query = "nwt"
        XCTAssertEqual(model.filtered.first?.title, "New Tab")
        model.query = "tinta"
        XCTAssertEqual(model.filtered.map(\.title), ["Theme: Tinta"])
        model.query = ""
        XCTAssertEqual(model.filtered.count, 3)
    }

    func testVersionComparison() {
        XCTAssertTrue(UpdateChecker.isNewer("0.5.0", than: "0.4.0"))
        XCTAssertTrue(UpdateChecker.isNewer("0.4.1", than: "0.4"))
        XCTAssertFalse(UpdateChecker.isNewer("0.4.0", than: "0.4.0"))
        XCTAssertFalse(UpdateChecker.isNewer("0.3.9", than: "0.4.0"))
        XCTAssertTrue(UpdateChecker.isNewer("0.10.0", than: "0.9.9"))
    }

    func testSSHHostValidation() {
        XCTAssertTrue(SSHHosts.isValidHost("prod-1.example.com"))
        XCTAssertFalse(SSHHosts.isValidHost("-oProxyCommand=x"))
        XCTAssertFalse(SSHHosts.isValidHost("a b"))
        XCTAssertFalse(SSHHosts.isValidHost("host;rm"))
        XCTAssertFalse(SSHHosts.isValidHost("*"))
        XCTAssertFalse(SSHHosts.isValidHost(""))
    }

    func testShellQuoting() {
        XCTAssertEqual(BrisaTerminalView.shellQuoted("/Users/a/plain-file_1.txt"), "/Users/a/plain-file_1.txt")
        XCTAssertEqual(BrisaTerminalView.shellQuoted("/tmp/my file (1).txt"), "/tmp/my\\ file\\ \\(1\\).txt")
        XCTAssertEqual(BrisaTerminalView.shellQuoted("/tmp/a'b$c;d"), "/tmp/a\\'b\\$c\\;d")
        XCTAssertEqual(BrisaTerminalView.shellQuoted("/tmp/a\nb"), "/tmp/ab")
        XCTAssertEqual(BrisaTerminalView.shellQuoted("/tmp/año"), "/tmp/año")
    }

    func testProfiles() {
        var config = Config()
        config.profiles = [
            Config.Profile(["name": "Work", "theme": "Papel", "font_size": 16.0, "match_directory": "/tmp/work"] as [String: Any])!,
            Config.Profile(["name": "Deep", "match_directory": "/tmp/work/deep"] as [String: Any])!,
        ]
        XCTAssertNil(Config.Profile(["theme": "Papel"] as [String: Any]))
        XCTAssertEqual(config.profile(matchingDirectory: "/tmp/work/src")?.name, "Work")
        XCTAssertEqual(config.profile(matchingDirectory: "/tmp/work/deep/x")?.name, "Deep")
        XCTAssertNil(config.profile(matchingDirectory: "/tmp/workshop"))
        let applied = config.applying(config.profile(named: "Work"))
        XCTAssertEqual(applied.fontSize, 16)
        XCTAssertEqual(Config.hexString(applied.background), "#f5f1e8")
        XCTAssertEqual(Config.hexString(config.background), "#12161b")
    }

    func testConfigChoices() {
        var config = Config()
        XCTAssertNil(config.optionMetaSide)
        config.optionAsMeta = "left"
        XCTAssertEqual(config.optionMetaSide, .left)
        XCTAssertEqual(config.themeForAppearance(isDark: false)?.name, "Papel")
        XCTAssertEqual(config.themeForAppearance(isDark: true)?.name, "Bruma")
    }

    func testReleaseParsing() {
        let digest = String(repeating: "ab", count: 32)
        let fields: [String: Any] = [
            "tag_name": "v0.6.0",
            "html_url": "https://github.com/KevinArce98/brisa/releases/tag/v0.6.0",
            "assets": [[
                "name": "Brisa-0.6.0.dmg",
                "browser_download_url": "https://github.com/KevinArce98/brisa/releases/download/v0.6.0/Brisa-0.6.0.dmg",
                "digest": "sha256:" + digest,
                "size": 6_000_000,
            ]],
        ]
        let release = ReleaseInfo.parse(fields)
        XCTAssertEqual(release?.version, "0.6.0")
        XCTAssertEqual(release?.sha256, digest)
        XCTAssertEqual(release?.size, 6_000_000)
        XCTAssertEqual(release?.canBeInstalled, true)

        var foreign = fields
        foreign["assets"] = [[
            "name": "Brisa-0.6.0.dmg",
            "browser_download_url": "https://example.com/Brisa-0.6.0.dmg",
            "digest": "sha256:" + digest,
        ]]
        XCTAssertEqual(ReleaseInfo.parse(foreign)?.canBeInstalled, false)

        var noDigest = fields
        noDigest["assets"] = [["name": "Brisa-0.6.0.dmg", "browser_download_url": "https://github.com/KevinArce98/brisa/releases/download/v0.6.0/Brisa-0.6.0.dmg"]]
        XCTAssertEqual(ReleaseInfo.parse(noDigest)?.canBeInstalled, false)

        XCTAssertNil(ReleaseInfo.parse(["tag_name": "v1.0; rm -rf"]))
    }

    func testDirectoryReportsFromThisMachine() {
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        XCTAssertEqual(Pane.filePath(fromDirectoryReport: "file://" + home), home)
        XCTAssertEqual(Pane.filePath(fromDirectoryReport: "file://localhost" + home), home)
        for name in Pane.localHostNames() {
            XCTAssertEqual(Pane.filePath(fromDirectoryReport: "file://\(name)" + home), home, name)
        }
        XCTAssertNil(Pane.filePath(fromDirectoryReport: "file://remote-server.example" + home))
        XCTAssertNil(Pane.filePath(fromDirectoryReport: "file:///no/such/folder"))
    }
}
