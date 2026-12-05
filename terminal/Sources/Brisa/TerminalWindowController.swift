import AppKit
import SwiftTerm

final class PaneSplitView: NSSplitView {
    override var dividerColor: NSColor { NSColor(white: 1, alpha: 0.14) }
    override var dividerThickness: CGFloat { 1 }
}

final class QuickTerminalWindow: NSWindow {
    override func constrainFrameRect(_ frameRect: NSRect, to screen: NSScreen?) -> NSRect { frameRect }
}

final class TerminalWindowController: NSWindowController, NSWindowDelegate, NSSplitViewDelegate, PaneOwner {
    var config: Config
    private var baseConfig: Config
    var profileName: String?
    var profileIsManual = false
    var isBroadcasting = false
    var hasUnseenBell = false
    private var savedRatios: [ObjectIdentifier: [Double]] = [:]
    private var includesScrollbackInSnapshot = false
    private var restoresScrollback = false
    let container: NSView
    let isQuickTerminal: Bool
    var customTitle: String?
    var tabColorName: String?
    var hasUnseenFailure = false
    var closeIsConfirmed = false
    weak var zoomedPane: Pane?
    var dividerPositionsBeforeZoom: [ObjectIdentifier: [CGFloat]] = [:]
    private var responderObservation: NSKeyValueObservation?
    private let blurView = NSVisualEffectView()
    private let tintView = NSView()
    private let titleLabel = NSTextField(labelWithString: "")
    private weak var lastActivePane: Pane?

    var onClose: ((TerminalWindowController) -> Void)?
    var onNewTabRequest: ((TerminalWindowController) -> Void)?
    var onStateChange: (() -> Void)?
    var onCommandFinished: ((TerminalWindowController, Pane, String, Int, Int) -> Void)?
    var onProgramNotification: ((Pane, String, String) -> Void)?
    var onProgressChange: (() -> Void)?
    var onResignKey: ((TerminalWindowController) -> Void)?
    private var pendingInitialCommand: String?

    init(
        layout: LayoutNode,
        config: Config,
        frame savedFrame: NSRect?,
        isQuickTerminal: Bool = false,
        profileName: String? = nil,
        initialCommand: String? = nil,
        restoresScrollback: Bool = false
    ) {
        baseConfig = config
        self.profileName = profileName
        profileIsManual = profileName != nil
        let profile = config.profile(named: profileName)
        self.config = config.applying(profile)
        self.isQuickTerminal = isQuickTerminal
        self.restoresScrollback = restoresScrollback
        pendingInitialCommand = initialCommand
        tabColorName = profile?.tabColor
        let frame = NSRect(x: 0, y: 0, width: 920, height: 580)
        container = NSView(frame: frame)
        let backdrop = NSView(frame: frame)

        let window = (isQuickTerminal ? QuickTerminalWindow.self : NSWindow.self).init(
            contentRect: frame,
            styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
            backing: .buffered,
            defer: false
        )
        window.tabbingMode = isQuickTerminal ? .disallowed : .preferred
        window.tabbingIdentifier = "brisa.terminal"
        if isQuickTerminal {
            window.level = .floating
            window.collectionBehavior = [.moveToActiveSpace, .fullScreenAuxiliary]
        }
        window.title = "Brisa"
        window.titlebarAppearsTransparent = true
        window.titleVisibility = .hidden
        window.appearance = NSAppearance(named: .darkAqua)
        window.minSize = NSSize(width: 320, height: 200)
        window.contentView = backdrop

        super.init(window: window)
        window.delegate = self
        installBackdrop(in: backdrop, window: window)
        installTitleLabel(in: window)
        applyWindowAppearance()

        if let savedFrame, savedFrame.width >= 320, savedFrame.height >= 200 {
            window.setFrame(savedFrame, display: false)
        } else {
            window.center()
        }

        let root = buildView(for: layout)
        root.frame = container.bounds
        root.autoresizingMask = [.width, .height]
        container.addSubview(root)
        lastActivePane = panes.first
        updateTitle()
        responderObservation = window.observe(\.firstResponder) { [weak self] _, _ in
            DispatchQueue.main.async {
                self?.panes.forEach { $0.clearSearchHighlightIfFindClosed() }
            }
        }
        DispatchQueue.main.async { [weak self] in
            self?.equalizeAllSplits()
            self?.applyAutomaticProfile()
        }
    }

