import AppKit

final class QuickTerminalWindow: NSWindow {
    override func constrainFrameRect(_ frameRect: NSRect, to screen: NSScreen?) -> NSRect { frameRect }
}

enum TabShortcuts {
    static func index(forTabNumber number: Int, tabCount: Int) -> Int? {
        let index = number == 9 ? tabCount - 1 : number - 1
        return (0..<tabCount).contains(index) ? index : nil
    }

    static func modifiers(of chord: String) -> NSEvent.ModifierFlags {
        let names = chord.hasSuffix("++") ? chord.dropLast(2).split(separator: "+") : chord.split(separator: "+").dropLast()
        var flags: NSEvent.ModifierFlags = []
        for name in names {
            switch name {
            case "cmd": flags.insert(.command)
            case "opt": flags.insert(.option)
            case "ctrl": flags.insert(.control)
            case "shift": flags.insert(.shift)
            default: break
            }
        }
        return flags
    }

    static func badges(for config: Config, tabCount: Int, holding modifiers: NSEvent.ModifierFlags) -> [String?] {
        var badges = [String?](repeating: nil, count: tabCount)
        guard !modifiers.isEmpty else { return badges }
        for number in 1...9 {
            guard let chord = config.firstChord(for: "tab_\(number)"), self.modifiers(of: chord) == modifiers,
                  let index = index(forTabNumber: number, tabCount: tabCount), badges[index] == nil else { continue }
            badges[index] = SettingsModel.display(chord)
        }
        return badges
    }

    static func badgeModifiers(for config: Config) -> Set<UInt> {
        Set((1...9).compactMap { config.firstChord(for: "tab_\($0)").map { modifiers(of: $0).rawValue } })
    }
}

final class TerminalWindowController: NSWindowController, NSWindowDelegate, TabStripDelegate {
    let isQuickTerminal: Bool
    private(set) var tabs: [TerminalTab] = []
    private(set) weak var selectedTab: TerminalTab?
    var closeIsConfirmed = false

    var onClose: ((TerminalWindowController) -> Void)?
    var onNewTabRequest: ((TerminalTab) -> Void)?
    var onResignKey: ((TerminalWindowController) -> Void)?
    var onStateChange: (() -> Void)?
    var onSidebarWidthChange: ((Double) -> Void)?

    private var config: Config
    private let blurView = NSVisualEffectView()
    private let tintView = NSView()
    private let titleLabel = NSTextField(labelWithString: "")
    private let content = NSView()
    let tabStrip = TabStripView()
    private let topAccessory = NSTitlebarAccessoryViewController()
    private var contentLeading: NSLayoutConstraint?
    private var sidebarConstraints: [NSLayoutConstraint] = []
    private var responderObservation: NSKeyValueObservation?
    private var modifierMonitor: Any?
    private var badgeTimer: Timer?

    init(config: Config, frame savedFrame: NSRect?, isQuickTerminal: Bool = false) {
        self.config = config
        self.isQuickTerminal = isQuickTerminal
        let frame = NSRect(x: 0, y: 0, width: 920, height: 580)
        let window = (isQuickTerminal ? QuickTerminalWindow.self : NSWindow.self).init(
            contentRect: frame,
            styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
            backing: .buffered,
            defer: false
        )
        window.tabbingMode = .disallowed
        if isQuickTerminal {
            window.level = .floating
            window.collectionBehavior = [.moveToActiveSpace, .fullScreenAuxiliary]
        }
        window.title = "Brisa"
        window.titlebarAppearsTransparent = true
        window.titleVisibility = .hidden
        window.minSize = NSSize(width: 320, height: 200)
        window.isReleasedWhenClosed = false
        super.init(window: window)
        window.delegate = self

        installViews(in: window)
        if let savedFrame, savedFrame.width >= 320, savedFrame.height >= 200 {
            window.setFrame(savedFrame, display: false)
        } else {
            window.center()
        }
        applyConfig()

        responderObservation = window.observe(\.firstResponder) { [weak self] _, _ in
            DispatchQueue.main.async {
                self?.selectedTab?.panes.forEach { $0.clearSearchHighlightIfFindClosed() }
            }
        }
        modifierMonitor = NSEvent.addLocalMonitorForEvents(matching: .flagsChanged) { [weak self] event in
            self?.modifiersChanged(event)
            return event
        }
    }

    required init?(coder: NSCoder) { nil }

    deinit {
        if let modifierMonitor { NSEvent.removeMonitor(modifierMonitor) }
    }

