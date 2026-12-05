import AppKit

enum MainMenu {
    static func build(config: Config) -> NSMenu {
        let mainMenu = NSMenu()
        mainMenu.addItem(submenuItem(applicationMenu(config)))
        mainMenu.addItem(submenuItem(shellMenu(config)))
        mainMenu.addItem(submenuItem(editMenu(config)))
        mainMenu.addItem(submenuItem(viewMenu(config)))
        let windowMenu = windowMenu(config)
        mainMenu.addItem(submenuItem(windowMenu))
        NSApp.windowsMenu = windowMenu
        return mainMenu
    }

    private static func submenuItem(_ menu: NSMenu) -> NSMenuItem {
        let item = NSMenuItem()
        item.submenu = menu
        return item
    }

    private static func standardItem(
        _ title: String,
        _ action: Selector?,
        _ key: String = "",
        modifiers: NSEvent.ModifierFlags = [.command]
    ) -> NSMenuItem {
        let item = NSMenuItem(title: title, action: action, keyEquivalent: key)
        item.keyEquivalentModifierMask = modifiers
        return item
    }

    private static func assignShortcut(of actionName: String, to item: NSMenuItem, config: Config) {
        guard let chord = config.firstChord(for: actionName),
              let equivalent = Chord.menuEquivalent(for: chord) else { return }
        item.keyEquivalent = equivalent.key
        item.keyEquivalentModifierMask = equivalent.modifiers
    }