    private func installBackdrop(in backdrop: NSView, window: NSWindow) {
        blurView.material = .hudWindow
        blurView.blendingMode = .behindWindow
        blurView.state = .active
        tintView.wantsLayer = true

        for layer in [blurView, tintView] {
            layer.frame = backdrop.bounds
            layer.autoresizingMask = [.width, .height]
            backdrop.addSubview(layer)
        }

        container.translatesAutoresizingMaskIntoConstraints = false
        backdrop.addSubview(container)
        var constraints = [
            container.leadingAnchor.constraint(equalTo: backdrop.leadingAnchor),
            container.trailingAnchor.constraint(equalTo: backdrop.trailingAnchor),
            container.bottomAnchor.constraint(equalTo: backdrop.bottomAnchor),
        ]
        if let contentGuide = window.contentLayoutGuide as? NSLayoutGuide {
            constraints.append(container.topAnchor.constraint(equalTo: contentGuide.topAnchor))
        } else {
            constraints.append(container.topAnchor.constraint(equalTo: backdrop.topAnchor, constant: 28))
        }
        NSLayoutConstraint.activate(constraints)
        backdrop.layoutSubtreeIfNeeded()
    }

    private func installTitleLabel(in window: NSWindow) {
        guard let titlebar = window.standardWindowButton(.closeButton)?.superview else { return }
        titleLabel.font = NSFont.systemFont(ofSize: 12, weight: .medium)
        titleLabel.translatesAutoresizingMaskIntoConstraints = false
        titlebar.addSubview(titleLabel)
        NSLayoutConstraint.activate([
            titleLabel.centerXAnchor.constraint(equalTo: titlebar.centerXAnchor),
            titleLabel.centerYAnchor.constraint(equalTo: titlebar.centerYAnchor),
        ])
    }

    private func applyWindowAppearance() {
        guard let window else { return }
        window.isOpaque = !config.isTranslucent
        window.appearance = NSAppearance(named: config.usesDarkBackground ? .darkAqua : .aqua)
        blurView.material = config.usesDarkBackground ? .hudWindow : .underWindowBackground
        window.backgroundColor = config.isTranslucent ? .clear : config.background
        blurView.isHidden = !config.isTranslucent
        tintView.layer?.backgroundColor = config.background.withAlphaComponent(config.backgroundOpacity).cgColor
        titleLabel.textColor = config.foreground.withAlphaComponent(0.45)
    }

    func updateTitle() {
        let baseTitle = customTitle ?? activePane?.title ?? "Brisa"
        let title = isBroadcasting ? "⦿ " + baseTitle : baseTitle
        window?.title = title
        titleLabel.stringValue = title
        titleLabel.isHidden = (window?.tabGroup?.windows.count ?? 1) > 1
    }

    required init?(coder: NSCoder) { nil }

    var panes: [Pane] {
        container.subviews.first.map(collectPanes) ?? []
    }

    var activePane: Pane? {
        if let focused = (window?.firstResponder as? BrisaTerminalView)?.superview as? Pane {
            return focused
        }
        return lastActivePane ?? panes.first
    }

    var focusedTerminal: BrisaTerminalView? {
        window?.firstResponder as? BrisaTerminalView
    }

    private func collectPanes(in view: NSView) -> [Pane] {
        if let pane = view as? Pane { return [pane] }
        if let split = view as? PaneSplitView { return split.arrangedSubviews.flatMap(collectPanes) }
        return []
    }

