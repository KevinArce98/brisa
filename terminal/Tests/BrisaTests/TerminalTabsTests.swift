import AppKit
import XCTest
@testable import Brisa

@MainActor
final class TerminalTabsTests: XCTestCase {
    private var config = Config()
    private var windows: [TerminalWindowController] = []

    override func setUp() async throws {
        config = Config()
        config.resetBindings()
        config.shell = "/bin/cat"
        config.confirmClose = false
    }

    override func tearDown() async throws {
        windows.forEach { $0.close() }
        windows = []
    }

    private func makeWindow(_ titles: [String]) -> TerminalWindowController {
        let host = TerminalWindowController(config: config, frame: NSRect(x: 100, y: 100, width: 900, height: 560))
        for title in titles {
            let tab = TerminalTab(layout: .pane(directory: "/tmp"), config: config)
            tab.customTitle = title
            host.add(tab)
        }
        windows.append(host)
        return host
    }

    private func titles(_ host: TerminalWindowController) -> [String] {
        host.tabs.map(\.title)
    }

    func testOnlyTheSelectedTabIsShown() {
        let host = makeWindow(["one", "two", "three"])
        XCTAssertEqual(host.selectedTab?.title, "three")
        host.selectTab(at: 1)
        XCTAssertTrue(host.tabs[1].isSelected)
        XCTAssertEqual(host.tabs.map(\.container.isHidden), [true, false, true])
        XCTAssertEqual(host.window?.title, "two")
    }

    func testClosingTheSelectedTabSelectsTheOneThatTakesItsPlace() {
        let host = makeWindow(["one", "two", "three"])
        host.selectTab(at: 1)
        host.close(host.tabs[1])
        XCTAssertEqual(titles(host), ["one", "three"])
        XCTAssertEqual(host.selectedTab?.title, "three")

        var closedWindow = false
        host.onClose = { _ in closedWindow = true }
        host.close(host.tabs[1])
        host.close(host.tabs[0])
        XCTAssertTrue(closedWindow)
        XCTAssertTrue(host.tabs.isEmpty)
    }

    func testClosingTheLastPaneClosesOnlyItsTab() {
        let host = makeWindow(["one", "two"])
        let closing = host.tabs[0]
        closing.closeActivePane()
        XCTAssertEqual(titles(host), ["two"])
        XCTAssertNil(closing.host.flatMap { $0.tabs.firstIndex(of: closing) })
    }

    func testNewTabsOpenNextToTheirParent() {
        let host = makeWindow(["one", "two", "three"])
        let tab = TerminalTab(layout: .pane(directory: "/tmp"), config: config)
        tab.customTitle = "new"
        host.add(tab, after: host.tabs[0])
        XCTAssertEqual(titles(host), ["one", "new", "two", "three"])
        XCTAssertTrue(tab.isSelected)
    }

    func testReorderingFollowsIntoTheSavedSession() {
        let host = makeWindow(["one", "two", "three"])
        host.selectTab(at: 0)
        host.moveTab(from: 0, to: 2)
        XCTAssertEqual(titles(host), ["two", "three", "one"])
        let saved = host.sessionWindow(savingScrollback: false)
        XCTAssertEqual(saved.tabNames, ["two", "three", "one"])
        XCTAssertEqual(saved.selectedTab, 2)
        XCTAssertEqual(saved.tabs.count, 3)
    }

    func testTheTabBarAppearsWithTwoTabsAndMovesToTheSide() throws {
        let host = makeWindow(["one"])
        let window = try XCTUnwrap(host.window)
        XCTAssertTrue(window.titlebarAccessoryViewControllers.isEmpty)

        host.add(TerminalTab(layout: .pane(directory: "/tmp"), config: config))
        XCTAssertEqual(window.titlebarAccessoryViewControllers.count, 1)
        XCTAssertEqual(host.tabStrip.items.count, 2)
        XCTAssertEqual(host.tabStrip.selectedIndex, 1)

        config.tabPosition = "side"
        config.tabSidebarWidth = 240
        host.apply(config)
        XCTAssertTrue(window.titlebarAccessoryViewControllers.isEmpty)
        XCTAssertTrue(host.tabStrip.superview === window.contentView)
        window.contentView?.layoutSubtreeIfNeeded()
        XCTAssertEqual(host.tabStrip.frame.width, 240)

        host.setSidebarWidth(300)
        window.contentView?.layoutSubtreeIfNeeded()
        XCTAssertEqual(host.tabStrip.frame.width, 300)
    }

