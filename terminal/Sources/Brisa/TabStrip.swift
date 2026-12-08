import AppKit

enum TabActivity: Equatable {
    case idle
    case marked(NSColor)
    case running
    case progress(Double?)
}

struct TabStripItem: Equatable {
    let id: ObjectIdentifier
    let title: String
    let activity: TabActivity
}

protocol TabStripDelegate: AnyObject {
    func tabStrip(_ strip: TabStripView, didSelectItemAt index: Int)
    func tabStrip(_ strip: TabStripView, didCloseItemAt index: Int)
    func tabStrip(_ strip: TabStripView, didMoveItemFrom source: Int, to destination: Int)
    func tabStrip(_ strip: TabStripView, menuForItemAt index: Int) -> NSMenu?
    func tabStripDidRequestNewTab(_ strip: TabStripView)
    func tabStrip(_ strip: TabStripView, isResizingSidebarTo width: CGFloat)
    func tabStripDidFinishResizingSidebar(_ strip: TabStripView)
}

final class TabStripView: NSView {
    enum Orientation { case horizontal, vertical }

    static let rowHeight: CGFloat = 30
    static let sidebarWidthRange: ClosedRange<CGFloat> = 140...420

    weak var delegate: TabStripDelegate?
    var orientation = Orientation.horizontal {
        didSet { needsLayout = true; updateChrome() }
    }
    var foreground = NSColor.white {
        didSet { itemViews.forEach { $0.foreground = foreground }; updateChrome() }
    }
    private(set) var items: [TabStripItem] = []
    private(set) var selectedIndex = 0
    private var badges: [String?] = []

    private let scrollView = NSScrollView()
    private let documentView = FlippedView()
    private let newTabButton = NSButton()
    private let resizeHandle = SidebarResizeHandle()
    private var itemViews: [TabItemView] = []
    private var draggedIndex: Int?

    override init(frame: NSRect) {
        super.init(frame: frame)
        scrollView.drawsBackground = false
        scrollView.hasHorizontalScroller = false
        scrollView.hasVerticalScroller = false
        scrollView.documentView = documentView
        scrollView.contentView.drawsBackground = false
        addSubview(scrollView)

        newTabButton.bezelStyle = .regularSquare
        newTabButton.isBordered = false
        newTabButton.image = NSImage(systemSymbolName: "plus", accessibilityDescription: localized("Nueva pestaña", "New Tab"))
        newTabButton.target = self
        newTabButton.action = #selector(requestNewTab)
        newTabButton.toolTip = localized("Nueva pestaña", "New Tab")
        addSubview(newTabButton)

        resizeHandle.onDrag = { [weak self] width in
            guard let self else { return }
            let clamped = min(max(width, TabStripView.sidebarWidthRange.lowerBound), TabStripView.sidebarWidthRange.upperBound)
            self.delegate?.tabStrip(self, isResizingSidebarTo: clamped)
        }
        resizeHandle.onDragEnd = { [weak self] in
            guard let self else { return }
            self.delegate?.tabStripDidFinishResizingSidebar(self)
        }
        addSubview(resizeHandle)
        setAccessibilityRole(.tabGroup)
        setAccessibilityLabel(localized("Pestañas", "Tabs"))
        updateChrome()
    }

    required init?(coder: NSCoder) { nil }

    override var mouseDownCanMoveWindow: Bool { orientation == .horizontal }

    func update(items newItems: [TabStripItem], selectedIndex newSelection: Int) {
        let structureChanged = newItems.map(\.id) != items.map(\.id)
        if structureChanged {
            var reusable = Dictionary(uniqueKeysWithValues: zip(items.map(\.id), itemViews))
            itemViews = newItems.map { item in
                if let view = reusable.removeValue(forKey: item.id) { return view }
                let view = makeItemView()
                documentView.addSubview(view)
                return view
            }
            reusable.values.forEach { $0.removeFromSuperview() }
        }
        items = newItems
        selectedIndex = newSelection
        for (index, view) in itemViews.enumerated() {
            view.index = index
            view.item = newItems[index]
            view.isSelected = index == newSelection
            view.badge = badges.indices.contains(index) ? badges[index] : nil
        }
        needsLayout = true
        if structureChanged || draggedIndex == nil {
            layoutSubtreeIfNeeded()
            revealSelectedItem()
        }
    }

