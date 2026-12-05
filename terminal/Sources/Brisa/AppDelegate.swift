import AppKit
import SwiftTerm

final class AppDelegate: NSObject, NSApplicationDelegate {
    private var controllers: [TerminalWindowController] = []
    private var keyMonitor: Any?
    private var config = Config()
    private let notifier = Notifier()
    private var isTerminating = false
    private var sessionSaveIsScheduled = false
    private var settingsWindowController: SettingsWindowController?
    private let palette = CommandPaletteController()
    private let quickTerminalHotkey = GlobalHotkey()
    private weak var quickTerminal: TerminalWindowController?
    private var applicationBeforeQuickTerminal: NSRunningApplication?
    private var configSaveIsScheduled = false
    private var hotkeyProblemWasShown = false

    func applicationDidFinishLaunching(_ notification: Notification) {
        NSWindow.allowsAutomaticWindowTabbing = true
        Config.registerBundledFonts()
        let loaded = Config.load()
        config = loaded.config
        NSApp.mainMenu = MainMenu.build(config: config)

        notifier.start()
        notifier.onActivate = { [weak self] paneID in
            NSApp.activate(ignoringOtherApps: true)
            _ = self?.controllers.contains { $0.focusPane(withID: paneID) }
        }

        keyMonitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in
            guard let self else { return event }
            return self.handleKeyDown(event) ? nil : event
        }

        if !(config.restoreSession && restoreSession()) {
            openTerminal(layout: .pane(directory: nil), asTabOf: nil, frame: nil)
        }
        quickTerminalHotkey.onPress = { [weak self] in
            self?.toggleQuickTerminal()
        }
        registerQuickTerminalHotkey()
        NSApp.activate(ignoringOtherApps: true)