    func testTheBarCanStayVisibleWithOneTab() throws {
        config.alwaysShowTabBar = true
        let host = makeWindow(["one"])
        XCTAssertEqual(host.window?.titlebarAccessoryViewControllers.count, 1)
        XCTAssertEqual(host.tabStrip.items.map(\.title), ["one"])
    }

    func testQuickTerminalsNeverShowTabs() {
        config.alwaysShowTabBar = true
        let host = TerminalWindowController(config: config, frame: nil, isQuickTerminal: true)
        windows.append(host)
        host.add(TerminalTab(layout: .pane(directory: "/tmp"), config: config, isQuickTerminal: true))
        XCTAssertEqual(host.window?.titlebarAccessoryViewControllers.count, 0)
    }

    func testTabColorShowsInTheStrip() {
        let host = makeWindow(["one", "two"])
        host.tabs[0].setTabColor(named: "verde")
        XCTAssertEqual(host.tabStrip.items[0].activity, .marked(.systemGreen))
        XCTAssertEqual(host.tabStrip.items[1].activity, .idle)
    }

    func testStripMenuOffersTabActions() throws {
        let host = makeWindow(["one", "two"])
        let menu = try XCTUnwrap(host.tabStrip(host.tabStrip, menuForItemAt: 0))
        XCTAssertEqual(menu.items.filter { !$0.isSeparatorItem }.count, 4)
    }

    func testNumberShortcutsReachTheLastTab() {
        XCTAssertEqual(TabShortcuts.index(forTabNumber: 1, tabCount: 3), 0)
        XCTAssertEqual(TabShortcuts.index(forTabNumber: 9, tabCount: 3), 2)
        XCTAssertNil(TabShortcuts.index(forTabNumber: 4, tabCount: 3))
    }

    func testBadgesFollowTheConfiguredShortcuts() {
        XCTAssertEqual(TabShortcuts.badges(for: config, tabCount: 3, holding: .command), ["⌘1", "⌘2", "⌘3"])

        let twelve = TabShortcuts.badges(for: config, tabCount: 12, holding: .command)
        XCTAssertEqual(twelve[7], "⌘8")
        XCTAssertNil(twelve[8])
        XCTAssertEqual(twelve[11], "⌘9")
        XCTAssertEqual(TabShortcuts.badges(for: config, tabCount: 3, holding: .control), [nil, nil, nil])

        config.removeBinding(chord: "cmd+1")
        config.setBinding(chord: "ctrl+1", text: "tab_1")
        XCTAssertEqual(TabShortcuts.badges(for: config, tabCount: 2, holding: .control), ["⌃1", nil])
        XCTAssertEqual(TabShortcuts.badges(for: config, tabCount: 2, holding: .command), [nil, "⌘2"])
        XCTAssertTrue(TabShortcuts.badgeModifiers(for: config).contains(NSEvent.ModifierFlags.control.rawValue))
    }

    func testDraggingATabReordersWithoutReplacingItsView() throws {
        let host = makeWindow(["one", "two", "three"])
        let strip = host.tabStrip
        strip.layoutSubtreeIfNeeded()
        func itemViews(in view: NSView) -> [TabItemView] {
            view.subviews.flatMap { ($0 as? TabItemView).map { [$0] } ?? itemViews(in: $0) }
        }
        let views = itemViews(in: strip)
        let dragged = try XCTUnwrap(views.first { $0.item.title == "one" })
        let target = try XCTUnwrap(views.first { $0.item.title == "three" })
        let end = target.convert(NSPoint(x: target.bounds.maxX - 4, y: target.bounds.midY), to: nil)
        dragged.onDrag?(dragged.index, end)
        XCTAssertEqual(titles(host), ["two", "three", "one"])
        XCTAssertEqual(dragged.index, 2)
        XCTAssertTrue(dragged.superview != nil)
    }
}
