use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::config::{Rgb, Theme, builtin_themes, config_path};

const MAX_THEME_BYTES: u64 = 2_000_000;
const MAX_PLIST_DEPTH: usize = 16;

pub fn themes_directory() -> Option<PathBuf> {
    config_path()?.parent().map(|parent| parent.join("themes"))
}

pub fn import(path: &Path) -> Result<Theme, String> {
    let directory = themes_directory().ok_or("no themes folder")?;
    import_into(path, &directory)
}

pub fn user_themes() -> Vec<Theme> {
    themes_directory().map(|directory| load(&directory)).unwrap_or_default()
}

pub fn all_themes() -> Vec<Theme> {
    with_builtins(user_themes())
}

pub fn parse(bytes: &[u8], name: &str, extension: &str) -> Option<Theme> {
    let extension = extension.to_lowercase();
    if extension == "itermcolors" {
        return parse_iterm(std::str::from_utf8(bytes).ok()?, name);
    }
    if extension == "json"
        && let Ok(Value::Object(fields)) = serde_json::from_slice::<Value>(bytes)
    {
        return parse_brisa(&fields, name);
    }
    let text = std::str::from_utf8(bytes).ok()?;
    if extension == "yaml" || extension == "yml" {
        return parse_base16(text, name);
    }
    parse_ghostty(text, name)
        .or_else(|| parse_base16(text, name))
        .or_else(|| parse_iterm(text, name))
}

pub fn parse_brisa(fields: &Map<String, Value>, fallback_name: &str) -> Option<Theme> {
    let field = |key: &str| fields.get(key).and_then(Value::as_str).and_then(color);
    let ansi: Vec<Rgb> = fields
        .get("ansi")?
        .as_array()?
        .iter()
        .filter_map(|value| value.as_str().and_then(color))
        .collect();
    let name = fields
        .get("name")
        .and_then(Value::as_str)
        .filter(|name| !name.is_empty())
        .unwrap_or(fallback_name);
    Some(with_fallbacks(
        name,
        field("background")?,
        field("foreground")?,
        field("cursor"),
        field("selection"),
        ansi.try_into().ok()?,
    ))
}

pub fn parse_iterm(text: &str, name: &str) -> Option<Theme> {
    let Node::Dict(root) = PlistReader::parse(text)? else {
        return None;
    };
    let color = |key: &str| -> Option<Rgb> {
        let Some(Node::Dict(entry)) = root.get(key) else {
            return None;
        };
        let component = |key: &str| match entry.get(key) {
            Some(Node::Number(value)) => Some((value.clamp(0.0, 1.0) * 255.0).round() as u8),
            _ => None,
        };
        Some(Rgb::new(component("Red Component")?, component("Green Component")?, component("Blue Component")?))
    };
    let ansi: Vec<Rgb> = (0..16).map(|index| color(&format!("Ansi {index} Color"))).collect::<Option<_>>()?;
    Some(with_fallbacks(
        name,
        color("Background Color")?,
        color("Foreground Color")?,
        color("Cursor Color"),
        color("Selection Color"),
        ansi.try_into().ok()?,
    ))
}

pub fn parse_ghostty(text: &str, name: &str) -> Option<Theme> {
    let mut values = HashMap::new();
    let mut palette = [None; 16];
    for line in lines(text).map(str::trim) {
        if line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        if key != "palette" {
            values.insert(key, value);
        } else if let Some((index, hex)) = value.split_once('=')
            && let Ok(index) = index.trim().parse::<usize>()
            && let Some(slot) = palette.get_mut(index)
            && let Some(rgb) = color(hex.trim())
        {
            *slot = Some(rgb);
        }
    }
    let value = |key: &str| values.get(key).and_then(|value| color(value));
    let ansi: Vec<Rgb> = palette.into_iter().collect::<Option<_>>()?;
    Some(with_fallbacks(
        name,
        value("background")?,
        value("foreground")?,
        value("cursor-color"),
        value("selection-background"),
        ansi.try_into().ok()?,
    ))
}

