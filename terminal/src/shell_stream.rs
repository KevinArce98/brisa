use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use base64::Engine;

use crate::i18n::Language;
use crate::images::{self, Geometry, Images, Inline};
use crate::kitty_graphics;
use crate::program_status;
use crate::shell::LineEditor;

pub const BLOCK_URI: &str = "brisa:block/";
const COMMAND_URI: &str = "brisa:command/";
const COMMAND_OSC: &[u8] = b"7773;";
const PREFIXES: [&[u8]; 11] = [
    b"133;",
    b"7770;",
    kitty_graphics::PLACEMENT_OSC,
    kitty_graphics::DELETE_OSC,
    COMMAND_OSC,
    b"1337;",
    b"7;",
    b"8;",
    b"9;",
    b"777;",
    program_status::OSC.as_bytes(),
];
const SMALL_LIMIT: usize = 512 * 1024;
const IMAGE_LIMIT: usize = 64 * 1024 * 1024;
const INTERRUPTED: [i32; 4] = [130, 146, 147, 148];
const RESET_KEYBOARD_MODES: &[u8] = b"\x1b[<99u\x1b[>4m";
const KEYBOARD_STACK_LIMIT: usize = 64;
const CSI_LIMIT: usize = 32;
const UNREADABLE_IMAGE: &str = "Image not shown: damaged, too large or in an unsupported format";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub action: String,
    pub directory: String,
    pub command: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShellEvent {
    AtPrompt,
    CommandText { block: u64, text: String },
    CommandStarted { block: u64 },
    CommandFinished { block: u64, status: i32, seconds: Option<u64> },
    Request(Request),
    Menu { token: String, items: Vec<String> },
    Region(bool),
    Editor { editor: LineEditor, draw_suggestions: bool, history_file: Option<PathBuf> },
    Directory(PathBuf),
    Notify { title: Option<String>, body: String },
    Progress(Option<Progress>),
    Status(program_status::Change),
    Reply(Vec<u8>),
    ImagesChanged,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    pub error: bool,
    pub paused: bool,
    pub percent: Option<u8>,
}

