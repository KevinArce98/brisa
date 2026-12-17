use std::path::PathBuf;

use crate::i18n::Language;

use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub fn parse(text: &str) -> Option<Self> {
        let hex = text.trim().trim_start_matches('#');
        if hex.len() != 6 {
            return None;
        }
        let value = u32::from_str_radix(hex, 16).ok()?;
        Some(Self::new((value >> 16) as u8, (value >> 8) as u8, value as u8))
    }

    pub fn mix(self, other: Rgb, amount: f32) -> Rgb {
        let blend = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * amount).round() as u8;
        Rgb::new(blend(self.r, other.r), blend(self.g, other.g), blend(self.b, other.b))
    }
}

#[derive(Clone, Debug)]
pub struct Theme {
    pub name: String,
    pub background: Rgb,
    pub foreground: Rgb,
    pub cursor: Rgb,
    pub selection: Rgb,
    pub ansi: [Rgb; 16],
}

fn hex_list(colors: [&str; 16]) -> [Rgb; 16] {
    colors.map(|color| Rgb::parse(color).unwrap_or(Rgb::new(0, 0, 0)))
}

fn theme(name: &str, colors: [&str; 4], ansi: [&str; 16]) -> Theme {
    let parse = |text: &str| Rgb::parse(text).unwrap_or(Rgb::new(0, 0, 0));
    Theme {
        name: name.to_string(),
        background: parse(colors[0]),
        foreground: parse(colors[1]),
        cursor: parse(colors[2]),
        selection: parse(colors[3]),
        ansi: hex_list(ansi),
    }
}

const DEFAULT_ANSI: [&str; 16] = [
    "#1b2129", "#ef8a80", "#8fdcc0", "#e6c07a", "#7fb0ea", "#b9a6ec", "#8fd0ea", "#b8c3d1", "#556171", "#f5a59d", "#a9e8d1", "#f0d29b",
    "#9dc4f2", "#ccbdf3", "#abdef2", "#eef2f7",
];

pub fn builtin_themes() -> Vec<Theme> {
    vec![
        theme("Bruma", ["#12161b", "#d6dde6", "#8fd0ea", "#26384a"], DEFAULT_ANSI),
        theme(
            "Tinta",
            ["#17140f", "#e8e0d0", "#e3b061", "#3a3122"],
            [
                "#221e17", "#d9694f", "#a3b88f", "#e3b061", "#8aa4b8", "#c49ab0", "#dcb26a", "#c9bfa9", "#5f574a", "#e58a74", "#b8cba6",
                "#edc584", "#a5bccd", "#d6b3c5", "#e8c98f", "#f4eee2",
            ],
        ),
        theme(
            "Grafito",
            ["#111111", "#cfcfcf", "#ff7a45", "#333333"],
            [
                "#1c1c1c", "#e5484d", "#ff7a45", "#d4a85a", "#8f8f8f", "#b0b0b0", "#f2f2f2", "#9a9a9a", "#555555", "#f2777a", "#ff9a70",
                "#e3c07f", "#b5b5b5", "#cfcfcf", "#ffffff", "#ffffff",
            ],
        ),
        theme(
            "Papel",
            ["#f5f1e8", "#2c2a26", "#b4532a", "#e2d9c5"],
            [
                "#2c2a26", "#c0392b", "#3d6b5c", "#b8860b", "#36648b", "#8a4f7d", "#b4532a", "#6b655a", "#a39b8b", "#d4513f", "#4f8573",
                "#cf9a1b", "#4a7ba6", "#a3639a", "#c96a3f", "#1a1917",
            ],
        ),
    ]
}

impl Rgb {
    pub fn hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }
}

impl Theme {
    pub fn is_dark(&self) -> bool {
        let rgb = self.background;
        (0.2126 * rgb.r as f32 + 0.7152 * rgb.g as f32 + 0.0722 * rgb.b as f32) / 255.0 < 0.5
    }

