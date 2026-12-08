import AppKit
import SwiftUI

struct CompletionCandidate: Identifiable, Equatable {
    enum Kind: Character {
        case directory = "d", file = "f", option = "o", other = "c"

        var symbol: String {
            switch self {
            case .directory: "folder"
            case .file: "doc"
            case .option: "flag"
            case .other: "chevron.forward"
            }
        }
    }

    let id: Int
    let kind: Kind
    let text: String
    let detail: String

    static func parse(_ fields: [Substring]) -> [CompletionCandidate] {
        fields.enumerated().compactMap { index, field in
            let label = decoded(field)
            guard let first = label.first, let kind = Kind(rawValue: first) else { return nil }
            let body = label.dropFirst()
            if let separator = body.range(of: " -- ") {
                let text = body[..<separator.lowerBound].trimmingCharacters(in: .whitespaces)
                let detail = body[separator.upperBound...].trimmingCharacters(in: .whitespaces)
                return CompletionCandidate(id: index, kind: kind, text: text, detail: detail)
            }
            return CompletionCandidate(id: index, kind: kind, text: String(body), detail: "")
        }
    }

    static func decoded(_ field: Substring) -> String {
        var scalars = String.UnicodeScalarView()
        var remaining = field.unicodeScalars[...]
        while let scalar = remaining.popFirst() {
            if scalar == "%", remaining.count >= 2,
               let value = UInt32(String(String.UnicodeScalarView(remaining.prefix(2))), radix: 16),
               let decodedScalar = Unicode.Scalar(value) {
                scalars.append(decodedScalar)
                remaining = remaining.dropFirst(2)
            } else {
                scalars.append(scalar)
            }
        }
        return String(scalars)
    }
}

final class CompletionMenuModel: ObservableObject {
    static let visibleRows = 10

    @Published private(set) var candidates: [CompletionCandidate] = []
    @Published var query = "" {
        didSet { selection = 0 }
    }
    @Published var selection = 0

    init(candidates: [CompletionCandidate]) {
        self.candidates = candidates
    }

    var filtered: [CompletionCandidate] {
        let needle = Array(PaletteModel.folded(query))
        guard !needle.isEmpty else { return candidates }
        return candidates
            .compactMap { candidate in
                PaletteModel.score(needle, in: Array(PaletteModel.folded(candidate.text))).map { (candidate, $0) }
            }
            .sorted { $0.1 != $1.1 ? $0.1 > $1.1 : $0.0.id < $1.0.id }
            .map(\.0)
    }

    var visible: ArraySlice<CompletionCandidate> {
        let all = filtered
        guard !all.isEmpty else { return [] }
        let first = max(0, min(selection - CompletionMenuModel.visibleRows + 1, all.count - CompletionMenuModel.visibleRows))
        return all[first..<min(first + CompletionMenuModel.visibleRows, all.count)]
    }

    var selected: CompletionCandidate? {
        let all = filtered
        return all.indices.contains(selection) ? all[selection] : nil
    }

    func moveSelection(by offset: Int) {
        let count = filtered.count
        guard count > 0 else { return }
        selection = (selection + offset % count + count) % count
    }

    func select(_ candidate: CompletionCandidate) {
        if let index = filtered.firstIndex(of: candidate) { selection = index }
    }
}

struct CompletionMenuView: View {
    @ObservedObject var model: CompletionMenuModel
    let font: NSFont
    let accept: (CompletionCandidate) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if !model.query.isEmpty {
                HStack(spacing: 6) {
                    Image(systemName: "line.3.horizontal.decrease")
                    Text(model.query).font(Font(font))
                    Spacer()
                    Text("\(model.filtered.count)/\(model.candidates.count)")
                }
                .font(.system(size: 11))
                .foregroundStyle(.secondary)
                .padding(.horizontal, 10)
                .padding(.top, 7)
                .padding(.bottom, 3)
            }
            if model.filtered.isEmpty {
                Text(localized("Sin coincidencias", "No matches"))
                    .foregroundStyle(.secondary)
                    .padding(10)
            } else {
                VStack(spacing: 1) {
                    ForEach(model.visible) { candidate in
                        row(candidate)
                    }
                }
                .padding(4)
            }
        }
        .background(.regularMaterial)
        .clipShape(RoundedRectangle(cornerRadius: 9, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 9, style: .continuous).strokeBorder(.separator))
    }

    private func row(_ candidate: CompletionCandidate) -> some View {
        let isSelected = model.selected == candidate
        return HStack(spacing: 8) {
            Image(systemName: candidate.kind.symbol)
                .frame(width: 14)
                .foregroundStyle(isSelected ? Color.primary : Color.secondary)
            Text(candidate.text)
                .font(Font(font))
                .lineLimit(1)
                .truncationMode(.middle)
            Spacer(minLength: 12)
            if !candidate.detail.isEmpty {
                Text(candidate.detail)
                    .font(.system(size: 11))
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
        }
        .padding(.horizontal, 7)
        .padding(.vertical, 3)
        .background(isSelected ? Color.accentColor.opacity(0.3) : Color.clear)
        .clipShape(RoundedRectangle(cornerRadius: 5, style: .continuous))
        .contentShape(Rectangle())
        .onTapGesture(count: 2) { accept(candidate) }
        .onTapGesture { model.select(candidate) }
    }
}

final class CompletionMenu {
    enum Outcome: Equatable {
        case accept(index: Int, drillIntoDirectory: Bool)
        case cancel
    }