    private func makePane(directory: String?, fontSize: Double? = nil, scrollback: String? = nil) -> Pane {
        let pane = Pane(
            directory: directory,
            config: config,
            fontSize: fontSize.map { CGFloat($0) },
            scrollbackID: restoresScrollback ? scrollback : nil,
            initialCommand: pendingInitialCommand
        )
        pendingInitialCommand = nil
        pane.owner = self
        pane.isBroadcasting = isBroadcasting
        return pane
    }

    private func makeSplit(sideBySide: Bool) -> PaneSplitView {
        let split = PaneSplitView()
        split.isVertical = sideBySide
        split.dividerStyle = .thin
        split.delegate = self
        split.autoresizingMask = [.width, .height]
        return split
    }

    private func buildView(for layout: LayoutNode) -> NSView {
        switch layout {
        case .pane(let directory, let fontSize, let scrollback):
            return makePane(directory: directory, fontSize: fontSize, scrollback: scrollback)
        case .split(let sideBySide, let children, let ratios):
            guard children.count > 1 else {
                return children.first.map(buildView) ?? makePane(directory: nil)
            }
            let split = makeSplit(sideBySide: sideBySide)
            for child in children {
                split.addArrangedSubview(buildView(for: child))
            }
            if let ratios, ratios.count == children.count, ratios.allSatisfy({ $0 > 0.02 && $0 < 1 }) {
                savedRatios[ObjectIdentifier(split)] = ratios
            }
            return split
        }
    }

    func snapshot(savingScrollback: Bool = false) -> LayoutNode {
        includesScrollbackInSnapshot = savingScrollback
        defer { includesScrollbackInSnapshot = false }
        return container.subviews.first.map(snapshot) ?? .pane(directory: nil)
    }

    private func snapshot(of view: NSView) -> LayoutNode {
        if let split = view as? PaneSplitView {
            let lengths = split.arrangedSubviews.map { Double(split.isVertical ? $0.frame.width : $0.frame.height) }
            let total = lengths.reduce(0, +)
            return .split(
                sideBySide: split.isVertical,
                children: split.arrangedSubviews.map(snapshot),
                ratios: total > 0 && zoomedPane == nil ? lengths.map { ($0 / total * 10_000).rounded() / 10_000 } : nil
            )
        }
        guard let pane = view as? Pane else { return .pane(directory: nil) }
        if includesScrollbackInSnapshot {
            pane.saveScrollback()
        }
        return .pane(
            directory: pane.currentDirectory,
            fontSize: pane.fontSizeOverride.map { Double($0) },
            scrollback: includesScrollbackInSnapshot ? pane.paneID : nil
        )
    }

    private func equalize(_ split: PaneSplitView) {
        split.layoutSubtreeIfNeeded()
        let count = split.arrangedSubviews.count
        guard count > 1 else { return }
        let total = split.isVertical ? split.bounds.width : split.bounds.height
        if let ratios = savedRatios.removeValue(forKey: ObjectIdentifier(split)), ratios.count == count {
            var position: CGFloat = 0
            for index in 0..<(count - 1) {
                position += total * CGFloat(ratios[index])
                split.setPosition(position, ofDividerAt: index)
            }
            return
        }
        for index in 0..<(count - 1) {
            split.setPosition(total * CGFloat(index + 1) / CGFloat(count), ofDividerAt: index)
        }
    }

    func equalizeAllSplits() {
        func visit(_ view: NSView) {
            guard let split = view as? PaneSplitView else { return }
            equalize(split)
            split.arrangedSubviews.forEach(visit)
        }
        container.subviews.first.map(visit)
    }

