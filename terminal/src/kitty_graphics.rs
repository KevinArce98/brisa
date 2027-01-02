use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine;
use image::imageops::FilterType;
use image::{Rgba, RgbaImage};

use crate::emulator::Color;
use crate::images::{self, Geometry, ImageStore, StoredImage};
use crate::opener::is_network_path;

pub const PLACEMENT_OSC: &[u8] = b"7771;";
pub const DELETE_OSC: &[u8] = b"7772;";
const REGISTRY_BUDGET: usize = 320 * 1024 * 1024;
const MAX_PAYLOAD_BYTES: usize = 64 * 1024 * 1024;
const TEMPORARY_MARKER: &str = "tty-graphics-protocol";
const MAX_PLACEMENTS: usize = 1024;
const MAX_FRAMES: usize = 4096;
const DEFAULT_GAP: u32 = 40;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Command {
    action: u8,
    quiet: u8,
    format: u32,
    medium: u8,
    more: bool,
    id: u32,
    number: u32,
    placement: u32,
    data_width: u32,
    data_height: u32,
    size: u64,
    offset: u64,
    compressed: bool,
    source: [u32; 4],
    cell_offset: [u32; 2],
    columns: u32,
    rows: u32,
    z: i32,
    keep_cursor: bool,
    virtual_placement: bool,
    delete: u8,
    only_chunk_keys: bool,
}

impl Default for Command {
    fn default() -> Self {
        Self {
            action: b't',
            quiet: 0,
            format: 32,
            medium: b'd',
            more: false,
            id: 0,
            number: 0,
            placement: 0,
            data_width: 0,
            data_height: 0,
            size: 0,
            offset: 0,
            compressed: false,
            source: [0; 4],
            cell_offset: [0; 2],
            columns: 0,
            rows: 0,
            z: 0,
            keep_cursor: false,
            virtual_placement: false,
            delete: b'a',
            only_chunk_keys: true,
        }
    }
}

