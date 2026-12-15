use std::collections::HashMap;
use std::fmt::Display;
use std::sync::OnceLock;

mod de;
mod es;
mod fr;
mod it;
mod ja;
mod ko;
mod pt_br;
mod zh_hans;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Language {
    #[default]
    English,
    Spanish,
    Portuguese,
    French,
    German,
    Italian,
    Japanese,
    Chinese,
    Korean,
}

impl Language {
    pub const ALL: [Language; 9] = [
        Language::English,
        Language::Spanish,
        Language::Portuguese,
        Language::French,
        Language::German,
        Language::Italian,
        Language::Japanese,
        Language::Chinese,
        Language::Korean,
    ];

    pub fn code(self) -> &'static str {
        match self {
            Language::English => "en",
            Language::Spanish => "es",
            Language::Portuguese => "pt-BR",
            Language::French => "fr",
            Language::German => "de",
            Language::Italian => "it",
            Language::Japanese => "ja",
            Language::Chinese => "zh-Hans",
            Language::Korean => "ko",
        }
    }

    pub fn native_name(self) -> &'static str {
        match self {
            Language::English => "English",
            Language::Spanish => "Español",
            Language::Portuguese => "Português (Brasil)",
            Language::French => "Français",
            Language::German => "Deutsch",
            Language::Italian => "Italiano",
            Language::Japanese => "日本語",
            Language::Chinese => "简体中文",
            Language::Korean => "한국어",
        }
    }

    pub fn setting_codes() -> Vec<&'static str> {
        std::iter::once("system").chain(Language::ALL.into_iter().map(Language::code)).collect()
    }

    pub fn from_code(code: &str) -> Option<Language> {
        Language::ALL.into_iter().find(|language| language.code() == code)
    }

    pub fn from_locale(locale: &str) -> Language {
        let locale = locale.split(['.', '@']).next().unwrap_or_default().replace('_', "-").to_ascii_lowercase();
        let mut parts = locale.split('-');
        match parts.next().unwrap_or_default() {
            "es" => Language::Spanish,
            "pt" => Language::Portuguese,
            "fr" => Language::French,
            "de" => Language::German,
            "it" => Language::Italian,
            "ja" => Language::Japanese,
            "ko" => Language::Korean,
            "zh" if !parts.any(|part| ["hant", "tw", "hk", "mo"].contains(&part)) => Language::Chinese,
            _ => Language::English,
        }
    }

    fn entries(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Language::English => &[],
            Language::Spanish => es::ENTRIES,
            Language::Portuguese => pt_br::ENTRIES,
            Language::French => fr::ENTRIES,
            Language::German => de::ENTRIES,
            Language::Italian => it::ENTRIES,
            Language::Japanese => ja::ENTRIES,
            Language::Chinese => zh_hans::ENTRIES,
            Language::Korean => ko::ENTRIES,
        }
    }

    fn table(self) -> &'static HashMap<&'static str, &'static str> {
        static TABLES: [OnceLock<HashMap<&str, &str>>; Language::ALL.len()] = [const { OnceLock::new() }; Language::ALL.len()];
        TABLES[self as usize].get_or_init(|| self.entries().iter().copied().collect())
    }

    #[cfg(test)]
    pub fn knows(english: &str) -> bool {
        Language::Spanish.table().contains_key(english)
    }

    pub fn tr(self, english: &'static str) -> &'static str {
        self.table().get(english).copied().unwrap_or_else(|| english.split_once('|').map_or(english, |(_, text)| text))
    }

    pub fn tr_with(self, english: &'static str, values: &[(&str, &dyn Display)]) -> String {
        let template = self.tr(english);
        let mut text = String::with_capacity(template.len());
        let mut rest = template;
        while let Some(start) = rest.find('{') {
            text.push_str(&rest[..start]);
            let after = &rest[start + 1..];
            let value =
                after.find('}').and_then(|end| values.iter().find(|(name, _)| *name == &after[..end]).map(|(_, value)| (end, value)));
            match value {
                Some((end, value)) => {
                    text.push_str(&value.to_string());
                    rest = &after[end + 1..];
                }
                None => {
                    text.push('{');
                    rest = after;
                }
            }
        }
        text.push_str(rest);
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::path::Path;

    fn placeholders(text: &str) -> BTreeSet<&str> {
        text.split('{')
            .skip(1)
            .filter_map(|piece| piece.split_once('}').map(|(name, _)| name))
            .filter(|name| name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
            .collect()
    }

    fn literal_after(source: &str) -> Option<String> {
        let mut chars = source.chars();
        let mut text = String::new();
        loop {
            match chars.next()? {
                '"' => return Some(text),
                '\\' => match chars.next()? {
                    'n' => text.push('\n'),
                    't' => text.push('\t'),
                    '\\' => text.push('\\'),
                    '"' => text.push('"'),
                    '\'' => text.push('\''),
                    '0' => text.push('\0'),
                    'u' => {
                        let rest: String = chars.by_ref().take_while(|c| *c != '}').collect();
                        text.push(char::from_u32(u32::from_str_radix(rest.trim_start_matches('{'), 16).ok()?)?);
                    }
                    other => text.push(other),
                },
                other => text.push(other),
            }
        }
    }

    fn keys_in(directory: &Path, keys: &mut BTreeSet<String>) {
        for entry in std::fs::read_dir(directory).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                keys_in(&path, keys);
            } else if path.extension().is_some_and(|extension| extension == "rs")
                && !path.starts_with(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/i18n"))
            {
                let source = std::fs::read_to_string(&path).unwrap();
                for needle in ["tr(\"", "tr_with(\"", "tr(language, \""] {
                    for (index, _) in source.match_indices(needle) {
                        let joined = source[..index].chars().next_back().is_some_and(|c| c.is_alphanumeric() || c == '_');
                        if let Some(key) = literal_after(&source[index + needle.len()..]).filter(|_| !joined) {
                            keys.insert(key);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn every_language_translates_the_same_strings() {
        let reference: BTreeSet<&str> = Language::Spanish.entries().iter().map(|(english, _)| *english).collect();
        for language in Language::ALL.into_iter().skip(1) {
            let keys: Vec<&str> = language.entries().iter().map(|(english, _)| *english).collect();
            let unique: BTreeSet<&str> = keys.iter().copied().collect();
            assert_eq!(keys.len(), unique.len(), "{} repeats a string", language.code());
            let missing: Vec<_> = reference.difference(&unique).collect();
            let extra: Vec<_> = unique.difference(&reference).collect();
            assert!(missing.is_empty() && extra.is_empty(), "{} is missing {missing:?} and has extra {extra:?}", language.code());
        }
    }

    #[test]
    fn translations_keep_their_placeholders_and_are_not_empty() {
        for language in Language::ALL.into_iter().skip(1) {
            for (english, translated) in language.entries() {
                assert!(!translated.trim().is_empty(), "{} leaves {english:?} empty", language.code());
                assert_eq!(placeholders(english), placeholders(translated), "{} changes the placeholders of {english:?}", language.code());
            }
        }
    }

    #[test]
    fn every_string_the_code_asks_for_is_translated() {
        let mut keys = BTreeSet::new();
        keys_in(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut keys);
        assert!(keys.len() > 100);
        let known: BTreeSet<&str> = Language::Spanish.entries().iter().map(|(english, _)| *english).collect();
        let missing: Vec<_> = keys.iter().filter(|key| !known.contains(key.as_str())).collect();
        assert!(missing.is_empty(), "untranslated strings: {missing:?}");
    }

    #[test]
    fn locales_pick_the_closest_language() {
        assert_eq!(Language::from_locale("es-CR"), Language::Spanish);
        assert_eq!(Language::from_locale("pt_PT.UTF-8"), Language::Portuguese);
        assert_eq!(Language::from_locale("zh-Hans-CN"), Language::Chinese);
        assert_eq!(Language::from_locale("zh_CN.UTF-8"), Language::Chinese);
        assert_eq!(Language::from_locale("zh-Hant-TW"), Language::English);
        assert_eq!(Language::from_locale("zh-TW"), Language::English);
        assert_eq!(Language::from_locale("ja-JP"), Language::Japanese);
        assert_eq!(Language::from_locale("de_DE@euro"), Language::German);
        assert_eq!(Language::from_locale("nl-NL"), Language::English);
        assert_eq!(Language::from_locale(""), Language::English);
    }

    #[test]
    fn codes_round_trip() {
        for language in Language::ALL {
            assert_eq!(Language::from_code(language.code()), Some(language));
        }
        assert_eq!(Language::from_code("pt"), None);
    }

    #[test]
    fn values_fill_named_placeholders() {
        assert_eq!(
            Language::English.tr_with("{key} must be one of: {list}.", &[("key", &"theme"), ("list", &"a, b")]),
            "theme must be one of: a, b."
        );
        assert_eq!(Language::English.tr_with("{missing} stays", &[]), "{missing} stays");
        assert_eq!(Language::English.tr_with("{a}{a}", &[("a", &"{a}")]), "{a}{a}");
    }
}