    private func installViews(in window: NSWindow) {
        let backdrop = NSView(frame: window.contentLayoutRect)
        window.contentView = backdrop
        blurView.blendingMode = .behindWindow
        blurView.state = .active
        tintView.wantsLayer = true
        for layer in [blurView, tintView] {
            layer.frame = backdrop.bounds
            layer.autoresizingMask = [.width, .height]
            backdrop.addSubview(layer)
        }

        content.translatesAutoresizingMaskIntoConstraints = false
        backdrop.addSubview(content)
        let top = (window.contentLayoutGuide as? NSLayoutGuide)?.topAnchor ?? backdrop.topAnchor
        let leading = content.leadingAnchor.constraint(equalTo: backdrop.leadingAnchor)
        contentLeading = leading
        NSLayoutConstraint.activate([
            leading,
            content.trailingAnchor.constraint(equalTo: backdrop.trailingAnchor),
            content.bottomAnchor.constraint(equalTo: backdrop.bottomAnchor),
            content.topAnchor.constraint(equalTo: top),
        ])

        tabStrip.delegate = self
        if let titlebar = window.standardWindowButton(.closeButton)?.superview {
            titleLabel.font = NSFont.systemFont(ofSize: 12, weight: .medium)
            titleLabel.translatesAutoresizingMaskIntoConstraints = false
            titlebar.addSubview(titleLabel)
            NSLayoutConstraint.activate([
                titleLabel.centerXAnchor.constraint(equalTo: titlebar.centerXAnchor),
                titleLabel.centerYAnchor.constraint(equalTo: titlebar.centerYAnchor),
            ])
        }
    }

    private var placement: String {
        isQuickTerminal ? "hidden" : config.tabPosition
    }

    private var tabBarIsVisible: Bool {
        !isQuickTerminal && (tabs.count > 1 || config.alwaysShowTabBar)
    }

    func apply(_ newConfig: Config) {
        config = newConfig
        applyConfig()
        tabs.forEach { $0.apply(newConfig) }
    }

    private func applyConfig() {
        applyAppearance()
        layoutTabBar()
    }

    private func applyAppearance() {
        guard let window else { return }
        let appearanceConfig = selectedTab?.config ?? config
        window.isOpaque = !appearanceConfig.isTranslucent
        window.appearance = NSAppearance(named: appearanceConfig.usesDarkBackground ? .darkAqua : .aqua)
        blurView.material = appearanceConfig.usesDarkBackground ? .hudWindow : .underWindowBackground
        window.backgroundColor = appearanceConfig.isTranslucent ? .clear : appearanceConfig.background
        blurView.isHidden = !appearanceConfig.isTranslucent
        tintView.layer?.backgroundColor = appearanceConfig.background.withAlphaComponent(appearanceConfig.backgroundOpacity).cgColor
        titleLabel.textColor = appearanceConfig.foreground.withAlphaComponent(0.45)
        tabStrip.foreground = appearanceConfig.foreground
    }

    private func layoutTabBar() {
        guard let window, let backdrop = window.contentView else { return }
        NSLayoutConstraint.deactivate(sidebarConstraints)
        sidebarConstraints = []
        let visible = tabBarIsVisible

        if visible && placement == "top" {
            if !window.titlebarAccessoryViewControllers.contains(topAccessory) {
                tabStrip.removeFromSuperview()
                tabStrip.translatesAutoresizingMaskIntoConstraints = true
                tabStrip.frame = NSRect(x: 0, y: 0, width: window.frame.width, height: 34)
                tabStrip.autoresizingMask = [.width]
                topAccessory.view = tabStrip
                topAccessory.layoutAttribute = .bottom
                topAccessory.fullScreenMinHeight = 34
                window.addTitlebarAccessoryViewController(topAccessory)
            }
            tabStrip.orientation = .horizontal
            topAccessory.isHidden = false
        } else if let index = window.titlebarAccessoryViewControllers.firstIndex(of: topAccessory) {
            window.removeTitlebarAccessoryViewController(at: index)
        }

        if visible && placement == "side" {
            tabStrip.orientation = .vertical
            if tabStrip.superview !== backdrop {
                tabStrip.removeFromSuperview()
                tabStrip.translatesAutoresizingMaskIntoConstraints = false
                backdrop.addSubview(tabStrip)
            }
            let top = (window.contentLayoutGuide as? NSLayoutGuide)?.topAnchor ?? backdrop.topAnchor
            let width = CGFloat(config.tabSidebarWidth)
            sidebarConstraints = [
                tabStrip.leadingAnchor.constraint(equalTo: backdrop.leadingAnchor),
                tabStrip.topAnchor.constraint(equalTo: top),
                tabStrip.bottomAnchor.constraint(equalTo: backdrop.bottomAnchor),
                tabStrip.widthAnchor.constraint(equalToConstant: width),
            ]
            NSLayoutConstraint.activate(sidebarConstraints)
            contentLeading?.constant = width
        } else {
            if tabStrip.superview === backdrop { tabStrip.removeFromSuperview() }
            contentLeading?.constant = 0
        }
        titleLabel.isHidden = visible && placement == "top"
        refreshStrip()
    }