    func split(sideBySide: Bool, directory: String? = nil, initialCommand: String? = nil) {
        unzoom()
        guard let current = activePane, let parent = current.superview else { return }
        pendingInitialCommand = initialCommand
        let newPane = makePane(directory: directory ?? current.currentDirectory)

        if let parentSplit = parent as? PaneSplitView, parentSplit.isVertical == sideBySide,
           let index = parentSplit.arrangedSubviews.firstIndex(of: current) {
            parentSplit.insertArrangedSubview(newPane, at: index + 1)
            equalize(parentSplit)
        } else {
            let split = makeSplit(sideBySide: sideBySide)
            split.frame = current.frame
            if let parentSplit = parent as? PaneSplitView,
               let index = parentSplit.arrangedSubviews.firstIndex(of: current) {
                current.removeFromSuperview()
                parentSplit.insertArrangedSubview(split, at: index)
            } else {
                current.removeFromSuperview()
                split.frame = container.bounds
                container.addSubview(split)
            }
            split.addArrangedSubview(current)
            split.addArrangedSubview(newPane)
            equalize(split)
        }

        focus(newPane)
        onStateChange?()
    }

    func closeActivePane() {
        guard let pane = activePane else { return }
        guard confirmClosing([pane]) else { return }
        close(pane)
    }

    private func close(_ pane: Pane) {
        unzoom()
        let all = panes
        guard all.count > 1, let index = all.firstIndex(of: pane) else {
            closeIsConfirmed = true
            window?.close()
            return
        }

        let closedPaneWasActive = pane === activePane
        pane.terminate()
        let parent = pane.superview
        pane.removeFromSuperview()

        if let split = parent as? PaneSplitView, split.arrangedSubviews.count == 1,
           let remaining = split.arrangedSubviews.first {
            if let grandparent = split.superview as? PaneSplitView,
               let splitIndex = grandparent.arrangedSubviews.firstIndex(of: split) {
                remaining.removeFromSuperview()
                split.removeFromSuperview()
                grandparent.insertArrangedSubview(remaining, at: splitIndex)
            } else {
                remaining.removeFromSuperview()
                split.removeFromSuperview()
                remaining.translatesAutoresizingMaskIntoConstraints = true
                remaining.frame = container.bounds
                remaining.autoresizingMask = [.width, .height]
                container.addSubview(remaining)
            }
        }

        let survivors = panes
        if closedPaneWasActive || focusedTerminal == nil {
            focus(survivors[min(index, survivors.count - 1)])
        } else {
            updateTitle()
            DispatchQueue.main.async { [weak self] in
                self?.focusActivePane()
            }
        }
        onStateChange?()
    }

    func focus(_ pane: Pane) {
        lastActivePane = pane
        window?.makeFirstResponder(pane.terminal)
        updateTitle()
        updateFocusAppearance()
    }

    func focusAdjacentPane(forward: Bool) {
        unzoom()
        let all = panes
        guard all.count > 1, let current = activePane, let index = all.firstIndex(of: current) else { return }
        let next = (index + (forward ? 1 : all.count - 1)) % all.count
        focus(all[next])
    }

    func focusPane(withID paneID: String) -> Bool {
        guard let pane = panes.first(where: { $0.paneID == paneID }) else { return false }
        unzoom()
        window?.makeKeyAndOrderFront(nil)
        focus(pane)
        return true
    }

    func focusActivePane() {
        activePane.map(focus)
    }

    private func updateFocusAppearance() {
        let all = panes
        let active = activePane
        for pane in all {
            pane.isDimmed = all.count > 1 && pane !== active
        }
    }