    func showBadges(_ newBadges: [String?]) {
        badges = newBadges
        for (index, view) in itemViews.enumerated() {
            view.badge = newBadges.indices.contains(index) ? newBadges[index] : nil
        }
    }

    private func makeItemView() -> TabItemView {
        let view = TabItemView()
        view.foreground = foreground
        view.onSelect = { [weak self] index in
            guard let self else { return }
            self.delegate?.tabStrip(self, didSelectItemAt: index)
        }
        view.onClose = { [weak self] index in
            guard let self else { return }
            self.delegate?.tabStrip(self, didCloseItemAt: index)
        }
        view.onMenu = { [weak self] index in
            guard let self else { return nil }
            return self.delegate?.tabStrip(self, menuForItemAt: index)
        }
        view.onDrag = { [weak self] index, location in
            self?.dragItem(at: index, to: location)
        }
        view.onDragEnd = { [weak self] in
            self?.draggedIndex = nil
            self?.needsLayout = true
        }
        return view
    }

    private func dragItem(at index: Int, to locationInWindow: NSPoint) {
        draggedIndex = index
        let point = documentView.convert(locationInWindow, from: nil)
        let frames = itemViews.map(\.frame)
        let target = frames.firstIndex { frame in
            orientation == .horizontal ? point.x < frame.midX : point.y < frame.midY
        } ?? frames.count
        let destination = target > index ? target - 1 : target
        let clamped = min(max(destination, 0), items.count - 1)
        guard clamped != index else { return }
        delegate?.tabStrip(self, didMoveItemFrom: index, to: clamped)
        draggedIndex = clamped
    }

    private func revealSelectedItem() {
        guard itemViews.indices.contains(selectedIndex) else { return }
        documentView.scrollToVisible(itemViews[selectedIndex].frame.insetBy(dx: -8, dy: -8))
    }

    private func updateChrome() {
        newTabButton.contentTintColor = foreground.withAlphaComponent(0.6)
        resizeHandle.isHidden = orientation == .horizontal
        scrollView.hasVerticalScroller = false
        wantsLayer = true
        layer?.backgroundColor = orientation == .vertical ? foreground.withAlphaComponent(0.035).cgColor : nil
        resizeHandle.lineColor = foreground.withAlphaComponent(0.12)
    }

    override func layout() {
        super.layout()
        let buttonSize: CGFloat = 26
        switch orientation {
        case .horizontal:
            let inset: CGFloat = 6
            newTabButton.frame = NSRect(x: bounds.maxX - buttonSize - inset, y: (bounds.height - buttonSize) / 2, width: buttonSize, height: buttonSize)
            scrollView.frame = NSRect(x: inset, y: 0, width: max(0, newTabButton.frame.minX - inset * 2), height: bounds.height)
            let available = scrollView.frame.width
            let count = CGFloat(max(itemViews.count, 1))
            let width = min(240, max(96, (available - 4 * (count - 1)) / count))
            let height = min(bounds.height - 6, 26)
            for (index, view) in itemViews.enumerated() {
                view.orientation = .horizontal
                view.frame = NSRect(x: CGFloat(index) * (width + 4), y: (bounds.height - height) / 2, width: width, height: height)
            }
            documentView.frame = NSRect(x: 0, y: 0, width: max(available, CGFloat(itemViews.count) * (width + 4) - 4), height: bounds.height)
        case .vertical:
            let inset: CGFloat = 8
            let handleWidth: CGFloat = 6
            resizeHandle.frame = NSRect(x: bounds.maxX - handleWidth, y: 0, width: handleWidth, height: bounds.height)
            newTabButton.frame = NSRect(x: inset, y: bounds.minY + 6, width: buttonSize, height: buttonSize)
            scrollView.frame = NSRect(x: 0, y: newTabButton.frame.maxY + 4, width: bounds.width - handleWidth / 2, height: max(0, bounds.height - newTabButton.frame.maxY - 4))
            let width = scrollView.frame.width - inset * 2
            for (index, view) in itemViews.enumerated() {
                view.orientation = .vertical
                view.frame = NSRect(x: inset, y: 6 + CGFloat(index) * (TabStripView.rowHeight + 2), width: width, height: TabStripView.rowHeight)
            }
            documentView.frame = NSRect(x: 0, y: 0, width: scrollView.frame.width, height: max(scrollView.frame.height, CGFloat(itemViews.count) * (TabStripView.rowHeight + 2) + 12))
        }
    }