    pub fn json(&self) -> Value {
        serde_json::json!({
            "background": self.background.hex(),
            "foreground": self.foreground.hex(),
            "cursor": self.cursor.hex(),
            "selection": self.selection.hex(),
            "ansi": self.ansi.iter().map(|color| color.hex()).collect::<Vec<_>>(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snippet {
    pub name: String,
    pub command: String,
    pub run: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Profile {
    pub name: String,
    pub theme: Option<String>,
    pub font_family: Option<String>,
    pub font_size: Option<f32>,
    pub command: Option<String>,
    pub directory: Option<String>,
    pub match_directory: Option<String>,
    pub tab_color: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuickPosition {
    Top,
    Bottom,
    Left,
    Right,
}

impl QuickPosition {
    pub const ALL: [QuickPosition; 4] = [QuickPosition::Top, QuickPosition::Bottom, QuickPosition::Left, QuickPosition::Right];

    pub fn key(self) -> &'static str {
        match self {
            QuickPosition::Top => "top",
            QuickPosition::Bottom => "bottom",
            QuickPosition::Left => "left",
            QuickPosition::Right => "right",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorShape {
    Bar,
    Block,
    Underline,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OptionAsMeta {
    Off,
    Left,
    Right,
    Both,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub font_family: String,
    pub font_size: f32,
    pub font_ligatures: bool,
    pub font_features: Vec<String>,
    pub theme: Theme,
    pub padding: f32,
    pub background_opacity: f32,
    pub scrollback: usize,
    pub cursor_shape: CursorShape,
    pub cursor_blinks: bool,
    pub shell: String,
    pub language: String,
    pub option_as_meta: OptionAsMeta,
    pub copy_on_select: bool,
    pub clipboard_read: bool,
    pub clipboard_write: bool,
    pub notify_after_seconds: u64,
    pub program_notifications: bool,
    pub completion_menu: bool,
    pub click_moves_cursor: bool,
    pub sticky_command_header: bool,
    pub grapheme_clustering: bool,
    pub always_show_tab_bar: bool,
    pub tab_position: String,
    pub tab_sidebar_width: f32,
    pub confirm_risky_paste: bool,
    pub editor: String,
    pub quick_terminal: bool,
    pub quick_terminal_hotkey: String,
    pub quick_terminal_position: QuickPosition,
    pub quick_terminal_size: f32,
    pub quick_terminal_screen: String,
    pub quick_terminal_autohide: bool,
    pub quick_terminal_animates: bool,
    pub profiles: Vec<Profile>,
    pub keys: Option<Value>,
    pub themes: Vec<Theme>,
    pub bell: String,
    pub confirm_close: bool,
    pub secure_keyboard_entry: bool,
    pub follow_system_appearance: bool,
    pub light_theme: String,
    pub dark_theme: String,
    pub snippets: Vec<Snippet>,
    pub restore_session: bool,
    pub restore_scrollback: bool,
    pub check_for_updates: bool,
    pub beta_updates: Option<bool>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            font_family: "DM Mono".to_string(),
            font_size: 13.0,
            font_ligatures: true,
            font_features: Vec::new(),
            theme: builtin_themes().remove(0),
            padding: 8.0,
            background_opacity: 0.78,
            scrollback: 10_000,
            cursor_shape: CursorShape::Bar,
            cursor_blinks: true,
            shell: String::new(),
            language: "system".to_string(),
            option_as_meta: OptionAsMeta::Off,
            copy_on_select: false,
            clipboard_read: false,
            clipboard_write: true,
            notify_after_seconds: 10,
            program_notifications: true,
            completion_menu: true,
            click_moves_cursor: true,
            sticky_command_header: true,
            grapheme_clustering: false,
            always_show_tab_bar: false,
            tab_position: "top".to_string(),
            tab_sidebar_width: 200.0,
            confirm_risky_paste: true,
            editor: "auto".to_string(),
            quick_terminal: true,
            quick_terminal_hotkey: "ctrl+opt+space".to_string(),
            quick_terminal_position: QuickPosition::Top,
            quick_terminal_size: 0.45,
            quick_terminal_screen: "main".to_string(),
            quick_terminal_autohide: false,
            quick_terminal_animates: true,
            profiles: Vec::new(),
            keys: None,
            themes: builtin_themes(),
            bell: "sound".to_string(),
            confirm_close: true,
            secure_keyboard_entry: false,
            follow_system_appearance: false,
            light_theme: "Papel".to_string(),
            dark_theme: "Bruma".to_string(),
            snippets: Vec::new(),
            restore_session: true,
            restore_scrollback: true,
            check_for_updates: true,
            beta_updates: None,
        }
    }
}

fn is_executable(path: &std::path::Path) -> bool {
    let Ok(metadata) = std::fs::metadata(path) else { return false };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        metadata.is_file()
    }
}

fn bare_name_in_path(name: &str) -> bool {
    !name.contains(['/', '\\'])
        && std::env::var_os("PATH").is_some_and(|paths| std::env::split_paths(&paths).any(|directory| directory.join(name).is_file()))
}

pub fn expand_home(raw: &str, home: Option<&std::path::Path>) -> String {
    match (raw.strip_prefix('~'), home) {
        (Some(rest), Some(home)) if rest.is_empty() || rest.starts_with(['/', '\\']) => format!("{}{rest}", home.to_string_lossy()),
        _ => raw.to_string(),
    }
}

fn comparable_path(raw: &str, ignore_case: bool) -> String {
    let without_prefix = match raw.strip_prefix(r"\\?\UNC\") {
        Some(rest) => format!(r"\\{rest}"),
        None => raw.strip_prefix(r"\\?\").unwrap_or(raw).to_string(),
    };
    let slashes = if ignore_case { without_prefix.replace('\\', "/") } else { without_prefix };
    let trimmed = match slashes.trim_end_matches('/') {
        "" if slashes.starts_with('/') => "/",
        trimmed => trimmed,
    };
    if ignore_case { trimmed.to_lowercase() } else { trimmed.to_string() }
}

fn directory_is_within(directory: &str, root: &str, windows_paths: bool) -> bool {
    let directory = comparable_path(directory, windows_paths);
    let root = comparable_path(root, windows_paths);
    if directory == root {
        return true;
    }
    let prefix = if root.ends_with('/') { root } else { format!("{root}/") };
    directory.starts_with(&prefix)
}

pub fn config_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("BRISA_CONFIG") {
        return Some(PathBuf::from(path));
    }
    if cfg!(windows) {
        dirs::config_dir().map(|directory| directory.join("Brisa").join("config.json"))
    } else {
        dirs::home_dir().map(|home| home.join(".config").join("brisa").join("config.json"))
    }
}

fn resolve_links(path: &std::path::Path) -> std::io::Result<std::path::PathBuf> {
    let mut current = path.to_path_buf();
    for _ in 0..32 {
        match std::fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                let target = std::fs::read_link(&current)?;
                current = match current.parent() {
                    Some(parent) if target.is_relative() => parent.join(target),
                    _ => target,
                };
            }
            Ok(_) => return Ok(std::fs::canonicalize(&current).unwrap_or(current)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(current),
            Err(error) => return Err(error),
        }
    }
    Err(std::io::Error::other("too many symbolic links in the config path"))
}

impl Config {
    pub fn read() -> Result<Self, String> {
        let Some(path) = config_path() else { return Ok(Self::default()) };
        match std::fs::read_to_string(&path) {
            Ok(text) => match serde_json::from_str::<Value>(&text) {
                Ok(root @ Value::Object(_)) => Ok(Self::from_json(&root).with_user_themes()),
                Ok(_) => Err("config.json is not a JSON object".to_string()),
                Err(error) => Err(error.to_string()),
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default().with_user_themes()),
            Err(error) => Err(error.to_string()),
        }
    }

    pub fn with_user_themes(mut self) -> Self {
        self.themes = crate::themes::all_themes();
        self
    }

    pub fn problems(root: &Value, language: Language) -> Vec<String> {
        let mut problems = Vec::new();
        let text = |key: &str| root.get(key).and_then(Value::as_str);
        let codes = Language::setting_codes();
        if text("language").is_some_and(|value| !codes.contains(&value)) {
            problems.push(language.tr_with("{key} must be one of: {list}.", &[("key", &"language"), ("list", &codes.join(", "))]));
        }
        if let Some(ansi) = root.get("theme").and_then(|theme| theme.get("ansi")) {
            let valid = ansi
                .as_array()
                .is_some_and(|colors| colors.len() == 16 && colors.iter().all(|color| color.as_str().and_then(Rgb::parse).is_some()));
            if !valid {
                problems.push(language.tr("theme.ansi needs 16 hexadecimal colors.").to_string());
            }
        }
        if text("tab_position").is_some_and(|value| value != "top" && value != "side") {
            problems.push(language.tr("tab_position must be top or side.").to_string());
        }
        if text("cursor_shape").is_some_and(|value| !["bar", "block", "underline"].contains(&value)) {
            problems.push(language.tr("cursor_shape must be bar, block or underline.").to_string());
        }
        let choices: [(&str, &[&str]); 4] = [
            ("option_as_meta", &["off", "left", "right", "both"]),
            ("bell", &["none", "sound", "visual", "both"]),
            ("quick_terminal_position", &["top", "bottom", "left", "right"]),
            ("quick_terminal_screen", &["main", "mouse"]),
        ];
        for (key, allowed) in choices {
            if text(key).is_some_and(|value| !allowed.contains(&value)) {
                let list = allowed.join(", ");
                problems.push(language.tr_with("{key} must be one of: {list}.", &[("key", &key), ("list", &list)]));
            }
        }
        if let Some(shell) = text("shell").filter(|shell| !shell.is_empty())
            && !is_executable(std::path::Path::new(shell))
            && !(cfg!(windows) && bare_name_in_path(shell))
        {
            problems.push(language.tr_with("shell is not an executable: {shell}", &[("shell", &shell)]));
        }
        problems
    }

    pub fn read_problems(language: Language) -> Vec<String> {
        let Some(path) = config_path() else { return Vec::new() };
        let Ok(text) = std::fs::read_to_string(&path) else { return Vec::new() };
        match serde_json::from_str::<Value>(&text) {
            Ok(root @ Value::Object(_)) => Self::problems(&root, language),
            Ok(_) => vec![language.tr("The file must contain a JSON object.").to_string()],
            Err(error) => vec![error.to_string()],
        }
    }

    pub fn write_default_file(keys: serde_json::Map<String, Value>) -> std::io::Result<bool> {
        let Some(path) = config_path() else { return Ok(false) };
        if path.exists() {
            return Ok(false);
        }
        let defaults = Self::default();
        let shape = match defaults.cursor_shape {
            CursorShape::Bar => "bar",
            CursorShape::Block => "block",
            CursorShape::Underline => "underline",
        };
        let root = serde_json::json!({
            "font": {"family": defaults.font_family, "size": defaults.font_size},
            "theme": defaults.theme.json(),
            "padding": defaults.padding,
            "background_opacity": defaults.background_opacity,
            "scrollback": defaults.scrollback,
            "restore_session": defaults.restore_session,
            "notify_after_seconds": defaults.notify_after_seconds,
            "click_moves_cursor": defaults.click_moves_cursor,
            "completion_menu": defaults.completion_menu,
            "tab_position": defaults.tab_position,
            "always_show_tab_bar": defaults.always_show_tab_bar,
            "cursor_shape": shape,
            "cursor_blinks": defaults.cursor_blinks,
            "language": defaults.language,
            "keys": keys,
        });
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let text = serde_json::to_string_pretty(&root).map_err(std::io::Error::other)?;
        std::fs::write(&path, text + "\n")?;
        Ok(true)
    }

    pub fn modified() -> Option<std::time::SystemTime> {
        std::fs::metadata(config_path()?).ok()?.modified().ok()
    }

    pub fn load() -> Self {
        Self::read().unwrap_or_else(|problem| {
            eprintln!("brisa: ignoring config.json: {problem}");
            Self::default().with_user_themes()
        })
    }

    pub fn from_json(root: &Value) -> Self {
        let mut config = Self::default();
        let text = |key: &str| root.get(key).and_then(Value::as_str).map(str::to_string);
        let number = |key: &str| root.get(key).and_then(Value::as_f64);
        let flag = |key: &str| root.get(key).and_then(Value::as_bool);

        if let Some(font) = root.get("font") {
            if let Some(family) = font.get("family").and_then(Value::as_str) {
                config.font_family = family.to_string();
            }
            if let Some(size) = font.get("size").and_then(Value::as_f64) {
                config.font_size = (size as f32).clamp(6.0, 72.0);
            }
            if let Some(ligatures) = font.get("ligatures").and_then(Value::as_bool) {
                config.font_ligatures = ligatures;
            }
            if let Some(features) = font.get("features").and_then(Value::as_array) {
                config.font_features = features.iter().filter_map(Value::as_str).map(str::to_string).collect();
            }
        }
        if let Some(colors) = root.get("theme") {
            let color = |key: &str| colors.get(key).and_then(Value::as_str).and_then(Rgb::parse);
            let theme = &mut config.theme;
            theme.name = "Custom".to_string();
            if let Some(value) = color("background") {
                theme.background = value;
            }
            if let Some(value) = color("foreground") {
                theme.foreground = value;
            }
            if let Some(value) = color("cursor") {
                theme.cursor = value;
            }
            if let Some(value) = color("selection") {
                theme.selection = value;
            }
            if let Some(ansi) = colors.get("ansi").and_then(Value::as_array) {
                for (index, value) in ansi.iter().take(16).enumerate() {
                    if let Some(parsed) = value.as_str().and_then(Rgb::parse) {
                        theme.ansi[index] = parsed;
                    }
                }
            }
        }
        if let Some(value) = number("padding") {
            config.padding = (value as f32).clamp(0.0, 64.0);
        }
        if let Some(value) = number("background_opacity") {
            config.background_opacity = (value as f32).clamp(0.2, 1.0);
        }
        if let Some(value) = number("scrollback") {
            config.scrollback = value.clamp(0.0, 1_000_000.0) as usize;
        }
        if let Some(value) = text("cursor_shape") {
            config.cursor_shape = match value.as_str() {
                "block" => CursorShape::Block,
                "underline" => CursorShape::Underline,
                _ => CursorShape::Bar,
            };
        }
        if let Some(value) = flag("cursor_blinks") {
            config.cursor_blinks = value;
        }
        if let Some(value) = text("shell") {
            config.shell = value;
        }
        if let Some(value) = text("language") {
            config.language = value;
        }
        if let Some(value) = text("option_as_meta") {
            config.option_as_meta = match value.as_str() {
                "left" => OptionAsMeta::Left,
                "right" => OptionAsMeta::Right,
                "both" => OptionAsMeta::Both,
                _ => OptionAsMeta::Off,
            };
        }
        if let Some(value) = flag("copy_on_select") {
            config.copy_on_select = value;
        }
        if let Some(value) = number("notify_after_seconds") {
            config.notify_after_seconds = value.clamp(0.0, 86_400.0) as u64;
        }
        if let Some(value) = flag("restore_session") {
            config.restore_session = value;
        }
        if let Some(value) = flag("restore_scrollback") {
            config.restore_scrollback = value;
        }
        if let Some(value) = flag("check_for_updates") {
            config.check_for_updates = value;
        }
        config.beta_updates = flag("beta_updates");
        if let Some(value) = flag("program_notifications") {
            config.program_notifications = value;
        }
        if let Some(value) = flag("completion_menu") {
            config.completion_menu = value;
        }
        if let Some(value) = flag("click_moves_cursor") {
            config.click_moves_cursor = value;
        }
        if let Some(value) = flag("sticky_command_header") {
            config.sticky_command_header = value;
        }
        if let Some(value) = flag("grapheme_clustering") {
            config.grapheme_clustering = value;
        }
        if let Some(value) = flag("always_show_tab_bar") {
            config.always_show_tab_bar = value;
        }
        if let Some(value) = flag("clipboard_read") {
            config.clipboard_read = value;
        }
        if let Some(value) = flag("clipboard_write") {
            config.clipboard_write = value;
        }
        if let Some(value) = flag("confirm_risky_paste") {
            config.confirm_risky_paste = value;
        }
        if let Some(value) = text("tab_position").filter(|value| value == "top" || value == "side") {
            config.tab_position = value;
        }
        if let Some(value) = number("tab_sidebar_width") {
            config.tab_sidebar_width = (value as f32).clamp(140.0, 420.0);
        }
        if let Some(value) = text("editor").filter(|value| !value.is_empty()) {
            config.editor = value;
        }
        if let Some(value) = flag("quick_terminal") {
            config.quick_terminal = value;
        }
        if let Some(value) = text("quick_terminal_hotkey").filter(|value| !value.trim().is_empty()) {
            config.quick_terminal_hotkey = value;
        }
        if let Some(value) = text("quick_terminal_position")
            && let Some(position) = QuickPosition::ALL.into_iter().find(|position| position.key() == value)
        {
            config.quick_terminal_position = position;
        }
        if let Some(value) = number("quick_terminal_size").filter(|value| (0.2..=1.0).contains(value)) {
            config.quick_terminal_size = value as f32;
        }
        if let Some(value) = text("quick_terminal_screen").filter(|value| value == "main" || value == "mouse") {
            config.quick_terminal_screen = value;
        }
        if let Some(value) = flag("quick_terminal_autohide") {
            config.quick_terminal_autohide = value;
        }
        if let Some(value) = flag("quick_terminal_animates") {
            config.quick_terminal_animates = value;
        }
        config.keys = root.get("keys").filter(|keys| keys.is_object()).cloned();
        if let Some(value) = text("bell").filter(|value| ["none", "sound", "visual", "both"].contains(&value.as_str())) {
            config.bell = value;
        }
        if let Some(value) = flag("confirm_close") {
            config.confirm_close = value;
        }
        if let Some(value) = flag("secure_keyboard_entry") {
            config.secure_keyboard_entry = value;
        }
        if let Some(profiles) = root.get("profiles").and_then(Value::as_array) {
            let field = |profile: &Value, key: &str| profile.get(key).and_then(Value::as_str).map(str::to_string);
            config.profiles = profiles
                .iter()
                .filter_map(|profile| {
                    let name = field(profile, "name").map(|name| name.trim().to_string()).filter(|name| !name.is_empty())?;
                    Some(Profile {
                        name,
                        theme: field(profile, "theme"),
                        font_family: field(profile, "font_family").filter(|family| !family.is_empty()),
                        font_size: profile
                            .get("font_size")
                            .and_then(Value::as_f64)
                            .filter(|size| (6.0..=72.0).contains(size))
                            .map(|size| size as f32),
                        command: field(profile, "command").filter(|command| !command.is_empty()),
                        directory: field(profile, "directory").filter(|directory| !directory.is_empty()),
                        match_directory: field(profile, "match_directory"),
                        tab_color: field(profile, "tab_color"),
                    })
                })
                .collect();
        }
        if let Some(value) = flag("follow_system_appearance") {
            config.follow_system_appearance = value;
        }
        if let Some(value) = text("light_theme") {
            config.light_theme = value;
        }
        if let Some(value) = text("dark_theme") {
            config.dark_theme = value;
        }
        if let Some(snippets) = root.get("snippets").and_then(Value::as_array) {
            config.snippets = snippets
                .iter()
                .filter_map(|snippet| {
                    let name = snippet.get("name")?.as_str()?.trim();
                    let command = snippet.get("command")?.as_str()?;
                    (!name.is_empty() && !command.is_empty()).then(|| Snippet {
                        name: name.to_string(),
                        command: command.to_string(),
                        run: snippet.get("run").and_then(Value::as_bool).unwrap_or(true),
                    })
                })
                .collect();
        }
        config
    }

    pub fn save(update: impl FnOnce(&mut serde_json::Map<String, Value>)) -> std::io::Result<()> {
        let path = config_path().ok_or_else(|| std::io::Error::other("no config path"))?;
        Self::save_to(&path, update)
    }

    pub fn save_to(path: &std::path::Path, update: impl FnOnce(&mut serde_json::Map<String, Value>)) -> std::io::Result<()> {
        let path = resolve_links(path)?;
        let mut root = match std::fs::read_to_string(&path) {
            Ok(text) => match serde_json::from_str::<Value>(&text) {
                Ok(Value::Object(map)) => map,
                Ok(_) => return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "config.json is not a JSON object")),
                Err(error) => return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, error.to_string())),
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => serde_json::Map::new(),
            Err(error) => return Err(error),
        };
        update(&mut root);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let text = serde_json::to_string_pretty(&Value::Object(root)).map_err(std::io::Error::other)?;
        let mut temporary_name = path.file_name().map(std::ffi::OsStr::to_os_string).unwrap_or_default();
        temporary_name.push(".tmp");
        let temporary = path.with_file_name(temporary_name);
        std::fs::write(&temporary, text + "\n")?;
        std::fs::rename(&temporary, &path)
    }

    pub fn wants_beta(&self) -> bool {
        self.beta_updates.unwrap_or_else(|| crate::update::is_prerelease(crate::update::current_version()))
    }

    pub fn tabs_on_side(&self) -> bool {
        self.tab_position == "side"
    }

    pub fn profile(&self, name: &str) -> Option<&Profile> {
        self.profiles.iter().find(|profile| profile.name == name)
    }

    pub fn theme_named(&self, name: &str) -> Option<Theme> {
        self.themes.iter().find(|theme| theme.name.eq_ignore_ascii_case(name)).cloned()
    }

    pub fn matching_profile(&self, directory: &std::path::Path) -> Option<&Profile> {
        let home = dirs::home_dir();
        let directory = directory.to_string_lossy();
        self.profiles
            .iter()
            .filter_map(|profile| {
                let raw = profile.match_directory.as_deref().filter(|raw| !raw.is_empty())?;
                let root = expand_home(raw, home.as_deref());
                directory_is_within(&directory, &root, cfg!(windows)).then_some((raw.len(), profile))
            })
            .max_by_key(|(length, _)| *length)
            .map(|(_, profile)| profile)
    }

    pub fn theme_for_appearance(&self, dark: bool) -> Theme {
        if !self.follow_system_appearance {
            return self.theme.clone();
        }
        let wanted = if dark { &self.dark_theme } else { &self.light_theme };
        self.theme_named(wanted).unwrap_or_else(|| self.theme.clone())
    }

    pub fn resolved_language(&self) -> Language {
        Language::from_code(&self.language).unwrap_or_else(|| Language::from_locale(&sys_locale::get_locale().unwrap_or_default()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_swift_app_config_format() {
        let json = serde_json::json!({
            "font": {"family": "Menlo", "size": 15},
            "theme": {"background": "#000000", "ansi": ["#111111"]},
            "background_opacity": 1,
            "cursor_shape": "block",
            "option_as_meta": "left",
            "unknown_key": true
        });
        let config = Config::from_json(&json);
        assert_eq!(config.font_family, "Menlo");
        assert_eq!(config.font_size, 15.0);
        assert_eq!(config.theme.background, Rgb::new(0, 0, 0));
        assert_eq!(config.theme.ansi[0], Rgb::new(0x11, 0x11, 0x11));
        assert_eq!(config.theme.ansi[1], Rgb::parse("#ef8a80").unwrap());
        assert_eq!(config.background_opacity, 1.0);
        assert_eq!(config.cursor_shape, CursorShape::Block);
        assert_eq!(config.option_as_meta, OptionAsMeta::Left);
        assert!(config.font_ligatures && config.font_features.is_empty());
        assert!(config.sticky_command_header && !config.grapheme_clustering);
    }

    #[test]
    fn reads_font_features_and_display_flags() {
        let json = serde_json::json!({
            "font": {"family": "Fira Code", "ligatures": false, "features": ["ss01", 3, "cv05=2"]},
            "sticky_command_header": false,
            "grapheme_clustering": true
        });
        let config = Config::from_json(&json);
        assert!(!config.font_ligatures);
        assert_eq!(config.font_features, ["ss01", "cv05=2"]);
        assert!(!config.sticky_command_header);
        assert!(config.grapheme_clustering);
    }

    #[test]
    fn snippets_and_theme_json_round_trip() {
        let json = serde_json::json!({
            "snippets": [
                {"name": "Deploy", "command": "make deploy"},
                {"name": "Draft", "command": "git commit -m ", "run": false},
                {"name": "", "command": "ignored"}
            ],
            "theme": builtin_themes()[2].json()
        });
        let config = Config::from_json(&json);
        assert_eq!(config.snippets.len(), 2);
        assert!(config.snippets[0].run);
        assert!(!config.snippets[1].run);
        assert_eq!(config.theme.background, builtin_themes()[2].background);
        assert_eq!(config.theme.ansi, builtin_themes()[2].ansi);
        assert!(builtin_themes()[0].is_dark());
        assert!(!builtin_themes()[3].is_dark());
    }

    #[test]
    fn profiles_and_quick_terminal_settings() {
        let json = serde_json::json!({
            "tab_position": "side",
            "tab_sidebar_width": 900,
            "quick_terminal_position": "left",
            "quick_terminal_size": 1.5,
            "profiles": [
                {"name": "Work", "theme": "Papel", "font_size": 15, "match_directory": "/srv/work"},
                {"name": "Deep", "match_directory": "/srv/work/deep/", "tab_color": "azul"},
                {"name": "", "theme": "Tinta"},
                {"name": "Huge", "font_size": 200}
            ]
        });
        let config = Config::from_json(&json);
        assert!(config.tabs_on_side());
        assert_eq!(config.tab_sidebar_width, 420.0);
        assert_eq!(config.quick_terminal_position, QuickPosition::Left);
        assert_eq!(config.quick_terminal_size, 0.45);
        assert_eq!(config.profiles.len(), 3);
        assert_eq!(config.profiles[2].font_size, None);
        let pick = |path: &str| config.matching_profile(std::path::Path::new(path)).map(|profile| profile.name.clone());
        assert_eq!(pick("/srv/work"), Some("Work".to_string()));
        assert_eq!(pick("/srv/work/deep/src"), Some("Deep".to_string()));
        assert_eq!(pick("/srv/workshop"), None);
        assert_eq!(config.theme_named("papel").map(|theme| theme.name), Some("Papel".to_string()));
        assert_eq!(expand_home("~/code", Some(std::path::Path::new("/home/me"))), "/home/me/code");
        assert_eq!(expand_home("~other", Some(std::path::Path::new("/home/me"))), "~other");
    }

    #[test]
    fn problems_name_the_bad_values() {
        let json = serde_json::json!({
            "language": "xx",
            "theme": {"ansi": ["#000000"]},
            "tab_position": "bottom",
            "cursor_shape": "beam",
            "bell": "loud",
            "shell": "/no/such/shell"
        });
        let problems = Config::problems(&json, Language::English);
        assert_eq!(
            problems,
            vec![
                "language must be one of: system, en, es, pt-BR, fr, de, it, ja, zh-Hans, ko.",
                "theme.ansi needs 16 hexadecimal colors.",
                "tab_position must be top or side.",
                "cursor_shape must be bar, block or underline.",
                "bell must be one of: none, sound, visual, both.",
                "shell is not an executable: /no/such/shell",
            ]
        );
        assert!(
            Config::problems(&serde_json::json!({"bell": "visual", "shell": "/bin/sh"}), Language::Spanish).is_empty() || cfg!(windows)
        );
    }

    #[test]
    fn beta_updates_follow_the_running_version_until_chosen() {
        let running_beta = crate::update::is_prerelease(crate::update::current_version());
        assert_eq!(Config::from_json(&serde_json::json!({})).wants_beta(), running_beta);
        assert!(Config::from_json(&serde_json::json!({"beta_updates": true})).wants_beta());
        assert!(!Config::from_json(&serde_json::json!({"beta_updates": false})).wants_beta());
    }

    #[test]
    fn rejects_malformed_colors() {
        assert_eq!(Rgb::parse("#12345"), None);
        assert_eq!(Rgb::parse("zzzzzz"), None);
        assert_eq!(Rgb::parse("#8fd0ea"), Some(Rgb::new(0x8f, 0xd0, 0xea)));
    }

    #[test]
    fn match_directory_understands_windows_paths() {
        assert!(directory_is_within(r"C:\Users\Me\Work\api", r"c:\users\me\work", true));
        assert!(directory_is_within(r"\\?\C:\Users\Me\Work", "C:/Users/Me/Work/", true));
        assert!(directory_is_within(r"\\?\UNC\server\share\code", r"\\server\share", true));
        assert!(!directory_is_within(r"C:\Users\Me\Workshop", r"C:\Users\Me\Work", true));
        assert!(directory_is_within("/", "/", false));
        assert!(directory_is_within("/srv/work/a", "/srv/work/", false));
        assert!(!directory_is_within("/srv/Work", "/srv/work", false));
        assert_eq!(expand_home(r"~\code", Some(std::path::Path::new(r"C:\Users\Me"))), r"C:\Users\Me\code");
    }

    #[test]
    fn saving_keeps_an_unreadable_file_and_follows_links() {
        let directory = std::env::temp_dir().join(format!("brisa-config-save-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        let broken = directory.join("broken.json");
        std::fs::write(&broken, "{\"font\": ").unwrap();
        let error = Config::save_to(&broken, |root| {
            root.insert("bell".to_string(), "none".into());
        })
        .unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
        assert_eq!(std::fs::read_to_string(&broken).unwrap(), "{\"font\": ");
        #[cfg(unix)]
        {
            let target = directory.join("real.json");
            std::fs::write(&target, "{\"bell\": \"sound\"}").unwrap();
            let link = directory.join("config.json");
            std::os::unix::fs::symlink(&target, &link).unwrap();
            Config::save_to(&link, |root| {
                root.insert("bell".to_string(), "none".into());
            })
            .unwrap();
            assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
            let saved: Value = serde_json::from_str(&std::fs::read_to_string(&target).unwrap()).unwrap();
            assert_eq!(saved["bell"], "none");
            let dangling = directory.join("dangling.json");
            std::os::unix::fs::symlink("dotfiles/missing.json", &dangling).unwrap();
            Config::save_to(&dangling, |root| {
                root.insert("bell".to_string(), "none".into());
            })
            .unwrap();
            assert!(std::fs::symlink_metadata(&dangling).unwrap().file_type().is_symlink());
            let saved: Value = serde_json::from_str(&std::fs::read_to_string(directory.join("dotfiles/missing.json")).unwrap()).unwrap();
            assert_eq!(saved["bell"], "none");
        }
        let _ = std::fs::remove_dir_all(&directory);
    }
}