    func focusPane(toward direction: NSRectEdge) {
        unzoom()
        guard let current = activePane else { return }
        let origin = current.convert(current.bounds, to: container)
        var best: (pane: Pane, distance: CGFloat)?
        for candidate in panes where candidate !== current {
            let frame = candidate.convert(candidate.bounds, to: container)
            let gap: CGFloat
            let overlap: CGFloat
            switch direction {
            case .minX:
                gap = origin.minX - frame.maxX
                overlap = min(origin.maxY, frame.maxY) - max(origin.minY, frame.minY)
            case .maxX:
                gap = frame.minX - origin.maxX
                overlap = min(origin.maxY, frame.maxY) - max(origin.minY, frame.minY)
            case .maxY:
                gap = container.isFlipped ? origin.minY - frame.maxY : frame.minY - origin.maxY
                overlap = min(origin.maxX, frame.maxX) - max(origin.minX, frame.minX)
            default:
                gap = container.isFlipped ? frame.minY - origin.maxY : origin.minY - frame.maxY
                overlap = min(origin.maxX, frame.maxX) - max(origin.minX, frame.minX)
            }
            guard gap > -2, overlap > 1 else { continue }
            let distance = gap - overlap / 10_000
            if best == nil || distance < best!.distance {
                best = (candidate, distance)
            }
        }
        if let best {
            focus(best.pane)
        }
    }

    func toggleBroadcast() {
        isBroadcasting.toggle()
        panes.forEach { $0.isBroadcasting = isBroadcasting }
        updateTitle()
    }

    func setProfile(named name: String?, manual: Bool) {
        guard name != profileName || manual != profileIsManual else { return }
        profileName = name
        profileIsManual = manual && name != nil
        apply(baseConfig)
        onStateChange?()
    }

    func applyAutomaticProfile() {
        guard !profileIsManual, !isQuickTerminal else { return }
        let matched = baseConfig.profile(matchingDirectory: activePane?.currentDirectory)?.name
        if matched != profileName {
            setProfile(named: matched, manual: false)
        }
    }

    func apply(_ newConfig: Config) {
        baseConfig = newConfig
        if baseConfig.profile(named: profileName) == nil {
            profileName = nil
            profileIsManual = false
        }
        config = baseConfig.applying(baseConfig.profile(named: profileName))
        applyWindowAppearance()
        panes.forEach { $0.apply(config) }
        updateTabIndicator()
    }

    override func newWindowForTab(_ sender: Any?) {
        onNewTabRequest?(self)
    }

    func windowDidBecomeKey(_ notification: Notification) {
        if focusedTerminal == nil {
            focusActivePane()
        }
        hasUnseenFailure = false
        hasUnseenBell = false
        updateTabIndicator()
    }

    func windowDidResignKey(_ notification: Notification) {
        onResignKey?(self)
    }

    func windowShouldClose(_ sender: NSWindow) -> Bool {
        closeIsConfirmed || confirmClosing(panes)
    }

    func windowDidResize(_ notification: Notification) {
        onStateChange?()
    }

    func windowDidMove(_ notification: Notification) {
        onStateChange?()
    }

    func windowWillClose(_ notification: Notification) {
        panes.forEach { $0.terminate() }
        onClose?(self)
    }

    func splitView(
        _ splitView: NSSplitView,
        effectiveRect proposedEffectiveRect: NSRect,
        forDrawnRect drawnRect: NSRect,
        ofDividerAt dividerIndex: Int
    ) -> NSRect {
        drawnRect.insetBy(dx: -3, dy: -3)
    }

    func paneTitleDidChange(_ pane: Pane) {
        if pane === activePane {
            updateTitle()
        }
    }

    func paneDirectoryDidChange(_ pane: Pane) {
        if pane === activePane {
            applyAutomaticProfile()
        }
        onStateChange?()
    }

    func paneDidRingBell(_ pane: Pane) {
        guard window?.isKeyWindow != true || !NSApp.isActive else { return }
        hasUnseenBell = true
        updateTabIndicator()
        if !NSApp.isActive {
            NSApp.requestUserAttention(.informationalRequest)
        }
    }

    func paneProgressDidChange(_ pane: Pane) {
        updateTabIndicator()
        onProgressChange?()
    }

    func pane(_ pane: Pane, didPostNotification title: String, body: String) {
        onProgramNotification?(pane, title, body)
    }

    func paneDidPaste(_ pane: Pane) {
        guard isBroadcasting else { return }
        for other in panes where other !== pane {
            other.terminal.pasteFromBroadcast()
        }
    }

