use crate::i18n::Language;

pub struct Risk {
    pub reasons: Vec<String>,
    pub preview: Vec<String>,
}

fn lines(text: &str) -> Vec<String> {
    let normalized = text.replace("\r\n", "\n");
    let mut lines: Vec<String> =
        normalized.split(['\n', '\r', '\u{b}', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}']).map(str::to_string).collect();
    while lines.len() > 1 && lines.last().is_some_and(|line| line.is_empty()) {
        lines.pop();
    }
    lines
}

fn hidden(character: char) -> bool {
    let code = character as u32;
    character.is_control() || (0x202a..=0x202e).contains(&code) || (0x2066..=0x2069).contains(&code)
}

fn visible(line: &str) -> String {
    line.chars().map(|character| if hidden(character) && character != '\t' { '·' } else { character }).collect()
}

fn has_word(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(index, _)| {
        let before = text[..index].chars().next_back();
        let after = text[index + word.len()..].chars().next();
        before.is_none_or(|character| character.is_whitespace() || ";&|".contains(character)) && after.is_none_or(char::is_whitespace)
    })
}

fn has_forced_removal(text: &str) -> bool {
    text.match_indices("rm").any(|(index, _)| {
        let before = text[..index].chars().next_back();
        if before.is_some_and(|character| character.is_alphanumeric() || character == '_') {
            return false;
        }
        let rest = &text[index + 2..];
        let trimmed = rest.trim_start();
        if trimmed.len() == rest.len() {
            return false;
        }
        let Some(flags) = trimmed.strip_prefix('-') else { return false };
        flags.chars().take_while(char::is_ascii_alphabetic).any(|flag| flag == 'r' || flag == 'f')
    })
}

// With bracketed paste the program gets the text as a block, so line breaks run nothing.
pub fn assess(text: &str, bracketed: bool, language: Language) -> Option<Risk> {
    let lines = lines(text);
    let mut reasons = Vec::new();
    if lines.len() > 1 && !bracketed {
        reasons.push(language.tr_with("It has {count} lines; each line break can run a command.", &[("count", &lines.len())]));
    }
    let joined = lines.join("\n");
    if joined.chars().any(|character| hidden(character) && character != '\n' && character != '\t') {
        reasons.push(language.tr("It contains control characters.").to_string());
    }
    if has_word(&joined, "sudo") {
        reasons.push(language.tr("It contains sudo.").to_string());
    }
    if has_forced_removal(&joined) {
        reasons.push(language.tr("It contains a deletion with rm.").to_string());
    }
    if reasons.is_empty() {
        return None;
    }
    let mut budget = 500usize;
    let mut preview = Vec::new();
    for line in lines.iter().take(8) {
        if budget == 0 {
            break;
        }
        let shown: String = visible(line).chars().take(budget).collect();
        budget = budget.saturating_sub(shown.chars().count() + 1);
        preview.push(shown);
    }
    if lines.len() > 8 || budget == 0 {
        preview.push("…".to_string());
    }
    Some(Risk { reasons, preview })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_single_lines_are_safe() {
        assert!(assess("ls -la\n", false, Language::English).is_none());
        assert!(assess("echo sudoku; rmdir x; echo farm -rf", false, Language::English).is_none());
    }

    #[test]
    fn bracketed_paste_allows_several_lines_but_not_the_other_risks() {
        assert!(assess("first\nsecond\r\nthird", true, Language::English).is_none());
        for text in ["make\nsudo make install", "cd x\nrm -rf build", "ls\x1b[201~\nid"] {
            let risk = assess(text, true, Language::English).unwrap();
            assert_eq!(risk.reasons.len(), 1, "{:?}", risk.reasons);
            assert!(!risk.reasons[0].contains("lines"));
        }
    }

    #[test]
    fn several_lines_sudo_rm_and_controls_are_reported() {
        let risk = assess("sudo apt update\r\nrm -rf /tmp/x\n\n", false, Language::English).unwrap();
        assert_eq!(risk.reasons.len(), 3);
        assert!(risk.reasons[0].contains("2 lines"));
        assert_eq!(risk.preview, vec!["sudo apt update", "rm -rf /tmp/x"]);
        let risk = assess("echo hi\x1b[31m", false, Language::Spanish).unwrap();
        assert_eq!(risk.reasons, vec!["Contiene caracteres de control."]);
        assert_eq!(risk.preview, vec!["echo hi·[31m"]);
        assert!(assess("x && sudo -i", false, Language::English).is_some());
        assert!(assess("rm -Rf build", false, Language::English).is_some());
        for text in ["ls\x7f\x7frm", "echo \u{9b}31m", "echo \u{202e}txt.exe"] {
            assert_eq!(assess(text, false, Language::English).unwrap().reasons, vec!["It contains control characters."]);
        }
    }

    #[test]
    fn long_pastes_are_cut() {
        let text: String = (0..20).map(|index| format!("line {index}\n")).collect();
        let risk = assess(&text, false, Language::English).unwrap();
        assert_eq!(risk.preview.len(), 9);
        assert_eq!(risk.preview.last().unwrap(), "…");
    }
}