        if let problem = loaded.problem {
            showConfigProblem(problem)
        }
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        !config.quickTerminalEnabled
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows: Bool) -> Bool {
        if !hasVisibleWindows {
            openTerminal(layout: .pane(directory: nil), asTabOf: nil, frame: nil)
        }
        return true
    }

    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        if config.confirmClose, !CloseConfirmation.confirm(commands: controllers.flatMap(\.runningCommands)) {
            return .terminateCancel
        }
        controllers.forEach { $0.closeIsConfirmed = true }
        flushConfigSave()
        saveSession()
        isTerminating = true
        return .terminateNow
    }

    private var activeController: TerminalWindowController? {
        controllers.first { $0.window === NSApp.keyWindow }
            ?? controllers.first { $0.window === NSApp.mainWindow }
    }

    private func handleKeyDown(_ event: NSEvent) -> Bool {
        guard let controller = controllers.first(where: { $0.window === event.window }),
              controller.focusedTerminal?.hasMarkedText() != true,
              let chord = Chord.from(event),
              let action = config.bindings[chord] else { return false }

        switch action {
        case .send(let bytes):
            guard let terminal = controller.focusedTerminal else { return false }
            terminal.send(bytes)
            return true
        case .sendToShell(let bytes):
            guard let terminal = controller.focusedTerminal, !terminal.fullScreenProgramIsRunning else { return false }
            terminal.send(bytes)
            return true
        case .app(let name):
            return perform(name, in: controller)
        }
    }

    @discardableResult
    private func perform(_ actionName: String, in controller: TerminalWindowController?) -> Bool {
        switch actionName {
        case "copy":
            guard let terminal = controller?.focusedTerminal else { return false }
            if terminal.selectionActive {
                terminal.copy(self)
            } else if !terminal.fullScreenProgramIsRunning {
                terminal.send(Chord.shellCopySequence)
            }
        case "paste":
            guard let terminal = controller?.focusedTerminal else { return false }
            terminal.paste(self)
        case "select_all":
            guard let terminal = controller?.focusedTerminal else { return false }
            terminal.selectAll(nil)
        case "clear":
            controller?.activePane?.clearScreenAndScrollback()
        case "find":
            controller?.activePane?.find(.showFindPanel)
        case "find_next":
            controller?.activePane?.find(.next)
        case "find_previous":
            controller?.activePane?.find(.previous)
        case "new_tab":
            openTerminal(
                layout: .pane(directory: controller?.activePane?.currentDirectory),
                asTabOf: controller,
                frame: nil
            )
        case "new_window":
            openTerminal(
                layout: .pane(directory: controller?.activePane?.currentDirectory),
                asTabOf: nil,
                frame: nil
            )
        case "close_pane":
            controller?.closeActivePane()
        case "close_tab":
            controller?.window?.performClose(nil)
        case "split_right":
            controller?.split(sideBySide: true)
        case "split_down":
            controller?.split(sideBySide: false)
        case "focus_next_pane":
            controller?.focusAdjacentPane(forward: true)
        case "focus_previous_pane":
            controller?.focusAdjacentPane(forward: false)
        case "next_tab":
            controller?.window?.selectNextTab(nil)
        case "previous_tab":
            controller?.window?.selectPreviousTab(nil)
        case "font_bigger":
            controller?.activePane?.changeFontSize(by: 1)
        case "font_smaller":
            controller?.activePane?.changeFontSize(by: -1)
        case "font_reset":
            controller?.activePane?.resetFontSize()
        case "open_config":
            showSettings()
        case "reload_config":
            reloadConfig()
        case "toggle_fullscreen":
            controller?.window?.toggleFullScreen(nil)
        case "previous_prompt":
            controller?.activePane?.jumpToPrompt(previous: true)
        case "next_prompt":
            controller?.activePane?.jumpToPrompt(previous: false)
        case "copy_last_output":
            controller?.activePane?.copyLastCommandOutput()
        case "command_palette":
            showPalette(for: controller)
        case "rename_tab":
            controller?.promptForTabName()
        case "zoom_pane":
            controller?.toggleZoom()
        case "resize_pane_left":
            controller?.resizeActivePane(sideBySide: true, by: -40)
        case "resize_pane_right":
            controller?.resizeActivePane(sideBySide: true, by: 40)
        case "resize_pane_up":
            controller?.resizeActivePane(sideBySide: false, by: -40)
        case "resize_pane_down":
            controller?.resizeActivePane(sideBySide: false, by: 40)
        case "toggle_quick_terminal":
            toggleQuickTerminal()
        default:
            guard actionName.hasPrefix("tab_"), let number = Int(actionName.dropFirst(4)) else { return false }
            selectTab(number, in: controller)
        }
        return true
    }

    @objc func performMenuAction(_ sender: NSMenuItem) {
        guard let actionName = sender.representedObject as? String else { return }
        let keyWindowIsTerminal = controllers.contains { $0.window === NSApp.keyWindow }
        if !keyWindowIsTerminal, let keyWindow = NSApp.keyWindow {
            let appLevelActions: Set<String> = [
                "new_tab", "new_window", "open_config", "reload_config", "toggle_quick_terminal",
            ]
            if actionName == "close_pane" || actionName == "close_tab" {
                keyWindow.performClose(nil)
                return
            }
            guard appLevelActions.contains(actionName) else { return }
        }
        perform(actionName, in: activeController)
    }

    @objc func setTabColor(_ sender: NSMenuItem) {
        activeController?.setTabColor(named: sender.representedObject as? String)
    }

    private func registerQuickTerminalHotkey() {
        guard config.quickTerminalEnabled else {
            quickTerminalHotkey.unregister()
            quickTerminal?.window?.performClose(nil)
            return
        }
        let registered = quickTerminalHotkey.register(chord: config.quickTerminalHotkey)
        if !registered, !hotkeyProblemWasShown {
            hotkeyProblemWasShown = true
            let alert = NSAlert()
            alert.alertStyle = .warning
            alert.messageText = localized("Atajo global no disponible", "Global shortcut unavailable")
            alert.informativeText = localized(
                "No se pudo registrar \(config.quickTerminalHotkey) para la terminal rápida. "
                    + "Otra app lo usa o la combinación no es válida. Cámbialo en quick_terminal_hotkey de config.json.",
                "Could not register \(config.quickTerminalHotkey) for the quick terminal. "
                    + "Another app uses it or the combination is not valid. Change quick_terminal_hotkey in config.json."
            )
            alert.runModal()
        }
    }

    private var quickTerminalFrame: NSRect {
        let screen = (NSScreen.main ?? NSScreen.screens.first)?.visibleFrame ?? NSRect(x: 0, y: 0, width: 1200, height: 800)
        let height = (screen.height * 0.45).rounded()
        return NSRect(x: screen.minX, y: screen.maxY - height, width: screen.width, height: height)
    }

    private func toggleQuickTerminal() {
        if let controller = quickTerminal, let window = controller.window {
            if window.isVisible && window.isKeyWindow && NSApp.isActive {
                window.orderOut(nil)
                applicationBeforeQuickTerminal?.activate()
                applicationBeforeQuickTerminal = nil
                return
            }
            rememberFrontmostApplication()
            window.setFrame(quickTerminalFrame, display: true)
            NSApp.activate(ignoringOtherApps: true)
            window.makeKeyAndOrderFront(nil)
            controller.focusActivePane()
            return
        }

        rememberFrontmostApplication()
        NSApp.activate(ignoringOtherApps: true)
        quickTerminal = openTerminal(
            layout: .pane(directory: nil),
            asTabOf: nil,
            frame: quickTerminalFrame,
            isQuickTerminal: true
        )
    }

    private func rememberFrontmostApplication() {
        let frontmost = NSWorkspace.shared.frontmostApplication
        if frontmost?.processIdentifier != ProcessInfo.processInfo.processIdentifier {
            applicationBeforeQuickTerminal = frontmost
        }
    }

    private func showPalette(for controller: TerminalWindowController?) {
        var items: [PaletteItem] = []

        for action in SettingsModel.shortcutActions where action.name != "command_palette" {
            let chord = config.firstChord(for: action.name).map(SettingsModel.display) ?? ""
            items.append(PaletteItem(title: action.label, detail: chord, symbol: "command") { [weak self] in
                self?.perform(action.name, in: controller)
            })
        }
        for name in TabColor.names {
            let title = "\(localized("Color de pestaña", "Tab color")): \(TabColor.displayName(of: name))"
            items.append(PaletteItem(title: title, detail: "", symbol: "circle.fill") {
                controller?.setTabColor(named: name)
            })
        }
        items.append(PaletteItem(title: localized("Color de pestaña: ninguno", "Tab color: none"), detail: "", symbol: "circle") {
            controller?.setTabColor(named: nil)
        })

        for candidate in controllers where !candidate.isQuickTerminal {
            let title = candidate.window?.title ?? "Brisa"
            let detail = candidate.activePane?.currentDirectory ?? ""
            items.append(PaletteItem(title: localized("Ir a pestaña: \(title)", "Go to tab: \(title)"), detail: detail, symbol: "macwindow") {
                candidate.window?.makeKeyAndOrderFront(nil)
                candidate.focusActivePane()
            })
        }

        for directory in recentDirectories() {
            let name = (directory as NSString).lastPathComponent
            items.append(PaletteItem(title: localized("Ir a carpeta: \(name)", "Go to folder: \(name)"), detail: directory, symbol: "folder") {
                let quoted = "'" + directory.replacingOccurrences(of: "'", with: "'\\''") + "'"
                controller?.activePane?.runCommand("cd \(quoted)")
            })
        }

        palette.show(items: items, over: controller?.window)
    }

    private func recentDirectories() -> [String] {
        let dataHome = ProcessInfo.processInfo.environment["XDG_DATA_HOME"]
            ?? FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".local/share").path
        guard let text = try? String(contentsOfFile: dataHome + "/brisa/dirs", encoding: .utf8) else { return [] }
        let entries: [(stamp: Int, directory: String)] = text.split(separator: "\n").compactMap { line in
            let fields = line.split(separator: "|", maxSplits: 2).map(String.init)
            guard fields.count == 3, let stamp = Int(fields[1]) else { return nil }
            return (stamp, fields[2])
        }
        let safe = entries.filter { entry in
            !entry.directory.unicodeScalars.contains { $0.value < 0x20 || $0.value == 0x7f }
        }
        let now = Int(Date().timeIntervalSince1970)
        return safe.filter { $0.stamp <= now + 60 }.sorted { $0.stamp > $1.stamp }.prefix(40).map(\.directory)
    }

    private func showSettings() {
        if settingsWindowController == nil {
            let controller = SettingsWindowController(config: config)
            controller.onChange = { [weak self] newConfig in
                self?.applyConfig(newConfig, save: true)
            }
            settingsWindowController = controller
        }
        settingsWindowController?.show(config: config)
    }

    private func applyConfig(_ newConfig: Config, save: Bool) {
        let bindingsChanged = newConfig.bindingTexts != config.bindingTexts
        let languageChanged = newConfig.language != config.language
        let quickTerminalChanged = newConfig.quickTerminalEnabled != config.quickTerminalEnabled
            || newConfig.quickTerminalHotkey != config.quickTerminalHotkey
        config = newConfig
        Localization.language = config.language
        if save {
            scheduleConfigSave()
        }
        if bindingsChanged || languageChanged {
            NSApp.mainMenu = MainMenu.build(config: config)
        }
        if languageChanged {
            settingsWindowController?.updateTitle()
        }
        controllers.forEach { $0.apply(config) }
        if quickTerminalChanged {
            hotkeyProblemWasShown = false
            registerQuickTerminalHotkey()
        }
    }

    private func scheduleConfigSave() {
        guard !configSaveIsScheduled else { return }
        configSaveIsScheduled = true
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.4) { [weak self] in
            self?.flushConfigSave()
        }
    }

    private func flushConfigSave() {
        guard configSaveIsScheduled else { return }
        configSaveIsScheduled = false
        config.save()
    }

    private func selectTab(_ number: Int, in controller: TerminalWindowController?) {
        guard let tabs = controller?.window?.tabGroup?.windows, !tabs.isEmpty else { return }
        let index = number == 9 ? tabs.count - 1 : number - 1
        guard tabs.indices.contains(index) else { return }
        tabs[index].makeKeyAndOrderFront(nil)
    }

    private func reloadConfig() {
        let loaded = Config.load()
        applyConfig(loaded.config, save: false)
        settingsWindowController?.replaceConfig(config)
        if let problem = loaded.problem {
            showConfigProblem(problem)
        }
    }

    private func showConfigProblem(_ problem: String) {
        let alert = NSAlert()
        alert.alertStyle = .warning
        alert.messageText = localized("Problema en config.json", "Problem in config.json")
        alert.informativeText = localized("\(problem)\n\nSe usan los valores por defecto donde aplica.\n\(Config.fileURL.path)", "\(problem)\n\nDefaults are used where applicable.\n\(Config.fileURL.path)")
        alert.runModal()
    }

    @discardableResult
    private func openTerminal(
        layout: LayoutNode,
        asTabOf parent: TerminalWindowController?,
        frame: NSRect?,
        isQuickTerminal: Bool = false
    ) -> TerminalWindowController {
        let controller = TerminalWindowController(
            layout: layout,
            config: config,
            frame: frame,
            isQuickTerminal: isQuickTerminal
        )
        controller.onClose = { [weak self] closed in
            self?.controllers.removeAll { $0 === closed }
            self?.scheduleSessionSave()
            self?.refreshTitlesSoon()
        }
        controller.onNewTabRequest = { [weak self] requester in
            self?.openTerminal(
                layout: .pane(directory: requester.activePane?.currentDirectory),
                asTabOf: requester,
                frame: nil
            )
        }
        controller.onStateChange = { [weak self] in
            self?.scheduleSessionSave()
        }
        controller.onCommandFinished = { [weak self] source, pane, command, exitStatus, seconds in
            self?.commandFinished(in: source, pane: pane, command: command, exitStatus: exitStatus, seconds: seconds)
        }
        controllers.append(controller)

        if let window = controller.window {
            if let parentWindow = parent?.window, parent?.isQuickTerminal != true {
                parentWindow.addTabbedWindow(window, ordered: .above)
            }
            window.makeKeyAndOrderFront(nil)
            controller.focusActivePane()
        }
        scheduleSessionSave()
        refreshTitlesSoon()
        return controller
    }

    private func refreshTitlesSoon() {
        DispatchQueue.main.async { [weak self] in
            self?.controllers.forEach { $0.updateTitle() }
        }
    }

    private func commandFinished(
        in controller: TerminalWindowController,
        pane: Pane,
        command: String,
        exitStatus: Int,
        seconds: Int
    ) {
        guard config.notifyAfterSeconds > 0, seconds >= config.notifyAfterSeconds else { return }
        let userIsWatching = NSApp.isActive && controller.window?.isKeyWindow == true
        guard !userIsWatching else { return }

        notifier.commandFinished(command: command, exitStatus: exitStatus, seconds: seconds, paneID: pane.paneID)
        if !NSApp.isActive {
            NSApp.requestUserAttention(.informationalRequest)
        }
    }

    private func scheduleSessionSave() {
        guard !isTerminating, !sessionSaveIsScheduled else { return }
        sessionSaveIsScheduled = true
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { [weak self] in
            guard let self else { return }
            self.sessionSaveIsScheduled = false
            if !self.isTerminating {
                self.saveSession()
            }
        }
    }

    private func saveSession() {
        var savedWindows: [SessionWindow] = []
        var visited = Set<ObjectIdentifier>()

        for controller in controllers where !controller.isQuickTerminal {
            guard let window = controller.window, !visited.contains(ObjectIdentifier(window)) else { continue }
            let group = window.tabGroup?.windows ?? [window]
            group.forEach { visited.insert(ObjectIdentifier($0)) }

            let tabControllers = group.compactMap { tabWindow in
                controllers.first { $0.window === tabWindow }
            }
            let selected = window.tabGroup?.selectedWindow.flatMap { group.firstIndex(of: $0) } ?? 0
            savedWindows.append(SessionWindow(
                frame: NSStringFromRect(window.frame),
                tabs: tabControllers.map { $0.snapshot() },
                selectedTab: selected,
                tabNames: tabControllers.map(\.customTitle),
                tabColors: tabControllers.map(\.tabColorName)
            ))
        }

        Session(windows: savedWindows).save()
    }

    private func restoreSession() -> Bool {
        guard let session = Session.load() else { return false }
        var restoredAny = false

        for savedWindow in session.windows where !savedWindow.tabs.isEmpty {
            var previous: TerminalWindowController?
            var opened: [TerminalWindowController] = []
            for (index, layout) in savedWindow.tabs.enumerated() {
                let controller = openTerminal(
                    layout: layout,
                    asTabOf: previous,
                    frame: previous == nil ? NSRectFromString(savedWindow.frame) : nil
                )
                if let names = savedWindow.tabNames, names.indices.contains(index) {
                    controller.customTitle = names[index]
                }
                if let colors = savedWindow.tabColors, colors.indices.contains(index) {
                    controller.tabColorName = colors[index]
                }
                controller.updateTitle()
                controller.updateTabIndicator()
                previous = controller
                opened.append(controller)
            }
            if opened.indices.contains(savedWindow.selectedTab) {
                opened[savedWindow.selectedTab].window?.makeKeyAndOrderFront(nil)
                opened[savedWindow.selectedTab].focusActivePane()
            }
            restoredAny = true
        }
        return restoredAny
    }
}