pub fn parse_base16(text: &str, name: &str) -> Option<Theme> {
    let mut values = HashMap::new();
    let mut scheme = None;
    for line in lines(text) {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        if key == "scheme" || key == "name" {
            scheme = Some(value.trim_matches(['"', '\'', ' ']));
            continue;
        }
        let key = key.to_lowercase();
        if !key.starts_with("base0") {
            continue;
        }
        let value = match value.char_indices().skip(1).find(|(_, character)| matches!(character, '"' | '\'')) {
            Some((end, _)) => &value[..=end],
            None => value.split_once(' ').map_or(value, |(head, _)| head),
        };
        if let Some(rgb) = color(value) {
            values.insert(key, rgb);
        }
    }
    let base: Vec<Rgb> = (0..16)
        .map(|index| values.get(&format!("base0{index:x}")).copied())
        .collect::<Option<_>>()?;
    Some(Theme {
        name: scheme.filter(|scheme| !scheme.is_empty()).unwrap_or(name).to_string(),
        background: base[0],
        foreground: base[5],
        cursor: base[5],
        selection: base[2],
        ansi: [0, 8, 11, 10, 13, 14, 12, 5, 3, 8, 11, 10, 13, 14, 12, 7].map(|index| base[index]),
    })
}

fn with_fallbacks(
    name: &str,
    background: Rgb,
    foreground: Rgb,
    cursor: Option<Rgb>,
    selection: Option<Rgb>,
    ansi: [Rgb; 16],
) -> Theme {
    Theme {
        name: name.to_string(),
        background,
        foreground,
        cursor: cursor.unwrap_or(foreground),
        selection: selection.unwrap_or(ansi[8]),
        ansi,
    }
}

fn color(text: &str) -> Option<Rgb> {
    let trimmed = text.trim_matches([' ', '\t', '"', '\'']);
    let digits = trimmed.strip_prefix('#').unwrap_or(trimmed);
    if digits.chars().count() != 6 {
        return None;
    }
    let value = u32::from_str_radix(digits, 16).ok()?;
    Some(Rgb::new((value >> 16) as u8, (value >> 8) as u8, value as u8))
}

fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.split(['\n', '\r', '\u{b}', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}'])
}

fn is_builtin(name: &str) -> bool {
    builtin_themes().iter().any(|theme| theme.name.eq_ignore_ascii_case(name))
}

fn with_builtins(user: Vec<Theme>) -> Vec<Theme> {
    let mut themes = builtin_themes();
    themes.extend(user.into_iter().filter(|theme| !is_builtin(&theme.name)));
    themes
}

fn load(directory: &Path) -> Vec<Theme> {
    let Ok(entries) = fs::read_dir(directory) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).filter(|path| path.is_file()).collect();
    paths.sort();
    let mut themes: Vec<Theme> = paths.iter().filter_map(|path| read(path).ok()).collect();
    themes.sort_by_cached_key(|theme| theme.name.to_lowercase());
    themes.dedup_by(|later, earlier| later.name.eq_ignore_ascii_case(&earlier.name));
    themes
}

fn read(path: &Path) -> Result<Theme, String> {
    let unreadable = |error: std::io::Error| format!("cannot read {}: {error}", path.display());
    if fs::metadata(path).map_err(unreadable)?.len() >= MAX_THEME_BYTES {
        return Err("the file is too large to be a theme".to_string());
    }
    let bytes = fs::read(path).map_err(unreadable)?;
    let name = path.file_stem().map(|stem| stem.to_string_lossy()).unwrap_or_default();
    let extension = path.extension().map(|extension| extension.to_string_lossy()).unwrap_or_default();
    parse(&bytes, &name, &extension).ok_or_else(|| "not a supported theme file".to_string())
}

fn import_into(path: &Path, directory: &Path) -> Result<Theme, String> {
    let theme = read(path)?;
    if is_builtin(&theme.name) {
        return Err(format!("{} is a built-in theme name", theme.name));
    }
    save(&theme, directory)?;
    Ok(theme)
}

fn save(theme: &Theme, directory: &Path) -> Result<PathBuf, String> {
    let mut fields = theme.json();
    fields["name"] = Value::from(theme.name.as_str());
    let text = serde_json::to_string_pretty(&fields).map_err(|error| error.to_string())?;
    let path = directory.join(format!("{}.json", file_name(&theme.name)));
    let temporary = path.with_extension("json.tmp");
    fs::create_dir_all(directory)
        .and_then(|()| fs::write(&temporary, text + "\n"))
        .and_then(|()| fs::rename(&temporary, &path))
        .map_err(|error| format!("cannot save the theme: {error}"))?;
    Ok(path)
}

fn file_name(name: &str) -> String {
    name.chars()
        .map(|character| match character {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            character if character.is_control() => '-',
            character => character,
        })
        .collect()
}

