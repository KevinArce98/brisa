import AppKit
import SwiftUI

struct PaletteItem: Identifiable {
    let id = UUID()
    let title: String
    let detail: String
    let symbol: String
    let run: () -> Void
}

final class PaletteModel: ObservableObject {
    static let visibleRows = 9

    @Published var query = "" {
        didSet { selection = 0 }
    }
    @Published var selection = 0
    var items: [PaletteItem] = []

    var filtered: [PaletteItem] {
        let words = query.folding(options: [.caseInsensitive, .diacriticInsensitive], locale: nil)
            .split(separator: " ")
        guard !words.isEmpty else { return items }
        return items.filter { item in
            let haystack = "\(item.title) \(item.detail)"
                .folding(options: [.caseInsensitive, .diacriticInsensitive], locale: nil)
            return words.allSatisfy { haystack.contains($0) }
        }
    }

    var visible: ArraySlice<PaletteItem> {
        let all = filtered
        guard !all.isEmpty else { return [] }
        let start = max(0, min(selection - PaletteModel.visibleRows + 1, all.count - PaletteModel.visibleRows))
        return all[start..<min(start + PaletteModel.visibleRows, all.count)]
    }

    var selectedItem: PaletteItem? {
        let all = filtered
        return all.indices.contains(selection) ? all[selection] : nil
    }

    func moveSelection(by offset: Int) {
        let count = filtered.count
        guard count > 0 else { return }
        selection = (selection + offset + count) % count
    }
}

struct PaletteView: View {
    @ObservedObject var model: PaletteModel
    @FocusState private var searchIsFocused: Bool

    var body: some View {
        VStack(spacing: 0) {
            TextField(localized("Buscar acción, pestaña o carpeta", "Search actions, tabs or folders"), text: $model.query)
                .textFieldStyle(.plain)
                .font(.system(size: 17))
                .padding(.horizontal, 16)
                .padding(.vertical, 13)
                .focused($searchIsFocused)
            Divider()
            if model.filtered.isEmpty {
                Text(localized("Sin coincidencias", "No matches"))
                    .foregroundStyle(.secondary)
                    .padding(18)
            } else {
                VStack(spacing: 2) {
                    ForEach(model.visible) { item in
                        row(for: item)
                    }
                }
                .padding(6)
            }
        }
        .frame(width: 580)
        .onAppear { searchIsFocused = true }
    }

    private func row(for item: PaletteItem) -> some View {
        let isSelected = model.selectedItem?.id == item.id
        return HStack(spacing: 10) {
            Image(systemName: item.symbol)
                .frame(width: 18)
                .foregroundStyle(.secondary)
            Text(item.title)
                .lineLimit(1)
            Spacer()
            Text(item.detail)
                .font(.system(size: 12))
                .foregroundStyle(.secondary)
                .lineLimit(1)
                .truncationMode(.head)
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
        .background(isSelected ? Color.accentColor.opacity(0.28) : Color.clear)
        .clipShape(RoundedRectangle(cornerRadius: 6))
    }
}

final class PalettePanel: NSPanel {
    override var canBecomeKey: Bool { true }
}

final class CommandPaletteController: NSObject, NSWindowDelegate {
    private let model = PaletteModel()
    private var panel: PalettePanel?
    private var keyMonitor: Any?

    func show(items: [PaletteItem], over parent: NSWindow?) {
        close()
        model.items = items
        model.query = ""
        model.selection = 0

        let hosting = NSHostingController(rootView: PaletteView(model: model))
        let panel = PalettePanel(contentViewController: hosting)
        panel.styleMask = [.titled, .fullSizeContentView, .nonactivatingPanel]
        panel.titleVisibility = .hidden
        panel.titlebarAppearsTransparent = true
        panel.isMovableByWindowBackground = true
        panel.level = .modalPanel
        panel.hidesOnDeactivate = true
        panel.delegate = self
        for button in [NSWindow.ButtonType.closeButton, .miniaturizeButton, .zoomButton] {
            panel.standardWindowButton(button)?.isHidden = true
        }

        let anchor = parent?.frame ?? NSScreen.main?.visibleFrame ?? .zero
        let size = hosting.view.fittingSize
        panel.setContentSize(NSSize(width: 580, height: max(size.height, 120)))
        panel.setFrameTopLeftPoint(NSPoint(
            x: anchor.midX - 290,
            y: anchor.maxY - min(90, anchor.height * 0.15)
        ))
        panel.makeKeyAndOrderFront(nil)
        self.panel = panel

        keyMonitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in
            guard let self, event.window === self.panel else { return event }
            return self.handleKey(event) ? nil : event
        }
    }

    private func handleKey(_ event: NSEvent) -> Bool {
        switch event.keyCode {
        case 125:
            model.moveSelection(by: 1)
        case 126:
            model.moveSelection(by: -1)
        case 53:
            close()
        case 36, 76:
            let item = model.selectedItem
            close()
            item?.run()
        default:
            return false
        }
        return true
    }

    func windowDidResignKey(_ notification: Notification) {
        close()
    }

    func close() {
        if let keyMonitor {
            NSEvent.removeMonitor(keyMonitor)
        }
        keyMonitor = nil
        panel?.delegate = nil
        panel?.orderOut(nil)
        panel = nil
        model.items = []
    }
}