    func add(_ tab: TerminalTab, after anchor: TerminalTab? = nil, selecting: Bool = true) {
        tab.host = self
        let index = anchor.flatMap { tabs.firstIndex(of: $0) }.map { $0 + 1 } ?? tabs.count
        tabs.insert(tab, at: index)
        window?.contentView?.layoutSubtreeIfNeeded()
        tab.container.frame = content.bounds
        tab.container.isHidden = true
        content.addSubview(tab.container)
        if selecting || selectedTab == nil {
            select(tab)
        }
        layoutTabBar()
        onStateChange?()
    }

    func select(_ tab: TerminalTab) {
        guard tabs.contains(tab) else { return }
        let previous = selectedTab
        selectedTab = tab
        if previous !== tab {
            previous?.container.isHidden = true
            tab.container.isHidden = false
            tab.container.frame = content.bounds
            tab.panes.forEach { $0.terminal.needsDisplay = true }
        }
        applyAppearance()
        if window?.isKeyWindow == true || previous == nil || previous !== tab {
            tab.focusActivePane()
        }
        tab.markSeen()
        refreshStrip()
        if previous !== tab { onStateChange?() }
    }

    func selectTab(at index: Int) {
        guard tabs.indices.contains(index) else { return }
        select(tabs[index])
    }

    func selectAdjacentTab(forward: Bool) {
        guard tabs.count > 1, let selectedTab, let index = tabs.firstIndex(of: selectedTab) else { return }
        selectTab(at: (index + (forward ? 1 : tabs.count - 1)) % tabs.count)
    }

    func moveTab(from source: Int, to destination: Int) {
        guard tabs.indices.contains(source), tabs.indices.contains(destination), source != destination else { return }
        let tab = tabs.remove(at: source)
        tabs.insert(tab, at: destination)
        refreshStrip()
        onStateChange?()
    }

    func close(_ tab: TerminalTab, confirmed: Bool = false) {
        guard let index = tabs.firstIndex(of: tab) else { return }
        guard confirmed || tab.confirmClosing(tab.panes) else { return }
        guard tabs.count > 1 else {
            closeIsConfirmed = true
            window?.close()
            return
        }
        tabs.remove(at: index)
        tab.container.removeFromSuperview()
        tab.terminate()
        if selectedTab === tab || selectedTab == nil {
            selectedTab = nil
            select(tabs[min(index, tabs.count - 1)])
        }
        layoutTabBar()
        onStateChange?()
    }

    func closeOtherTabs(than kept: TerminalTab) {
        let others = tabs.filter { $0 !== kept }
        guard config.confirmClose == false
                || CloseConfirmation.confirm(commands: others.flatMap(\.runningCommands)) else { return }
        others.forEach { close($0, confirmed: true) }
    }

    func tabDidChange(_ tab: TerminalTab) {
        if tab === selectedTab {
            window?.title = tab.title
            titleLabel.stringValue = tab.title
        }
        refreshStrip()
    }

    func tabConfigDidChange(_ tab: TerminalTab) {
        if tab === selectedTab { applyAppearance() }
    }

    private func refreshStrip() {
        guard tabBarIsVisible else { return }
        let items = tabs.map { TabStripItem(id: ObjectIdentifier($0), title: $0.title, activity: $0.activity) }
        tabStrip.update(items: items, selectedIndex: selectedTab.flatMap { tabs.firstIndex(of: $0) } ?? 0)
    }

    func sessionWindow(savingScrollback: Bool) -> SessionWindow {
        SessionWindow(
            frame: NSStringFromRect(window?.frame ?? .zero),
            tabs: tabs.map { $0.snapshot(savingScrollback: savingScrollback) },
            selectedTab: selectedTab.flatMap { tabs.firstIndex(of: $0) } ?? 0,
            tabNames: tabs.map(\.customTitle),
            tabColors: tabs.map(\.tabColorName),
            tabProfiles: tabs.map { $0.profileIsManual ? $0.profileName : nil }
        )
    }