fn parse(control: &[u8]) -> Option<Command> {
    let mut command = Command::default();
    for pair in control.split(|&byte| byte == b',').filter(|pair| !pair.is_empty()) {
        let (&key, rest) = pair.split_first()?;
        let value = rest.strip_prefix(b"=")?;
        let text = std::str::from_utf8(value).ok()?;
        let unsigned = || text.parse::<u32>().ok();
        let letter = || (value.len() == 1).then(|| value[0]);
        if !matches!(key, b'm' | b'q') {
            command.only_chunk_keys = false;
        }
        match key {
            b'a' => command.action = letter()?,
            b'q' => command.quiet = unsigned()?.min(2) as u8,
            b'f' => command.format = unsigned()?,
            b't' => command.medium = letter()?,
            b'm' => command.more = unsigned()? == 1,
            b'i' => command.id = unsigned()?,
            b'I' => command.number = unsigned()?,
            b'p' => command.placement = unsigned()?,
            b's' => command.data_width = unsigned()?,
            b'v' => command.data_height = unsigned()?,
            b'S' => command.size = text.parse().ok()?,
            b'O' => command.offset = text.parse().ok()?,
            b'o' => command.compressed = letter()? == b'z',
            b'x' => command.source[0] = unsigned()?,
            b'y' => command.source[1] = unsigned()?,
            b'w' => command.source[2] = unsigned()?,
            b'h' => command.source[3] = unsigned()?,
            b'X' => command.cell_offset[0] = unsigned()?,
            b'Y' => command.cell_offset[1] = unsigned()?,
            b'c' => command.columns = unsigned()?,
            b'r' => command.rows = unsigned()?,
            b'z' => command.z = text.parse().ok()?,
            b'C' => command.keep_cursor = unsigned()? == 1,
            b'U' => command.virtual_placement = unsigned()? == 1,
            b'd' => command.delete = letter()?,
            _ => {}
        }
    }
    Some(command)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Failure {
    NotFound,
    Invalid(&'static str),
    BadFile,
    NoData,
    TooLarge,
    NoFrame,
}

impl Failure {
    fn message(self) -> String {
        match self {
            Failure::NotFound => "ENOENT:no image with this id or number".to_string(),
            Failure::NoFrame => "ENOENT:no frame with this number".to_string(),
            Failure::Invalid(reason) => format!("EINVAL:{reason}"),
            Failure::BadFile => "EBADF:cannot read the image file".to_string(),
            Failure::NoData => "ENODATA:not enough image data".to_string(),
            Failure::TooLarge => "EFBIG:image too large".to_string(),
        }
    }
}

struct Placed {
    placement: u32,
    store: u64,
    z: i32,
    virtual_placement: bool,
    command: Command,
    geometry: Geometry,
}

struct Frame {
    pixels: Arc<RgbaImage>,
    gap: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Playback {
    #[default]
    Stopped,
    Loading,
    Running,
}

#[derive(Default)]
struct Animation {
    playback: Playback,
    loops: u32,
    finished_loops: u32,
    due: Option<Instant>,
}

struct Image {
    frames: Vec<Frame>,
    current: usize,
    animation: Animation,
    number: u32,
    anonymous: bool,
    serial: u64,
    placements: Vec<Placed>,
}

impl Image {
    fn bytes(&self) -> usize {
        self.frames.iter().map(|frame| frame.pixels.as_raw().len()).sum()
    }

    fn shown(&self) -> &RgbaImage {
        &self.frames[self.current].pixels
    }

    fn frame_index(&self, number: u32) -> Result<usize, Failure> {
        let index = (number as usize).checked_sub(1).ok_or(Failure::NoFrame)?;
        if index < self.frames.len() { Ok(index) } else { Err(Failure::NoFrame) }
    }

    fn refresh(&self, store: &mut ImageStore) {
        for placed in &self.placements {
            let picture = if placed.virtual_placement {
                render_virtual(self.shown(), &placed.command, &placed.geometry)
            } else {
                render(self.shown(), &placed.command, &placed.geometry).map(|shown| shown.image)
            };
            if let Ok(picture) = picture {
                store.replace(placed.store, picture);
            }
        }
    }

    fn remove_placements(&mut self, doomed: impl Fn(&Placed) -> bool, store: &mut ImageStore) {
        self.placements.retain(|placed| {
            let removed = doomed(placed);
            if removed {
                store.remove(placed.store);
            }
            !removed
        });
    }

    fn cycle(&self) -> Duration {
        Duration::from_millis(self.frames.iter().map(|frame| u64::from(frame.gap)).sum())
    }

    fn gap(&self) -> Duration {
        Duration::from_millis(u64::from(self.frames[self.current].gap))
    }

    fn waiting_for_frames(&self) -> bool {
        self.animation.playback == Playback::Loading && self.current + 1 == self.frames.len()
    }

    fn animated(&self) -> bool {
        let animation = &self.animation;
        animation.playback != Playback::Stopped
            && self.frames.len() > 1
            && !self.placements.is_empty()
            && !self.cycle().is_zero()
            && (animation.loops == 0 || animation.finished_loops < animation.loops)
            && !self.waiting_for_frames()
    }

    fn advance(&mut self, now: Instant) -> bool {
        if self.waiting_for_frames() {
            return false;
        }
        if !self.animated() {
            self.animation.due = None;
            return false;
        }
        let Some(mut due) = self.animation.due else {
            self.animation.due = Some(now + self.gap());
            return false;
        };
        if now.saturating_duration_since(due) > self.cycle() {
            due = now;
        }
        let start = self.current;
        while due <= now {
            if self.current + 1 < self.frames.len() {
                self.current += 1;
            } else if self.animation.playback == Playback::Loading {
                break;
            } else {
                self.current = 0;
                self.animation.finished_loops += 1;
                if self.animation.loops != 0 && self.animation.finished_loops >= self.animation.loops {
                    self.animation.due = None;
                    return self.current != start;
                }
            }
            due += self.gap();
        }
        self.animation.due = Some(due);
        self.current != start
    }
}

fn frame_gap(z: i32, unchanged: u32) -> u32 {
    match z {
        0 => unchanged,
        gap if gap < 0 => 0,
        gap => gap as u32,
    }
}

fn paint(canvas: &mut RgbaImage, data: &RgbaImage, x: u32, y: u32, overwrite: bool) {
    if overwrite {
        image::imageops::replace(canvas, data, i64::from(x), i64::from(y));
    } else {
        image::imageops::overlay(canvas, data, i64::from(x), i64::from(y));
    }
}

#[derive(Default)]
struct Registry {
    images: HashMap<u32, Image>,
    bytes: usize,
    serial: u64,
    next_id: u32,
}

impl Registry {
    fn unused_id(&mut self) -> u32 {
        loop {
            self.next_id = self.next_id.wrapping_add(1).max(1);
            if !self.images.contains_key(&self.next_id) {
                return self.next_id;
            }
        }
    }

    fn by_number(&self, number: u32) -> Option<u32> {
        self.images.iter().filter(|(_, image)| image.number == number).max_by_key(|(_, image)| image.serial).map(|(id, _)| *id)
    }

    fn find(&self, command: &Command) -> Option<u32> {
        if command.id != 0 {
            self.images.contains_key(&command.id).then_some(command.id)
        } else if command.number != 0 {
            self.by_number(command.number)
        } else {
            None
        }
    }

    fn remove_image(&mut self, id: u32, store: &mut ImageStore) {
        if let Some(image) = self.images.remove(&id) {
            self.bytes -= image.bytes();
            for placed in image.placements {
                store.remove(placed.store);
            }
        }
    }

    fn make_room(&mut self, keep: u32, extra: usize, store: &mut ImageStore) -> Result<(), Failure> {
        while self.bytes + extra > REGISTRY_BUDGET {
            let oldest = self.images.iter().filter(|(known, _)| **known != keep).min_by_key(|(_, image)| image.serial).map(|(id, _)| *id);
            self.remove_image(oldest.ok_or(Failure::TooLarge)?, store);
        }
        Ok(())
    }

    fn insert(&mut self, id: u32, number: u32, anonymous: bool, pixels: RgbaImage, store: &mut ImageStore) {
        self.remove_image(id, store);
        let size = pixels.as_raw().len();
        let _ = self.make_room(id, size, store);
        self.bytes += size;
        self.serial += 1;
        self.images.insert(
            id,
            Image {
                frames: vec![Frame { pixels: Arc::new(pixels), gap: 0 }],
                current: 0,
                animation: Animation::default(),
                number,
                anonymous,
                serial: self.serial,
                placements: Vec::new(),
            },
        );
    }

    fn clear(&mut self, store: &mut ImageStore) {
        let ids: Vec<u32> = self.images.keys().copied().collect();
        for id in ids {
            self.remove_image(id, store);
        }
    }

    fn remove_placements(
        &mut self,
        chosen: impl Fn(u32, &Image) -> bool,
        doomed: impl Fn(&Placed) -> bool,
        free: bool,
        store: &mut ImageStore,
    ) {
        let mut emptied = Vec::new();
        for (&id, image) in &mut self.images {
            if !chosen(id, image) {
                continue;
            }
            image.remove_placements(&doomed, store);
            if image.placements.is_empty() && (free || image.anonymous) {
                emptied.push(id);
            }
        }
        for id in emptied {
            self.remove_image(id, store);
        }
    }
}

struct Pending {
    command: Command,
    payload: Vec<u8>,
}

#[derive(Default)]
pub struct KittyGraphics {
    screens: [Registry; 2],
    alternate: bool,
    pending: Option<Pending>,
    changed: bool,
}

impl KittyGraphics {
    fn registry(&mut self) -> &mut Registry {
        &mut self.screens[usize::from(self.alternate)]
    }

    pub fn use_screen(&mut self, alternate: bool, store: &mut ImageStore) {
        if alternate != self.alternate {
            self.screens[1].clear(store);
            self.alternate = alternate;
        }
    }

    pub fn reset(&mut self, store: &mut ImageStore) {
        for registry in &mut self.screens {
            registry.clear(store);
        }
        self.alternate = false;
        self.pending = None;
    }

    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    pub fn next_frame(&self, now: Instant) -> Option<Instant> {
        self.screens[usize::from(self.alternate)]
            .images
            .values()
            .filter(|image| image.animated())
            .map(|image| image.animation.due.unwrap_or(now))
            .min()
    }

    pub fn animate(&mut self, now: Instant, store: &mut ImageStore) -> bool {
        let mut changed = false;
        for image in self.screens[usize::from(self.alternate)].images.values_mut() {
            if image.advance(now) {
                image.refresh(store);
                changed = true;
            }
        }
        changed
    }

    pub fn remove_placements(&mut self, stores: &[u64], free: bool, store: &mut ImageStore) {
        for registry in &mut self.screens {
            let hit = |placed: &Placed| stores.contains(&placed.store);
            registry.remove_placements(|_, image| image.placements.iter().any(hit), hit, free, store);
        }
    }

    pub fn handle(&mut self, body: &[u8], geometry: &Geometry, store: &mut ImageStore, output: &mut Vec<u8>) -> Option<Vec<u8>> {
        let body = body.strip_prefix(b"G")?;
        let (control, payload) = match body.iter().position(|&byte| byte == b';') {
            Some(separator) => (&body[..separator], &body[separator + 1..]),
            None => (body, &[][..]),
        };
        let command = parse(control)?;
        if let Some(mut pending) = self.pending.take()
            && command.only_chunk_keys
        {
            if pending.payload.len() + payload.len() > MAX_PAYLOAD_BYTES {
                return reply(&pending.command, pending.command.id, Err(Failure::TooLarge));
            }
            pending.payload.extend_from_slice(payload);
            pending.command.quiet = command.quiet.max(pending.command.quiet);
            if command.more {
                self.pending = Some(pending);
                return None;
            }
            return self.run(pending.command, &pending.payload, geometry, store, output);
        }
        if command.more && command.medium == b'd' && matches!(command.action, b't' | b'T' | b'q' | b'f') {
            self.pending = Some(Pending { command, payload: payload.to_vec() });
            return None;
        }
        self.run(command, payload, geometry, store, output)
    }

    fn run(
        &mut self,
        command: Command,
        payload: &[u8],
        geometry: &Geometry,
        store: &mut ImageStore,
        output: &mut Vec<u8>,
    ) -> Option<Vec<u8>> {
        match command.action {
            b'q' => reply(&command, command.id, load(&command, payload).map(|_| ())),
            b't' | b'T' => {
                let pixels = match load(&command, payload) {
                    Ok(pixels) => pixels,
                    Err(failure) => return reply(&command, command.id, Err(failure)),
                };
                self.changed = true;
                let registry = self.registry();
                let id = if command.id != 0 { command.id } else { registry.unused_id() };
                registry.insert(id, command.number, command.id == 0 && command.number == 0, pixels, store);
                let shown = if command.action == b'T' { self.place(id, &command, geometry, store, output) } else { Ok(()) };
                let reported = if command.id != 0 || command.number != 0 { id } else { 0 };
                reply(&command, reported, shown)
            }
            b'd' => {
                self.delete(&command, store, output);
                self.changed = true;
                None
            }
            b'p' | b'f' | b'a' | b'c' => {
                let found = self.registry().find(&command);
                let result = match found {
                    Some(id) => match command.action {
                        b'p' => self.place(id, &command, geometry, store, output),
                        b'f' => self.add_frame(id, &command, payload, store),
                        b'a' => self.control(id, &command, store),
                        _ => self.compose_frames(id, &command, store),
                    },
                    None => Err(Failure::NotFound),
                };
                self.changed |= result.is_ok();
                reply(&command, found.unwrap_or(command.id), result)
            }
            _ => reply(&command, command.id, Err(Failure::Invalid("unknown action"))),
        }
    }

    fn place(
        &mut self,
        id: u32,
        command: &Command,
        geometry: &Geometry,
        store: &mut ImageStore,
        output: &mut Vec<u8>,
    ) -> Result<(), Failure> {
        let registry = self.registry();
        let image = registry.images.get_mut(&id).ok_or(Failure::NotFound)?;
        let (picture, marks) = if command.virtual_placement {
            (render_virtual(image.shown(), command, geometry)?, None)
        } else {
            let shown = render(image.shown(), command, geometry)?;
            (shown.image, Some(Marks { rows: shown.rows, columns: shown.columns }))
        };
        let replaced = |placed: &Placed| {
            placed.placement == command.placement && (command.placement != 0 || (command.virtual_placement && placed.virtual_placement))
        };
        if let Some(index) = image.placements.iter().position(replaced) {
            store.remove(image.placements.remove(index).store);
        }
        if image.placements.len() >= MAX_PLACEMENTS {
            store.remove(image.placements.remove(0).store);
        }
        let stored = store.insert(picture);
        image.placements.push(Placed {
            placement: command.placement,
            store: stored,
            z: command.z,
            virtual_placement: command.virtual_placement,
            command: *command,
            geometry: *geometry,
        });
        match marks {
            Some(marks) => output.extend_from_slice(&placement_osc(stored, &marks, command.keep_cursor)),
            None => store.set_virtual(id, command.placement, stored),
        }
        Ok(())
    }

    fn add_frame(&mut self, id: u32, command: &Command, payload: &[u8], store: &mut ImageStore) -> Result<(), Failure> {
        let data = load(command, payload)?;
        let registry = self.registry();
        let image = registry.images.get(&id).ok_or(Failure::NotFound)?;
        let edited = if command.rows != 0 { Some(image.frame_index(command.rows)?) } else { None };
        if edited.is_none() && image.frames.len() >= MAX_FRAMES {
            return Err(Failure::TooLarge);
        }
        let mut canvas = match (edited, command.columns) {
            (Some(index), _) => image.frames[index].pixels.as_ref().clone(),
            (None, 0) => {
                let (width, height) = image.frames[0].pixels.dimensions();
                RgbaImage::from_pixel(width, height, Rgba(command.cell_offset[1].to_be_bytes()))
            }
            (None, base) => image.frames[image.frame_index(base)?].pixels.as_ref().clone(),
        };
        paint(&mut canvas, &data, command.source[0], command.source[1], command.cell_offset[0] == 1);
        let pixels = Arc::new(canvas);
        match edited {
            Some(index) => {
                let image = registry.images.get_mut(&id).ok_or(Failure::NotFound)?;
                let gap = frame_gap(command.z, image.frames[index].gap);
                image.frames[index] = Frame { pixels, gap };
                if index == image.current {
                    image.refresh(store);
                }
            }
            None => {
                let size = pixels.as_raw().len();
                registry.make_room(id, size, store)?;
                registry.bytes += size;
                let image = registry.images.get_mut(&id).ok_or(Failure::NotFound)?;
                image.frames.push(Frame { pixels, gap: frame_gap(command.z, DEFAULT_GAP) });
            }
        }
        Ok(())
    }

    fn control(&mut self, id: u32, command: &Command, store: &mut ImageStore) -> Result<(), Failure> {
        let image = self.registry().images.get_mut(&id).ok_or(Failure::NotFound)?;
        let timed = if command.rows != 0 && command.z != 0 { Some(image.frame_index(command.rows)?) } else { None };
        let current = if command.columns != 0 { Some(image.frame_index(command.columns)?) } else { None };
        if let Some(index) = timed {
            image.frames[index].gap = frame_gap(command.z, image.frames[index].gap);
        }
        if let Some(index) = current {
            image.animation.due = None;
            if index != image.current {
                image.current = index;
                image.refresh(store);
            }
        }
        let playback = match command.data_width {
            1 => Some(Playback::Stopped),
            2 => Some(Playback::Loading),
            3 => Some(Playback::Running),
            _ => None,
        };
        if let Some(playback) = playback {
            if playback != image.animation.playback {
                image.animation.due = None;
            }
            image.animation.playback = playback;
            image.animation.finished_loops = 0;
        }
        if command.data_height != 0 {
            image.animation.loops = command.data_height - 1;
            image.animation.finished_loops = 0;
        }
        Ok(())
    }

    fn compose_frames(&mut self, id: u32, command: &Command, store: &mut ImageStore) -> Result<(), Failure> {
        let image = self.registry().images.get_mut(&id).ok_or(Failure::NotFound)?;
        let source = image.frame_index(command.rows)?;
        let target = image.frame_index(command.columns)?;
        let (width, height) = image.frames[0].pixels.dimensions();
        let [x, y, wanted_width, wanted_height] = command.source;
        let [from_x, from_y] = command.cell_offset;
        if from_x >= width || from_y >= height || x >= width || y >= height {
            return Err(Failure::Invalid("rectangle is outside the frame"));
        }
        let fitting = |wanted: u32, limit: u32| if wanted == 0 { limit } else { wanted.min(limit) };
        let piece_width = fitting(wanted_width, (width - from_x).min(width - x));
        let piece_height = fitting(wanted_height, (height - from_y).min(height - y));
        let piece = image::imageops::crop_imm(image.frames[source].pixels.as_ref(), from_x, from_y, piece_width, piece_height).to_image();
        paint(Arc::make_mut(&mut image.frames[target].pixels), &piece, x, y, command.keep_cursor);
        if target == image.current {
            image.refresh(store);
        }
        Ok(())
    }

    fn delete(&mut self, command: &Command, store: &mut ImageStore, output: &mut Vec<u8>) {
        let free = command.delete.is_ascii_uppercase();
        let kind = command.delete.to_ascii_lowercase();
        if matches!(kind, b'c' | b'p' | b'q' | b'x' | b'y') {
            self.delete_at(command, kind, free, output);
            return;
        }
        let registry = self.registry();
        let only_placement = matches!(kind, b'i' | b'n').then_some(command.placement).filter(|placement| *placement != 0);
        let only_z = (kind == b'z').then_some(command.z);
        let target = match kind {
            b'i' => registry.images.contains_key(&command.id).then_some(command.id),
            b'n' => registry.by_number(command.number),
            _ => None,
        };
        let (first, last) = (command.source[0], command.source[1]);
        let chosen = |id: u32| match kind {
            b'a' | b'z' => true,
            b'i' | b'n' => target == Some(id),
            b'r' => (first..=last).contains(&id),
            _ => false,
        };
        registry.remove_placements(
            |id, _| chosen(id),
            |placed| only_placement.is_none_or(|placement| placed.placement == placement) && only_z.is_none_or(|z| placed.z == z),
            free,
            store,
        );
    }

    fn delete_at(&mut self, command: &Command, kind: u8, free: bool, output: &mut Vec<u8>) {
        let only_z = (kind == b'q').then_some(command.z);
        let links: Vec<String> = self
            .registry()
            .images
            .values()
            .flat_map(|image| &image.placements)
            .filter(|placed| !placed.virtual_placement && only_z.is_none_or(|z| placed.z == z))
            .map(|placed| format!("{}{}/", images::IMAGE_URI, placed.store))
            .collect();
        if links.is_empty() {
            return;
        }
        let mode = if kind == b'q' { 'p' } else { kind as char };
        let [x, y, ..] = command.source;
        output.extend_from_slice(format!("\x1b]7772;{};{mode};{x};{y};{}\x07", u8::from(free), links.join(",")).as_bytes());
    }
}

struct Marks {
    rows: usize,
    columns: usize,
}

fn placement_osc(store_id: u64, marks: &Marks, keep_cursor: bool) -> Vec<u8> {
    format!("\x1b]7771;{};{};{};{}{store_id}/\x07", marks.rows, marks.columns, u8::from(keep_cursor), images::IMAGE_URI).into_bytes()
}

fn reply(command: &Command, id: u32, result: Result<(), Failure>) -> Option<Vec<u8>> {
    if id == 0 && command.number == 0 {
        return None;
    }
    let quiet = match result {
        Ok(()) => command.quiet >= 1,
        Err(_) => command.quiet >= 2,
    };
    if quiet {
        return None;
    }
    let mut keys = Vec::new();
    if id != 0 {
        keys.push(format!("i={id}"));
    }
    if command.number != 0 {
        keys.push(format!("I={}", command.number));
    }
    if command.placement != 0 {
        keys.push(format!("p={}", command.placement));
    }
    let message = match result {
        Ok(()) => "OK".to_string(),
        Err(failure) => failure.message(),
    };
    Some(format!("\x1b_G{};{message}\x1b\\", keys.join(",")).into_bytes())
}

fn load(command: &Command, payload: &[u8]) -> Result<RgbaImage, Failure> {
    let data = match command.medium {
        b'd' => decode_base64(payload).ok_or(Failure::Invalid("payload is not base64"))?,
        b'f' | b't' => {
            let path = decode_base64(payload).and_then(|bytes| String::from_utf8(bytes).ok()).ok_or(Failure::Invalid("bad file name"))?;
            read_file(Path::new(&path), command, command.medium == b't')?
        }
        b's' => {
            let name = decode_base64(payload).and_then(|bytes| String::from_utf8(bytes).ok()).ok_or(Failure::Invalid("bad name"))?;
            shared_memory::read(&name, command)?
        }
        _ => return Err(Failure::Invalid("unknown transmission medium")),
    };
    let data = if command.compressed {
        miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&data, images::MAX_RGBA_BYTES as usize)
            .map_err(|_| Failure::Invalid("bad zlib data"))?
    } else {
        data
    };
    pixels(command, data)
}

fn decode_base64(payload: &[u8]) -> Option<Vec<u8>> {
    images::LENIENT_BASE64.decode(payload).ok().or_else(|| {
        let compact: Vec<u8> = payload.iter().copied().filter(|byte| !byte.is_ascii_whitespace()).collect();
        images::LENIENT_BASE64.decode(compact).ok()
    })
}

fn pixels(command: &Command, data: Vec<u8>) -> Result<RgbaImage, Failure> {
    let channels = match command.format {
        100 => return images::decode(&data).ok_or(Failure::Invalid("cannot decode the image")),
        24 => 3,
        32 => 4,
        _ => return Err(Failure::Invalid("unknown format")),
    };
    let (width, height) = (command.data_width, command.data_height);
    if width == 0 || height == 0 {
        return Err(Failure::Invalid("width and height are required"));
    }
    if !images::fits_in_memory(width, height) {
        return Err(Failure::TooLarge);
    }
    let needed = width as usize * height as usize * channels;
    if data.len() < needed {
        return Err(Failure::NoData);
    }
    let rgba = if channels == 4 {
        let mut data = data;
        data.truncate(needed);
        data
    } else {
        data[..needed].as_chunks::<3>().0.iter().flat_map(|&[red, green, blue]| [red, green, blue, 255]).collect()
    };
    RgbaImage::from_raw(width, height, rgba).ok_or(Failure::NoData)
}

fn allowed_temporary(path: &Path) -> bool {
    let mut roots = vec![std::env::temp_dir(), PathBuf::from("/tmp"), PathBuf::from("/dev/shm")];
    roots.retain_mut(|root| match root.canonicalize() {
        Ok(real) => {
            *root = real;
            true
        }
        Err(_) => false,
    });
    path.to_string_lossy().contains(TEMPORARY_MARKER) && roots.iter().any(|root| path.starts_with(root))
}

fn sensitive(path: &Path) -> bool {
    ["/proc", "/sys", "/dev"].iter().any(|root| path.starts_with(root)) && !path.starts_with("/dev/shm")
}

fn read_file(path: &Path, command: &Command, temporary: bool) -> Result<Vec<u8>, Failure> {
    // Windows signs in to the server as soon as anything looks at \\server\share, so
    // program output that names one would hand it the user's credentials.
    if cfg!(windows) && is_network_path(&path.to_string_lossy()) {
        return Err(Failure::BadFile);
    }
    let real = path.canonicalize().map_err(|_| Failure::BadFile)?;
    if temporary && !allowed_temporary(&real) {
        return Err(Failure::Invalid("temporary files must be in a temporary folder and named tty-graphics-protocol"));
    }
    if sensitive(&real) {
        return Err(Failure::BadFile);
    }
    let result = read_regular(&real, command.offset, command.size);
    if temporary {
        let _ = std::fs::remove_file(&real);
    }
    result
}

fn read_regular(path: &Path, offset: u64, size: u64) -> Result<Vec<u8>, Failure> {
    let mut file = std::fs::File::open(path).map_err(|_| Failure::BadFile)?;
    let metadata = file.metadata().map_err(|_| Failure::BadFile)?;
    if !metadata.is_file() {
        return Err(Failure::BadFile);
    }
    let available = metadata.len().saturating_sub(offset);
    let wanted = if size == 0 { available } else { size.min(available) };
    if wanted > MAX_PAYLOAD_BYTES as u64 {
        return Err(Failure::TooLarge);
    }
    file.seek(SeekFrom::Start(offset)).map_err(|_| Failure::BadFile)?;
    let mut data = Vec::with_capacity(wanted as usize);
    file.take(wanted).read_to_end(&mut data).map_err(|_| Failure::BadFile)?;
    Ok(data)
}

struct Shown {
    image: StoredImage,
    rows: usize,
    columns: usize,
}

fn source_rectangle(pixels: &RgbaImage, command: &Command) -> Result<[u32; 4], Failure> {
    let (image_width, image_height) = pixels.dimensions();
    let [x, y, w, h] = command.source;
    if x >= image_width || y >= image_height {
        return Err(Failure::Invalid("source rectangle is outside the image"));
    }
    let width = if w == 0 { image_width - x } else { w.min(image_width - x) };
    let height = if h == 0 { image_height - y } else { h.min(image_height - y) };
    Ok([x, y, width, height])
}

fn cell_size(geometry: &Geometry) -> (f32, f32) {
    (geometry.cell_width.max(1.0), geometry.cell_height.max(1.0))
}

fn most_rows(geometry: &Geometry) -> usize {
    (geometry.lines.max(1) as f32 * images::MAX_SCREENS_TALL).ceil() as usize
}

fn render(pixels: &RgbaImage, command: &Command, geometry: &Geometry) -> Result<Shown, Failure> {
    let source = source_rectangle(pixels, command)?;
    let [_, _, width, height] = source;
    let (cell_width, cell_height) = cell_size(geometry);
    let offset_x = (command.cell_offset[0] as f32).min(cell_width - 1.0).max(0.0);
    let offset_y = (command.cell_offset[1] as f32).min(cell_height - 1.0).max(0.0);
    let aspect = width as f32 / height as f32;
    let (display_width, display_height) = match (command.columns, command.rows) {
        (0, 0) => (width as f32, height as f32),
        (columns, 0) => {
            let display = (columns as f32 * cell_width - offset_x).max(1.0);
            (display, display / aspect)
        }
        (0, rows) => {
            let display = (rows as f32 * cell_height - offset_y).max(1.0);
            (display * aspect, display)
        }
        (columns, rows) => ((columns as f32 * cell_width - offset_x).max(1.0), (rows as f32 * cell_height - offset_y).max(1.0)),
    };
    let total = (offset_x + display_width, offset_y + display_height);
    let columns = if command.columns != 0 { command.columns as usize } else { (total.0 / cell_width).ceil() as usize };
    let rows = if command.rows != 0 { command.rows as usize } else { (total.1 / cell_height).ceil() as usize };
    Ok(Shown {
        image: compose(pixels, source, (display_width, display_height), (offset_x, offset_y), total, geometry),
        rows: rows.clamp(1, most_rows(geometry)),
        columns: columns.clamp(1, 4 * geometry.columns.max(1)),
    })
}

fn render_virtual(pixels: &RgbaImage, command: &Command, geometry: &Geometry) -> Result<StoredImage, Failure> {
    let source = source_rectangle(pixels, command)?;
    let [_, _, width, height] = source;
    let (cell_width, cell_height) = cell_size(geometry);
    let (width, height) = (width as f32, height as f32);
    let natural_columns = || (width / cell_width).ceil().max(1.0);
    let natural_rows = || (height / cell_height).ceil().max(1.0);
    let (columns, rows) = match (command.columns, command.rows) {
        (0, 0) => (natural_columns(), natural_rows()),
        (columns, 0) => (columns as f32, (height * columns as f32 * cell_width / width / cell_height).ceil().max(1.0)),
        (0, rows) => ((width * rows as f32 * cell_height / height / cell_width).ceil().max(1.0), rows as f32),
        (columns, rows) => (columns as f32, rows as f32),
    };
    let columns = columns.min(4.0 * geometry.columns.max(1) as f32);
    let rows = rows.min(most_rows(geometry) as f32);
    let total = (columns * cell_width, rows * cell_height);
    let fit = (total.0 / width).min(total.1 / height);
    let display = (width * fit, height * fit);
    let offset = ((total.0 - display.0) / 2.0, (total.1 - display.1) / 2.0);
    Ok(compose(pixels, source, display, offset, total, geometry))
}

fn compose(
    pixels: &RgbaImage,
    source: [u32; 4],
    display: (f32, f32),
    offset: (f32, f32),
    total: (f32, f32),
    geometry: &Geometry,
) -> StoredImage {
    let [x, y, width, height] = source;
    let (cell_width, cell_height) = cell_size(geometry);
    let limit = images::MAX_TEXTURE_SIDE as f32;
    let scale = (width as f32 / display.0).min(height as f32 / display.1).min(1.0).min(limit / total.0).min(limit / total.1);
    let canvas_width = ((total.0 * scale).ceil() as u32).clamp(1, images::MAX_TEXTURE_SIDE);
    let canvas_height = ((total.1 * scale).ceil() as u32).clamp(1, images::MAX_TEXTURE_SIDE);
    let content_width = ((display.0 * scale).round() as u32).clamp(1, canvas_width);
    let content_height = ((display.1 * scale).round() as u32).clamp(1, canvas_height);
    let cropped = image::imageops::crop_imm(pixels, x, y, width, height).to_image();
    let content = if (content_width, content_height) == (width, height) {
        cropped
    } else {
        image::imageops::resize(&cropped, content_width, content_height, FilterType::Triangle)
    };
    let canvas = if (canvas_width, canvas_height) == (content_width, content_height) {
        content
    } else {
        let mut canvas = RgbaImage::new(canvas_width, canvas_height);
        let left = ((offset.0 * scale).round() as i64).min(i64::from(canvas_width - content_width));
        let top = ((offset.1 * scale).round() as i64).min(i64::from(canvas_height - content_height));
        image::imageops::overlay(&mut canvas, &content, left, top);
        canvas
    };
    StoredImage {
        width: canvas.width(),
        height: canvas.height(),
        rgba: canvas.into_raw(),
        columns: total.0 / cell_width,
        rows: total.1 / cell_height,
    }
}

#[cfg(unix)]
mod shared_memory {
    use super::{Command, Failure, MAX_PAYLOAD_BYTES};

    pub fn read(name: &str, command: &Command) -> Result<Vec<u8>, Failure> {
        if !name.starts_with('/') || name[1..].contains('/') || name.len() > 250 {
            return Err(Failure::Invalid("bad shared memory name"));
        }
        let name = std::ffi::CString::new(name).map_err(|_| Failure::Invalid("bad shared memory name"))?;
        let descriptor = unsafe { libc::shm_open(name.as_ptr(), libc::O_RDONLY, 0) };
        if descriptor < 0 {
            return Err(Failure::BadFile);
        }
        let result = copy(descriptor, command);
        unsafe {
            libc::close(descriptor);
            libc::shm_unlink(name.as_ptr());
        }
        result
    }

    fn copy(descriptor: libc::c_int, command: &Command) -> Result<Vec<u8>, Failure> {
        let mut status: libc::stat = unsafe { std::mem::zeroed() };
        if unsafe { libc::fstat(descriptor, &mut status) } != 0 {
            return Err(Failure::BadFile);
        }
        let length = usize::try_from(status.st_size).map_err(|_| Failure::BadFile)?;
        let offset = usize::try_from(command.offset).map_err(|_| Failure::NoData)?;
        let available = length.saturating_sub(offset);
        let wanted = if command.size == 0 { available } else { (command.size as usize).min(available) };
        if wanted > MAX_PAYLOAD_BYTES {
            return Err(Failure::TooLarge);
        }
        if wanted == 0 {
            return Err(Failure::NoData);
        }
        let mapping = unsafe { libc::mmap(std::ptr::null_mut(), length, libc::PROT_READ, libc::MAP_SHARED, descriptor, 0) };
        if mapping == libc::MAP_FAILED {
            return Err(Failure::BadFile);
        }
        let data = unsafe { std::slice::from_raw_parts((mapping as *const u8).add(offset), wanted) }.to_vec();
        unsafe { libc::munmap(mapping, length) };
        Ok(data)
    }
}

#[cfg(not(unix))]
mod shared_memory {
    use super::{Command, Failure};

    pub fn read(_name: &str, _command: &Command) -> Result<Vec<u8>, Failure> {
        Err(Failure::Invalid("shared memory is not supported on this system"))
    }
}

const DIACRITICS: [char; 297] = [
    '\u{0305}',
    '\u{030D}',
    '\u{030E}',
    '\u{0310}',
    '\u{0312}',
    '\u{033D}',
    '\u{033E}',
    '\u{033F}',
    '\u{0346}',
    '\u{034A}',
    '\u{034B}',
    '\u{034C}',
    '\u{0350}',
    '\u{0351}',
    '\u{0352}',
    '\u{0357}',
    '\u{035B}',
    '\u{0363}',
    '\u{0364}',
    '\u{0365}',
    '\u{0366}',
    '\u{0367}',
    '\u{0368}',
    '\u{0369}',
    '\u{036A}',
    '\u{036B}',
    '\u{036C}',
    '\u{036D}',
    '\u{036E}',
    '\u{036F}',
    '\u{0483}',
    '\u{0484}',
    '\u{0485}',
    '\u{0486}',
    '\u{0487}',
    '\u{0592}',
    '\u{0593}',
    '\u{0594}',
    '\u{0595}',
    '\u{0597}',
    '\u{0598}',
    '\u{0599}',
    '\u{059C}',
    '\u{059D}',
    '\u{059E}',
    '\u{059F}',
    '\u{05A0}',
    '\u{05A1}',
    '\u{05A8}',
    '\u{05A9}',
    '\u{05AB}',
    '\u{05AC}',
    '\u{05AF}',
    '\u{05C4}',
    '\u{0610}',
    '\u{0611}',
    '\u{0612}',
    '\u{0613}',
    '\u{0614}',
    '\u{0615}',
    '\u{0616}',
    '\u{0617}',
    '\u{0657}',
    '\u{0658}',
    '\u{0659}',
    '\u{065A}',
    '\u{065B}',
    '\u{065D}',
    '\u{065E}',
    '\u{06D6}',
    '\u{06D7}',
    '\u{06D8}',
    '\u{06D9}',
    '\u{06DA}',
    '\u{06DB}',
    '\u{06DC}',
    '\u{06DF}',
    '\u{06E0}',
    '\u{06E1}',
    '\u{06E2}',
    '\u{06E4}',
    '\u{06E7}',
    '\u{06E8}',
    '\u{06EB}',
    '\u{06EC}',
    '\u{0730}',
    '\u{0732}',
    '\u{0733}',
    '\u{0735}',
    '\u{0736}',
    '\u{073A}',
    '\u{073D}',
    '\u{073F}',
    '\u{0740}',
    '\u{0741}',
    '\u{0743}',
    '\u{0745}',
    '\u{0747}',
    '\u{0749}',
    '\u{074A}',
    '\u{07EB}',
    '\u{07EC}',
    '\u{07ED}',
    '\u{07EE}',
    '\u{07EF}',
    '\u{07F0}',
    '\u{07F1}',
    '\u{07F3}',
    '\u{0816}',
    '\u{0817}',
    '\u{0818}',
    '\u{0819}',
    '\u{081B}',
    '\u{081C}',
    '\u{081D}',
    '\u{081E}',
    '\u{081F}',
    '\u{0820}',
    '\u{0821}',
    '\u{0822}',
    '\u{0823}',
    '\u{0825}',
    '\u{0826}',
    '\u{0827}',
    '\u{0829}',
    '\u{082A}',
    '\u{082B}',
    '\u{082C}',
    '\u{082D}',
    '\u{0951}',
    '\u{0953}',
    '\u{0954}',
    '\u{0F82}',
    '\u{0F83}',
    '\u{0F86}',
    '\u{0F87}',
    '\u{135D}',
    '\u{135E}',
    '\u{135F}',
    '\u{17DD}',
    '\u{193A}',
    '\u{1A17}',
    '\u{1A75}',
    '\u{1A76}',
    '\u{1A77}',
    '\u{1A78}',
    '\u{1A79}',
    '\u{1A7A}',
    '\u{1A7B}',
    '\u{1A7C}',
    '\u{1B6B}',
    '\u{1B6D}',
    '\u{1B6E}',
    '\u{1B6F}',
    '\u{1B70}',
    '\u{1B71}',
    '\u{1B72}',
    '\u{1B73}',
    '\u{1CD0}',
    '\u{1CD1}',
    '\u{1CD2}',
    '\u{1CDA}',
    '\u{1CDB}',
    '\u{1CE0}',
    '\u{1DC0}',
    '\u{1DC1}',
    '\u{1DC3}',
    '\u{1DC4}',
    '\u{1DC5}',
    '\u{1DC6}',
    '\u{1DC7}',
    '\u{1DC8}',
    '\u{1DC9}',
    '\u{1DCB}',
    '\u{1DCC}',
    '\u{1DD1}',
    '\u{1DD2}',
    '\u{1DD3}',
    '\u{1DD4}',
    '\u{1DD5}',
    '\u{1DD6}',
    '\u{1DD7}',
    '\u{1DD8}',
    '\u{1DD9}',
    '\u{1DDA}',
    '\u{1DDB}',
    '\u{1DDC}',
    '\u{1DDD}',
    '\u{1DDE}',
    '\u{1DDF}',
    '\u{1DE0}',
    '\u{1DE1}',
    '\u{1DE2}',
    '\u{1DE3}',
    '\u{1DE4}',
    '\u{1DE5}',
    '\u{1DE6}',
    '\u{1DFE}',
    '\u{20D0}',
    '\u{20D1}',
    '\u{20D4}',
    '\u{20D5}',
    '\u{20D6}',
    '\u{20D7}',
    '\u{20DB}',
    '\u{20DC}',
    '\u{20E1}',
    '\u{20E7}',
    '\u{20E9}',
    '\u{20F0}',
    '\u{2CEF}',
    '\u{2CF0}',
    '\u{2CF1}',
    '\u{2DE0}',
    '\u{2DE1}',
    '\u{2DE2}',
    '\u{2DE3}',
    '\u{2DE4}',
    '\u{2DE5}',
    '\u{2DE6}',
    '\u{2DE7}',
    '\u{2DE8}',
    '\u{2DE9}',
    '\u{2DEA}',
    '\u{2DEB}',
    '\u{2DEC}',
    '\u{2DED}',
    '\u{2DEE}',
    '\u{2DEF}',
    '\u{2DF0}',
    '\u{2DF1}',
    '\u{2DF2}',
    '\u{2DF3}',
    '\u{2DF4}',
    '\u{2DF5}',
    '\u{2DF6}',
    '\u{2DF7}',
    '\u{2DF8}',
    '\u{2DF9}',
    '\u{2DFA}',
    '\u{2DFB}',
    '\u{2DFC}',
    '\u{2DFD}',
    '\u{2DFE}',
    '\u{2DFF}',
    '\u{A66F}',
    '\u{A67C}',
    '\u{A67D}',
    '\u{A6F0}',
    '\u{A6F1}',
    '\u{A8E0}',
    '\u{A8E1}',
    '\u{A8E2}',
    '\u{A8E3}',
    '\u{A8E4}',
    '\u{A8E5}',
    '\u{A8E6}',
    '\u{A8E7}',
    '\u{A8E8}',
    '\u{A8E9}',
    '\u{A8EA}',
    '\u{A8EB}',
    '\u{A8EC}',
    '\u{A8ED}',
    '\u{A8EE}',
    '\u{A8EF}',
    '\u{A8F0}',
    '\u{A8F1}',
    '\u{AAB0}',
    '\u{AAB2}',
    '\u{AAB3}',
    '\u{AAB7}',
    '\u{AAB8}',
    '\u{AABE}',
    '\u{AABF}',
    '\u{AAC1}',
    '\u{FE20}',
    '\u{FE21}',
    '\u{FE22}',
    '\u{FE23}',
    '\u{FE24}',
    '\u{FE25}',
    '\u{FE26}',
    '\u{10A0F}',
    '\u{10A38}',
    '\u{1D185}',
    '\u{1D186}',
    '\u{1D187}',
    '\u{1D188}',
    '\u{1D189}',
    '\u{1D1AA}',
    '\u{1D1AB}',
    '\u{1D1AC}',
    '\u{1D1AD}',
    '\u{1D242}',
    '\u{1D243}',
    '\u{1D244}',
];

pub const PLACEHOLDER: char = '\u{10EEEE}';

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placeholder {
    pub image: u32,
    pub placement: u32,
    pub row: Option<u32>,
    pub column: Option<u32>,
}

fn diacritic(character: Option<&char>) -> Option<u32> {
    DIACRITICS.binary_search(character?).ok().map(|index| index as u32)
}

fn color_number(color: Color) -> Option<u32> {
    match color {
        Color::Rgb(rgb) => Some(u32::from(rgb.r) << 16 | u32::from(rgb.g) << 8 | u32::from(rgb.b)),
        Color::Indexed(index) if index < 256 => Some(index as u32),
        Color::Indexed(_) => None,
    }
}

pub fn placeholder(zerowidth: &[char], foreground: Color, underline: Option<Color>) -> Option<Placeholder> {
    let high = diacritic(zerowidth.get(2)).unwrap_or(0);
    let image = (color_number(foreground)? & 0xff_ffff) | high << 24;
    let placement = underline.and_then(color_number).unwrap_or(0);
    (image != 0).then(|| Placeholder { image, placement, row: diacritic(zerowidth.first()), column: diacritic(zerowidth.get(1)) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const GEOMETRY: Geometry = Geometry { columns: 80, lines: 24, cell_width: 10.0, cell_height: 20.0, scale: 2.0 };

    fn encode(bytes: &[u8]) -> String {
        base64::engine::general_purpose::STANDARD.encode(bytes)
    }

    fn png(width: u32, height: u32) -> Vec<u8> {
        let image = RgbaImage::from_pixel(width, height, image::Rgba([10, 200, 30, 255]));
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgba8(image).write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png).unwrap();
        bytes
    }

    struct Harness {
        graphics: KittyGraphics,
        store: ImageStore,
    }

    impl Harness {
        fn new() -> Self {
            Self { graphics: KittyGraphics::default(), store: ImageStore::default() }
        }

        fn send(&mut self, control: &str, payload: &[u8]) -> (Option<String>, String) {
            let mut body = format!("G{control}").into_bytes();
            if !payload.is_empty() {
                body.push(b';');
                body.extend_from_slice(payload);
            }
            let mut output = Vec::new();
            let reply = self.graphics.handle(&body, &GEOMETRY, &mut self.store, &mut output);
            (reply.map(|bytes| String::from_utf8(bytes).unwrap()), String::from_utf8(output).unwrap())
        }
    }

    #[test]
    fn control_data_parses_every_key_and_ignores_unknown_ones() {
        let command = parse(b"a=T,f=24,t=d,i=7,I=9,p=3,s=4,v=5,o=z,x=1,y=2,w=3,h=4,X=5,Y=6,c=7,r=8,z=-9,C=1,q=2,m=1,k=1").unwrap();
        assert_eq!((command.action, command.format, command.medium), (b'T', 24, b'd'));
        assert_eq!((command.id, command.number, command.placement), (7, 9, 3));
        assert_eq!((command.data_width, command.data_height, command.compressed), (4, 5, true));
        assert_eq!((command.source, command.cell_offset, command.columns, command.rows), ([1, 2, 3, 4], [5, 6], 7, 8));
        assert_eq!((command.z, command.keep_cursor, command.quiet, command.more), (-9, true, 2, true));
        assert!(!command.only_chunk_keys);
        assert!(parse(b"m=0,q=1").unwrap().only_chunk_keys);
        assert!(parse(b"i=x").is_none());
        assert!(parse(b"i").is_none());
    }

    #[test]
    fn transmit_and_display_png_answers_ok_and_marks_whole_cells() {
        let mut harness = Harness::new();
        let (reply, output) = harness.send("a=T,f=100,i=31", encode(&png(25, 30)).as_bytes());
        assert_eq!(reply.as_deref(), Some("\x1b_Gi=31;OK\x1b\\"));
        assert_eq!(output, "\x1b]7771;2;3;0;brisa:image/1/\x07");
        let stored = harness.store.get(1).unwrap();
        assert_eq!((stored.width, stored.height), (25, 30));
        assert_eq!((stored.columns, stored.rows), (2.5, 1.5));
    }

    #[test]
    fn raw_rgb_and_rgba_need_their_size_and_enough_data() {
        let mut harness = Harness::new();
        let rgb = encode(&[255, 0, 0, 0, 255, 0]);
        let (reply, output) = harness.send("a=T,f=24,s=2,v=1,i=1", rgb.as_bytes());
        assert_eq!(reply.as_deref(), Some("\x1b_Gi=1;OK\x1b\\"));
        assert!(output.contains("7771;1;1;0;"));
        assert_eq!(harness.store.get(1).unwrap().rgba, vec![255, 0, 0, 255, 0, 255, 0, 255]);
        let (reply, _) = harness.send("a=T,f=32,s=2,v=1,i=2", rgb.as_bytes());
        assert_eq!(reply.as_deref(), Some("\x1b_Gi=2;ENODATA:not enough image data\x1b\\"));
        let (reply, _) = harness.send("a=T,f=32,i=3", rgb.as_bytes());
        assert!(reply.unwrap().contains("EINVAL"));
    }

    #[test]
    fn zlib_compressed_data_is_inflated() {
        let pixels = [1u8, 2, 3, 4].repeat(6);
        let compressed = miniz_oxide::deflate::compress_to_vec_zlib(&pixels, 6);
        let mut harness = Harness::new();
        let (reply, _) = harness.send("a=T,f=32,s=3,v=2,o=z,i=5", encode(&compressed).as_bytes());
        assert_eq!(reply.as_deref(), Some("\x1b_Gi=5;OK\x1b\\"));
        assert_eq!(harness.store.get(1).unwrap().rgba, pixels);
    }

    #[test]
    fn chunks_are_joined_until_the_last_one() {
        let data = encode(&png(8, 8));
        let (first, second) = data.as_bytes().split_at(8);
        let mut harness = Harness::new();
        assert_eq!(harness.send("a=T,f=100,i=4,m=1", first), (None, String::new()));
        let (reply, output) = harness.send("m=0", second);
        assert_eq!(reply.as_deref(), Some("\x1b_Gi=4;OK\x1b\\"));
        assert!(output.starts_with("\x1b]7771;1;1;0;"));
    }

    #[test]
    fn a_new_command_drops_an_unfinished_transmission() {
        let mut harness = Harness::new();
        harness.send("a=T,f=100,i=4,m=1", b"iVBORw0K");
        let (reply, _) = harness.send("a=p,i=4", b"");
        assert_eq!(reply.as_deref(), Some("\x1b_Gi=4;ENOENT:no image with this id or number\x1b\\"));
    }

    #[test]
    fn queries_check_the_data_without_keeping_it() {
        let mut harness = Harness::new();
        let (reply, output) = harness.send("a=q,i=31,s=1,v=1,t=d,f=24", b"AAAA");
        assert_eq!(reply.as_deref(), Some("\x1b_Gi=31;OK\x1b\\"));
        assert!(output.is_empty());
        assert!(!harness.store.contains(1));
        assert_eq!(harness.send("a=q,s=1,v=1,f=24", b"AAAA").0, None);
    }

    #[test]
    fn quiet_levels_hide_answers() {
        let mut harness = Harness::new();
        assert_eq!(harness.send("a=T,f=24,s=1,v=1,i=1,q=1", b"AAAA").0, None);
        assert!(harness.send("a=p,i=9,q=1", b"").0.is_some());
        assert_eq!(harness.send("a=p,i=9,q=2", b"").0, None);
    }

    #[test]
    fn transmit_then_put_places_the_same_image_again() {
        let mut harness = Harness::new();
        let (reply, output) = harness.send("a=t,f=100,i=2", encode(&png(20, 20)).as_bytes());
        assert_eq!(reply.as_deref(), Some("\x1b_Gi=2;OK\x1b\\"));
        assert!(output.is_empty());
        let (reply, output) = harness.send("a=p,i=2,p=5,c=4,C=1", b"");
        assert_eq!(reply.as_deref(), Some("\x1b_Gi=2,p=5;OK\x1b\\"));
        assert_eq!(output, "\x1b]7771;2;4;1;brisa:image/1/\x07");
        let (_, output) = harness.send("a=p,i=2,p=5", b"");
        assert!(output.contains("brisa:image/2/"));
        assert!(!harness.store.contains(1), "putting the same placement again replaces it");
    }

    #[test]
    fn numbers_get_an_id_from_the_terminal_and_put_finds_the_newest() {
        let mut harness = Harness::new();
        let (reply, _) = harness.send("a=t,f=24,s=1,v=1,I=13", b"AAAA");
        assert_eq!(reply.as_deref(), Some("\x1b_Gi=1,I=13;OK\x1b\\"));
        let (reply, _) = harness.send("a=t,f=24,s=1,v=1,I=13", b"AAAA");
        assert_eq!(reply.as_deref(), Some("\x1b_Gi=2,I=13;OK\x1b\\"));
        let (reply, _) = harness.send("a=p,I=13", b"");
        assert_eq!(reply.as_deref(), Some("\x1b_Gi=2,I=13;OK\x1b\\"));
    }

    #[test]
    fn deleting_removes_placements_and_uppercase_frees_the_image() {
        let mut harness = Harness::new();
        harness.send("a=T,f=24,s=1,v=1,i=1", b"AAAA");
        harness.send("a=T,f=24,s=1,v=1,i=2", b"AAAA");
        harness.send("a=d,d=i,i=1", b"");
        assert!(!harness.store.contains(1) && harness.store.contains(2));
        assert!(harness.send("a=p,i=1", b"").1.contains("7771"), "lowercase keeps the image");
        harness.send("a=d,d=A", b"");
        assert!(!harness.store.contains(2) && !harness.store.contains(3));
        assert!(harness.send("a=p,i=1", b"").0.unwrap().contains("ENOENT"));
    }

    #[test]
    fn deleting_by_z_index_and_id_range() {
        let mut harness = Harness::new();
        harness.send("a=T,f=24,s=1,v=1,i=1,z=-1", b"AAAA");
        harness.send("a=T,f=24,s=1,v=1,i=2,z=5", b"AAAA");
        harness.send("a=T,f=24,s=1,v=1,i=3", b"AAAA");
        harness.send("a=d,d=z,z=5", b"");
        assert!(harness.store.contains(1) && !harness.store.contains(2) && harness.store.contains(3));
        harness.send("a=d,d=R,x=1,y=1", b"");
        assert!(!harness.store.contains(1) && harness.store.contains(3));
    }

    #[test]
    fn images_without_an_id_go_away_with_their_placement() {
        let mut harness = Harness::new();
        harness.send("a=T,f=24,s=1,v=1", b"AAAA");
        harness.send("a=d", b"");
        assert!(harness.graphics.screens[0].images.is_empty());
    }

    #[test]
    fn the_alternate_screen_has_its_own_images() {
        let mut harness = Harness::new();
        harness.send("a=t,f=24,s=1,v=1,i=1", b"AAAA");
        harness.graphics.use_screen(true, &mut harness.store);
        assert!(harness.send("a=p,i=1", b"").0.unwrap().contains("ENOENT"));
        harness.send("a=T,f=24,s=1,v=1,i=1", b"AAAA");
        assert!(harness.store.contains(1));
        harness.graphics.use_screen(false, &mut harness.store);
        assert!(!harness.store.contains(1));
        assert!(harness.send("a=p,i=1", b"").0.unwrap().ends_with("OK\x1b\\"));
    }

    #[test]
    fn sizes_in_cells_scale_and_keep_the_aspect_when_only_one_is_given() {
        let pixels = RgbaImage::from_pixel(200, 100, image::Rgba([0, 0, 0, 255]));
        let shown = render(&pixels, &Command { columns: 10, ..Command::default() }, &GEOMETRY).unwrap();
        assert_eq!((shown.columns, shown.rows), (10, 3));
        assert_eq!((shown.image.width, shown.image.height), (100, 50));
        let shown = render(&pixels, &Command { columns: 4, rows: 4, ..Command::default() }, &GEOMETRY).unwrap();
        assert_eq!((shown.columns, shown.rows), (4, 4));
        assert_eq!((shown.image.columns, shown.image.rows), (4.0, 4.0));
        let shown = render(&pixels, &Command { source: [50, 0, 100, 0], ..Command::default() }, &GEOMETRY).unwrap();
        assert_eq!((shown.image.width, shown.image.height, shown.columns, shown.rows), (100, 100, 10, 5));
        assert!(render(&pixels, &Command { source: [200, 0, 0, 0], ..Command::default() }, &GEOMETRY).is_err());
    }

    #[test]
    fn a_pixel_offset_pads_the_picture_inside_its_first_cell() {
        let pixels = RgbaImage::from_pixel(10, 20, image::Rgba([255, 255, 255, 255]));
        let shown = render(&pixels, &Command { cell_offset: [5, 4], ..Command::default() }, &GEOMETRY).unwrap();
        assert_eq!((shown.columns, shown.rows), (2, 2));
        assert_eq!((shown.image.width, shown.image.height), (15, 24));
        assert_eq!(shown.image.rgba[3], 0);
        let inside = ((4 * 15 + 5) * 4 + 3) as usize;
        assert_eq!(shown.image.rgba[inside], 255);
    }

    #[test]
    fn huge_sizes_stay_bounded() {
        let pixels = RgbaImage::from_pixel(2, 2, image::Rgba([0, 0, 0, 255]));
        let shown = render(&pixels, &Command { columns: u32::MAX, rows: u32::MAX, ..Command::default() }, &GEOMETRY).unwrap();
        assert!(shown.rows <= 96 && shown.columns <= 320);
        assert!(shown.image.width <= images::MAX_TEXTURE_SIDE && shown.image.height <= images::MAX_TEXTURE_SIDE);
    }

    #[test]
    fn files_are_read_and_temporary_files_must_be_named_and_are_removed() {
        let folder = std::env::temp_dir().join(format!("brisa-kitty-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("picture.png");
        std::fs::write(&file, png(4, 4)).unwrap();
        let mut harness = Harness::new();
        let (reply, _) = harness.send("a=T,t=f,f=100,i=1", encode(file.to_string_lossy().as_bytes()).as_bytes());
        assert_eq!(reply.as_deref(), Some("\x1b_Gi=1;OK\x1b\\"));
        assert!(file.exists());
        let (reply, _) = harness.send("a=T,t=t,f=100,i=2", encode(file.to_string_lossy().as_bytes()).as_bytes());
        assert!(reply.unwrap().contains("EINVAL"));
        let temporary = folder.join("tty-graphics-protocol-1.png");
        std::fs::File::create(&temporary).unwrap().write_all(&png(4, 4)).unwrap();
        let (reply, _) = harness.send("a=T,t=t,f=100,i=3", encode(temporary.to_string_lossy().as_bytes()).as_bytes());
        assert_eq!(reply.as_deref(), Some("\x1b_Gi=3;OK\x1b\\"));
        assert!(!temporary.exists());
        let (reply, _) = harness.send("a=T,t=f,f=100,i=4", encode(folder.to_string_lossy().as_bytes()).as_bytes());
        assert!(reply.unwrap().contains("EBADF"));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn files_on_other_computers_are_refused() {
        let file = std::env::temp_dir().canonicalize().unwrap().join(format!("brisa-kitty-share-{}.png", std::process::id()));
        std::fs::write(&file, png(4, 4)).unwrap();
        let local = file.to_string_lossy().trim_start_matches(r"\\?\").to_string();
        let shared = format!(r"localhost\{}", local.replacen(':', "$", 1));
        let mut harness = Harness::new();
        let (reply, _) = harness.send("a=T,t=f,f=100,i=1", encode(local.as_bytes()).as_bytes());
        assert_eq!(reply.as_deref(), Some("\x1b_Gi=1;OK\x1b\\"));
        for path in [format!(r"\\{shared}"), format!(r"\\?\UNC\{shared}"), format!(r"\??\UNC\{shared}"), format!("//{shared}")] {
            let (reply, _) = harness.send("a=T,t=f,f=100,i=2", encode(path.as_bytes()).as_bytes());
            assert!(reply.unwrap().contains("EBADF"), "{path}");
        }
        std::fs::remove_file(&file).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn device_and_kernel_files_are_refused() {
        assert!(sensitive(Path::new("/dev/zero")));
        assert!(sensitive(Path::new("/proc/self/environ")));
        assert!(!sensitive(Path::new("/dev/shm/tty-graphics-protocol")));
        let mut harness = Harness::new();
        let (reply, _) = harness.send("a=T,t=f,f=100,i=1", encode(b"/dev/zero").as_bytes());
        assert!(reply.unwrap().contains("EBADF"));
    }

    #[cfg(unix)]
    #[test]
    fn shared_memory_is_read_and_unlinked() {
        let name = format!("/brisa-kitty-{}", std::process::id());
        let pixels = [9u8, 8, 7, 255];
        let c_name = std::ffi::CString::new(name.clone()).unwrap();
        unsafe {
            let descriptor = libc::shm_open(c_name.as_ptr(), libc::O_CREAT | libc::O_RDWR, 0o600);
            assert!(descriptor >= 0);
            assert_eq!(libc::ftruncate(descriptor, pixels.len() as libc::off_t), 0);
            let mapping = libc::mmap(std::ptr::null_mut(), pixels.len(), libc::PROT_WRITE, libc::MAP_SHARED, descriptor, 0);
            assert_ne!(mapping, libc::MAP_FAILED);
            std::ptr::copy_nonoverlapping(pixels.as_ptr(), mapping as *mut u8, pixels.len());
            libc::munmap(mapping, pixels.len());
            libc::close(descriptor);
        }
        let mut harness = Harness::new();
        let (reply, _) = harness.send("a=T,t=s,f=32,s=1,v=1,i=1", encode(name.as_bytes()).as_bytes());
        assert_eq!(reply.as_deref(), Some("\x1b_Gi=1;OK\x1b\\"));
        assert_eq!(harness.store.get(1).unwrap().rgba, pixels);
        assert!(unsafe { libc::shm_open(c_name.as_ptr(), libc::O_RDONLY, 0) } < 0);
    }

    #[test]
    fn placeholder_cells_decode_image_placement_row_and_column() {
        use crate::emulator::Rgb;
        let found = placeholder(&['\u{0305}', '\u{030D}'], Color::Rgb(Rgb { r: 0, g: 1, b: 2 }), Some(Color::Indexed(5))).unwrap();
        assert_eq!(found, Placeholder { image: 258, placement: 5, row: Some(0), column: Some(1) });
        let high = placeholder(&['\u{0305}', '\u{0305}', '\u{030E}'], Color::Indexed(9), None).unwrap();
        assert_eq!((high.image, high.row, high.column), (2 << 24 | 9, Some(0), Some(0)));
        assert_eq!(placeholder(&[], Color::Indexed(42), None).unwrap().row, None);
        assert!(placeholder(&[], Color::Indexed(256), None).is_none());
        assert!(placeholder(&[], Color::Indexed(0), None).is_none());
        assert_eq!(diacritic(Some(&'\u{1D244}')), Some(296));
        assert_eq!(diacritic(Some(&'a')), None);
    }

    #[test]
    fn random_commands_never_panic_and_stay_within_bounds() {
        const KEYS: &[u8] = b"atfmiIpsvSOoxywhXYcrzCUdq";
        const VALUES: [&str; 12] = ["0", "1", "2", "T", "t", "p", "d", "q", "z", "100", "4294967295", "-2147483648"];
        let mut seed: u64 = 0x2545_f491_4f6c_dd1d;
        let mut next = move |limit: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % limit as u64) as usize
        };
        let mut harness = Harness::new();
        let payloads = [encode(&png(3, 2)), "AAAA".to_string(), String::new(), "!!".to_string(), encode(b"/dev/zero")];
        for _ in 0..3000 {
            let control: Vec<String> =
                (0..next(6)).map(|_| format!("{}={}", KEYS[next(KEYS.len())] as char, VALUES[next(VALUES.len())])).collect();
            let payload = payloads[next(payloads.len())].clone();
            let (_, output) = harness.send(&control.join(","), payload.as_bytes());
            for mark in output.split("\x1b]7771;").skip(1) {
                let fields: Vec<usize> = mark.split(';').take(2).map(|field| field.parse().unwrap()).collect();
                assert!(fields[0] <= 96 && fields[1] <= 320, "{mark:?}");
            }
        }
    }

    fn rgba(pixels: &[[u8; 4]]) -> String {
        encode(&pixels.concat())
    }

    const RED: [u8; 4] = [255, 0, 0, 255];
    const GREEN: [u8; 4] = [0, 255, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];

    impl Harness {
        fn image(&self, id: u32) -> &Image {
            &self.graphics.screens[0].images[&id]
        }

        fn frame(&self, id: u32, number: usize) -> Vec<u8> {
            self.image(id).frames[number - 1].pixels.as_raw().clone()
        }

        fn shown(&self, store: u64) -> Vec<u8> {
            self.store.get(store).unwrap().rgba.clone()
        }

        fn animate(&mut self, now: Instant) -> bool {
            self.graphics.animate(now, &mut self.store)
        }
    }

    #[test]
    fn frames_are_painted_over_a_background_color_or_a_base_frame() {
        let mut harness = Harness::new();
        harness.send("a=t,f=32,s=2,v=1,i=1", rgba(&[RED, RED]).as_bytes());
        let (reply, _) = harness.send("a=f,i=1,f=32,s=1,v=1,x=1,Y=65535", rgba(&[GREEN]).as_bytes());
        assert_eq!(reply.as_deref(), Some("\x1b_Gi=1;OK\x1b\\"));
        assert_eq!(harness.frame(1, 2), [BLUE, GREEN].concat());
        harness.send("a=f,i=1,f=32,s=1,v=1,c=1,z=100", rgba(&[[0, 0, 0, 0]]).as_bytes());
        assert_eq!(harness.frame(1, 3), [RED, RED].concat(), "alpha blending keeps what is under transparent pixels");
        harness.send("a=f,i=1,f=32,s=1,v=1,r=3,X=1,z=-1", rgba(&[[0, 0, 0, 0]]).as_bytes());
        assert_eq!(harness.frame(1, 3), [[0, 0, 0, 0], RED].concat(), "overwrite replaces the pixels");
        let gaps: Vec<u32> = harness.image(1).frames.iter().map(|frame| frame.gap).collect();
        assert_eq!(gaps, [0, DEFAULT_GAP, 0]);
    }

    #[test]
    fn frames_need_an_existing_image_and_frame() {
        let mut harness = Harness::new();
        harness.send("a=t,f=32,s=1,v=1,i=1", rgba(&[RED]).as_bytes());
        assert!(harness.send("a=f,i=9,f=32,s=1,v=1", rgba(&[RED]).as_bytes()).0.unwrap().contains("ENOENT:no image"));
        assert!(harness.send("a=f,i=1,f=32,s=1,v=1,r=2", rgba(&[RED]).as_bytes()).0.unwrap().contains("ENOENT:no frame"));
        assert!(harness.send("a=f,i=1,f=32,s=1,v=1,c=5", rgba(&[RED]).as_bytes()).0.unwrap().contains("ENOENT:no frame"));
        assert!(harness.send("a=a,i=1,c=3", b"").0.unwrap().contains("ENOENT:no frame"));
        assert_eq!(harness.image(1).frames.len(), 1);
    }

    #[test]
    fn frame_data_can_arrive_in_chunks() {
        let mut harness = Harness::new();
        harness.send("a=t,f=32,s=1,v=1,i=1", rgba(&[RED]).as_bytes());
        let data = rgba(&[GREEN]);
        let (first, second) = data.as_bytes().split_at(4);
        assert_eq!(harness.send("a=f,i=1,f=32,s=1,v=1,m=1", first).0, None);
        assert_eq!(harness.send("m=0", second).0.as_deref(), Some("\x1b_Gi=1;OK\x1b\\"));
        assert_eq!(harness.frame(1, 2), GREEN);
    }

    #[test]
    fn a_running_animation_shows_each_frame_for_its_gap_and_loops() {
        let mut harness = Harness::new();
        harness.send("a=T,f=32,s=1,v=1,i=1", rgba(&[RED]).as_bytes());
        harness.send("a=f,i=1,f=32,s=1,v=1,z=100", rgba(&[GREEN]).as_bytes());
        harness.send("a=a,i=1,r=1,z=50", b"");
        let start = Instant::now();
        assert_eq!(harness.graphics.next_frame(start), None, "stopped until the program starts it");
        harness.send("a=a,i=1,s=3", b"");
        assert_eq!(harness.graphics.next_frame(start), Some(start));
        assert!(!harness.animate(start));
        assert_eq!(harness.graphics.next_frame(start), Some(start + Duration::from_millis(50)));
        assert!(!harness.animate(start + Duration::from_millis(49)));
        assert!(harness.animate(start + Duration::from_millis(50)));
        assert_eq!(harness.shown(1), GREEN);
        assert!(harness.animate(start + Duration::from_millis(150)));
        assert_eq!(harness.shown(1), RED);
        assert!(!harness.animate(start + Duration::from_millis(160)));
        harness.send("a=a,i=1,s=1", b"");
        assert_eq!(harness.graphics.next_frame(start), None);
    }

    #[test]
    fn gapless_frames_are_skipped_and_animations_without_placements_wait() {
        let mut harness = Harness::new();
        harness.send("a=t,f=32,s=1,v=1,i=1", rgba(&[RED]).as_bytes());
        harness.send("a=f,i=1,f=32,s=1,v=1,z=-1", rgba(&[GREEN]).as_bytes());
        harness.send("a=f,i=1,f=32,s=1,v=1,z=30", rgba(&[BLUE]).as_bytes());
        harness.send("a=a,i=1,s=3", b"");
        let start = Instant::now();
        assert_eq!(harness.graphics.next_frame(start), None, "nothing to animate until it is placed");
        harness.send("a=p,i=1", b"");
        harness.animate(start);
        assert!(harness.animate(start));
        assert_eq!(harness.shown(1), BLUE, "the root frame has no gap and the green one is gapless");
    }

    #[test]
    fn loops_end_on_the_root_frame() {
        let mut harness = Harness::new();
        harness.send("a=T,f=32,s=1,v=1,i=1", rgba(&[RED]).as_bytes());
        harness.send("a=f,i=1,f=32,s=1,v=1", rgba(&[GREEN]).as_bytes());
        harness.send("a=a,i=1,r=1,z=40,s=3,v=2", b"");
        let start = Instant::now();
        harness.animate(start);
        assert!(harness.animate(start + Duration::from_millis(40)));
        assert_eq!(harness.shown(1), GREEN);
        assert!(harness.animate(start + Duration::from_millis(80)));
        assert_eq!(harness.shown(1), RED);
        assert_eq!(harness.graphics.next_frame(start), None);
    }

    #[test]
    fn loading_mode_waits_on_the_last_frame_for_more() {
        let mut harness = Harness::new();
        harness.send("a=T,f=32,s=1,v=1,i=1", rgba(&[RED]).as_bytes());
        harness.send("a=f,i=1,f=32,s=1,v=1", rgba(&[GREEN]).as_bytes());
        harness.send("a=a,i=1,r=1,z=40,s=2", b"");
        let start = Instant::now();
        harness.animate(start);
        assert!(harness.animate(start + Duration::from_millis(40)));
        assert_eq!(harness.graphics.next_frame(start), None);
        assert!(!harness.animate(start + Duration::from_millis(500)));
        harness.send("a=f,i=1,f=32,s=1,v=1", rgba(&[BLUE]).as_bytes());
        let later = start + Duration::from_secs(1);
        assert_eq!(harness.graphics.next_frame(later), Some(start + Duration::from_millis(80)), "the green frame's time is already up");
        assert!(harness.animate(later));
        assert_eq!(harness.shown(1), BLUE);
    }

    #[test]
    fn choosing_the_current_frame_redraws_every_placement() {
        let mut harness = Harness::new();
        harness.send("a=T,f=32,s=1,v=1,i=1", rgba(&[RED]).as_bytes());
        harness.send("a=p,i=1,p=2,U=1", b"");
        harness.send("a=f,i=1,f=32,s=1,v=1", rgba(&[GREEN]).as_bytes());
        let (reply, _) = harness.send("a=a,i=1,c=2", b"");
        assert_eq!(reply.as_deref(), Some("\x1b_Gi=1;OK\x1b\\"));
        assert_eq!(harness.shown(1), GREEN);
        let virtual_placement = harness.store.virtual_image(1, 2).unwrap();
        assert!(harness.store.get(virtual_placement).unwrap().rgba.chunks(4).any(|pixel| pixel == GREEN));
        harness.send("a=f,i=1,f=32,s=1,v=1,r=2,X=1", rgba(&[BLUE]).as_bytes());
        assert_eq!(harness.shown(1), BLUE, "editing the frame on screen shows the change");
    }

    #[test]
    fn composing_copies_a_rectangle_between_frames() {
        let mut harness = Harness::new();
        harness.send("a=T,f=32,s=2,v=1,i=1", rgba(&[RED, RED]).as_bytes());
        harness.send("a=f,i=1,f=32,s=2,v=1", rgba(&[GREEN, BLUE]).as_bytes());
        let (reply, _) = harness.send("a=c,i=1,r=2,c=1,X=1,w=1,h=1,C=1", b"");
        assert_eq!(reply.as_deref(), Some("\x1b_Gi=1;OK\x1b\\"));
        assert_eq!(harness.frame(1, 1), [BLUE, RED].concat());
        assert_eq!(harness.shown(1), [BLUE, RED].concat());
        harness.send("a=c,i=1,r=1,c=1,x=1", b"");
        assert_eq!(harness.frame(1, 1), [BLUE, BLUE].concat(), "a frame can be composed onto itself");
        assert!(harness.send("a=c,i=1,r=1,c=2,X=2", b"").0.unwrap().contains("EINVAL"));
        assert!(harness.send("a=c,i=1,r=3,c=1", b"").0.unwrap().contains("ENOENT"));
    }

    #[test]
    fn deleting_by_position_asks_the_core_about_the_placements_it_may_hit() {
        let mut harness = Harness::new();
        harness.send("a=T,f=32,s=1,v=1,i=1", rgba(&[RED]).as_bytes());
        harness.send("a=T,f=32,s=1,v=1,i=2,z=5", rgba(&[RED]).as_bytes());
        harness.send("a=p,i=2,U=1,z=5", b"");
        let (_, output) = harness.send("a=d,d=p,x=3,y=2", b"");
        let (head, links) = output.strip_suffix('\x07').unwrap().rsplit_once(';').unwrap();
        assert_eq!(head, "\x1b]7772;0;p;3;2");
        let mut links: Vec<&str> = links.split(',').collect();
        links.sort_unstable();
        assert_eq!(links, ["brisa:image/1/", "brisa:image/2/"], "virtual placements are never on the grid");
        assert_eq!(harness.send("a=d,d=Q,x=1,y=1,z=5", b"").1, "\x1b]7772;1;p;1;1;brisa:image/2/\x07");
        assert!(harness.send("a=d,d=c", b"").1.starts_with("\x1b]7772;0;c;0;0;"));
        assert_eq!(harness.send("a=d,d=q,z=9", b"").1, "", "nothing to ask when no placement has that z-index");
    }

    #[test]
    fn placements_found_by_the_core_are_removed_and_uppercase_frees_the_image() {
        let mut harness = Harness::new();
        harness.send("a=T,f=32,s=1,v=1,i=1", rgba(&[RED]).as_bytes());
        harness.send("a=T,f=32,s=1,v=1,i=2", rgba(&[RED]).as_bytes());
        harness.send("a=T,f=32,s=1,v=1", rgba(&[RED]).as_bytes());
        harness.graphics.remove_placements(&[1], false, &mut harness.store);
        assert!(!harness.store.contains(1) && harness.store.contains(2));
        assert!(harness.graphics.screens[0].images.contains_key(&1), "lowercase keeps the image");
        harness.graphics.remove_placements(&[2, 3], true, &mut harness.store);
        assert_eq!(harness.graphics.screens[0].images.keys().collect::<Vec<_>>(), [&1]);
    }

    #[test]
    fn virtual_placements_touch_no_cell_and_fit_the_picture_centered() {
        let mut harness = Harness::new();
        harness.send("a=t,f=100,i=7", encode(&png(40, 20)).as_bytes());
        let (reply, output) = harness.send("a=p,U=1,i=7,c=4,r=4", b"");
        assert_eq!(reply.as_deref(), Some("\x1b_Gi=7;OK\x1b\\"));
        assert!(output.is_empty());
        let stored = harness.store.virtual_image(7, 0).expect("virtual placement");
        let picture = harness.store.get(stored).unwrap();
        assert_eq!((picture.columns, picture.rows), (4.0, 4.0));
        assert_eq!((picture.width, picture.height), (40, 80));
        assert_eq!(picture.rgba[3], 0, "centered vertically, so the top is transparent");
        harness.send("a=p,U=1,i=7,c=2,r=1", b"");
        assert!(!harness.store.contains(stored), "a new virtual placement replaces the old one");
        let newest = harness.store.virtual_image(7, 0).unwrap();
        harness.send("a=d,d=i,i=7", b"");
        assert!(harness.store.virtual_image(7, 0).is_none() && !harness.store.contains(newest));
    }
}