fn progress_report(message: &str) -> Option<Option<Progress>> {
    let mut parts = message.split(';');
    if parts.next()? != "4" {
        return None;
    }
    let state: u8 = parts.next()?.parse().ok()?;
    let percent: Option<u8> = parts.next().and_then(|value| value.parse::<i64>().ok()).map(|value| value.clamp(0, 100) as u8);
    if !(1..=4).contains(&state) {
        return Some(None);
    }
    let percent = if state == 3 { None } else { percent };
    Some(Some(Progress { error: state == 2, paused: state == 4, percent }))
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && index + 2 < bytes.len()
            && let Some(value) = text.get(index + 1..index + 3).and_then(|hex| u8::from_str_radix(hex, 16).ok())
        {
            decoded.push(value);
            index += 3;
            continue;
        }
        decoded.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

#[cfg(unix)]
pub(crate) fn machine_name() -> Option<String> {
    let mut buffer = [0u8; 256];
    let result = unsafe { libc::gethostname(buffer.as_mut_ptr().cast(), buffer.len()) };
    if result != 0 {
        return None;
    }
    let end = buffer.iter().position(|byte| *byte == 0).unwrap_or(buffer.len());
    String::from_utf8(buffer[..end].to_vec()).ok()
}

#[cfg(windows)]
pub(crate) fn machine_name() -> Option<String> {
    std::env::var("COMPUTERNAME").ok()
}

fn base_name(host: &str) -> String {
    let lower = host.trim_end_matches('.').to_ascii_lowercase();
    lower.strip_suffix(".local").unwrap_or(&lower).to_string()
}

pub(crate) fn local_host(host: &str) -> bool {
    static NAME: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    let host = base_name(host);
    host.is_empty() || host == "localhost" || NAME.get_or_init(machine_name).as_deref().map(base_name).is_some_and(|name| name == host)
}

fn directory_from_url(url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix("file://")?;
    let slash = rest.find('/')?;
    if !local_host(&rest[..slash]) {
        return None;
    }
    let path = &rest[slash..];
    let decoded = percent_decode(path);
    if cfg!(windows) {
        let trimmed = decoded.strip_prefix('/').unwrap_or(&decoded);
        if trimmed.starts_with(['/', '\\']) {
            return None;
        }
        return Some(PathBuf::from(trimmed.replace('/', "\\")));
    }
    Some(PathBuf::from(decoded))
}

pub fn is_failure(status: i32) -> bool {
    status != 0 && !INTERRUPTED.contains(&status)
}

fn ignored_in_osc(byte: u8) -> bool {
    matches!(byte, 0x00..=0x06 | 0x08..=0x17 | 0x19 | 0x1c..=0x1f)
}

fn is_internal_link(link: &[u8]) -> bool {
    let uri = link.splitn(2, |&byte| byte == b';').nth(1).unwrap_or_default();
    let uri = uri.trim_ascii_start();
    uri.len() >= 6 && uri[..6].eq_ignore_ascii_case(b"brisa:")
}

pub fn parse_block_uri(uri: &str) -> Option<u64> {
    uri.strip_prefix(BLOCK_URI)?.parse().ok()
}

pub fn parse_command_uri(uri: &str) -> Option<u64> {
    uri.strip_prefix(COMMAND_URI)?.parse().ok()
}

pub(crate) fn visible_text(text: &str, limit: usize) -> String {
    text.chars().filter(|character| !is_hidden(*character)).take(limit).collect()
}

pub fn is_hidden(character: char) -> bool {
    let value = character as u32;
    value < 0x20
        || value == 0x7f
        || value == 0x061c
        || value == 0xfeff
        || (0x80..=0x9f).contains(&value)
        || (0x200b..=0x200f).contains(&value)
        || (0x2028..=0x202e).contains(&value)
        || (0x2060..=0x2069).contains(&value)
}

fn base64_text(text: &str) -> Option<String> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(text.trim()).ok()?;
    String::from_utf8(bytes).ok()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Ground,
    Escape,
    CsiStart,
    Csi,
    Osc,
    OscEscape,
    Apc,
    ApcEscape,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct KeyboardDepth {
    active: usize,
    inactive: usize,
    alternate: bool,
}

impl KeyboardDepth {
    fn push(&mut self) -> bool {
        if self.active >= KEYBOARD_STACK_LIMIT {
            return false;
        }
        self.active += 1;
        true
    }

    fn pop(&mut self, count: usize) {
        self.active = self.active.saturating_sub(count);
    }

    fn use_screen(&mut self, alternate: bool) {
        if alternate != self.alternate {
            std::mem::swap(&mut self.active, &mut self.inactive);
            self.alternate = alternate;
        }
    }
}

fn pop_count(params: &[u8]) -> usize {
    let first = params.split(|&byte| byte == b';' || byte == b':').next().unwrap_or_default();
    let count = first
        .iter()
        .try_fold(0usize, |total, byte| byte.is_ascii_digit().then(|| total.saturating_mul(10).saturating_add((byte - b'0') as usize)));
    match count {
        Some(0) | None => 1,
        Some(count) => count,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Decision {
    Pending,
    Ours,
    Theirs,
}

pub struct ShellFilter {
    state: State,
    decision: Decision,
    body: Vec<u8>,
    csi: Vec<u8>,
    keyboard: KeyboardDepth,
    reports_status: bool,
    overflow: bool,
    block: u64,
    prompt_open: bool,
    integrated_block: Option<u64>,
    token: String,
    geometry: Arc<Mutex<Geometry>>,
    images: Arc<Mutex<Images>>,
    apc: Option<Vec<u8>>,
    unreadable_image: &'static str,
    events: Vec<ShellEvent>,
}

impl ShellFilter {
    pub fn new(token: String, geometry: Arc<Mutex<Geometry>>, images: Arc<Mutex<Images>>) -> Self {
        Self {
            state: State::Ground,
            decision: Decision::Pending,
            body: Vec::new(),
            csi: Vec::new(),
            keyboard: KeyboardDepth::default(),
            reports_status: false,
            overflow: false,
            block: 0,
            prompt_open: false,
            integrated_block: None,
            token,
            geometry,
            images,
            apc: None,
            unreadable_image: Language::English.tr(UNREADABLE_IMAGE),
            events: Vec::new(),
        }
    }

    pub fn set_language(&mut self, language: Language) {
        self.unreadable_image = language.tr(UNREADABLE_IMAGE);
    }

    pub fn resume_after(&mut self, block: u64) {
        self.block = block;
    }

    pub fn take_events(&mut self) -> Vec<ShellEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn feed(&mut self, input: &[u8], output: &mut Vec<u8>) {
        let mut index = 0;
        while index < input.len() {
            match self.state {
                State::Ground => {
                    let rest = &input[index..];
                    match rest.iter().position(|&byte| byte == 0x1b) {
                        Some(escape) => {
                            output.extend_from_slice(&rest[..escape]);
                            index += escape + 1;
                            self.state = State::Escape;
                        }
                        None => {
                            output.extend_from_slice(rest);
                            index = input.len();
                        }
                    }
                }
                State::Escape => {
                    let byte = input[index];
                    index += 1;
                    match byte {
                        b']' => self.begin_osc(),
                        b'[' => self.state = State::CsiStart,
                        b'_' => {
                            self.apc = Some(Vec::new());
                            self.overflow = false;
                            self.state = State::Apc;
                        }
                        0x1b => output.push(0x1b),
                        _ => {
                            if byte == b'c' {
                                self.keyboard = KeyboardDepth::default();
                                self.images.lock().expect("images").reset();
                                if std::mem::take(&mut self.reports_status) {
                                    self.events.push(ShellEvent::Status(program_status::Change::Reset));
                                }
                            }
                            output.extend_from_slice(&[0x1b, byte]);
                            self.state = State::Ground;
                        }
                    }
                }
                State::CsiStart => {
                    let byte = input[index];
                    if matches!(byte, b'>' | b'<' | b'?') {
                        index += 1;
                        self.csi.clear();
                        self.csi.push(byte);
                        self.state = State::Csi;
                    } else {
                        output.extend_from_slice(b"\x1b[");
                        self.state = State::Ground;
                    }
                }
                State::Csi => {
                    let byte = input[index];
                    match byte {
                        0x30..=0x3f if self.csi.len() < CSI_LIMIT => {
                            index += 1;
                            self.csi.push(byte);
                        }
                        0x40..=0x7e => {
                            index += 1;
                            self.finish_csi(byte, output);
                        }
                        _ => {
                            output.extend_from_slice(b"\x1b[");
                            output.append(&mut self.csi);
                            self.state = State::Ground;
                        }
                    }
                }
                State::Osc => {
                    let byte = input[index];
                    index += 1;
                    match byte {
                        0x07 => self.finish_osc(b"\x07", output),
                        0x1b => self.state = State::OscEscape,
                        _ => self.push_osc(byte, output),
                    }
                }
                State::Apc => {
                    let rest = &input[index..];
                    let end = rest.iter().position(|&byte| byte == 0x1b).unwrap_or(rest.len());
                    self.push_apc(&rest[..end], output);
                    index += end;
                    if end < rest.len() {
                        index += 1;
                        self.state = State::ApcEscape;
                    }
                }
                State::ApcEscape => {
                    if input[index] == b'\\' {
                        index += 1;
                        self.finish_apc(output);
                    } else {
                        self.apc = None;
                        self.state = State::Escape;
                    }
                }
                State::OscEscape => {
                    let byte = input[index];
                    if byte == b'\\' {
                        index += 1;
                        self.finish_osc(b"\x1b\\", output);
                    } else {
                        self.abandon_osc(output);
                        self.state = State::Escape;
                    }
                }
            }
        }
    }

    fn finish_csi(&mut self, final_byte: u8, output: &mut Vec<u8>) {
        self.state = State::Ground;
        let (marker, params) = (self.csi[0], &self.csi[1..]);
        let forward = match (marker, final_byte) {
            (b'>', b'u') => self.keyboard.push(),
            (b'<', b'u') => {
                self.keyboard.pop(pop_count(params));
                true
            }
            (b'?', b'h' | b'l') => {
                if params.split(|&byte| byte == b';').any(|mode| mode == b"1049") {
                    self.keyboard.use_screen(final_byte == b'h');
                    self.images.lock().expect("images").use_screen(final_byte == b'h');
                }
                true
            }
            _ => true,
        };
        if forward {
            output.extend_from_slice(b"\x1b[");
            output.append(&mut self.csi);
            output.push(final_byte);
        } else {
            self.csi.clear();
        }
    }

    fn push_apc(&mut self, bytes: &[u8], output: &mut Vec<u8>) {
        if bytes.is_empty() {
            return;
        }
        match &mut self.apc {
            Some(body) if body.is_empty() && !self.overflow && bytes[0] != b'G' => {
                self.apc = None;
                output.extend_from_slice(b"\x1b_");
                output.extend_from_slice(bytes);
            }
            Some(body) => {
                if body.len() + bytes.len() > IMAGE_LIMIT {
                    self.overflow = true;
                    body.clear();
                } else if !self.overflow {
                    body.extend_from_slice(bytes);
                }
            }
            None => output.extend_from_slice(bytes),
        }
    }

    fn finish_apc(&mut self, output: &mut Vec<u8>) {
        self.state = State::Ground;
        let Some(body) = self.apc.take() else {
            output.extend_from_slice(b"\x1b\\");
            return;
        };
        if std::mem::take(&mut self.overflow) || body.is_empty() {
            return;
        }
        let geometry = *self.geometry.lock().expect("geometry");
        let mut images = self.images.lock().expect("images");
        if let Some(reply) = images.kitty_command(&body, &geometry, output) {
            self.events.push(ShellEvent::Reply(reply));
        }
        if images.take_kitty_changes() && !self.events.contains(&ShellEvent::ImagesChanged) {
            self.events.push(ShellEvent::ImagesChanged);
        }
    }

    fn begin_osc(&mut self) {
        self.state = State::Osc;
        self.decision = Decision::Pending;
        self.body.clear();
        self.overflow = false;
    }

    fn push_osc(&mut self, byte: u8, output: &mut Vec<u8>) {
        match self.decision {
            Decision::Theirs => output.push(byte),
            Decision::Ours => {
                if self.overflow {
                    return;
                }
                let limit = if self.body.starts_with(b"1337;") { IMAGE_LIMIT } else { SMALL_LIMIT };
                if self.body.len() >= limit {
                    self.overflow = true;
                    self.body.clear();
                } else {
                    self.body.push(byte);
                }
            }
            Decision::Pending if ignored_in_osc(byte) => {}
            Decision::Pending => {
                self.body.push(byte);
                self.decide(output);
            }
        }
    }

    fn decide(&mut self, output: &mut Vec<u8>) {
        if PREFIXES.iter().any(|prefix| self.body.starts_with(prefix)) {
            self.decision = Decision::Ours;
        } else if !PREFIXES.iter().any(|prefix| prefix.starts_with(&self.body)) {
            self.decision = Decision::Theirs;
            output.extend_from_slice(b"\x1b]");
            output.append(&mut self.body);
        }
    }

    fn abandon_osc(&mut self, output: &mut Vec<u8>) {
        match self.decision {
            Decision::Theirs => {}
            Decision::Pending => {
                output.extend_from_slice(b"\x1b]");
                output.append(&mut self.body);
            }
            Decision::Ours => self.body.clear(),
        }
    }

    fn finish_osc(&mut self, terminator: &[u8], output: &mut Vec<u8>) {
        self.state = State::Ground;
        match self.decision {
            Decision::Theirs => output.extend_from_slice(terminator),
            Decision::Pending => {
                output.extend_from_slice(b"\x1b]");
                output.append(&mut self.body);
                output.extend_from_slice(terminator);
            }
            Decision::Ours => {
                let body = std::mem::take(&mut self.body);
                if !self.overflow {
                    self.handle(&body, terminator, output);
                }
            }
        }
    }

    fn handle(&mut self, body: &[u8], terminator: &[u8], output: &mut Vec<u8>) {
        if body.starts_with(b"8;") {
            let visible: Vec<u8> = body.iter().copied().filter(|&byte| !ignored_in_osc(byte)).collect();
            if !is_internal_link(&visible[2..]) {
                output.extend_from_slice(b"\x1b]");
                output.extend_from_slice(&visible);
                output.extend_from_slice(terminator);
            }
            return;
        }
        if let Some(image) = body.strip_prefix(b"1337;") {
            let geometry = *self.geometry.lock().expect("geometry");
            let mut shared = self.images.lock().expect("images");
            match images::handle_osc(image, &geometry, &mut shared.store) {
                Some(Inline::Shown(bytes)) => output.extend_from_slice(&bytes),
                Some(Inline::Unreadable) => output.extend_from_slice(format!("[{}]", self.unreadable_image).as_bytes()),
                None => {}
            }
            return;
        }
        let Ok(text) = std::str::from_utf8(body) else { return };
        if let Some(marker) = text.strip_prefix("133;") {
            self.semantic_prompt(marker, output);
        } else if let Some(message) = text.strip_prefix("7770;") {
            self.shell_integration(message);
        } else if let Some(url) = text.strip_prefix("7;") {
            if let Some(directory) = directory_from_url(url) {
                self.events.push(ShellEvent::Directory(directory));
            }
        } else if let Some(message) = text.strip_prefix("9;") {
            let numbered = message.split_once(';').is_some_and(|(code, _)| code.chars().all(|c| c.is_ascii_digit()));
            if let Some(progress) = progress_report(message) {
                self.events.push(ShellEvent::Progress(progress));
            } else if !numbered && !message.is_empty() {
                self.events.push(ShellEvent::Notify { title: None, body: visible_text(message, 400) });
            }
        } else if let Some(report) = text.strip_prefix(program_status::OSC) {
            if program_status::is_query(report) {
                self.events.push(ShellEvent::Reply(program_status::SUPPORTED.to_vec()));
            } else if let Some(change) = program_status::parse(report) {
                self.reports_status = true;
                self.events.push(ShellEvent::Status(change));
            }
        } else if let Some(message) = text.strip_prefix("777;notify;") {
            let (title, body) = message.split_once(';').unwrap_or((message, ""));
            self.events.push(ShellEvent::Notify {
                title: Some(visible_text(title, 120)).filter(|title| !title.is_empty()),
                body: visible_text(body, 400),
            });
        }
    }

    fn semantic_prompt(&mut self, marker: &str, output: &mut Vec<u8>) {
        let mut fields = marker.split(';');
        match fields.next() {
            Some("A") => {
                if !self.prompt_open {
                    self.block += 1;
                    self.prompt_open = true;
                    if self.reports_status {
                        self.events.push(ShellEvent::Status(program_status::Change::PromptStarted));
                    }
                }
                self.open_block_link(output);
            }
            Some("P") if self.prompt_open => self.open_block_link(output),
            Some("B") => output.extend_from_slice(b"\x1b]8;;\x07"),
            Some("C") => {
                self.prompt_open = false;
                let block = self.block;
                output.extend_from_slice(b"\x1b]8;;\x07");
                output.extend_from_slice(format!("\x1b]7773;{BLOCK_URI}{block};{COMMAND_URI}{block}\x07").as_bytes());
                self.events.push(ShellEvent::CommandStarted { block });
            }
            Some("D") => {
                self.prompt_open = false;
                output.extend_from_slice(b"\x1b]8;;\x07");
                output.extend_from_slice(RESET_KEYBOARD_MODES);
                self.keyboard.pop(usize::MAX);
                if self.integrated_block == Some(self.block) {
                    return;
                }
                if let Some(status) = fields.next().and_then(|status| status.parse().ok()) {
                    self.events.push(ShellEvent::CommandFinished { block: self.block, status, seconds: None });
                }
            }
            _ => {}
        }
    }

    fn open_block_link(&self, output: &mut Vec<u8>) {
        let block = self.block;
        output.extend_from_slice(format!("\x1b]8;id=brisa-block-{block};{BLOCK_URI}{block}\x07").as_bytes());
    }

    fn shell_integration(&mut self, message: &str) {
        let (kind, rest) = message.split_once(';').unwrap_or((message, ""));
        match kind {
            "prompt" => {
                if self.authentic(rest) {
                    self.integrated_block = Some(self.block);
                    self.events.push(ShellEvent::AtPrompt);
                }
            }
            "region" => self.events.push(ShellEvent::Region(rest == "1")),
            "editor" => {
                let mut fields = rest.split(';');
                if !self.authentic(fields.next().unwrap_or_default()) {
                    return;
                }
                let editor = match fields.next() {
                    Some("powershell") => LineEditor::PowerShell,
                    Some("bash") => LineEditor::Bash,
                    _ => return,
                };
                let draw_suggestions = fields.next() == Some("suggest");
                let history_file = fields.next().map(crate::menu::decode).filter(|path| !path.is_empty()).map(PathBuf::from);
                self.events.push(ShellEvent::Editor { editor, draw_suggestions, history_file });
            }
            "menu" => {
                let mut fields = rest.split(';');
                let token = fields.next().unwrap_or_default();
                if !token.is_empty() && token.len() <= 8 && token.bytes().all(|b| b.is_ascii_alphanumeric()) {
                    self.events.push(ShellEvent::Menu { token: token.to_string(), items: fields.map(str::to_string).collect() });
                }
            }
            "command" => {
                let Some((token, command)) = rest.split_once(';') else { return };
                if self.authentic(token) && !command.is_empty() && !command.chars().any(is_hidden) {
                    self.events.push(ShellEvent::CommandText { block: self.block, text: command.to_string() });
                }
            }
            "end" => {
                let mut fields = rest.split(';');
                if !self.authentic(fields.next().unwrap_or_default()) {
                    return;
                }
                let block = *self.integrated_block.get_or_insert(self.block);
                let status = fields.next().and_then(|status| status.parse().ok());
                let seconds = fields.next().and_then(|seconds| seconds.parse().ok());
                if let Some(status) = status {
                    self.events.push(ShellEvent::CommandFinished { block, status, seconds });
                }
            }
            "request" => {
                let fields: Vec<&str> = rest.splitn(4, ';').collect();
                if fields.len() != 4 || !self.authentic(fields[0]) {
                    return;
                }
                let (Some(directory), Some(command)) = (base64_text(fields[2]), base64_text(fields[3])) else {
                    return;
                };
                if directory.chars().any(is_hidden) || command.chars().any(is_hidden) {
                    return;
                }
                self.events.push(ShellEvent::Request(Request { action: visible_text(fields[1], 32), directory, command }));
            }
            _ => {}
        }
    }

    fn authentic(&self, token: &str) -> bool {
        !self.token.is_empty()
            && token.len() == self.token.len()
            && token.bytes().zip(self.token.bytes()).fold(0, |difference, (a, b)| difference | (a ^ b)) == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filter(token: &str) -> ShellFilter {
        let geometry = Geometry { columns: 80, lines: 24, cell_width: 10.0, cell_height: 20.0, scale: 1.0 };
        ShellFilter::new(token.to_string(), Arc::new(Mutex::new(geometry)), Arc::new(Mutex::new(Images::default())))
    }

    fn run(filter: &mut ShellFilter, chunks: &[&[u8]]) -> Vec<u8> {
        let mut output = Vec::new();
        for chunk in chunks {
            filter.feed(chunk, &mut output);
        }
        output
    }

    #[test]
    fn kitty_graphics_are_answered_and_placed_through_the_core() {
        let mut filter = filter("t");
        let output = run(&mut filter, &[b"a\x1b_Ga=q,i=31,s=1,v=1,f=24;AAAA\x1b\\b\x1b_Ga=T,f=24,s=1,v=1,i=2", b";AAAA\x1b", b"\\c"]);
        assert_eq!(output, b"ab\x1b]7771;1;1;0;brisa:image/1/\x07c");
        assert_eq!(
            filter.take_events(),
            vec![
                ShellEvent::Reply(b"\x1b_Gi=31;OK\x1b\\".to_vec()),
                ShellEvent::Reply(b"\x1b_Gi=2;OK\x1b\\".to_vec()),
                ShellEvent::ImagesChanged
            ]
        );
    }

    #[test]
    fn other_application_commands_pass_through_and_forged_image_marks_are_dropped() {
        let mut filter = filter("t");
        assert_eq!(run(&mut filter, &[b"x\x1b_", b"Xyz\x1b", b"\\y"]), b"x\x1b_Xyz\x1b\\y");
        assert_eq!(run(&mut filter, &[b"\x1b]7771;1;1;0;brisa:image/1/\x07z"]), b"z");
        assert_eq!(run(&mut filter, &[b"\x1b]7772;1;c;0;0;brisa:image/1/\x07z"]), b"z");
        assert_eq!(run(&mut filter, &[b"\x1b_Ga=T\x1b[31mq"]), b"\x1b[31mq");
        assert!(filter.take_events().is_empty());
    }

    #[test]
    fn plain_output_and_other_escapes_pass_through() {
        let mut filter = filter("t");
        let input: &[u8] = b"hi \x1b[31mred\x1b[0m \x1b]0;title\x07 \x1b]8;;https://x\x1b\\link\x1b]8;;\x1b\\";
        assert_eq!(run(&mut filter, &[input]), input);
        assert!(filter.take_events().is_empty());
    }

    #[test]
    fn the_keyboard_protocol_is_reset_when_a_command_ends() {
        let mut filter = filter("t");
        let output = run(&mut filter, &[b"\x1b[>5uout\x1b]133;D;0\x07"]);
        assert_eq!(output, b"\x1b[>5uout\x1b]8;;\x07\x1b[<99u\x1b[>4m");
        let output = run(&mut filter, &[&b"\x1b[>1u".repeat(KEYBOARD_STACK_LIMIT)]);
        assert_eq!(output, b"\x1b[>1u".repeat(KEYBOARD_STACK_LIMIT));
    }

    #[test]
    fn keyboard_protocol_pushes_stop_at_the_limit_until_something_pops() {
        let mut filter = filter("t");
        let output = run(&mut filter, &[&b"\x1b[>1u".repeat(KEYBOARD_STACK_LIMIT + 10)]);
        assert_eq!(output, b"\x1b[>1u".repeat(KEYBOARD_STACK_LIMIT));
        let output = run(&mut filter, &[b"\x1b[<3u", &b"\x1b[>1u".repeat(4)]);
        assert_eq!(output, [b"\x1b[<3u".to_vec(), b"\x1b[>1u".repeat(3)].concat());
        let output = run(&mut filter, &[b"\x1b[<u\x1b[<0u\x1b[>1u\x1b[>1u\x1b[>1u"]);
        assert_eq!(output, b"\x1b[<u\x1b[<0u\x1b[>1u\x1b[>1u");
    }

    #[test]
    fn each_screen_keeps_its_own_keyboard_limit() {
        let mut filter = filter("t");
        run(&mut filter, &[&b"\x1b[>1u".repeat(KEYBOARD_STACK_LIMIT)]);
        let output = run(&mut filter, &[b"\x1b[?1049h\x1b[>1u\x1b[<99u\x1b[?1049l\x1b[>1u"]);
        assert_eq!(output, b"\x1b[?1049h\x1b[>1u\x1b[<99u\x1b[?1049l");
        let output = run(&mut filter, &[b"\x1b[?25;1049h\x1b[>1u"]);
        assert_eq!(output, b"\x1b[?25;1049h\x1b[>1u");
    }

    #[test]
    fn a_full_reset_clears_the_keyboard_limit() {
        let mut filter = filter("t");
        run(&mut filter, &[&b"\x1b[>1u".repeat(KEYBOARD_STACK_LIMIT)]);
        let output = run(&mut filter, &[b"\x1bc\x1b[>1u"]);
        assert_eq!(output, b"\x1bc\x1b[>1u");
    }

    #[test]
    fn other_csi_sequences_pass_through_even_when_split() {
        let mut filter = filter("t");
        let input: &[&[u8]] = &[b"a\x1b", b"[", b"?2", b"5l\x1b[>0q\x1b[1;31mx\x1b[?u\x1b[=5;1u\x1b[> c\x1b[", b"Ab"];
        let output = run(&mut filter, input);
        assert_eq!(output, b"a\x1b[?25l\x1b[>0q\x1b[1;31mx\x1b[?u\x1b[=5;1u\x1b[> c\x1b[Ab");
        let long = [b"\x1b[?".to_vec(), b"1;".repeat(40), b"h".to_vec()].concat();
        assert_eq!(run(&mut filter, &[&long]), long);
    }

    #[test]
    fn prompt_markers_become_block_links() {
        let mut filter = filter("t");
        let output = run(&mut filter, &[b"\x1b]133;A\x07$ \x1b]133;B\x07ls"]);
        assert_eq!(output, b"\x1b]8;id=brisa-block-1;brisa:block/1\x07$ \x1b]8;;\x07ls");
        assert_eq!(parse_block_uri("brisa:block/1"), Some(1));
    }

    #[test]
    fn later_prompt_lines_rejoin_the_current_block() {
        let mut filter = filter("t");
        let link = b"\x1b]8;id=brisa-block-1;brisa:block/1\x07";
        let output =
            run(&mut filter, &[b"\x1b]133;P\x07out\x1b]133;A\x07top\r\n\x1b]133;P\x07> \x1b]133;B\x07ls\r\x1b]133;P\x07> \x1b]133;B\x07"]);
        let expected = [b"out".as_slice(), link, b"top\r\n", link, b"> \x1b]8;;\x07ls\r", link, b"> \x1b]8;;\x07"].concat();
        assert_eq!(output, expected);
        let output = run(&mut filter, &[b"\x1b]133;C\x07\x1b]133;P\x07x"]);
        assert_eq!(output, b"\x1b]8;;\x07\x1b]7773;brisa:block/1;brisa:command/1\x07x");
    }

    #[test]
    fn prompts_without_an_end_marker_close_at_command_start() {
        let mut filter = filter("t");
        let output = run(&mut filter, &[b"\x1b]133;A\x07> ls\r\n\x1b]133;C\x07out"]);
        let expected = "\x1b]8;id=brisa-block-1;brisa:block/1\x07> ls\r\n\x1b]8;;\x07\x1b]7773;brisa:block/1;brisa:command/1\x07out";
        assert_eq!(output, expected.as_bytes());
    }

    #[test]
    fn program_status_is_answered_reported_and_dropped_at_the_next_prompt() {
        use crate::program_status::{Change, State};
        let mut filter = filter("t");
        let status = |filter: &mut ShellFilter| -> Vec<ShellEvent> {
            filter.take_events().into_iter().filter(|event| matches!(event, ShellEvent::Status(_) | ShellEvent::Reply(_))).collect()
        };
        let output = run(&mut filter, &[b"\x1b]133;A\x07\x1b]7501;?\x1b\\\x1b]75", b"01;state=what\x07"]);
        assert_eq!(output, b"\x1b]8;id=brisa-block-1;brisa:block/1\x07");
        assert_eq!(status(&mut filter), [ShellEvent::Reply(b"\x1b]7501;?\x1b\\".to_vec())]);
        assert_eq!(run(&mut filter, &[b"\x1b]133;C\x07\x1b]7501;state=blocked:app=demo\x1b\\"]).last(), Some(&7));
        assert!(matches!(&status(&mut filter)[..], [ShellEvent::Status(Change::Report { record, .. })] if record.state == State::Blocked));
        run(&mut filter, &[b"\x1b]133;D;0\x07\x1b]133;A\x07"]);
        assert_eq!(status(&mut filter), [ShellEvent::Status(Change::PromptStarted)]);
        run(&mut filter, &[b"\x1bc\x1bc"]);
        assert_eq!(status(&mut filter), [ShellEvent::Status(Change::Reset)]);
    }

    #[test]
    fn sequences_split_across_reads_are_reassembled() {
        let mut filter = filter("t");
        let output = run(&mut filter, &[b"a\x1b", b"]1", b"33;A", b"\x1b", b"\\b\x1b]", b"0;x\x07"]);
        assert_eq!(output, b"a\x1b]8;id=brisa-block-1;brisa:block/1\x07b\x1b]0;x\x07");
    }

    #[test]
    fn lifecycle_events_follow_the_current_block() {
        let mut filter = filter("secret");
        run(
            &mut filter,
            &[b"\x1b]133;A\x07\x1b]133;B\x07\x1b]7770;prompt;secret\x07\x1b]7770;command;secret;make test\x07\x1b]133;C\x07out\x1b]133;D;2\x07\x1b]7770;end;secret;2;14\x07"],
        );
        assert_eq!(
            filter.take_events(),
            vec![
                ShellEvent::AtPrompt,
                ShellEvent::CommandText { block: 1, text: "make test".into() },
                ShellEvent::CommandStarted { block: 1 },
                ShellEvent::CommandFinished { block: 1, status: 2, seconds: Some(14) },
            ]
        );
    }

    #[test]
    fn an_unreadable_inline_image_leaves_a_notice_in_its_language() {
        let mut filter = filter("secret");
        let output = run(&mut filter, &[b"a\x1b]1337;File=inline=1:aGVsbG8=\x07b"]);
        assert_eq!(String::from_utf8(output).unwrap(), "a[Image not shown: damaged, too large or in an unsupported format]b");
        filter.set_language(Language::Spanish);
        let output = run(&mut filter, &[b"\x1b]1337;File=inline=1:aGVsbG8=\x07"]);
        assert!(String::from_utf8(output).unwrap().starts_with("[Imagen no mostrada"));
        let output = run(&mut filter, &[b"\x1b]1337;File=name=eA==:aGVsbG8=\x07"]);
        assert!(output.is_empty());
    }

    #[test]
    fn a_second_prompt_marker_cannot_move_the_integrated_command_to_another_block() {
        let mut filter = filter("secret");
        run(
            &mut filter,
            &[b"\x1b]133;A\x07\x1b]7770;prompt;secret\x07\x1b]133;A;click_events=1\x07$ \x1b]7770;command;secret;cat x\x07\x1b]133;C\x07\x1b]133;C\x07"],
        );
        run(&mut filter, &[b"forged\x1b]133;D;7\x07\x1b]133;D;0\x07\x1b]133;D;0\x07\x1b]7770;end;secret;0;1\x07"]);
        assert_eq!(
            filter.take_events(),
            vec![
                ShellEvent::AtPrompt,
                ShellEvent::CommandText { block: 1, text: "cat x".into() },
                ShellEvent::CommandStarted { block: 1 },
                ShellEvent::CommandStarted { block: 1 },
                ShellEvent::CommandFinished { block: 1, status: 0, seconds: Some(1) },
            ]
        );
    }

    #[test]
    fn foreign_shells_finish_commands_with_standard_markers_only() {
        let mut filter = filter("secret");
        run(&mut filter, &[b"\x1b]133;A\x07\x1b]133;C\x07out\x1b]133;D;1\x07"]);
        assert_eq!(
            filter.take_events(),
            vec![ShellEvent::CommandStarted { block: 1 }, ShellEvent::CommandFinished { block: 1, status: 1, seconds: None }]
        );
    }

    #[test]
    fn program_output_cannot_fake_the_prompt_or_a_finished_command() {
        let mut filter = filter("secret");
        run(&mut filter, &[b"\x1b]7770;prompt\x07\x1b]7770;prompt;guess\x07\x1b]7770;end;0;99\x07\x1b]7770;end;guess;0;99\x07"]);
        assert!(filter.take_events().is_empty());
        run(&mut filter, &[b"\x1b]7770;prompt;secret\x07\x1b]133;D;0\x07"]);
        assert_eq!(filter.take_events(), vec![ShellEvent::AtPrompt]);
    }

    #[test]
    fn nested_shells_finish_their_own_blocks_while_the_outer_command_runs() {
        let mut filter = filter("secret");
        run(&mut filter, &[b"\x1b]133;A\x07\x1b]7770;prompt;secret\x07\x1b]133;C\x07"]);
        run(&mut filter, &[b"\x1b]133;A\x07\x1b]133;C\x07remote\x1b]133;D;2\x07"]);
        run(&mut filter, &[b"\x1b]7770;end;secret;0;5\x07"]);
        let events = filter.take_events();
        assert_eq!(
            events,
            vec![
                ShellEvent::AtPrompt,
                ShellEvent::CommandStarted { block: 1 },
                ShellEvent::CommandStarted { block: 2 },
                ShellEvent::CommandFinished { block: 2, status: 2, seconds: None },
                ShellEvent::CommandFinished { block: 1, status: 0, seconds: Some(5) },
            ]
        );
        let mut state = crate::blocks::ShellState::default();
        for (index, event) in events.into_iter().enumerate() {
            state.apply(event);
            assert_eq!(state.running, (1..4).contains(&index), "after event {index}");
        }
        assert!(state.failed(2));
    }

    #[test]
    fn program_output_cannot_create_internal_links() {
        let mut filter = filter("t");
        let output = run(&mut filter, &[b"a\x1b]8;id=x;brisa:block/1\x07b\x1b]8;;BRISA:image/1/0\x1b\\c\x1b]8;; brisa:block/2\x07d"]);
        assert_eq!(output, b"abcd");
        let link: &[u8] = b"\x1b]8;id=1;https://example.com/brisa:x\x07t\x1b]8;;\x07";
        assert_eq!(run(&mut filter, &[link]), link);
        let output = run(&mut filter, &[b"e\x1b]8;;bri\x01sa:restored\x07f\x1b]\x008;;brisa:block/3\x07g"]);
        assert_eq!(output, b"efg");
        assert_eq!(run(&mut filter, &[b"\x1b]8\x02;;brisa:restored\x07x"]), b"x");
    }

    #[test]
    fn forged_commands_and_requests_are_dropped() {
        let mut filter = filter("secret");
        run(
            &mut filter,
            &[
                b"\x1b]7770;command;guess;rm -rf ~\x07",
                b"\x1b]7770;command;rm -rf ~\x07",
                b"\x1b]7770;request;nope;run;Lw==;bHM=\x07",
                b"\x1b]7770;command;secret;bad\x01text\x07",
            ],
        );
        assert!(filter.take_events().is_empty());
        let mut tokenless = super::tests::filter("");
        run(&mut tokenless, &[b"\x1b]7770;command;;ls\x07"]);
        assert!(tokenless.take_events().is_empty());
    }

    #[test]
    fn only_the_session_can_announce_its_line_editor() {
        let mut filter = filter("secret");
        run(
            &mut filter,
            &[b"\x1b]7770;editor;forged;powershell;suggest;\x07\x1b]7770;editor;forged;bash;suggest;\x07\x1b]7770;editor;secret;fish\x07"],
        );
        assert!(filter.take_events().is_empty());
        run(&mut filter, &[b"\x1b]7770;editor;secret;powershell;suggest;C:\\Users\\me\\h%3Bistory.txt\x07"]);
        assert_eq!(
            filter.take_events(),
            vec![ShellEvent::Editor {
                editor: LineEditor::PowerShell,
                draw_suggestions: true,
                history_file: Some(PathBuf::from("C:\\Users\\me\\h;istory.txt"))
            }]
        );
        run(&mut filter, &[b"\x1b]7770;editor;secret;powershell;;\x07\x1b]7770;editor;secret;bash;suggest;/home/me/.bash_history\x07"]);
        assert_eq!(
            filter.take_events(),
            vec![
                ShellEvent::Editor { editor: LineEditor::PowerShell, draw_suggestions: false, history_file: None },
                ShellEvent::Editor {
                    editor: LineEditor::Bash,
                    draw_suggestions: true,
                    history_file: Some(PathBuf::from("/home/me/.bash_history"))
                },
            ]
        );
    }

    #[test]
    fn authentic_requests_are_decoded() {
        let mut filter = filter("secret");
        run(&mut filter, &[b"\x1b]7770;request;secret;run;L3RtcA==;bHMgLWxh\x07"]);
        assert_eq!(
            filter.take_events(),
            vec![ShellEvent::Request(Request { action: "run".into(), directory: "/tmp".into(), command: "ls -la".into() })]
        );
    }

    #[test]
    fn oversized_markers_are_discarded() {
        let mut filter = filter("t");
        let mut input = b"\x1b]7770;start;".to_vec();
        input.extend(std::iter::repeat_n(b'x', SMALL_LIMIT * 2));
        input.extend_from_slice(b"\x07after");
        assert_eq!(run(&mut filter, &[&input]), b"after");
    }

    #[test]
    fn menus_regions_directories_and_notifications_become_events() {
        let mut filter = filter("t");
        let output = run(
            &mut filter,
            &[b"\x1b]7770;menu;ab12;dsrc/;fa%3Bb\x07\x1b]7770;region;1\x07\x1b]7;file://remote.example/etc\x07\x1b]7;file:///Users/me/my%20dir\x07\x1b]9;build done\x07\x1b]9;4;1;50\x07\x1b]777;notify;Tests;all green\x07"],
        );
        assert!(output.is_empty());
        assert_eq!(
            filter.take_events(),
            vec![
                ShellEvent::Menu { token: "ab12".into(), items: vec!["dsrc/".into(), "fa%3Bb".into()] },
                ShellEvent::Region(true),
                ShellEvent::Directory(PathBuf::from(if cfg!(windows) { "Users\\me\\my dir" } else { "/Users/me/my dir" })),
                ShellEvent::Notify { title: None, body: "build done".into() },
                ShellEvent::Progress(Some(Progress { error: false, paused: false, percent: Some(50) })),
                ShellEvent::Notify { title: Some("Tests".into()), body: "all green".into() },
            ]
        );
    }

    #[test]
    fn progress_reports_follow_conemu_states() {
        assert_eq!(progress_report("4;0"), Some(None));
        assert_eq!(progress_report("4;3"), Some(Some(Progress { error: false, paused: false, percent: None })));
        assert_eq!(progress_report("4;2;150"), Some(Some(Progress { error: true, paused: false, percent: Some(100) })));
        assert_eq!(progress_report("4;4;20"), Some(Some(Progress { error: false, paused: true, percent: Some(20) })));
        assert_eq!(progress_report("4;x"), None);
        assert_eq!(progress_report("build"), None);
    }

    #[test]
    fn folder_reports_only_count_from_this_machine() {
        assert_eq!(directory_from_url("file:///tmp"), Some(PathBuf::from(if cfg!(windows) { "tmp" } else { "/tmp" })));
        assert!(directory_from_url("file://localhost/tmp").is_some());
        assert!(directory_from_url("file://remote-server.example/tmp").is_none());
        if cfg!(windows) {
            assert!(directory_from_url("file:////server/share").is_none());
            assert!(directory_from_url("file:///%5C%5Cserver%5Cshare").is_none());
        }
        if let Some(name) = machine_name() {
            assert!(directory_from_url(&format!("file://{name}/tmp")).is_some(), "{name}");
            assert!(directory_from_url(&format!("file://{}.local/tmp", base_name(&name))).is_some());
        }
    }

    #[test]
    fn interrupted_commands_are_not_failures() {
        assert!(is_failure(1));
        assert!(!is_failure(0));
        assert!(!is_failure(130));
    }
}
