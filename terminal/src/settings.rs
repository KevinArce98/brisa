use serde_json::Value;

use crate::config::{Config, CursorShape, OptionAsMeta, QuickPosition, Snippet};
use crate::form::{Change, Field, Line, Page};
use crate::keymap::Keymap;
use crate::opener::EDITORS;
use crate::quick;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Key {
    Theme,
    FollowSystem,
    LightTheme,
    DarkTheme,
    CursorShape,
    CursorBlinks,
    FontFamily,
    FontSize,
    Opacity,
    Padding,
    TabPosition,
    AlwaysShowTabBar,
    Language,
    Shell,
    RestoreSession,
    RestoreScrollback,
    ClickMovesCursor,
    CompletionMenu,
    ConfirmPaste,
    CopyOnSelect,
    OptionAsMeta,
    Editor,
    ClipboardRead,
    QuickTerminal,
    QuickHotkey,
    QuickPosition,
    QuickScreen,
    QuickSize,
    QuickAutohide,
    QuickAnimates,
    QuickCommand,
    NotifyLong,
    NotifyAfter,
    ProgramNotifications,
    CheckUpdates,
    BetaUpdates,
    Scrollback,
    SnippetName(usize),
    SnippetCommand(usize),
    SnippetRun(usize),
    SnippetDelete(usize),
    SnippetAdd,
    OpenConfig,
    Shortcut(String),
    ResetShortcuts,
    Color(ColorSlot),
    ImportTheme,
    Bell,
    ConfirmClose,
    SecureInput,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorSlot {
    Background,
    Foreground,
    Cursor,
    Selection,
    Ansi(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    Saved,
    Theme,
    Font,
    Terminal,
    Hotkey,
    OpenConfig,
    ImportTheme,
    Secure,
    Rejected,
}

fn pick(spanish: bool, es: &str, en: &str) -> String {
    if spanish { es.to_string() } else { en.to_string() }
}

fn toggle(key: Key, label: String, on: bool) -> Line<Key> {
    Line::Row { key, label, field: Field::Toggle(on) }
}

fn choice(key: Key, label: String, options: Vec<String>, selected: usize) -> Line<Key> {
    Line::Row { key, label, field: Field::Choice { options, selected } }
}

fn number(key: Key, label: String, value: f32, range: (f32, f32), step: f32, suffix: &str) -> Line<Key> {
    Line::Row {
        key,
        label,
        field: Field::Number { value, min: range.0, max: range.1, step, decimals: 0, suffix: suffix.to_string() },
    }
}

fn shell_values(config: &Config, spanish: bool) -> Vec<(String, String)> {
    let automatic = pick(spanish, "Automático", "Automatic");
    let mut values = vec![(String::new(), automatic)];
    values.extend(crate::shell::available(spanish));
    let current = config.shell.trim();
    if !current.is_empty() && !values.iter().any(|(value, _)| value.eq_ignore_ascii_case(current)) {
        values.push((current.to_string(), current.to_string()));
    }
    values
}

fn family_values(config: &Config, families: &[String]) -> Vec<String> {
    let mut values = vec![String::new()];
    if !config.font_family.is_empty() && !families.contains(&config.font_family) {
        values.push(config.font_family.clone());
    }
    values.extend(families.iter().cloned());
    values
}

fn family_choices(config: &Config, families: &[String], spanish: bool) -> Vec<String> {
    let system = if cfg!(target_os = "macos") { "SF Mono" } else if cfg!(windows) { "Cascadia Mono" } else { "monospace" };
    family_values(config, families)
        .into_iter()
        .map(|family| if family.is_empty() { format!("{} ({system})", pick(spanish, "Sistema", "System")) } else { family })
        .collect()
}

pub fn theme_names(config: &Config) -> Vec<String> {
    config.themes.iter().map(|theme| theme.name.clone()).collect()
}

const CURSOR_SHAPES: [(CursorShape, &str, &str); 3] =
    [(CursorShape::Bar, "Barra", "Bar"), (CursorShape::Block, "Bloque", "Block"), (CursorShape::Underline, "Subrayado", "Underline")];
const META: [(OptionAsMeta, &str, &str, &str); 4] = [
    (OptionAsMeta::Off, "off", "No", "Off"),
    (OptionAsMeta::Left, "left", "Option izquierda", "Left Option"),
    (OptionAsMeta::Right, "right", "Option derecha", "Right Option"),
    (OptionAsMeta::Both, "both", "Ambas", "Both"),
];
const BELLS: [(&str, &str, &str); 4] =
    [("none", "Ninguna", "None"), ("sound", "Sonido", "Sound"), ("visual", "Destello", "Flash"), ("both", "Sonido y destello", "Sound and flash")];
const LANGUAGES: [(&str, &str, &str); 3] = [("system", "Sistema", "System"), ("es", "Español", "Español"), ("en", "English", "English")];
const POSITIONS: [(QuickPosition, &str, &str); 4] = [
    (QuickPosition::Top, "Arriba", "Top"),
    (QuickPosition::Bottom, "Abajo", "Bottom"),
    (QuickPosition::Left, "Izquierda", "Left"),
    (QuickPosition::Right, "Derecha", "Right"),
];

pub const SHORTCUTS: &[(&str, &str, &str)] = &[
    ("new_tab", "Nueva pestaña", "New Tab"),
    ("new_window", "Nueva ventana", "New Window"),
    ("close_pane", "Cerrar panel", "Close Pane"),
    ("close_tab", "Cerrar pestaña", "Close Tab"),
    ("split_right", "Dividir a la derecha", "Split Right"),
    ("split_down", "Dividir abajo", "Split Down"),
    ("focus_next_pane", "Panel siguiente", "Next Pane"),
    ("focus_previous_pane", "Panel anterior", "Previous Pane"),
    ("next_tab", "Pestaña siguiente", "Next Tab"),
    ("previous_tab", "Pestaña anterior", "Previous Tab"),
    ("find", "Buscar", "Find"),
    ("find_next", "Buscar siguiente", "Find Next"),
    ("find_previous", "Buscar anterior", "Find Previous"),
    ("clear", "Limpiar pantalla", "Clear Screen"),
    ("copy", "Copiar", "Copy"),
    ("paste", "Pegar", "Paste"),
    ("select_all", "Seleccionar todo", "Select All"),
    ("font_bigger", "Aumentar texto", "Make Text Bigger"),
    ("font_smaller", "Reducir texto", "Make Text Smaller"),
    ("font_reset", "Tamaño original", "Actual Size"),
    ("toggle_fullscreen", "Pantalla completa", "Toggle Full Screen"),
    ("open_config", "Abrir ajustes", "Open Settings"),
    ("reload_config", "Recargar ajustes", "Reload Settings"),
    ("command_palette", "Paleta de comandos", "Command Palette"),
    ("previous_prompt", "Ir al comando anterior", "Jump to Previous Command"),
    ("next_prompt", "Ir al comando siguiente", "Jump to Next Command"),
    ("copy_last_output", "Copiar salida del último comando", "Copy Last Command Output"),
    ("rename_tab", "Renombrar pestaña", "Rename Tab"),
    ("zoom_pane", "Maximizar panel", "Zoom Pane"),
    ("resize_pane_left", "Mover división a la izquierda", "Move Divider Left"),
    ("resize_pane_right", "Mover división a la derecha", "Move Divider Right"),
    ("resize_pane_up", "Mover división arriba", "Move Divider Up"),
    ("resize_pane_down", "Mover división abajo", "Move Divider Down"),
    ("focus_pane_left", "Panel de la izquierda", "Pane on the Left"),
    ("focus_pane_right", "Panel de la derecha", "Pane on the Right"),
    ("focus_pane_up", "Panel de arriba", "Pane Above"),
    ("focus_pane_down", "Panel de abajo", "Pane Below"),
    ("toggle_broadcast", "Escribir en todos los paneles", "Type in All Panes"),
    ("rerun_last_command", "Repetir último comando", "Run Last Command Again"),
    ("copy_last_command", "Copiar último comando", "Copy Last Command"),
    ("select_last_output", "Seleccionar salida del último comando", "Select Last Command Output"),
    ("new_ssh_tab", "Nueva pestaña SSH", "New SSH Tab"),
    ("toggle_secure_input", "Entrada de teclado segura", "Secure Keyboard Entry"),
    ("import_theme", "Importar tema", "Import Theme"),
    ("check_for_updates", "Buscar actualizaciones", "Check for Updates"),
    ("toggle_quick_terminal", "Terminal rápida", "Quick Terminal"),
];

fn quick_shortcut(config: &Config, spanish: bool, binding: &quick::Binding) -> Vec<Line<Key>> {
    match binding {
        quick::Binding::App => vec![Line::Row {
            key: Key::QuickHotkey,
            label: pick(spanish, "Combinación", "Combination"),
            field: Field::Text {
                value: config.quick_terminal_hotkey.clone(),
                placeholder: pick(spanish, "Atajo (Intro para aplicar)", "Shortcut (Return to apply)"),
            },
        }],
        quick::Binding::Asking => vec![Line::Note(pick(spanish, "Pidiendo el atajo al escritorio…", "Asking the desktop for the shortcut…"))],
        quick::Binding::Desktop(_) => vec![
            Line::Note(pick(spanish, "El escritorio gestiona este atajo.", "The desktop manages this shortcut.")),
            Line::Note(pick(spanish, "Cámbialo en su configuración de teclado.", "Change it in its keyboard settings.")),
        ],
        quick::Binding::Command(command) => vec![
            Line::Note(pick(spanish, "Este escritorio no deja a las apps crear atajos globales.", "This desktop does not let apps add global shortcuts.")),
            Line::Note(pick(spanish, "Crea uno en su configuración de teclado que ejecute:", "Add one in its keyboard settings that runs:")),
            Line::Note(command.clone()),
            Line::Row { key: Key::QuickCommand, label: String::new(), field: Field::Button(pick(spanish, "Copiar comando", "Copy Command")) },
        ],
    }
}

pub fn pages(
    config: &Config,
    spanish: bool,
    families: &[String],
    keymap: &Keymap,
    recording: Option<&str>,
    binding: &quick::Binding,
) -> Vec<Page<Key>> {
    let themes = theme_names(config);
    let mut theme_options = themes.clone();
    let matched = config.themes.iter().position(|theme| {
        theme.background == config.theme.background
            && theme.foreground == config.theme.foreground
            && theme.cursor == config.theme.cursor
            && theme.ansi == config.theme.ansi
    });
    let theme_index = matched.unwrap_or_else(|| {
        theme_options.push(pick(spanish, "Personalizado", "Custom"));
        theme_options.len() - 1
    });
    let index_of = |name: &str| themes.iter().position(|theme| theme == name).unwrap_or(0);
    let mut appearance = vec![
        Line::Heading(pick(spanish, "Tema", "Theme")),
        choice(Key::Theme, pick(spanish, "Tema", "Theme"), theme_options, theme_index),
        toggle(Key::FollowSystem, pick(spanish, "Seguir claro/oscuro del sistema", "Follow system light/dark"), config.follow_system_appearance),
    ];
    if config.follow_system_appearance {
        appearance.push(choice(Key::LightTheme, pick(spanish, "Tema claro", "Light theme"), themes.clone(), index_of(&config.light_theme)));
        appearance.push(choice(Key::DarkTheme, pick(spanish, "Tema oscuro", "Dark theme"), themes.clone(), index_of(&config.dark_theme)));
    }
    appearance.push(Line::Row {
        key: Key::ImportTheme,
        label: pick(spanish, "Temas de iTerm2, Ghostty, base16 o Brisa", "iTerm2, Ghostty, base16 or Brisa themes"),
        field: Field::Button(pick(spanish, "Importar tema…", "Import Theme…")),
    });
    let theme = &config.theme;
    let colors = [
        (ColorSlot::Background, pick(spanish, "Fondo", "Background"), theme.background),
        (ColorSlot::Foreground, pick(spanish, "Texto", "Text"), theme.foreground),
        (ColorSlot::Cursor, "Cursor".to_string(), theme.cursor),
        (ColorSlot::Selection, pick(spanish, "Selección", "Selection"), theme.selection),
    ];
    appearance.push(Line::Heading(pick(spanish, "Colores", "Colors")));
    for (slot, label, color) in colors {
        appearance.push(Line::Row { key: Key::Color(slot), label, field: Field::Color(color) });
    }
    for (index, color) in theme.ansi.iter().enumerate() {
        appearance.push(Line::Row { key: Key::Color(ColorSlot::Ansi(index)), label: format!("ANSI {index}"), field: Field::Color(*color) });
    }
    let family_options = family_choices(config, families, spanish);
    let family_index = family_values(config, families).iter().position(|family| *family == config.font_family).unwrap_or(0);
    appearance.extend([
        Line::Heading("Cursor".to_string()),
        choice(
            Key::CursorShape,
            pick(spanish, "Forma", "Shape"),
            CURSOR_SHAPES.iter().map(|(_, es, en)| pick(spanish, es, en)).collect(),
            CURSOR_SHAPES.iter().position(|(shape, ..)| *shape == config.cursor_shape).unwrap_or(0),
        ),
        toggle(Key::CursorBlinks, pick(spanish, "Parpadea", "Blinks"), config.cursor_blinks),
        Line::Heading(pick(spanish, "Fuente", "Font")),
        choice(Key::FontFamily, pick(spanish, "Familia", "Family"), family_options, family_index),
        number(Key::FontSize, pick(spanish, "Tamaño", "Size"), config.font_size.round(), (8.0, 40.0), 1.0, " pt"),
        Line::Heading(pick(spanish, "Ventana", "Window")),
        number(
            Key::Opacity,
            pick(spanish, "Opacidad del fondo", "Background opacity"),
            (config.background_opacity * 100.0).round(),
            (20.0, 100.0),
            5.0,
            " %",
        ),
        number(Key::Padding, pick(spanish, "Margen interior", "Padding"), config.padding.round(), (0.0, 32.0), 1.0, " pt"),
        Line::Heading(pick(spanish, "Pestañas", "Tabs")),
        choice(
            Key::TabPosition,
            pick(spanish, "Posición", "Position"),
            vec![pick(spanish, "Arriba", "Top"), pick(spanish, "A un lado", "Side")],
            usize::from(config.tabs_on_side()),
        ),
    ]);
    if !crate::menus::IN_WINDOW {
        appearance.push(toggle(
            Key::AlwaysShowTabBar,
            pick(spanish, "Mostrar la barra con una sola pestaña", "Show the bar with a single tab"),
            config.always_show_tab_bar,
        ));
    }

    let mut behavior = vec![
        Line::Heading(pick(spanish, "Idioma", "Language")),
        choice(
            Key::Language,
            pick(spanish, "Idioma de la interfaz", "Interface language"),
            LANGUAGES.iter().map(|(_, es, en)| pick(spanish, es, en)).collect(),
            LANGUAGES.iter().position(|(key, ..)| *key == config.language).unwrap_or(0),
        ),
        Line::Heading("Shell".to_string()),
        {
            let shells = shell_values(config, spanish);
            let current = config.shell.trim();
            let selected = shells.iter().position(|(value, _)| value.eq_ignore_ascii_case(current)).unwrap_or(0);
            choice(
                Key::Shell,
                pick(spanish, "Shell para pestañas nuevas", "Shell for new tabs"),
                shells.into_iter().map(|(_, label)| label).collect(),
                selected,
            )
        },
        Line::Heading(pick(spanish, "Sesión", "Session")),
        toggle(Key::RestoreSession, pick(spanish, "Restaurar pestañas y carpetas al abrir", "Restore tabs and folders on launch"), config.restore_session),
    ];
    if config.restore_session {
        behavior.push(toggle(
            Key::RestoreScrollback,
            pick(spanish, "Restaurar también el texto de pantalla", "Also restore the screen text"),
            config.restore_scrollback,
        ));
    }
    behavior.extend([
        Line::Heading(pick(spanish, "Línea de comando", "Command line")),
        toggle(Key::ClickMovesCursor, pick(spanish, "Clic mueve el cursor", "Click moves the cursor"), config.click_moves_cursor),
        toggle(Key::CompletionMenu, pick(spanish, "Tab muestra un menú de completado", "Tab shows a completion menu"), config.completion_menu),
        toggle(
            Key::ConfirmPaste,
            pick(spanish, "Confirmar al pegar varias líneas, sudo o rm", "Confirm before pasting multiple lines, sudo or rm"),
            config.confirm_risky_paste,
        ),
        toggle(Key::CopyOnSelect, pick(spanish, "Copiar al seleccionar", "Copy on select"), config.copy_on_select),
    ]);
    if cfg!(target_os = "macos") {
        behavior.push(choice(
            Key::OptionAsMeta,
            pick(spanish, "Option como Meta", "Option as Meta"),
            META.iter().map(|(_, _, es, en)| pick(spanish, es, en)).collect(),
            META.iter().position(|(value, ..)| *value == config.option_as_meta).unwrap_or(0),
        ));
    }
    behavior.extend([
        choice(
            Key::Editor,
            pick(spanish, "Editor para archivo:línea", "Editor for file:line"),
            EDITORS.iter().map(|(key, label)| if *key == "auto" { pick(spanish, label, "Automatic") } else { label.to_string() }).collect(),
            EDITORS.iter().position(|(key, _)| *key == config.editor).unwrap_or(0),
        ),
        Line::Heading(pick(spanish, "Seguridad", "Security")),
        toggle(
            Key::ClipboardRead,
            pick(spanish, "Permitir que los programas lean el portapapeles (OSC 52)", "Let programs read the clipboard (OSC 52)"),
            config.clipboard_read,
        ),
    ]);
    if cfg!(target_os = "macos") {
        behavior.push(toggle(Key::SecureInput, pick(spanish, "Entrada de teclado segura", "Secure keyboard entry"), config.secure_keyboard_entry));
    }
    behavior.extend([
        Line::Heading(pick(spanish, "Campana", "Bell")),
        choice(
            Key::Bell,
            pick(spanish, "Campana", "Bell"),
            BELLS.iter().map(|(_, es, en)| pick(spanish, es, en)).collect(),
            BELLS.iter().position(|(value, ..)| *value == config.bell).unwrap_or(1),
        ),
        Line::Heading(pick(spanish, "Cierre", "Closing")),
        toggle(
            Key::ConfirmClose,
            pick(spanish, "Confirmar al cerrar con un comando en ejecución", "Confirm before closing while a command is running"),
            config.confirm_close,
        ),
        Line::Heading(pick(spanish, "Terminal rápida", "Quick Terminal")),
        toggle(
            Key::QuickTerminal,
            match binding {
                quick::Binding::Desktop(Some(trigger)) => format!("{} {trigger}", pick(spanish, "Atajo global", "Global shortcut")),
                quick::Binding::Desktop(None) | quick::Binding::Command(_) => pick(spanish, "Atajo global", "Global shortcut"),
                _ => format!("{} {}", pick(spanish, "Atajo global", "Global shortcut"), quick::symbols(&config.quick_terminal_hotkey)),
            },
            config.quick_terminal,
        ),
    ]);
    behavior.extend(quick_shortcut(config, spanish, binding));
    behavior.extend([
        choice(
            Key::QuickPosition,
            pick(spanish, "Posición", "Position"),
            POSITIONS.iter().map(|(_, es, en)| pick(spanish, es, en)).collect(),
            POSITIONS.iter().position(|(position, ..)| *position == config.quick_terminal_position).unwrap_or(0),
        ),
        choice(
            Key::QuickScreen,
            pick(spanish, "Pantalla", "Screen"),
            vec![pick(spanish, "Principal", "Main"), pick(spanish, "Donde está el puntero", "Where the pointer is")],
            usize::from(config.quick_terminal_screen == "mouse"),
        ),
        number(Key::QuickSize, pick(spanish, "Tamaño", "Size"), (config.quick_terminal_size * 100.0).round(), (20.0, 100.0), 5.0, " %"),
        toggle(Key::QuickAutohide, pick(spanish, "Ocultar al perder el foco", "Hide when it loses focus"), config.quick_terminal_autohide),
    ]);
    if *binding == quick::Binding::App {
        behavior.push(toggle(Key::QuickAnimates, pick(spanish, "Animar", "Animate"), config.quick_terminal_animates));
    } else {
        behavior.push(Line::Note(pick(spanish, "En Wayland el escritorio decide dónde se abre.", "On Wayland the desktop decides where it opens.")));
    }
    behavior.extend([
        Line::Heading(pick(spanish, "Notificaciones", "Notifications")),
        toggle(
            Key::NotifyLong,
            pick(spanish, "Avisar cuando termina un comando largo", "Notify when a long command finishes"),
            config.notify_after_seconds > 0,
        ),
    ]);
    if config.notify_after_seconds > 0 {
        behavior.push(number(
            Key::NotifyAfter,
            pick(spanish, "Después de", "After"),
            config.notify_after_seconds as f32,
            (5.0, 600.0),
            5.0,
            " s",
        ));
    }
    behavior.extend([
        toggle(
            Key::ProgramNotifications,
            pick(spanish, "Mostrar avisos que envían los programas", "Show notifications sent by programs"),
            config.program_notifications,
        ),
        Line::Heading(pick(spanish, "Actualizaciones", "Updates")),
        toggle(
            Key::CheckUpdates,
            pick(spanish, "Buscar versiones nuevas una vez al día", "Check for new versions once a day"),
            config.check_for_updates,
        ),
        toggle(Key::BetaUpdates, pick(spanish, "Recibir versiones beta", "Receive beta versions"), config.wants_beta()),
        Line::Note(pick(
            spanish,
            "Las betas traen funciones antes, pero pueden tener errores.",
            "Betas get features sooner, but they may have bugs.",
        )),
        Line::Heading(pick(spanish, "Historial de pantalla", "Scrollback")),
        number(
            Key::Scrollback,
            pick(spanish, "Líneas guardadas", "Saved lines"),
            config.scrollback as f32,
            (1000.0, 100_000.0),
            1000.0,
            "",
        ),
    ]);

    let mut shortcuts: Vec<Line<Key>> = SHORTCUTS
        .iter()
        .filter(|(name, ..)| *name != "toggle_secure_input" || cfg!(target_os = "macos"))
        .map(|(name, es, en)| {
            let shown = if recording == Some(*name) {
                pick(spanish, "Presiona teclas…", "Press keys…")
            } else {
                keymap
                    .chords_for(name)
                    .first()
                    .map(|chord| crate::keymap::label(chord))
                    .unwrap_or_else(|| pick(spanish, "Sin atajo", "No shortcut"))
            };
            Line::Row { key: Key::Shortcut(name.to_string()), label: pick(spanish, es, en), field: Field::Button(shown) }
        })
        .collect();
    shortcuts.push(Line::Note(pick(
        spanish,
        "Clic en un atajo y presiona la combinación nueva. Esc cancela.",
        "Click a shortcut and press the new combination. Esc cancels.",
    )));
    shortcuts.push(Line::Note(pick(
        spanish,
        "Los atajos de edición de texto se cambian en config.json.",
        "Text editing shortcuts are changed in config.json.",
    )));
    shortcuts.push(Line::Row {
        key: Key::ResetShortcuts,
        label: String::new(),
        field: Field::Button(pick(spanish, "Restablecer atajos", "Reset Shortcuts")),
    });
    shortcuts.push(Line::Row {
        key: Key::OpenConfig,
        label: String::new(),
        field: Field::Button(pick(spanish, "Abrir config.json", "Open config.json")),
    });

    let mut snippets = Vec::new();
    for (index, snippet) in config.snippets.iter().enumerate() {
        snippets.push(Line::Heading(snippet.name.clone()));
        snippets.push(Line::Row {
            key: Key::SnippetName(index),
            label: pick(spanish, "Nombre", "Name"),
            field: Field::Text { value: snippet.name.clone(), placeholder: String::new() },
        });
        snippets.push(Line::Row {
            key: Key::SnippetCommand(index),
            label: pick(spanish, "Comando", "Command"),
            field: Field::Text { value: snippet.command.clone(), placeholder: "make deploy".to_string() },
        });
        snippets.push(toggle(Key::SnippetRun(index), pick(spanish, "Ejecutar al insertar", "Run when inserted"), snippet.run));
        snippets.push(Line::Row {
            key: Key::SnippetDelete(index),
            label: String::new(),
            field: Field::Button(pick(spanish, "Eliminar", "Delete")),
        });
    }
    snippets.push(Line::Note(pick(
        spanish,
        "Los snippets aparecen en la paleta de comandos.",
        "Snippets appear in the command palette.",
    )));
    snippets.push(Line::Note(pick(
        spanish,
        "Para un atajo, usa \"snippet:Nombre\" en keys de config.json.",
        "For a shortcut, use \"snippet:Name\" in keys of config.json.",
    )));
    snippets.push(Line::Row {
        key: Key::SnippetAdd,
        label: String::new(),
        field: Field::Button(pick(spanish, "Añadir snippet", "Add Snippet")),
    });

    vec![
        Page { title: pick(spanish, "Apariencia", "Appearance"), lines: appearance },
        Page { title: pick(spanish, "Comportamiento", "Behavior"), lines: behavior },
        Page { title: pick(spanish, "Atajos", "Shortcuts"), lines: shortcuts },
        Page { title: "Snippets".to_string(), lines: snippets },
    ]
}

fn snippets_json(snippets: &[Snippet]) -> Value {
    Value::Array(
        snippets
            .iter()
            .map(|snippet| serde_json::json!({"name": snippet.name, "command": snippet.command, "run": snippet.run}))
            .collect(),
    )
}

pub type Updates = Vec<(String, Value)>;

pub fn apply(config: &mut Config, key: &Key, change: Change, families: &[String]) -> (Effect, Updates) {
    let flag = match change {
        Change::Flag(value) => Some(value),
        _ => None,
    };
    let index = match change {
        Change::Index(value) => Some(value),
        _ => None,
    };
    let value = match change {
        Change::Number(value) => Some(value),
        _ => None,
    };
    let text = match &change {
        Change::Text(value) => Some(value.clone()),
        _ => None,
    };
    let saved = |entries: Vec<(&str, Value)>| entries.into_iter().map(|(key, value)| (key.to_string(), value)).collect::<Updates>();
    let themes = config.themes.clone();
    match key {
        Key::Theme => {
            let Some(theme) = index.and_then(|index| themes.get(index)).cloned() else { return (Effect::Rejected, Vec::new()) };
            let mut updates = vec![("theme".to_string(), theme.json())];
            if config.follow_system_appearance {
                if theme.is_dark() {
                    config.dark_theme = theme.name.clone();
                    updates.push(("dark_theme".to_string(), theme.name.clone().into()));
                } else {
                    config.light_theme = theme.name.clone();
                    updates.push(("light_theme".to_string(), theme.name.clone().into()));
                }
            }
            config.theme = theme;
            (Effect::Theme, updates)
        }
        Key::LightTheme | Key::DarkTheme => {
            let Some(theme) = index.and_then(|index| themes.get(index)) else { return (Effect::Rejected, Vec::new()) };
            let name = theme.name.clone();
            if *key == Key::LightTheme {
                config.light_theme = name.clone();
                (Effect::Theme, saved(vec![("light_theme", name.into())]))
            } else {
                config.dark_theme = name.clone();
                (Effect::Theme, saved(vec![("dark_theme", name.into())]))
            }
        }
        Key::FollowSystem => {
            config.follow_system_appearance = flag.unwrap_or(false);
            (Effect::Theme, saved(vec![("follow_system_appearance", config.follow_system_appearance.into())]))
        }
        Key::CursorShape => {
            let Some((shape, ..)) = index.and_then(|index| CURSOR_SHAPES.get(index)) else { return (Effect::Rejected, Vec::new()) };
            config.cursor_shape = *shape;
            let name = match shape {
                CursorShape::Bar => "bar",
                CursorShape::Block => "block",
                CursorShape::Underline => "underline",
            };
            (Effect::Terminal, saved(vec![("cursor_shape", name.into())]))
        }
        Key::CursorBlinks => {
            config.cursor_blinks = flag.unwrap_or(true);
            (Effect::Terminal, saved(vec![("cursor_blinks", config.cursor_blinks.into())]))
        }
        Key::FontFamily => {
            let options = family_values(config, families);
            let Some(family) = index.and_then(|index| options.get(index)).cloned() else { return (Effect::Rejected, Vec::new()) };
            config.font_family = family;
            (Effect::Font, saved(vec![("font", serde_json::json!({"family": config.font_family, "size": config.font_size}))]))
        }
        Key::FontSize => {
            config.font_size = value.unwrap_or(config.font_size).clamp(6.0, 72.0);
            (Effect::Font, saved(vec![("font", serde_json::json!({"family": config.font_family, "size": config.font_size}))]))
        }
        Key::Opacity => {
            config.background_opacity = (value.unwrap_or(100.0) / 100.0).clamp(0.2, 1.0);
            (Effect::Theme, saved(vec![("background_opacity", serde_json::json!((config.background_opacity * 100.0).round() / 100.0))]))
        }
        Key::Padding => {
            config.padding = value.unwrap_or(config.padding).clamp(0.0, 64.0);
            (Effect::Theme, saved(vec![("padding", serde_json::json!(config.padding))]))
        }
        Key::TabPosition => {
            config.tab_position = if index == Some(1) { "side" } else { "top" }.to_string();
            (Effect::Theme, saved(vec![("tab_position", config.tab_position.clone().into())]))
        }
        Key::AlwaysShowTabBar => {
            config.always_show_tab_bar = flag.unwrap_or(false);
            (Effect::Theme, saved(vec![("always_show_tab_bar", config.always_show_tab_bar.into())]))
        }
        Key::Language => {
            let Some((language, ..)) = index.and_then(|index| LANGUAGES.get(index)) else { return (Effect::Rejected, Vec::new()) };
            config.language = language.to_string();
            (Effect::Theme, saved(vec![("language", config.language.clone().into())]))
        }
        Key::Shell => {
            let Some((shell, _)) = index.and_then(|index| shell_values(config, false).into_iter().nth(index)) else {
                return (Effect::Rejected, Vec::new());
            };
            config.shell = shell;
            (Effect::Saved, saved(vec![("shell", config.shell.clone().into())]))
        }
        Key::RestoreSession => {
            config.restore_session = flag.unwrap_or(true);
            (Effect::Saved, saved(vec![("restore_session", config.restore_session.into())]))
        }
        Key::RestoreScrollback => {
            config.restore_scrollback = flag.unwrap_or(true);
            (Effect::Saved, saved(vec![("restore_scrollback", config.restore_scrollback.into())]))
        }
        Key::ClickMovesCursor => {
            config.click_moves_cursor = flag.unwrap_or(true);
            (Effect::Saved, saved(vec![("click_moves_cursor", config.click_moves_cursor.into())]))
        }
        Key::CompletionMenu => {
            config.completion_menu = flag.unwrap_or(true);
            (Effect::Saved, saved(vec![("completion_menu", config.completion_menu.into())]))
        }
        Key::ConfirmPaste => {
            config.confirm_risky_paste = flag.unwrap_or(true);
            (Effect::Saved, saved(vec![("confirm_risky_paste", config.confirm_risky_paste.into())]))
        }
        Key::CopyOnSelect => {
            config.copy_on_select = flag.unwrap_or(false);
            (Effect::Saved, saved(vec![("copy_on_select", config.copy_on_select.into())]))
        }
        Key::OptionAsMeta => {
            let Some((meta, name, ..)) = index.and_then(|index| META.get(index)) else { return (Effect::Rejected, Vec::new()) };
            config.option_as_meta = *meta;
            (Effect::Saved, saved(vec![("option_as_meta", (*name).into())]))
        }
        Key::Editor => {
            let Some((editor, _)) = index.and_then(|index| EDITORS.get(index)) else { return (Effect::Rejected, Vec::new()) };
            config.editor = editor.to_string();
            (Effect::Saved, saved(vec![("editor", (*editor).into())]))
        }
        Key::ClipboardRead => {
            config.clipboard_read = flag.unwrap_or(false);
            (Effect::Terminal, saved(vec![("clipboard_read", config.clipboard_read.into())]))
        }
        Key::QuickTerminal => {
            config.quick_terminal = flag.unwrap_or(true);
            (Effect::Hotkey, saved(vec![("quick_terminal", config.quick_terminal.into())]))
        }
        Key::QuickHotkey => {
            let Some(normalized) = text.as_deref().and_then(quick::normalize).filter(|text| quick::hotkey(text).is_some()) else {
                return (Effect::Rejected, Vec::new());
            };
            config.quick_terminal_hotkey = normalized.clone();
            (Effect::Hotkey, saved(vec![("quick_terminal_hotkey", normalized.into())]))
        }
        Key::QuickPosition => {
            let Some((position, ..)) = index.and_then(|index| POSITIONS.get(index)) else { return (Effect::Rejected, Vec::new()) };
            config.quick_terminal_position = *position;
            (Effect::Hotkey, saved(vec![("quick_terminal_position", position.key().into())]))
        }
        Key::QuickScreen => {
            config.quick_terminal_screen = if index == Some(1) { "mouse" } else { "main" }.to_string();
            (Effect::Hotkey, saved(vec![("quick_terminal_screen", config.quick_terminal_screen.clone().into())]))
        }
        Key::QuickSize => {
            config.quick_terminal_size = (value.unwrap_or(45.0) / 100.0).clamp(0.2, 1.0);
            (Effect::Hotkey, saved(vec![("quick_terminal_size", serde_json::json!((config.quick_terminal_size * 100.0).round() / 100.0))]))
        }
        Key::QuickAutohide => {
            config.quick_terminal_autohide = flag.unwrap_or(false);
            (Effect::Saved, saved(vec![("quick_terminal_autohide", config.quick_terminal_autohide.into())]))
        }
        Key::QuickAnimates => {
            config.quick_terminal_animates = flag.unwrap_or(true);
            (Effect::Saved, saved(vec![("quick_terminal_animates", config.quick_terminal_animates.into())]))
        }
        Key::NotifyLong => {
            config.notify_after_seconds = if flag == Some(true) { 10 } else { 0 };
            (Effect::Saved, saved(vec![("notify_after_seconds", config.notify_after_seconds.into())]))
        }
        Key::NotifyAfter => {
            config.notify_after_seconds = value.unwrap_or(10.0).clamp(5.0, 600.0) as u64;
            (Effect::Saved, saved(vec![("notify_after_seconds", config.notify_after_seconds.into())]))
        }
        Key::ProgramNotifications => {
            config.program_notifications = flag.unwrap_or(true);
            (Effect::Saved, saved(vec![("program_notifications", config.program_notifications.into())]))
        }
        Key::CheckUpdates => {
            config.check_for_updates = flag.unwrap_or(true);
            (Effect::Saved, saved(vec![("check_for_updates", config.check_for_updates.into())]))
        }
        Key::BetaUpdates => {
            let value = flag.unwrap_or(false);
            config.beta_updates = Some(value);
            (Effect::Saved, saved(vec![("beta_updates", value.into())]))
        }
        Key::Scrollback => {
            config.scrollback = value.unwrap_or(10_000.0).clamp(1000.0, 100_000.0) as usize;
            (Effect::Terminal, saved(vec![("scrollback", config.scrollback.into())]))
        }
        Key::SnippetName(position) | Key::SnippetCommand(position) => {
            let Some(text) = text else { return (Effect::Rejected, Vec::new()) };
            let Some(snippet) = config.snippets.get_mut(*position) else { return (Effect::Rejected, Vec::new()) };
            if matches!(key, Key::SnippetName(_)) {
                if text.trim().is_empty() {
                    return (Effect::Rejected, Vec::new());
                }
                snippet.name = text.trim().to_string();
            } else {
                snippet.command = text;
            }
            (Effect::Saved, vec![("snippets".to_string(), snippets_json(&config.snippets))])
        }
        Key::SnippetRun(position) => {
            if let Some(snippet) = config.snippets.get_mut(*position) {
                snippet.run = flag.unwrap_or(true);
            }
            (Effect::Saved, vec![("snippets".to_string(), snippets_json(&config.snippets))])
        }
        Key::SnippetDelete(position) => {
            if *position < config.snippets.len() {
                config.snippets.remove(*position);
            }
            (Effect::Saved, vec![("snippets".to_string(), snippets_json(&config.snippets))])
        }
        Key::SnippetAdd => {
            let number = (1..).find(|number| !config.snippets.iter().any(|snippet| snippet.name == format!("Snippet {number}"))).unwrap_or(1);
            config.snippets.push(Snippet { name: format!("Snippet {number}"), command: String::new(), run: true });
            (Effect::Saved, vec![("snippets".to_string(), snippets_json(&config.snippets))])
        }
        Key::OpenConfig => (Effect::OpenConfig, Vec::new()),
        Key::Shortcut(_) | Key::ResetShortcuts | Key::QuickCommand => (Effect::Rejected, Vec::new()),
        Key::ImportTheme => (Effect::ImportTheme, Vec::new()),
        Key::Bell => {
            let Some((value, ..)) = index.and_then(|index| BELLS.get(index)) else { return (Effect::Rejected, Vec::new()) };
            config.bell = value.to_string();
            (Effect::Saved, saved(vec![("bell", (*value).into())]))
        }
        Key::ConfirmClose => {
            config.confirm_close = flag.unwrap_or(true);
            (Effect::Saved, saved(vec![("confirm_close", config.confirm_close.into())]))
        }
        Key::SecureInput => {
            config.secure_keyboard_entry = flag.unwrap_or(false);
            (Effect::Secure, saved(vec![("secure_keyboard_entry", config.secure_keyboard_entry.into())]))
        }
        Key::Color(slot) => {
            let Some(color) = text.as_deref().and_then(crate::config::Rgb::parse) else { return (Effect::Rejected, Vec::new()) };
            let theme = &mut config.theme;
            match slot {
                ColorSlot::Background => theme.background = color,
                ColorSlot::Foreground => theme.foreground = color,
                ColorSlot::Cursor => theme.cursor = color,
                ColorSlot::Selection => theme.selection = color,
                ColorSlot::Ansi(index) if *index < 16 => theme.ansi[*index] = color,
                ColorSlot::Ansi(_) => return (Effect::Rejected, Vec::new()),
            }
            theme.name = "Custom".to_string();
            (Effect::Theme, vec![("theme".to_string(), theme.json())])
        }
    }
}

pub fn choice_options(pages: &[Page<Key>], key: &Key) -> Vec<String> {
    pages
        .iter()
        .flat_map(|page| page.lines.iter())
        .find_map(|line| match line {
            Line::Row { key: row_key, field: Field::Choice { options, .. }, .. } if row_key == key => Some(options.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

pub fn text_value(pages: &[Page<Key>], key: &Key) -> String {
    pages
        .iter()
        .flat_map(|page| page.lines.iter())
        .find_map(|line| match line {
            Line::Row { key: row_key, field: Field::Text { value, .. }, .. } if row_key == key => Some(value.clone()),
            Line::Row { key: row_key, field: Field::Color(color), .. } if row_key == key => Some(color.hex()),
            _ => None,
        })
        .unwrap_or_default()
}

pub struct SettingsWindow {
    pub window: std::sync::Arc<winit::window::Window>,
    pub renderer: crate::render::WindowRenderer,
    pub cell: crate::frame::CellMetrics,
    /// The background the native title bar was last painted with.
    pub styled: Option<crate::config::Rgb>,
    pub page: usize,
    pub scroll: f32,
    pub content_height: f32,
    pub editing: Option<(Key, String)>,
    pub popup: Option<crate::popup::Popup<(Key, usize)>>,
    pub popup_geometry: Option<crate::window::PopupGeometry>,
    pub hits: Vec<(crate::layout::Rect, crate::form::Hit<Key>)>,
    pub cursor: (f32, f32),
    pub titlebar: f32,
    pub modifiers_primary: bool,
    pub modifiers_ctrl: bool,
    pub modifiers_alt: bool,
    pub modifiers_shift: bool,
    pub recording: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wayland_shortcuts_point_to_the_desktop() {
        let config = Config::default();
        let families = vec!["Menlo".to_string()];
        let keymap = Keymap::default();
        let has = |pages: &[Page<Key>], wanted: &Key| pages[1].lines.iter().any(|line| matches!(line, Line::Row { key, .. } if key == wanted));
        let notes = |pages: &[Page<Key>]| -> Vec<String> {
            pages[1].lines.iter().filter_map(|line| if let Line::Note(text) = line { Some(text.clone()) } else { None }).collect()
        };
        let native = pages(&config, false, &families, &keymap, None, &quick::Binding::App);
        assert!(has(&native, &Key::QuickHotkey) && has(&native, &Key::QuickAnimates) && !has(&native, &Key::QuickCommand));
        let desktop = pages(&config, false, &families, &keymap, None, &quick::Binding::Desktop(Some("Ctrl+Alt+Space".to_string())));
        assert!(!has(&desktop, &Key::QuickHotkey) && !has(&desktop, &Key::QuickAnimates));
        assert!(desktop[1].lines.iter().any(|line| matches!(line, Line::Row { key: Key::QuickTerminal, label, .. } if label.ends_with("Ctrl+Alt+Space"))));
        let command = "/opt/Brisa/brisa --toggle-quick".to_string();
        let fallback = pages(&config, true, &families, &keymap, None, &quick::Binding::Command(command.clone()));
        assert!(has(&fallback, &Key::QuickCommand) && !has(&fallback, &Key::QuickHotkey));
        assert!(notes(&fallback).contains(&command));
    }

    #[test]
    fn pages_follow_the_language_and_dependent_rows() {
        let mut config = Config::default();
        let families = vec!["DM Mono".to_string(), "Menlo".to_string()];
        let keymap = Keymap::default();
        let english = pages(&config, false, &families, &keymap, None, &quick::Binding::App);
        assert_eq!(english.iter().map(|page| page.title.as_str()).collect::<Vec<_>>(), ["Appearance", "Behavior", "Shortcuts", "Snippets"]);
        assert!(!english[0].lines.iter().any(|line| matches!(line, Line::Row { key: Key::LightTheme, .. })));
        config.follow_system_appearance = true;
        config.notify_after_seconds = 0;
        let spanish = pages(&config, true, &families, &keymap, Some("new_tab"), &quick::Binding::App);
        assert_eq!(spanish[0].title, "Apariencia");
        assert!(spanish[0].lines.iter().any(|line| matches!(line, Line::Row { key: Key::LightTheme, .. })));
        assert!(!spanish[1].lines.iter().any(|line| matches!(line, Line::Row { key: Key::NotifyAfter, .. })));
        assert_eq!(choice_options(&spanish, &Key::TabPosition), ["Arriba", "A un lado"]);
        assert_eq!(text_value(&spanish, &Key::QuickHotkey), "ctrl+opt+space");
        let new_tab = spanish[2].lines.iter().find_map(|line| match line {
            Line::Row { key: Key::Shortcut(name), field: Field::Button(text), .. } if name == "new_tab" => Some(text.clone()),
            _ => None,
        });
        assert_eq!(new_tab.as_deref(), Some("Presiona teclas…"));
    }

    #[test]
    fn changes_update_the_config_and_the_saved_keys() {
        let mut config = Config::default();
        let families = vec!["DM Mono".to_string(), "Menlo".to_string()];
        let (effect, updates) = apply(&mut config, &Key::Theme, Change::Index(3), &families);
        assert_eq!(effect, Effect::Theme);
        assert_eq!(config.theme.name, "Papel");
        assert_eq!(updates[0].0, "theme");
        let (_, updates) = apply(&mut config, &Key::FontFamily, Change::Index(2), &families);
        assert_eq!(config.font_family, "Menlo");
        assert_eq!(updates[0].1["family"], "Menlo");
        let (effect, _) = apply(&mut config, &Key::QuickHotkey, Change::Text("Shift + Cmd + K".to_string()), &families);
        assert_eq!(effect, Effect::Hotkey);
        assert_eq!(config.quick_terminal_hotkey, "shift+cmd+k");
        let (effect, _) = apply(&mut config, &Key::QuickHotkey, Change::Text("k".to_string()), &families);
        assert_eq!(effect, Effect::Rejected);
        assert_eq!(config.quick_terminal_hotkey, "shift+cmd+k");
        apply(&mut config, &Key::Opacity, Change::Number(85.0), &families);
        assert_eq!(config.background_opacity, 0.85);
        apply(&mut config, &Key::NotifyLong, Change::Flag(false), &families);
        assert_eq!(config.notify_after_seconds, 0);
        apply(&mut config, &Key::SnippetAdd, Change::Press, &families);
        apply(&mut config, &Key::SnippetAdd, Change::Press, &families);
        assert_eq!(config.snippets[1].name, "Snippet 2");
        let (_, updates) = apply(&mut config, &Key::SnippetDelete(0), Change::Press, &families);
        assert_eq!(updates[0].1.as_array().map(Vec::len), Some(1));
        apply(&mut config, &Key::TabPosition, Change::Index(1), &families);
        assert!(config.tabs_on_side());
    }
}
