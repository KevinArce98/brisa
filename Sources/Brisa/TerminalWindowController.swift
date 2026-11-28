import AppKit
import SwiftTerm

final class PaneSplitView: NSSplitView {
    override var dividerColor: NSColor { NSColor(white: 1, alpha: 0.14) }
    override var dividerThickness: CGFloat { 1 }
}

final class TerminalWindowController: NSWindowController, NSWindowDelegate, NSSplitViewDelegate, PaneOwner {
    var config: Config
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

    init(layout: LayoutNode, config: Config, frame savedFrame: NSRect?, isQuickTerminal: Bool = false) {
        self.config = config
        self.isQuickTerminal = isQuickTerminal
        let frame = NSRect(x: 0, y: 0, width: 920, height: 580)
        container = NSView(frame: frame)
        let backdrop = NSView(frame: frame)

        let window = NSWindow(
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
        let title = customTitle ?? activePane?.title ?? "Brisa"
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

    private func makePane(directory: String?) -> Pane {
        let pane = Pane(directory: directory, config: config)
        pane.owner = self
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
        case .pane(let directory):
            return makePane(directory: directory)
        case .split(let sideBySide, let children):
            guard children.count > 1 else {
                return children.first.map(buildView) ?? makePane(directory: nil)
            }
            let split = makeSplit(sideBySide: sideBySide)
            for child in children {
                split.addArrangedSubview(buildView(for: child))
            }
            return split
        }
    }

    func snapshot() -> LayoutNode {
        container.subviews.first.map(snapshot) ?? .pane(directory: nil)
    }

    private func snapshot(of view: NSView) -> LayoutNode {
        if let split = view as? PaneSplitView {
            return .split(sideBySide: split.isVertical, children: split.arrangedSubviews.map(snapshot))
        }
        return .pane(directory: (view as? Pane)?.currentDirectory)
    }

    private func equalize(_ split: PaneSplitView) {
        split.layoutSubtreeIfNeeded()
        let count = split.arrangedSubviews.count
        guard count > 1 else { return }
        let total = split.isVertical ? split.bounds.width : split.bounds.height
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

    func split(sideBySide: Bool) {
        unzoom()
        guard let current = activePane, let parent = current.superview else { return }
        let newPane = makePane(directory: current.currentDirectory)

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

    func apply(_ newConfig: Config) {
        config = newConfig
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
        updateTabIndicator()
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
        onStateChange?()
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