    @objc private func requestNewTab() {
        delegate?.tabStripDidRequestNewTab(self)
    }

    override func scrollWheel(with event: NSEvent) {
        guard orientation == .horizontal, abs(event.scrollingDeltaY) > abs(event.scrollingDeltaX) else {
            super.scrollWheel(with: event)
            return
        }
        let clip = scrollView.contentView
        var origin = clip.bounds.origin
        origin.x = min(max(0, origin.x - event.scrollingDeltaY), max(0, documentView.frame.width - clip.bounds.width))
        clip.setBoundsOrigin(origin)
    }
}

private final class FlippedView: NSView {
    override var isFlipped: Bool { true }
}

private final class SidebarResizeHandle: NSView {
    var onDrag: ((CGFloat) -> Void)?
    var onDragEnd: (() -> Void)?
    var lineColor = NSColor.separatorColor {
        didSet { needsDisplay = true }
    }

    override func resetCursorRects() {
        addCursorRect(bounds, cursor: .resizeLeftRight)
    }

    override func draw(_ dirtyRect: NSRect) {
        lineColor.setFill()
        NSRect(x: bounds.maxX - 1, y: 0, width: 1, height: bounds.height).fill()
    }

    override func mouseDragged(with event: NSEvent) {
        guard let strip = superview else { return }
        let location = strip.convert(event.locationInWindow, from: nil)
        onDrag?(location.x)
    }

    override func mouseUp(with event: NSEvent) {
        onDragEnd?()
    }
}

final class TabItemView: NSView {
    var index = 0
    var item = TabStripItem(id: ObjectIdentifier(NSObject.self), title: "", activity: .idle) {
        didSet {
            guard item != oldValue else { return }
            titleField.stringValue = item.title
            toolTip = item.title
            setAccessibilityLabel(item.title)
            updateIndicator()
        }
    }
    var isSelected = false {
        didSet {
            guard isSelected != oldValue else { return }
            setAccessibilityValue(isSelected)
            updateAppearance()
        }
    }
    var badge: String? {
        didSet {
            badgeField.stringValue = badge ?? ""
            badgeField.isHidden = badge == nil
            needsLayout = true
        }
    }
    var orientation = TabStripView.Orientation.horizontal {
        didSet { needsLayout = true }
    }
    var foreground = NSColor.white {
        didSet { updateAppearance() }
    }

    var onSelect: ((Int) -> Void)?
    var onClose: ((Int) -> Void)?
    var onMenu: ((Int) -> NSMenu?)?
    var onDrag: ((Int, NSPoint) -> Void)?
    var onDragEnd: (() -> Void)?

    private let titleField = NSTextField(labelWithString: "")
    private let badgeField = NSTextField(labelWithString: "")
    private let closeButton = NSButton()
    private let indicatorView = NSView()
    private var spinner: NSProgressIndicator?
    private var isHovered = false
    private var mouseDownPoint: NSPoint?
    private var isDragging = false

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        layer?.cornerRadius = 6
        titleField.lineBreakMode = .byTruncatingTail
        titleField.font = .systemFont(ofSize: 12)
        titleField.cell?.truncatesLastVisibleLine = true
        addSubview(titleField)

        badgeField.font = .monospacedSystemFont(ofSize: 10, weight: .semibold)
        badgeField.alignment = .center
        badgeField.wantsLayer = true
        badgeField.layer?.cornerRadius = 4
        badgeField.isHidden = true
        addSubview(badgeField)

        closeButton.isBordered = false
        closeButton.bezelStyle = .regularSquare
        closeButton.image = NSImage(systemSymbolName: "xmark", accessibilityDescription: localized("Cerrar pestaña", "Close Tab"))
        closeButton.imageScaling = .scaleProportionallyDown
        closeButton.target = self
        closeButton.action = #selector(closeTab)
        closeButton.isHidden = true
        addSubview(closeButton)

        indicatorView.wantsLayer = true
        indicatorView.layer?.cornerRadius = 3.5
        addSubview(indicatorView)