    private func modifiersChanged(_ event: NSEvent) {
        badgeTimer?.invalidate()
        badgeTimer = nil
        tabStrip.showBadges([])
        guard event.window === window, window?.isKeyWindow == true, tabBarIsVisible else { return }
        let held = event.modifierFlags.intersection([.command, .option, .control, .shift])
        guard TabShortcuts.badgeModifiers(for: config).contains(held.rawValue) else { return }
        badgeTimer = Timer.scheduledTimer(withTimeInterval: 1, repeats: false) { [weak self] _ in
            guard let self else { return }
            self.tabStrip.showBadges(TabShortcuts.badges(for: self.config, tabCount: self.tabs.count, holding: held))
        }
    }

    func tabStrip(_ strip: TabStripView, didSelectItemAt index: Int) {
        selectTab(at: index)
    }

    func tabStrip(_ strip: TabStripView, didCloseItemAt index: Int) {
        guard tabs.indices.contains(index) else { return }
        close(tabs[index])
    }

    func tabStrip(_ strip: TabStripView, didMoveItemFrom source: Int, to destination: Int) {
        moveTab(from: source, to: destination)
    }

    func tabStripDidRequestNewTab(_ strip: TabStripView) {
        if let selectedTab { onNewTabRequest?(selectedTab) }
    }

    func tabStrip(_ strip: TabStripView, isResizingSidebarTo width: CGFloat) {
        setSidebarWidth(Double(width.rounded()))
    }

    func tabStripDidFinishResizingSidebar(_ strip: TabStripView) {
        onSidebarWidthChange?(config.tabSidebarWidth)
    }

    func setSidebarWidth(_ width: Double) {
        guard width != config.tabSidebarWidth || contentLeading?.constant != CGFloat(width) else { return }
        config.tabSidebarWidth = width
        layoutTabBar()
    }

    func tabStrip(_ strip: TabStripView, menuForItemAt index: Int) -> NSMenu? {
        guard tabs.indices.contains(index) else { return nil }
        let tab = tabs[index]
        let menu = NSMenu()
        menu.addItem(ClosureMenuItem(title: localized("Renombrar…", "Rename…")) { [weak self, weak tab] in
            guard let tab else { return }
            self?.select(tab)
            tab.promptForTabName()
        })
        let colors = NSMenuItem(title: localized("Color", "Color"), action: nil, keyEquivalent: "")
        let colorMenu = NSMenu()
        for name in TabColor.names {
            let item = ClosureMenuItem(title: TabColor.displayName(of: name).capitalized) { [weak tab] in
                tab?.setTabColor(named: name)
            }
            item.state = tab.tabColorName == name ? .on : .off
            colorMenu.addItem(item)
        }
        colorMenu.addItem(.separator())
        colorMenu.addItem(ClosureMenuItem(title: localized("Ninguno", "None")) { [weak tab] in
            tab?.setTabColor(named: nil)
        })
        colors.submenu = colorMenu
        menu.addItem(colors)
        menu.addItem(.separator())
        menu.addItem(ClosureMenuItem(title: localized("Cerrar pestaña", "Close Tab")) { [weak self, weak tab] in
            guard let tab else { return }
            self?.close(tab)
        })
        let others = ClosureMenuItem(title: localized("Cerrar las demás pestañas", "Close Other Tabs")) { [weak self, weak tab] in
            guard let tab else { return }
            self?.closeOtherTabs(than: tab)
        }
        others.isEnabled = tabs.count > 1
        menu.addItem(others)
        menu.autoenablesItems = false
        return menu
    }

    func windowDidBecomeKey(_ notification: Notification) {
        if selectedTab?.focusedTerminal == nil {
            selectedTab?.focusActivePane()
        }
        selectedTab?.markSeen()
    }

    func windowDidResignKey(_ notification: Notification) {
        badgeTimer?.invalidate()
        tabStrip.showBadges([])
        onResignKey?(self)
    }

    func windowShouldClose(_ sender: NSWindow) -> Bool {
        closeIsConfirmed || !config.confirmClose
            || CloseConfirmation.confirm(commands: tabs.flatMap(\.runningCommands))
    }

    func windowDidResize(_ notification: Notification) {
        onStateChange?()
    }

    func windowDidMove(_ notification: Notification) {
        onStateChange?()
    }

    func windowWillClose(_ notification: Notification) {
        let closing = tabs
        tabs = []
        selectedTab = nil
        closing.forEach { $0.terminate() }
        if let modifierMonitor { NSEvent.removeMonitor(modifierMonitor) }
        modifierMonitor = nil
        onClose?(self)
    }
}