    enum KeyResult {
        case handled, finishedAndForward
    }

    let model: CompletionMenuModel
    private let panel: NSPanel
    private weak var parent: NSWindow?
    private var onFinish: ((Outcome) -> Void)?
    private var mouseMonitor: Any?
    private var observers: [NSObjectProtocol] = []

    init(candidates: [CompletionCandidate], font: NSFont, onFinish: @escaping (Outcome) -> Void) {
        model = CompletionMenuModel(candidates: candidates)
        self.onFinish = onFinish
        panel = NSPanel(contentRect: .zero, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: true)
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = true
        panel.isReleasedWhenClosed = false
        let view = CompletionMenuView(model: model, font: font) { [weak self] candidate in
            self?.finish(.accept(index: candidate.id, drillIntoDirectory: false))
        }
        let hosting = NSHostingView(rootView: view)
        panel.contentView = hosting

        let widest = candidates.prefix(200).map { candidate -> CGFloat in
            let text = (candidate.text as NSString).size(withAttributes: [.font: font]).width
            let detail = candidate.detail.isEmpty ? 0 : (candidate.detail as NSString).size(withAttributes: [.font: NSFont.systemFont(ofSize: 11)]).width + 20
            return text + min(detail, 260)
        }.max() ?? 0
        panel.setContentSize(NSSize(width: min(max(widest + 60, 200), 640), height: hosting.fittingSize.height))
    }

    var isVisible: Bool { onFinish != nil }

    func show(below caret: NSRect, in parent: NSWindow) {
        self.parent = parent
        let screen = parent.screen?.visibleFrame ?? NSScreen.main?.visibleFrame ?? .zero
        let size = panel.frame.size
        var origin = NSPoint(x: caret.minX - 26, y: caret.minY - size.height - 2)
        if origin.y < screen.minY { origin.y = caret.maxY + 2 }
        origin.x = min(max(origin.x, screen.minX), screen.maxX - size.width)
        panel.setFrameOrigin(origin)
        parent.addChildWindow(panel, ordered: .above)
        panel.orderFront(nil)
        resizeToFit()

        mouseMonitor = NSEvent.addLocalMonitorForEvents(matching: [.leftMouseDown, .rightMouseDown, .otherMouseDown]) { [weak self] event in
            if let self, event.window !== self.panel { self.finish(.cancel) }
            return event
        }
        let center = NotificationCenter.default
        observers = [
            center.addObserver(forName: NSWindow.didResignKeyNotification, object: parent, queue: .main) { [weak self] _ in
                self?.finish(.cancel)
            },
            center.addObserver(forName: NSApplication.didResignActiveNotification, object: nil, queue: .main) { [weak self] _ in
                self?.finish(.cancel)
            },
        ]
    }

    private func resizeToFit() {
        guard let hosting = panel.contentView else { return }
        let height = hosting.fittingSize.height
        guard abs(height - panel.frame.height) > 0.5 else { return }
        var frame = panel.frame
        frame.origin.y += frame.height - height
        frame.size.height = height
        panel.setFrame(frame, display: true)
    }

    func handle(_ event: NSEvent) -> KeyResult {
        let modifiers = event.modifierFlags.intersection([.command, .control, .option, .shift])
        if modifiers.contains(.command) || modifiers.contains(.option) {
            finish(.cancel)
            return .finishedAndForward
        }
        if modifiers == [.control] {
            switch event.charactersIgnoringModifiers {
            case "n": model.moveSelection(by: 1)
            case "p": model.moveSelection(by: -1)
            case "c", "g": finish(.cancel)
            default:
                finish(.cancel)
                return .finishedAndForward
            }
            return .handled
        }

        switch event.keyCode {
        case 125:
            model.moveSelection(by: 1)
        case 126:
            model.moveSelection(by: -1)
        case 121:
            model.moveSelection(by: CompletionMenuModel.visibleRows)
        case 116:
            model.moveSelection(by: -CompletionMenuModel.visibleRows)
        case 48 where modifiers == [.shift]:
            model.moveSelection(by: -1)
        case 48:
            guard let candidate = model.selected else { return .handled }
            finish(.accept(index: candidate.id, drillIntoDirectory: candidate.kind == .directory))
        case 36, 76:
            guard let candidate = model.selected else { return .handled }
            finish(.accept(index: candidate.id, drillIntoDirectory: false))
        case 53:
            finish(.cancel)
        case 51:
            if model.query.isEmpty {
                finish(.cancel)
                return .finishedAndForward
            }
            model.query.removeLast()
        case 123, 124, 49:
            finish(.cancel)
            return .finishedAndForward
        default:
            guard let characters = event.characters, !characters.isEmpty,
                  characters.unicodeScalars.allSatisfy({ $0.value >= 0x21 && $0.value != 0x7f && !(0xf700...0xf8ff).contains($0.value) }) else {
                finish(.cancel)
                return .finishedAndForward
            }
            model.query += characters
        }
        resizeToFit()
        return .handled
    }

    func finish(_ outcome: Outcome) {
        guard let onFinish else { return }
        self.onFinish = nil
        if let mouseMonitor { NSEvent.removeMonitor(mouseMonitor) }
        mouseMonitor = nil
        observers.forEach(NotificationCenter.default.removeObserver)
        observers = []
        parent?.removeChildWindow(panel)
        panel.orderOut(nil)
        onFinish(outcome)
    }
}