        setAccessibilityElement(true)
        setAccessibilityRole(.radioButton)
        updateAppearance()
    }

    required init?(coder: NSCoder) { nil }

    override var mouseDownCanMoveWindow: Bool { false }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(rect: bounds, options: [.mouseEnteredAndExited, .activeInKeyWindow, .inVisibleRect], owner: self))
    }

    override func mouseEntered(with event: NSEvent) {
        isHovered = true
        updateAppearance()
    }

    override func mouseExited(with event: NSEvent) {
        isHovered = false
        updateAppearance()
    }

    override func mouseDown(with event: NSEvent) {
        mouseDownPoint = event.locationInWindow
        isDragging = false
        onSelect?(index)
    }

    override func mouseDragged(with event: NSEvent) {
        guard let start = mouseDownPoint else { return }
        let location = event.locationInWindow
        if !isDragging, hypot(location.x - start.x, location.y - start.y) < 5 { return }
        isDragging = true
        onDrag?(index, location)
    }

    override func mouseUp(with event: NSEvent) {
        if isDragging { onDragEnd?() }
        mouseDownPoint = nil
        isDragging = false
    }

    override func otherMouseUp(with event: NSEvent) {
        if event.buttonNumber == 2, bounds.contains(convert(event.locationInWindow, from: nil)) {
            onClose?(index)
        }
    }

    override func menu(for event: NSEvent) -> NSMenu? {
        onMenu?(index)
    }

    override func accessibilityPerformPress() -> Bool {
        onSelect?(index)
        return true
    }

    @objc private func closeTab() {
        onClose?(index)
    }

    private func updateIndicator() {
        spinner?.removeFromSuperview()
        spinner = nil
        indicatorView.isHidden = true
        switch item.activity {
        case .idle:
            break
        case .marked(let color):
            indicatorView.layer?.backgroundColor = color.cgColor
            indicatorView.isHidden = false
        case .running, .progress:
            let indicator = NSProgressIndicator()
            indicator.style = .spinning
            indicator.controlSize = .small
            if case .progress(let fraction?) = item.activity {
                indicator.isIndeterminate = false
                indicator.minValue = 0
                indicator.maxValue = 1
                indicator.doubleValue = fraction
            } else {
                indicator.startAnimation(nil)
            }
            addSubview(indicator)
            spinner = indicator
        }
        needsLayout = true
    }

    private func updateAppearance() {
        let fill: CGFloat = isSelected ? 0.15 : (isHovered ? 0.07 : 0)
        layer?.backgroundColor = foreground.withAlphaComponent(fill).cgColor
        titleField.textColor = foreground.withAlphaComponent(isSelected ? 0.95 : 0.62)
        titleField.font = .systemFont(ofSize: 12, weight: isSelected ? .medium : .regular)
        closeButton.contentTintColor = foreground.withAlphaComponent(0.55)
        closeButton.isHidden = !(isHovered || isSelected)
        badgeField.textColor = foreground
        badgeField.layer?.backgroundColor = foreground.withAlphaComponent(0.2).cgColor
        needsLayout = true
    }

    override func layout() {
        super.layout()
        let inset: CGFloat = 8
        let side: CGFloat = 14
        let midY = (bounds.height - side) / 2
        closeButton.frame = NSRect(x: bounds.maxX - side - 6, y: midY, width: side, height: side)

        var leading = inset
        if !indicatorView.isHidden {
            indicatorView.frame = NSRect(x: leading, y: (bounds.height - 7) / 2, width: 7, height: 7)
            leading += 13
        }
        if let spinner {
            spinner.frame = NSRect(x: leading - 1, y: (bounds.height - 12) / 2, width: 12, height: 12)
            leading += 16
        }
        var trailing = closeButton.isHidden ? bounds.maxX - inset : closeButton.frame.minX - 4
        if !badgeField.isHidden {
            let width = max(22, badgeField.intrinsicContentSize.width + 8)
            badgeField.frame = NSRect(x: trailing - width, y: (bounds.height - 16) / 2, width: width, height: 16)
            trailing = badgeField.frame.minX - 4
        }
        let titleHeight = titleField.intrinsicContentSize.height
        titleField.alignment = orientation == .horizontal && indicatorView.isHidden && spinner == nil ? .center : .left
        titleField.frame = NSRect(x: leading, y: (bounds.height - titleHeight) / 2, width: max(0, trailing - leading), height: titleHeight)
    }
}