    private static func actionItem(_ title: String, _ actionName: String, _ config: Config) -> NSMenuItem {
        let item = NSMenuItem(title: title, action: #selector(AppDelegate.performMenuAction(_:)), keyEquivalent: "")
        item.representedObject = actionName
        assignShortcut(of: actionName, to: item, config: config)
        return item
    }

    private static func responderItem(
        _ title: String,
        _ action: Selector,
        _ actionName: String,
        _ config: Config
    ) -> NSMenuItem {
        let item = NSMenuItem(title: title, action: action, keyEquivalent: "")
        assignShortcut(of: actionName, to: item, config: config)
        return item
    }

    private static func applicationMenu(_ config: Config) -> NSMenu {
        let menu = NSMenu()
        menu.addItem(standardItem(localized("Acerca de Brisa", "About Brisa"), #selector(NSApplication.orderFrontStandardAboutPanel(_:))))
        menu.addItem(.separator())
        menu.addItem(actionItem(localized("Ajustes…", "Settings…"), "open_config", config))
        menu.addItem(actionItem(localized("Recargar ajustes", "Reload Settings"), "reload_config", config))
        menu.addItem(actionItem(localized("Buscar actualizaciones…", "Check for Updates…"), "check_for_updates", config))
        menu.addItem(.separator())
        menu.addItem(actionItem(localized("Entrada de teclado segura", "Secure Keyboard Entry"), "toggle_secure_input", config))
        menu.addItem(.separator())
        menu.addItem(standardItem(localized("Ocultar Brisa", "Hide Brisa"), #selector(NSApplication.hide(_:)), "h"))
        menu.addItem(standardItem(
            localized("Ocultar otros", "Hide Others"),
            #selector(NSApplication.hideOtherApplications(_:)),
            "h",
            modifiers: [.command, .option]
        ))
        menu.addItem(.separator())
        menu.addItem(standardItem(localized("Salir de Brisa", "Quit Brisa"), #selector(NSApplication.terminate(_:)), "q"))
        return menu
    }

    private static func shellMenu(_ config: Config) -> NSMenu {
        let menu = NSMenu(title: "Shell")
        menu.addItem(actionItem(localized("Nueva pestaña", "New Tab"), "new_tab", config))
        menu.addItem(actionItem(localized("Nueva ventana", "New Window"), "new_window", config))
        menu.addItem(actionItem(localized("Nueva pestaña SSH…", "New SSH Tab…"), "new_ssh_tab", config))
        menu.addItem(.separator())
        menu.addItem(actionItem(localized("Dividir a la derecha", "Split Right"), "split_right", config))
        menu.addItem(actionItem(localized("Dividir abajo", "Split Down"), "split_down", config))
        menu.addItem(actionItem(localized("Panel siguiente", "Next Pane"), "focus_next_pane", config))
        menu.addItem(actionItem(localized("Panel anterior", "Previous Pane"), "focus_previous_pane", config))
        menu.addItem(actionItem(localized("Panel de la izquierda", "Pane on the Left"), "focus_pane_left", config))
        menu.addItem(actionItem(localized("Panel de la derecha", "Pane on the Right"), "focus_pane_right", config))
        menu.addItem(actionItem(localized("Panel de arriba", "Pane Above"), "focus_pane_up", config))
        menu.addItem(actionItem(localized("Panel de abajo", "Pane Below"), "focus_pane_down", config))
        menu.addItem(.separator())
        menu.addItem(actionItem(localized("Escribir en todos los paneles", "Type in All Panes"), "toggle_broadcast", config))
        menu.addItem(actionItem(localized("Maximizar panel", "Zoom Pane"), "zoom_pane", config))
        menu.addItem(.separator())
        menu.addItem(actionItem(localized("Renombrar pestaña…", "Rename Tab…"), "rename_tab", config))
        let colorItem = NSMenuItem(title: localized("Color de pestaña", "Tab Color"), action: nil, keyEquivalent: "")
        let colorMenu = NSMenu(title: localized("Color de pestaña", "Tab Color"))
        let noColor = NSMenuItem(title: localized("Ninguno", "None"), action: #selector(AppDelegate.setTabColor(_:)), keyEquivalent: "")
        colorMenu.addItem(noColor)
        for name in TabColor.names {
            let displayName = TabColor.displayName(of: name)
            let entry = NSMenuItem(
                title: displayName.prefix(1).uppercased() + displayName.dropFirst(),
                action: #selector(AppDelegate.setTabColor(_:)),
                keyEquivalent: ""
            )
            entry.representedObject = name
            colorMenu.addItem(entry)
        }
        colorItem.submenu = colorMenu
        menu.addItem(colorItem)
        menu.addItem(.separator())
        menu.addItem(actionItem(localized("Cerrar panel", "Close Pane"), "close_pane", config))
        menu.addItem(actionItem(localized("Cerrar pestaña", "Close Tab"), "close_tab", config))
        return menu
    }

    private static func editMenu(_ config: Config) -> NSMenu {
        let menu = NSMenu(title: localized("Edición", "Edit"))
        menu.addItem(responderItem(localized("Copiar", "Copy"), #selector(NSText.copy(_:)), "copy", config))
        menu.addItem(responderItem(localized("Pegar", "Paste"), #selector(NSText.paste(_:)), "paste", config))
        menu.addItem(responderItem(localized("Seleccionar todo", "Select All"), #selector(NSText.selectAll(_:)), "select_all", config))
        menu.addItem(.separator())
        menu.addItem(actionItem(localized("Buscar…", "Find…"), "find", config))
        menu.addItem(actionItem(localized("Buscar siguiente", "Find Next"), "find_next", config))
        menu.addItem(actionItem(localized("Buscar anterior", "Find Previous"), "find_previous", config))
        menu.addItem(.separator())
        menu.addItem(actionItem(localized("Copiar salida del último comando", "Copy Last Command Output"), "copy_last_output", config))
        menu.addItem(actionItem(localized("Seleccionar salida del último comando", "Select Last Command Output"), "select_last_output", config))
        menu.addItem(actionItem(localized("Copiar último comando", "Copy Last Command"), "copy_last_command", config))
        menu.addItem(actionItem(localized("Repetir último comando", "Run Last Command Again"), "rerun_last_command", config))
        menu.addItem(actionItem(localized("Limpiar", "Clear"), "clear", config))
        return menu
    }

    private static func viewMenu(_ config: Config) -> NSMenu {
        let menu = NSMenu(title: localized("Vista", "View"))
        menu.addItem(actionItem(localized("Aumentar texto", "Make Text Bigger"), "font_bigger", config))
        menu.addItem(actionItem(localized("Reducir texto", "Make Text Smaller"), "font_smaller", config))
        menu.addItem(actionItem(localized("Tamaño original", "Actual Size"), "font_reset", config))
        menu.addItem(.separator())
        menu.addItem(actionItem(localized("Paleta de comandos", "Command Palette"), "command_palette", config))
        menu.addItem(actionItem(localized("Ir al comando anterior", "Jump to Previous Command"), "previous_prompt", config))
        menu.addItem(actionItem(localized("Ir al comando siguiente", "Jump to Next Command"), "next_prompt", config))
        menu.addItem(.separator())
        menu.addItem(actionItem(localized("Importar tema…", "Import Theme…"), "import_theme", config))
        menu.addItem(.separator())
        menu.addItem(actionItem(localized("Pantalla completa", "Toggle Full Screen"), "toggle_fullscreen", config))
        return menu
    }

    private static func windowMenu(_ config: Config) -> NSMenu {
        let menu = NSMenu(title: localized("Ventana", "Window"))
        menu.addItem(standardItem(localized("Minimizar", "Minimize"), #selector(NSWindow.performMiniaturize(_:)), "m"))
        menu.addItem(standardItem("Zoom", #selector(NSWindow.performZoom(_:))))
        menu.addItem(.separator())
        menu.addItem(actionItem(localized("Terminal rápida", "Quick Terminal"), "toggle_quick_terminal", config))
        menu.addItem(.separator())
        menu.addItem(actionItem(localized("Pestaña anterior", "Previous Tab"), "previous_tab", config))
        menu.addItem(actionItem(localized("Pestaña siguiente", "Next Tab"), "next_tab", config))
        menu.addItem(.separator())
        for number in 1...9 {
            menu.addItem(actionItem(localized("Pestaña \(number)", "Tab \(number)"), "tab_\(number)", config))
        }
        return menu
    }
}