    private static let broadcastKeySequences: [UInt16: [UInt8]] = [
        36: [0x0d], 76: [0x0d], 48: [0x09], 51: [0x7f], 53: [0x1b],
        123: Array("\u{1b}[D".utf8), 124: Array("\u{1b}[C".utf8),
        125: Array("\u{1b}[B".utf8), 126: Array("\u{1b}[A".utf8),
        117: Array("\u{1b}[3~".utf8), 115: Array("\u{1b}[H".utf8), 119: Array("\u{1b}[F".utf8),
        116: Array("\u{1b}[5~".utf8), 121: Array("\u{1b}[6~".utf8),
    ]

    private func broadcastBytes(for event: NSEvent) -> [UInt8]? {
        let flags = event.modifierFlags.intersection([.command, .option, .control])
        guard !flags.contains(.command) else { return nil }
        if let sequence = TerminalWindowController.broadcastKeySequences[event.keyCode] {
            return sequence
        }
        if flags.contains(.option), config.optionMetaSide != nil,
           let plain = event.charactersIgnoringModifiers, !plain.isEmpty {
            return [0x1b] + Array(plain.utf8)
        }
        guard let characters = event.characters, !characters.isEmpty,
              !characters.unicodeScalars.contains(where: { (0xf700...0xf8ff).contains($0.value) }) else { return nil }
        return Array(characters.utf8)
    }

    func broadcast(keyEvent event: NSEvent) {
        guard isBroadcasting, let source = focusedTerminal, let bytes = broadcastBytes(for: event) else { return }
        for pane in panes where pane.terminal !== source {
            pane.terminal.send(bytes)
        }
    }

    func broadcast(bytes: [UInt8]) {
        guard isBroadcasting, let source = focusedTerminal else { return }
        for pane in panes where pane.terminal !== source {
            pane.terminal.send(bytes)
        }
    }

    func pane(_ pane: Pane, willShowContextMenu menu: NSMenu) {
        focus(pane)
        menu.addItem(ClosureMenuItem(title: localized("Buscar…", "Find…")) { [weak pane] in
            pane?.find(.showFindPanel)
        })
        menu.addItem(ClosureMenuItem(title: localized("Limpiar", "Clear")) { [weak pane] in
            pane?.clearScreenAndScrollback()
        })
        menu.addItem(.separator())
        menu.addItem(ClosureMenuItem(title: localized("Dividir a la derecha", "Split Right")) { [weak self] in
            self?.split(sideBySide: true)
        })
        menu.addItem(ClosureMenuItem(title: localized("Dividir abajo", "Split Down")) { [weak self] in
            self?.split(sideBySide: false)
        })
        let broadcast = ClosureMenuItem(title: localized("Escribir en todos los paneles", "Type in All Panes")) { [weak self] in
            self?.toggleBroadcast()
        }
        broadcast.state = isBroadcasting ? .on : .off
        menu.addItem(broadcast)
        menu.addItem(.separator())
        menu.addItem(ClosureMenuItem(title: localized("Cerrar panel", "Close Pane")) { [weak self] in
            self?.closeActivePane()
        })
    }

    func paneProcessDidExit(_ pane: Pane) {
        close(pane)
    }

    func paneDidRequestFocus(_ pane: Pane) {
        lastActivePane = pane
        updateTitle()
        DispatchQueue.main.async { [weak self] in
            self?.updateFocusAppearance()
        }
    }

    func pane(_ pane: Pane, didFinishCommand command: String, exitStatus: Int, seconds: Int) {
        if exitStatus != 0, window?.isKeyWindow != true {
            hasUnseenFailure = true
        }
        updateTabIndicator()
        onCommandFinished?(self, pane, command, exitStatus, seconds)
    }

    func paneCommandDidStart(_ pane: Pane) {
        updateTabIndicator()
    }
}