enum Node {
    Dict(HashMap<String, Node>),
    Number(f64),
    Other,
}

enum Tag<'a> {
    Open(&'a str),
    Close(&'a str),
    Empty(&'a str),
    Text(&'a str),
}

struct PlistReader<'a> {
    rest: &'a str,
}

impl<'a> PlistReader<'a> {
    fn parse(text: &'a str) -> Option<Node> {
        let mut reader = Self { rest: text.trim_start_matches('\u{feff}') };
        let tag = match reader.next()? {
            Tag::Open("plist") => reader.next()?,
            tag => tag,
        };
        reader.value(tag, MAX_PLIST_DEPTH)
    }

    fn next(&mut self) -> Option<Tag<'a>> {
        loop {
            let (text, rest) = self.rest.split_at(self.rest.find('<')?);
            self.rest = rest;
            if !text.trim().is_empty() {
                return Some(Tag::Text(text));
            }
            let terminator = if rest.starts_with("<!--") {
                "-->"
            } else if rest.starts_with("<![CDATA[") {
                "]]>"
            } else {
                ">"
            };
            let end = rest.find(terminator)? + terminator.len();
            let inner = &rest[1..end - 1];
            self.rest = &rest[end..];
            if inner.starts_with(['?', '!']) {
                continue;
            }
            if let Some(name) = inner.strip_prefix('/') {
                return Some(Tag::Close(name.trim()));
            }
            let element = |tag: &'a str| tag.split_whitespace().next().unwrap_or_default();
            return Some(match inner.strip_suffix('/') {
                Some(body) => Tag::Empty(element(body)),
                None => Tag::Open(element(inner)),
            });
        }
    }

    fn value(&mut self, tag: Tag<'a>, depth: usize) -> Option<Node> {
        match tag {
            Tag::Open("dict") if depth > 0 => {
                let mut entries = HashMap::new();
                loop {
                    match self.next()? {
                        Tag::Close("dict") => return Some(Node::Dict(entries)),
                        Tag::Open("key") => {
                            let key = self.text("key")?.to_string();
                            let tag = self.next()?;
                            entries.insert(key, self.value(tag, depth - 1)?);
                        }
                        _ => return None,
                    }
                }
            }
            Tag::Open("array") if depth > 0 => loop {
                match self.next()? {
                    Tag::Close("array") => return Some(Node::Other),
                    tag => {
                        self.value(tag, depth - 1)?;
                    }
                }
            },
            Tag::Open(name @ ("real" | "integer")) => self.text(name)?.trim().parse().ok().map(Node::Number),
            Tag::Open(name) => self.text(name).map(|_| Node::Other),
            Tag::Empty("dict") => Some(Node::Dict(HashMap::new())),
            Tag::Empty(_) => Some(Node::Other),
            Tag::Close(_) | Tag::Text(_) => None,
        }
    }

    fn text(&mut self, name: &str) -> Option<&'a str> {
        let (text, close) = match self.next()? {
            Tag::Text(text) => (text, self.next()?),
            close => ("", close),
        };
        matches!(close, Tag::Close(found) if found == name).then_some(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(label: &str) -> Self {
            let path = std::env::temp_dir().join(format!("brisa-themes-{label}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn ghostty_text() -> String {
        let mut text =
            "background = 101010\nforeground = #eeeeee\ncursor-color = #ff0000\nselection-background = 333333\n".to_string();
        for index in 0..16 {
            text += &format!("palette = {index}=#0000{index:02x}\n");
        }
        text
    }

    fn base16_text() -> String {
        let mut text = "scheme: \"Sample\"\nauthor: \"x\"\n".to_string();
        for index in 0..16 {
            text += &format!("base0{index:X}: \"f{index:x}f{index:x}f{index:x}\" # note\n");
        }
        text
    }

    fn iterm_text() -> String {
        let mut colors: Vec<(String, f64)> =
            (0..16).map(|index| (format!("Ansi {index} Color"), index as f64 / 15.0)).collect();
        colors.push(("Background Color".to_string(), 0.0));
        colors.push(("Foreground Color".to_string(), 1.0));
        let mut text = concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
            "<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n",
            "<plist version=\"1.0\">\n<dict>\n",
        )
        .to_string();
        for (key, red) in colors {
            text += &format!(
                concat!(
                    "\t<key>{key}</key>\n\t<dict>\n",
                    "\t\t<key>Alpha Component</key>\n\t\t<real>1</real>\n",
                    "\t\t<key>Blue Component</key>\n\t\t<integer>1</integer>\n",
                    "\t\t<key>Color Space</key>\n\t\t<string>sRGB</string>\n",
                    "\t\t<key>Green Component</key>\n\t\t<real>0.0</real>\n",
                    "\t\t<key>Red Component</key>\n\t\t<real>{red}</real>\n",
                    "\t</dict>\n",
                ),
                key = key,
                red = red,
            );
        }
        text + "</dict>\n</plist>\n"
    }

    fn names(themes: Vec<Theme>) -> Vec<String> {
        themes.into_iter().map(|theme| theme.name).collect()
    }

    #[test]
    fn ghostty_theme() {
        let theme = parse(ghostty_text().as_bytes(), "Ghost", "").unwrap();
        assert_eq!(theme.name, "Ghost");
        assert_eq!(theme.background.hex(), "#101010");
        assert_eq!(theme.foreground.hex(), "#eeeeee");
        assert_eq!(theme.cursor.hex(), "#ff0000");
        assert_eq!(theme.selection.hex(), "#333333");
        assert_eq!(theme.ansi[15].hex(), "#00000f");
        assert!(theme.is_dark());
    }

    #[test]
    fn ghostty_fallbacks_and_incomplete_palette() {
        let text = ghostty_text()
            .replace("cursor-color = #ff0000\n", "")
            .replace("selection-background", "# selection-background");
        let theme = parse_ghostty(&text, "Ghost").unwrap();
        assert_eq!(theme.cursor, theme.foreground);
        assert_eq!(theme.selection, theme.ansi[8]);
        assert!(parse_ghostty(&ghostty_text().replace("palette = 7=#000007\n", ""), "Ghost").is_none());
        assert!(parse_ghostty(&ghostty_text().replace("background = 101010", "background = black"), "Ghost").is_none());
    }

    #[test]
    fn base16_theme() {
        let theme = parse(base16_text().as_bytes(), "file", "yaml").unwrap();
        assert_eq!(theme.name, "Sample");
        assert_eq!(theme.background.hex(), "#f0f0f0");
        assert_eq!(theme.ansi[1].hex(), "#f8f8f8");
        assert!(!theme.is_dark());
    }

    #[test]
    fn base16_mapping_and_name_fallback() {
        let theme = parse_base16(&base16_text().replace("scheme: \"Sample\"", "scheme: \"\""), "file").unwrap();
        let base = |index: usize| format!("#f{index:x}f{index:x}f{index:x}");
        assert_eq!(theme.name, "file");
        assert_eq!(theme.foreground.hex(), base(5));
        assert_eq!(theme.cursor.hex(), base(5));
        assert_eq!(theme.selection.hex(), base(2));
        assert_eq!(theme.ansi.map(Rgb::hex), [0, 8, 11, 10, 13, 14, 12, 5, 3, 8, 11, 10, 13, 14, 12, 7].map(base));
        assert!(parse_base16(&base16_text().replace("base0F", "base1F"), "file").is_none());
    }

    #[test]
    fn iterm_theme() {
        let theme = parse(iterm_text().as_bytes(), "Term", "itermcolors").unwrap();
        assert_eq!(theme.name, "Term");
        assert_eq!(theme.background.hex(), "#0000ff");
        assert_eq!(theme.foreground.hex(), "#ff00ff");
        assert_eq!(theme.ansi[8].hex(), "#8800ff");
        assert_eq!(theme.cursor, theme.foreground);
        assert_eq!(theme.selection, theme.ansi[8]);
        assert!(parse(b"nonsense", "x", "txt").is_none());
    }

    #[test]
    fn iterm_detected_by_content_and_robust_reader() {
        let decorated = iterm_text().replacen(
            "<dict>\n",
            "<dict>\n\t<!-- exported -->\n\t<key>Extra</key>\n\t<array><string><![CDATA[a<b]]></string><true/><dict/></array>\n",
            1,
        );
        let theme = parse(format!("\u{feff}{decorated}").as_bytes(), "Term", "").unwrap();
        assert_eq!(theme.foreground.hex(), "#ff00ff");
        assert!(parse(iterm_text().replace("Foreground Color", "Other").as_bytes(), "Term", "itermcolors").is_none());
        let nested = "<dict><key>a</key>".repeat(100_000);
        assert!(parse_iterm(&nested, "Deep").is_none());
    }

    #[test]
    fn brisa_json_fallbacks() {
        let tinta = &builtin_themes()[1];
        let mut fields = serde_json::json!({"name": "", "background": "#000000", "foreground": "ffffff", "ansi": tinta.json()["ansi"]});
        fields["ansi"].as_array_mut().unwrap().push(Value::from(7));
        let theme = parse(fields.to_string().as_bytes(), "Stem", "JSON").unwrap();
        assert_eq!(theme.name, "Stem");
        assert_eq!(theme.cursor.hex(), "#ffffff");
        assert_eq!(theme.selection, tinta.ansi[8]);
        assert_eq!(theme.ansi, tinta.ansi);
        fields["ansi"].as_array_mut().unwrap().truncate(15);
        assert!(parse(fields.to_string().as_bytes(), "Stem", "json").is_none());
        assert_eq!(parse(ghostty_text().as_bytes(), "Ghost", "json").map(|theme| theme.name), Some("Ghost".to_string()));
    }

    #[test]
    fn import_saves_brisa_json_that_loads_back() {
        let source = Scratch::new("import-source");
        let themes = Scratch::new("import-themes");
        let file = source.0.join("Night.itermcolors");
        fs::write(&file, iterm_text()).unwrap();
        let imported = import_into(&file, &themes.0).unwrap();
        let saved = themes.0.join("Night.json");
        let fields: Value = serde_json::from_str(&fs::read_to_string(&saved).unwrap()).unwrap();
        assert_eq!(fields["name"], "Night");
        let loaded = load(&themes.0);
        assert_eq!(names(loaded.clone()), ["Night"]);
        assert_eq!(loaded[0].json(), imported.json());

        let replacement = source.0.join("Night");
        fs::write(&replacement, ghostty_text()).unwrap();
        import_into(&replacement, &themes.0).unwrap();
        let loaded = load(&themes.0);
        assert_eq!(fs::read_dir(&themes.0).unwrap().count(), 1);
        assert_eq!(loaded[0].background.hex(), "#101010");
    }

    #[test]
    fn import_rejects_builtin_names_and_sanitizes_file_names() {
        let source = Scratch::new("names-source");
        let themes = Scratch::new("names-themes");
        let clash = source.0.join("bruma");
        fs::write(&clash, ghostty_text()).unwrap();
        assert!(import_into(&clash, &themes.0).is_err());
        assert!(load(&themes.0).is_empty());

        let slashed = source.0.join("slashed.yml");
        fs::write(&slashed, base16_text().replace("Sample", "One/Two:Three")).unwrap();
        assert_eq!(import_into(&slashed, &themes.0).unwrap().name, "One/Two:Three");
        assert!(themes.0.join("One-Two-Three.json").is_file());
        assert_eq!(names(load(&themes.0)), ["One/Two:Three"]);

        let invalid = source.0.join("notes.txt");
        fs::write(&invalid, "nonsense").unwrap();
        assert!(import_into(&invalid, &themes.0).is_err());
        assert!(import_into(&source.0.join("missing.json"), &themes.0).is_err());
    }

    #[test]
    fn user_themes_load_every_format_sorted_and_deduplicated() {
        let themes = Scratch::new("load");
        fs::write(themes.0.join("zeta"), ghostty_text()).unwrap();
        fs::write(themes.0.join("Alpha.itermcolors"), iterm_text()).unwrap();
        fs::write(themes.0.join("scheme.yaml"), base16_text()).unwrap();
        fs::write(themes.0.join("broken.json"), "{").unwrap();
        fs::create_dir(themes.0.join("nested")).unwrap();
        let mut upper = builtin_themes().remove(2);
        upper.name = "ZETA".to_string();
        save(&upper, &themes.0).unwrap();
        assert_eq!(names(load(&themes.0)), ["Alpha", "Sample", "ZETA"]);
        assert!(load(&themes.0.join("absent")).is_empty());
    }

    #[test]
    fn all_themes_list_builtins_first_and_skip_clashing_names() {
        let mut clash = builtin_themes().remove(0);
        clash.name = "PAPEL".to_string();
        let mut custom = clash.clone();
        custom.name = "Custom".to_string();
        assert_eq!(names(with_builtins(vec![clash, custom])), ["Bruma", "Tinta", "Grafito", "Papel", "Custom"]);
    }
}
