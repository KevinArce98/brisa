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
        menu.addItem(standardItem("Acerca de Brisa", #selector(NSApplication.orderFrontStandardAboutPanel(_:))))
        menu.addItem(.separator())
        menu.addItem(actionItem("Ajustes…", "open_config", config))
        menu.addItem(actionItem("Recargar ajustes", "reload_config", config))
        menu.addItem(.separator())
        menu.addItem(standardItem("Ocultar Brisa", #selector(NSApplication.hide(_:)), "h"))
        menu.addItem(standardItem(
            "Ocultar otros",
            #selector(NSApplication.hideOtherApplications(_:)),
            "h",
            modifiers: [.command, .option]
        ))
        menu.addItem(.separator())
        menu.addItem(standardItem("Salir de Brisa", #selector(NSApplication.terminate(_:)), "q"))
        return menu
    }

    private static func shellMenu(_ config: Config) -> NSMenu {
        let menu = NSMenu(title: "Shell")
        menu.addItem(actionItem("Nueva pestaña", "new_tab", config))
        menu.addItem(actionItem("Nueva ventana", "new_window", config))
        menu.addItem(.separator())
        menu.addItem(actionItem("Dividir a la derecha", "split_right", config))
        menu.addItem(actionItem("Dividir abajo", "split_down", config))
        menu.addItem(actionItem("Panel siguiente", "focus_next_pane", config))
        menu.addItem(actionItem("Panel anterior", "focus_previous_pane", config))
        menu.addItem(.separator())
        menu.addItem(actionItem("Maximizar panel", "zoom_pane", config))
        menu.addItem(.separator())
        menu.addItem(actionItem("Renombrar pestaña…", "rename_tab", config))
        let colorItem = NSMenuItem(title: "Color de pestaña", action: nil, keyEquivalent: "")
        let colorMenu = NSMenu(title: "Color de pestaña")
        let noColor = NSMenuItem(title: "Ninguno", action: #selector(AppDelegate.setTabColor(_:)), keyEquivalent: "")
        colorMenu.addItem(noColor)
        for name in TabColor.names {
            let entry = NSMenuItem(
                title: name.prefix(1).uppercased() + name.dropFirst(),
                action: #selector(AppDelegate.setTabColor(_:)),
                keyEquivalent: ""
            )
            entry.representedObject = name
            colorMenu.addItem(entry)
        }
        colorItem.submenu = colorMenu
        menu.addItem(colorItem)
        menu.addItem(.separator())
        menu.addItem(actionItem("Cerrar panel", "close_pane", config))
        menu.addItem(actionItem("Cerrar pestaña", "close_tab", config))
        return menu
    }

    private static func editMenu(_ config: Config) -> NSMenu {
        let menu = NSMenu(title: "Edición")
        menu.addItem(responderItem("Copiar", #selector(NSText.copy(_:)), "copy", config))
        menu.addItem(responderItem("Pegar", #selector(NSText.paste(_:)), "paste", config))
        menu.addItem(responderItem("Seleccionar todo", #selector(NSText.selectAll(_:)), "select_all", config))
        menu.addItem(.separator())
        menu.addItem(actionItem("Buscar…", "find", config))
        menu.addItem(actionItem("Buscar siguiente", "find_next", config))
        menu.addItem(actionItem("Buscar anterior", "find_previous", config))
        menu.addItem(.separator())
        menu.addItem(actionItem("Copiar salida del último comando", "copy_last_output", config))
        menu.addItem(actionItem("Limpiar", "clear", config))
        return menu
    }

    private static func viewMenu(_ config: Config) -> NSMenu {
        let menu = NSMenu(title: "Vista")
        menu.addItem(actionItem("Aumentar texto", "font_bigger", config))
        menu.addItem(actionItem("Reducir texto", "font_smaller", config))
        menu.addItem(actionItem("Tamaño original", "font_reset", config))
        menu.addItem(.separator())
        menu.addItem(actionItem("Paleta de comandos", "command_palette", config))
        menu.addItem(actionItem("Ir al comando anterior", "previous_prompt", config))
        menu.addItem(actionItem("Ir al comando siguiente", "next_prompt", config))
        menu.addItem(.separator())
        menu.addItem(actionItem("Pantalla completa", "toggle_fullscreen", config))
        return menu
    }

    private static func windowMenu(_ config: Config) -> NSMenu {
        let menu = NSMenu(title: "Ventana")
        menu.addItem(standardItem("Minimizar", #selector(NSWindow.performMiniaturize(_:)), "m"))
        menu.addItem(standardItem("Zoom", #selector(NSWindow.performZoom(_:))))
        menu.addItem(.separator())
        menu.addItem(actionItem("Terminal rápida", "toggle_quick_terminal", config))
        menu.addItem(.separator())
        menu.addItem(actionItem("Pestaña anterior", "previous_tab", config))
        menu.addItem(actionItem("Pestaña siguiente", "next_tab", config))
        menu.addItem(.separator())
        for number in 1...9 {
            menu.addItem(actionItem("Pestaña \(number)", "tab_\(number)", config))
        }
        return menu
    }
}
