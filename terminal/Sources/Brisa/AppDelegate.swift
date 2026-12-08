import AppKit
import SwiftTerm

final class AppDelegate: NSObject, NSApplicationDelegate, NSMenuItemValidation {
    private var tabs: [TerminalTab] = []
    private var windowControllers: [TerminalWindowController] = []
    private var keyMonitor: Any?
    private var config = Config()
    private let notifier = Notifier()
    private var isTerminating = false
    private var sessionSaveIsScheduled = false
    private var settingsWindowController: SettingsWindowController?
    private let palette = CommandPaletteController()
    private let quickTerminalHotkey = GlobalHotkey()
    private weak var quickTerminal: TerminalTab?
    private var applicationBeforeQuickTerminal: NSRunningApplication?
    private var configSaveIsScheduled = false
    private var hotkeyProblemWasShown = false
    private let configWatcher = ConfigWatcher()
    private let updateChecker = UpdateChecker()
    private var appearanceObservation: NSKeyValueObservation?
    private var didFinishLaunching = false
    private var pendingURLs: [URL] = []
    private var quickTerminalIsAnimating = false
    private var pendingConfirmations = Set<String>()

    func applicationDidFinishLaunching(_ notification: Notification) {
        NSWindow.allowsAutomaticWindowTabbing = false
        Config.registerBundledFonts()
        let loaded = Config.load()
        config = loaded.config
        NSApp.mainMenu = MainMenu.build(config: config)

        notifier.start()
        notifier.onActivate = { [weak self] paneID in
            NSApp.activate(ignoringOtherApps: true)
            _ = self?.tabs.contains { $0.focusPane(withID: paneID) }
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
        NSApp.servicesProvider = self

        configWatcher.onChange = { [weak self] in
            self?.reloadConfig(showsProblems: false)
        }
        configWatcher.start()
        appearanceObservation = NSApp.observe(\.effectiveAppearance) { [weak self] _, _ in
            DispatchQueue.main.async {
                self?.applySystemAppearanceIfNeeded()
            }
        }
        applySystemAppearanceIfNeeded()
        SecureInput.set(config.secureKeyboardEntry)

        if let problem = loaded.problem {
            showConfigProblem(problem)
        }
        didFinishLaunching = true
        let queued = pendingURLs
        pendingURLs = []
        queued.forEach(handle)
        if config.checkForUpdates {
            DispatchQueue.main.asyncAfter(deadline: .now() + 5) { [weak self] in
                self?.updateChecker.checkAutomatically()
            }
        }
    }

    func applicationDidBecomeActive(_ notification: Notification) {
        SecureInput.set(config.secureKeyboardEntry)
    }

    func applicationWillResignActive(_ notification: Notification) {
        SecureInput.set(false)
    }

    func application(_ application: NSApplication, open urls: [URL]) {
        guard didFinishLaunching else {
            pendingURLs.append(contentsOf: urls)
            return
        }
        DispatchQueue.main.async { [weak self] in
            urls.forEach { self?.handle($0) }
        }
    }

    @objc func openInBrisa(_ pasteboard: NSPasteboard, userData: String, error: AutoreleasingUnsafeMutablePointer<NSString>) {
        let options: [NSPasteboard.ReadingOptionKey: Any] = [.urlReadingFileURLsOnly: true]
        let urls = pasteboard.readObjects(forClasses: [NSURL.self], options: options) as? [URL] ?? []
        urls.forEach(handle)
    }

    func validateMenuItem(_ menuItem: NSMenuItem) -> Bool {
        switch menuItem.representedObject as? String {
        case "toggle_secure_input":
            menuItem.state = config.secureKeyboardEntry ? .on : .off
        case "toggle_broadcast":
            menuItem.state = activeController?.isBroadcasting == true ? .on : .off
        default:
            break
        }
        return true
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

    func applicationWillTerminate(_ notification: Notification) {
        updateChecker.installer.installIfStaged()
    }

    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        if config.confirmClose, !CloseConfirmation.confirm(commands: tabs.flatMap(\.runningCommands)) {
            return .terminateCancel
        }
        windowControllers.forEach { $0.closeIsConfirmed = true }
        flushConfigSave()
        saveSession(includingScrollback: config.restoreSession && config.restoreScrollback)
        SecureInput.set(false)
        isTerminating = true
        return .terminateNow
    }

    private var activeController: TerminalTab? {
        for window in [NSApp.keyWindow, NSApp.mainWindow].compactMap({ $0 }) {
            if let tab = tabs.first(where: { $0.isSelected && $0.window === window }) { return tab }
        }
        return nil
    }

    private func handleKeyDown(_ event: NSEvent) -> Bool {
        guard let controller = tabs.first(where: { $0.isSelected && $0.window === event.window }),
              controller.focusedTerminal?.hasMarkedText() != true else { return false }
        if controller.focusedTerminal?.handleCompletionMenuKey(event) == true {
            return true
        }
        guard let chord = Chord.from(event), let action = config.bindings[chord] else {
            controller.broadcast(keyEvent: event)
            return false
        }

        switch action {
        case .send(let bytes):
            guard let terminal = controller.focusedTerminal else { return false }
            terminal.send(bytes)
            controller.broadcast(bytes: bytes)
            return true
        case .sendToShell(let bytes):
            guard let terminal = controller.focusedTerminal, !terminal.fullScreenProgramIsRunning,
                  controller.activePane?.shellKind == .zsh else { return false }
            terminal.send(bytes)
            controller.broadcast(bytes: bytes)
            return true
        case .snippet(let name):
            return runSnippet(named: name, in: controller)
        case .app(let name):
            return perform(name, in: controller)
        }
    }

    @discardableResult
    private func perform(_ actionName: String, in controller: TerminalTab?) -> Bool {
        switch actionName {
        case "copy":
            guard let terminal = controller?.focusedTerminal else { return false }
            if terminal.selectionActive {
                terminal.copy(self)
            } else if !terminal.fullScreenProgramIsRunning, controller?.activePane?.shellKind == .zsh {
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
                frame: nil,
                profileName: controller?.profileIsManual == true ? controller?.profileName : nil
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
            if let controller { controller.host?.close(controller) }
        case "split_right":
            controller?.split(sideBySide: true)
        case "split_down":
            controller?.split(sideBySide: false)
        case "focus_next_pane":
            controller?.focusAdjacentPane(forward: true)
        case "focus_previous_pane":
            controller?.focusAdjacentPane(forward: false)
        case "next_tab":
            controller?.host?.selectAdjacentTab(forward: true)
        case "previous_tab":
            controller?.host?.selectAdjacentTab(forward: false)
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
        case "focus_pane_left":
            controller?.focusPane(toward: .minX)
        case "focus_pane_right":
            controller?.focusPane(toward: .maxX)
        case "focus_pane_up":
            controller?.focusPane(toward: .maxY)
        case "focus_pane_down":
            controller?.focusPane(toward: .minY)
        case "toggle_broadcast":
            controller?.toggleBroadcast()
        case "toggle_secure_input":
            updateConfig { $0.secureKeyboardEntry.toggle() }
        case "rerun_last_command":
            controller?.activePane?.rerunLastCommand()
        case "copy_last_command":
            controller?.activePane?.copyLastCommand()
        case "select_last_output":
            controller?.activePane?.selectLastCommandOutput()
        case "import_theme":
            importTheme()
        case "check_for_updates":
            updateChecker.check(reportsWhenCurrent: true)
        case "new_ssh_tab":
            showSSHPalette(for: controller)
        default:
            guard actionName.hasPrefix("tab_"), let number = Int(actionName.dropFirst(4)) else { return false }
            selectTab(number, in: controller)
        }
        return true
    }

    @objc func performMenuAction(_ sender: NSMenuItem) {
        guard let actionName = sender.representedObject as? String else { return }
        let keyWindowIsTerminal = windowControllers.contains { $0.window === NSApp.keyWindow }
        if !keyWindowIsTerminal, let keyWindow = NSApp.keyWindow {
            let appLevelActions: Set<String> = [
                "new_tab", "new_window", "open_config", "reload_config", "toggle_quick_terminal",
                "toggle_secure_input", "import_theme", "check_for_updates", "new_ssh_tab",
            ]
            if actionName == "close_pane" || actionName == "close_tab" {
                keyWindow.performClose(nil)
                return
            }
            guard appLevelActions.contains(actionName) else { return }
        }
        perform(actionName, in: activeController)
    }

    @objc func showAboutPanel(_ sender: Any?) {
        AboutPanel.show()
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

    private func updateConfig(_ change: (inout Config) -> Void) {
        var updated = config
        change(&updated)
        applyConfig(updated, save: true)
    }

    private func runSnippet(named name: String, in controller: TerminalTab?) -> Bool {
        guard let snippet = config.snippets.first(where: { $0.name == name }), let pane = controller?.activePane else {
            return false
        }
        if snippet.runs {
            pane.runCommand(snippet.command)
        } else {
            pane.insertText(snippet.command)
        }
        return true
    }

    private func applySystemAppearanceIfNeeded() {
        guard config.followSystemAppearance else { return }
        let isDark = NSApp.effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        guard let theme = config.themeForAppearance(isDark: isDark), config.matchingThemeName != theme.name else { return }
        updateConfig { $0.apply(theme) }
    }

    private func importTheme() {
        let panel = NSOpenPanel()
        panel.allowsMultipleSelection = true
        panel.canChooseDirectories = false
        panel.message = localized(
            "Elige temas de iTerm2 (.itermcolors), Ghostty, base16 (.yaml) o Brisa (.json).",
            "Choose iTerm2 (.itermcolors), Ghostty, base16 (.yaml) or Brisa (.json) themes."
        )
        guard panel.runModal() == .OK else { return }
        let imported = panel.urls.compactMap(ThemeImporter.importTheme)
        guard let last = imported.last else {
            let alert = NSAlert()
            alert.alertStyle = .warning
            alert.messageText = localized("No se pudo importar el tema", "Could not import the theme")
            alert.informativeText = localized(
                "El archivo no tiene fondo, texto y 16 colores ANSI en un formato reconocido.",
                "The file does not have a background, a foreground and 16 ANSI colors in a known format."
            )
            alert.runModal()
            return
        }
        updateConfig { $0.apply(last) }
    }

    private var quickTerminalScreenFrame: NSRect {
        var screen = NSScreen.main ?? NSScreen.screens.first
        if config.quickTerminalScreen == "mouse" {
            let mouse = NSEvent.mouseLocation
            screen = NSScreen.screens.first { NSMouseInRect(mouse, $0.frame, false) } ?? screen
        }
        return screen?.visibleFrame ?? NSRect(x: 0, y: 0, width: 1200, height: 800)
    }

    private func quickTerminalFrames() -> (shown: NSRect, hidden: NSRect) {
        let screen = quickTerminalScreenFrame
        let fraction = config.quickTerminalSize
        switch config.quickTerminalPosition {
        case "bottom":
            let height = (screen.height * fraction).rounded()
            let shown = NSRect(x: screen.minX, y: screen.minY, width: screen.width, height: height)
            return (shown, shown.offsetBy(dx: 0, dy: -height))
        case "left":
            let width = (screen.width * fraction).rounded()
            let shown = NSRect(x: screen.minX, y: screen.minY, width: width, height: screen.height)
            return (shown, shown.offsetBy(dx: -width, dy: 0))
        case "right":
            let width = (screen.width * fraction).rounded()
            let shown = NSRect(x: screen.maxX - width, y: screen.minY, width: width, height: screen.height)
            return (shown, shown.offsetBy(dx: width, dy: 0))
        default:
            let height = (screen.height * fraction).rounded()
            let shown = NSRect(x: screen.minX, y: screen.maxY - height, width: screen.width, height: height)
            return (shown, shown.offsetBy(dx: 0, dy: height))
        }
    }

    private var quickTerminalAnimates: Bool {
        config.quickTerminalAnimates && !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
    }

    private func showQuickTerminal(_ controller: TerminalTab) {
        guard let window = controller.window else { return }
        let frames = quickTerminalFrames()
        NSApp.activate(ignoringOtherApps: true)
        if quickTerminalAnimates {
            window.setFrame(frames.hidden, display: false)
            window.alphaValue = 0
            window.makeKeyAndOrderFront(nil)
            quickTerminalIsAnimating = true
            NSAnimationContext.runAnimationGroup({ context in
                context.duration = 0.16
                context.timingFunction = CAMediaTimingFunction(name: .easeOut)
                window.animator().setFrame(frames.shown, display: true)
                window.animator().alphaValue = 1
            }, completionHandler: { [weak self] in
                self?.quickTerminalIsAnimating = false
            })
        } else {
            window.alphaValue = 1
            window.setFrame(frames.shown, display: true)
            window.makeKeyAndOrderFront(nil)
        }
        controller.focusActivePane()
    }

    private func hideQuickTerminal(_ controller: TerminalTab, restoresPreviousApplication: Bool) {
        guard let window = controller.window, window.isVisible else { return }
        let previous = applicationBeforeQuickTerminal
        applicationBeforeQuickTerminal = nil
        let finish = {
            window.orderOut(nil)
            window.alphaValue = 1
            if restoresPreviousApplication {
                previous?.activate()
            }
        }
        guard quickTerminalAnimates else {
            finish()
            return
        }
        quickTerminalIsAnimating = true
        NSAnimationContext.runAnimationGroup({ context in
            context.duration = 0.14
            context.timingFunction = CAMediaTimingFunction(name: .easeIn)
            window.animator().setFrame(quickTerminalFrames().hidden, display: true)
            window.animator().alphaValue = 0
        }, completionHandler: { [weak self] in
            self?.quickTerminalIsAnimating = false
            finish()
        })
    }

    private func toggleQuickTerminal() {
        guard !quickTerminalIsAnimating else { return }
        if let controller = quickTerminal, let window = controller.window {
            if window.isVisible && window.isKeyWindow && NSApp.isActive {
                hideQuickTerminal(controller, restoresPreviousApplication: true)
                return
            }
            rememberFrontmostApplication()
            showQuickTerminal(controller)
            return
        }

        rememberFrontmostApplication()
        let controller = openTerminal(
            layout: .pane(directory: nil),
            asTabOf: nil,
            frame: quickTerminalFrames().shown,
            isQuickTerminal: true
        )
        quickTerminal = controller
        showQuickTerminal(controller)
    }

    private func quickTerminalDidResignKey(_ controller: TerminalTab) {
        guard config.quickTerminalAutohide, !quickTerminalIsAnimating else { return }
        DispatchQueue.main.async { [weak self, weak controller] in
            guard let self, let controller, let window = controller.window, window.isVisible, !window.isKeyWindow,
                  window.attachedSheet == nil, !(NSApp.keyWindow is PalettePanel) else { return }
            self.hideQuickTerminal(controller, restoresPreviousApplication: false)
        }
    }

    private func rememberFrontmostApplication() {
        let frontmost = NSWorkspace.shared.frontmostApplication
        if frontmost?.processIdentifier != ProcessInfo.processInfo.processIdentifier {
            applicationBeforeQuickTerminal = frontmost
        }
    }

    private func openSSHTab(host: String, from controller: TerminalTab?) {
        openTerminal(
            layout: .pane(directory: nil),
            asTabOf: controller,
            frame: nil,
            initialCommand: "ssh " + BrisaTerminalView.shellQuoted(host)
        )
    }

    private func sshItems(for controller: TerminalTab?) -> [PaletteItem] {
        SSHHosts.configured().map { host in
            PaletteItem(title: "SSH: \(host)", detail: "~/.ssh/config", symbol: "network") { [weak self] in
                self?.openSSHTab(host: host, from: controller)
            }
        }
    }

    private func showSSHPalette(for controller: TerminalTab?) {
        let items = sshItems(for: controller)
        guard !items.isEmpty else {
            let alert = NSAlert()
            alert.messageText = localized("No hay hosts en ~/.ssh/config", "No hosts in ~/.ssh/config")
            alert.informativeText = localized(
                "Añade entradas Host a ~/.ssh/config para verlas aquí.",
                "Add Host entries to ~/.ssh/config to see them here."
            )
            alert.runModal()
            return
        }
        palette.show(items: items, over: controller?.window)
    }

    private func toggleItems() -> [PaletteItem] {
        let toggles: [(String, String, WritableKeyPath<Config, Bool>)] = [
            ("Seguir tema claro/oscuro del sistema", "Follow system light/dark theme", \.followSystemAppearance),
            ("Copiar al seleccionar", "Copy on select", \.copyOnSelect),
            ("Entrada de teclado segura", "Secure keyboard entry", \.secureKeyboardEntry),
            ("Permitir que los programas lean el portapapeles", "Let programs read the clipboard", \.clipboardRead),
            ("Notificaciones de programas", "Notifications from programs", \.programNotifications),
            ("Renderizado por GPU (Metal)", "GPU rendering (Metal)", \.gpuRendering),
            ("Ocultar terminal rápida al perder el foco", "Hide quick terminal when it loses focus", \.quickTerminalAutohide),
            ("Clic mueve el cursor", "Click moves the cursor", \.clickMovesCursor),
            ("Menú de completado con Tab", "Tab completion menu", \.completionMenu),
            ("Mostrar la barra con una sola pestaña", "Show the tab bar with a single tab", \.alwaysShowTabBar),
        ]
        return toggles.map { spanish, english, keyPath in
            let state = config[keyPath: keyPath] ? localized("activado", "on") : localized("desactivado", "off")
            return PaletteItem(title: localized("Alternar: \(spanish)", "Toggle: \(english)"), detail: state, symbol: "switch.2") { [weak self] in
                self?.updateConfig { $0[keyPath: keyPath].toggle() }
            }
        }
    }

    private func showPalette(for controller: TerminalTab?) {
        var items: [PaletteItem] = []

        for action in SettingsModel.shortcutActions where action.name != "command_palette" {
            let chord = config.firstChord(for: action.name).map(SettingsModel.display) ?? ""
            items.append(PaletteItem(title: action.label, detail: chord, symbol: "command") { [weak self] in
                self?.perform(action.name, in: controller)
            })
        }
        for snippet in config.snippets {
            items.append(PaletteItem(title: "Snippet: \(snippet.name)", detail: snippet.command, symbol: "text.insert") { [weak self] in
                _ = self?.runSnippet(named: snippet.name, in: controller)
            })
        }
        for theme in Config.allThemes {
            items.append(PaletteItem(title: localized("Tema: \(theme.name)", "Theme: \(theme.name)"), detail: "", symbol: "paintpalette") { [weak self] in
                self?.updateConfig { config in
                    config.apply(theme)
                    if config.followSystemAppearance {
                        if theme.isDark { config.darkTheme = theme.name } else { config.lightTheme = theme.name }
                    }
                }
            })
        }
        for profile in config.profiles {
            items.append(PaletteItem(
                title: localized("Nueva pestaña con perfil: \(profile.name)", "New tab with profile: \(profile.name)"),
                detail: profile.command ?? "",
                symbol: "person.crop.rectangle"
            ) { [weak self] in
                self?.openTerminal(
                    layout: .pane(directory: profile.directory.map { ($0 as NSString).expandingTildeInPath }
                        ?? controller?.activePane?.currentDirectory),
                    asTabOf: controller,
                    frame: nil,
                    profileName: profile.name,
                    initialCommand: profile.command
                )
            })
            items.append(PaletteItem(
                title: localized("Perfil de esta pestaña: \(profile.name)", "Profile for this tab: \(profile.name)"),
                detail: "",
                symbol: "person.crop.rectangle"
            ) {
                controller?.setProfile(named: profile.name, manual: true)
            })
        }
        if controller?.profileName != nil {
            items.append(PaletteItem(title: localized("Perfil de esta pestaña: ninguno", "Profile for this tab: none"), detail: "", symbol: "person.crop.rectangle") {
                controller?.setProfile(named: nil, manual: false)
                controller?.applyAutomaticProfile()
            })
        }
        items.append(contentsOf: toggleItems())
        for name in TabColor.names {
            let title = "\(localized("Color de pestaña", "Tab color")): \(TabColor.displayName(of: name))"
            items.append(PaletteItem(title: title, detail: "", symbol: "circle.fill") {
                controller?.setTabColor(named: name)
            })
        }
        items.append(PaletteItem(title: localized("Color de pestaña: ninguno", "Tab color: none"), detail: "", symbol: "circle") {
            controller?.setTabColor(named: nil)
        })
        let tabsOnSide = config.tabPosition == "side"
        items.append(PaletteItem(
            title: tabsOnSide ? localized("Mover las pestañas arriba", "Move tabs to the top") : localized("Mover las pestañas a un lado", "Move tabs to the side"),
            detail: "",
            symbol: tabsOnSide ? "rectangle.topthird.inset.filled" : "sidebar.left"
        ) { [weak self] in
            self?.updateConfig { $0.tabPosition = tabsOnSide ? "top" : "side" }
        })

        for candidate in tabs where !candidate.isQuickTerminal {
            let title = candidate.title
            let detail = candidate.activePane?.currentDirectory ?? ""
            items.append(PaletteItem(title: localized("Ir a pestaña: \(title)", "Go to tab: \(title)"), detail: detail, symbol: "macwindow") {
                candidate.reveal()
            })
        }

        for directory in recentDirectories() {
            let name = (directory as NSString).lastPathComponent
            items.append(PaletteItem(title: localized("Ir a carpeta: \(name)", "Go to folder: \(name)"), detail: directory, symbol: "folder") {
                let quoted = "'" + directory.replacingOccurrences(of: "'", with: "'\\''") + "'"
                controller?.activePane?.runCommand("cd \(quoted)")
            })
        }
        items.append(contentsOf: sshItems(for: controller))
        for command in ShellHistory.recent() {
            items.append(PaletteItem(title: command, detail: localized("historial", "history"), symbol: "clock.arrow.circlepath") {
                controller?.activePane?.insertText(command)
            })
        }

        palette.show(items: items, over: controller?.window)
    }

    private static let requestsDirectory = FileManager.default.homeDirectoryForCurrentUser
        .appendingPathComponent("Library/Application Support/Brisa/requests")

    private func existingDirectory(_ path: String?) -> String? {
        guard let path, !path.isEmpty else { return nil }
        let expanded = ((path as NSString).expandingTildeInPath as NSString).standardizingPath
        var isDirectory: ObjCBool = false
        guard expanded.hasPrefix("/"), FileManager.default.fileExists(atPath: expanded, isDirectory: &isDirectory) else { return nil }
        return isDirectory.boolValue ? expanded : (expanded as NSString).deletingLastPathComponent
    }

    private func handle(_ url: URL) {
        if url.isFileURL {
            performRequest(action: "new-tab", directory: url.path, command: nil, isTrusted: true)
            return
        }
        switch url.scheme?.lowercased() {
        case "ssh":
            guard let host = url.host, SSHHosts.isValidHost(host) else { return }
            var arguments: [String] = []
            if let port = url.port, (1...65_535).contains(port) {
                arguments += ["-p", String(port)]
            }
            if let user = url.user, SSHHosts.isValidHost(user) {
                arguments.append("\(user)@\(host)")
            } else {
                arguments.append(host)
            }
            performRequest(action: "run", directory: nil, command: "ssh " + arguments.joined(separator: " "), isTrusted: false)
        case "brisa":
            guard let action = url.host?.lowercased() else { return }
            if action == "request" {
                handleLocalRequest(named: url.lastPathComponent)
                return
            }
            let query = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems ?? []
            func value(_ name: String) -> String? { query.first { $0.name == name }?.value }
            var resolved = action
            if action == "split" {
                resolved = value("direction") == "down" ? "split-down" : "split-right"
            }
            performRequest(action: resolved, directory: value("dir"), command: value("cmd"), isTrusted: false)
        default:
            break
        }
    }

    private func handleLocalRequest(named name: String) {
        guard UUID(uuidString: name) != nil else { return }
        let file = AppDelegate.requestsDirectory.appendingPathComponent(name)
        defer { try? FileManager.default.removeItem(at: file) }
        guard let attributes = try? FileManager.default.attributesOfItem(atPath: file.path),
              (attributes[.ownerAccountID] as? NSNumber)?.uint32Value == getuid(),
              attributes[.type] as? FileAttributeType == .typeRegular,
              let text = try? String(contentsOf: file, encoding: .utf8) else { return }
        let lines = text.split(separator: "\n", maxSplits: 2, omittingEmptySubsequences: false).map(String.init)
        guard lines.count == 3 else { return }
        let command = lines[2].trimmingCharacters(in: .newlines)
        performRequest(action: lines[0], directory: lines[1], command: command.isEmpty ? nil : command, isTrusted: true)
    }

    private func performRequest(action: String, directory: String?, command: String?, isTrusted: Bool) {
        let directory = existingDirectory(directory)
        var command = command
        if let text = command {
            let hasControls = text.unicodeScalars.contains { $0.value < 0x20 || $0.value == 0x7f }
            guard !hasControls, text.count <= 2000 else {
                NSSound.beep()
                return
            }
        }
        guard ["new-tab", "new-window", "split-right", "split-down", "run"].contains(action) else { return }
        if action != "run" && !isTrusted {
            command = nil
        }
        if action == "run", command == nil { return }

        NSApp.activate(ignoringOtherApps: true)
        if let command, !isTrusted {
            guard !pendingConfirmations.contains(command) else { return }
            let alert = NSAlert()
            alert.alertStyle = .warning
            alert.messageText = localized("¿Ejecutar este comando?", "Run this command?")
            alert.informativeText = localized(
                "Un enlace abierto fuera de Brisa quiere ejecutar:\n\n\(command)",
                "A link opened outside Brisa wants to run:\n\n\(command)"
            )
            alert.addButton(withTitle: localized("Cancelar", "Cancel"))
            alert.addButton(withTitle: localized("Ejecutar", "Run"))
            pendingConfirmations.insert(command)
            let response = alert.runModal()
            pendingConfirmations.remove(command)
            guard response == .alertSecondButtonReturn else { return }
        }

        let target = activeController.flatMap { $0.isQuickTerminal ? nil : $0 } ?? tabs.first { !$0.isQuickTerminal }
        switch action {
        case "split-right", "split-down":
            guard let target else {
                openTerminal(layout: .pane(directory: directory), asTabOf: nil, frame: nil, initialCommand: command)
                return
            }
            target.window?.makeKeyAndOrderFront(nil)
            target.split(sideBySide: action == "split-right", directory: directory, initialCommand: command)
        case "new-window":
            openTerminal(layout: .pane(directory: directory), asTabOf: nil, frame: nil, initialCommand: command)
        default:
            openTerminal(layout: .pane(directory: directory), asTabOf: target, frame: nil, initialCommand: command)
        }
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
                self?.applyConfig(newConfig, save: true, syncsSettings: false)
            }
            controller.onImportTheme = { [weak self] in
                self?.importTheme()
            }
            settingsWindowController = controller
        }
        settingsWindowController?.show(config: config)
    }

    private func applyConfig(_ newConfig: Config, save: Bool, syncsSettings: Bool = true) {
        let bindingsChanged = newConfig.bindingTexts != config.bindingTexts
        let languageChanged = newConfig.language != config.language
        let quickTerminalChanged = newConfig.quickTerminalEnabled != config.quickTerminalEnabled
            || newConfig.quickTerminalHotkey != config.quickTerminalHotkey
        let quickTerminalPlacementChanged = newConfig.quickTerminalPosition != config.quickTerminalPosition
            || newConfig.quickTerminalSize != config.quickTerminalSize
            || newConfig.quickTerminalScreen != config.quickTerminalScreen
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
        windowControllers.forEach { $0.apply(config) }
        if quickTerminalChanged {
            hotkeyProblemWasShown = false
            registerQuickTerminalHotkey()
        }
        if quickTerminalPlacementChanged, let window = quickTerminal?.window, window.isVisible {
            window.setFrame(quickTerminalFrames().shown, display: true)
        }
        SecureInput.set(config.secureKeyboardEntry && NSApp.isActive)
        if syncsSettings {
            settingsWindowController?.replaceConfig(config)
        }
        applySystemAppearanceIfNeeded()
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
        configWatcher.remember()
    }

    private func selectTab(_ number: Int, in controller: TerminalTab?) {
        guard let host = controller?.host,
              let index = TabShortcuts.index(forTabNumber: number, tabCount: host.tabs.count) else { return }
        host.selectTab(at: index)
    }

    private func reloadConfig(showsProblems: Bool = true) {
        Config.reloadUserThemes()
        let loaded = Config.load()
        configWatcher.remember()
        if Config.fileOnDiskIsUnreadable, !showsProblems { return }
        applyConfig(loaded.config, save: false)
        if showsProblems, let problem = loaded.problem {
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
        asTabOf parent: TerminalTab?,
        frame: NSRect?,
        isQuickTerminal: Bool = false,
        profileName: String? = nil,
        initialCommand: String? = nil,
        restoresScrollback: Bool = false
    ) -> TerminalTab {
        let tab = TerminalTab(
            layout: layout,
            config: config,
            isQuickTerminal: isQuickTerminal,
            profileName: profileName,
            initialCommand: initialCommand,
            restoresScrollback: restoresScrollback
        )
        tab.onProgramNotification = { [weak self, weak tab] pane, title, body in
            guard let self, let tab, self.config.programNotifications else { return }
            guard !(tab.isVisibleToUser && tab.activePane === pane) else { return }
            self.notifier.programNotification(title: title.isEmpty ? pane.title : title, body: body, paneID: pane.paneID)
        }
        tab.onProgressChange = { [weak self] in
            DockProgress.show(self?.tabs.flatMap(\.panes).compactMap(\.progress).first)
        }
        tab.onClose = { [weak self] closed in
            self?.tabs.removeAll { $0 === closed }
            self?.scheduleSessionSave()
            self?.refreshTitlesSoon()
        }
        tab.onStateChange = { [weak self] in
            self?.scheduleSessionSave()
        }
        tab.onCommandFinished = { [weak self] source, pane, command, exitStatus, seconds in
            self?.commandFinished(in: source, pane: pane, command: command, exitStatus: exitStatus, seconds: seconds)
        }
        tabs.append(tab)

        if let parent, let host = parent.host, !parent.isQuickTerminal, !isQuickTerminal {
            host.add(tab, after: parent)
            host.window?.makeKeyAndOrderFront(nil)
            tab.focusActivePane()
        } else {
            let host = makeWindowController(frame: frame, isQuickTerminal: isQuickTerminal)
            host.add(tab)
            if !isQuickTerminal {
                host.window?.makeKeyAndOrderFront(nil)
                tab.focusActivePane()
            }
        }
        scheduleSessionSave()
        refreshTitlesSoon()
        return tab
    }

    private func makeWindowController(frame: NSRect?, isQuickTerminal: Bool) -> TerminalWindowController {
        let host = TerminalWindowController(config: config, frame: frame, isQuickTerminal: isQuickTerminal)
        host.onClose = { [weak self] closed in
            self?.windowControllers.removeAll { $0 === closed }
            self?.scheduleSessionSave()
        }
        host.onNewTabRequest = { [weak self] requester in
            self?.openTerminal(
                layout: .pane(directory: requester.activePane?.currentDirectory),
                asTabOf: requester,
                frame: nil,
                profileName: requester.profileIsManual ? requester.profileName : nil
            )
        }
        host.onResignKey = { [weak self] resigned in
            if resigned.isQuickTerminal, let tab = resigned.tabs.first {
                self?.quickTerminalDidResignKey(tab)
            }
        }
        host.onStateChange = { [weak self] in
            self?.scheduleSessionSave()
        }
        host.onSidebarWidthChange = { [weak self] width in
            guard let self else { return }
            self.config.tabSidebarWidth = width
            self.windowControllers.forEach { $0.setSidebarWidth(width) }
            self.settingsWindowController?.replaceConfig(self.config)
            self.scheduleConfigSave()
        }
        windowControllers.append(host)
        return host
    }

    private func refreshTitlesSoon() {
        DispatchQueue.main.async { [weak self] in
            self?.tabs.forEach { $0.updateTitle() }
        }
    }

    private func commandFinished(
        in controller: TerminalTab,
        pane: Pane,
        command: String,
        exitStatus: Int,
        seconds: Int
    ) {
        guard config.notifyAfterSeconds > 0, seconds >= config.notifyAfterSeconds else { return }
        guard !controller.isVisibleToUser else { return }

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

    private func saveSession(includingScrollback: Bool = false) {
        if includingScrollback {
            try? FileManager.default.removeItem(at: Pane.scrollbackDirectory)
        }
        let savedWindows = windowControllers
            .filter { !$0.isQuickTerminal && !$0.tabs.isEmpty }
            .map { $0.sessionWindow(savingScrollback: includingScrollback) }
        Session(windows: savedWindows).save()
    }

    private func restoreSession() -> Bool {
        guard let session = Session.load() else { return false }
        var restoredAny = false
        defer { try? FileManager.default.removeItem(at: Pane.scrollbackDirectory) }

        for savedWindow in session.windows where !savedWindow.tabs.isEmpty {
            var previous: TerminalTab?
            var opened: [TerminalTab] = []
            for (index, layout) in savedWindow.tabs.enumerated() {
                var profileName: String?
                if let profiles = savedWindow.tabProfiles, profiles.indices.contains(index) {
                    profileName = profiles[index]
                }
                let controller = openTerminal(
                    layout: layout,
                    asTabOf: previous,
                    frame: previous == nil ? NSRectFromString(savedWindow.frame) : nil,
                    profileName: profileName,
                    restoresScrollback: config.restoreScrollback
                )
                if let names = savedWindow.tabNames, names.indices.contains(index) {
                    controller.customTitle = names[index]
                }
                if let colors = savedWindow.tabColors, colors.indices.contains(index), colors[index] != nil {
                    controller.tabColorName = colors[index]
                }
                controller.updateTitle()
                controller.updateTabIndicator()
                previous = controller
                opened.append(controller)
            }
            if opened.indices.contains(savedWindow.selectedTab) {
                opened[savedWindow.selectedTab].reveal()
            }
            restoredAny = true
        }
        return restoredAny
    }
}
