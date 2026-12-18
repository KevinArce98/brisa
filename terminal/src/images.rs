use std::collections::{HashMap, VecDeque};
use std::io::Cursor;
use std::sync::Arc;
use std::time::Instant;

use base64::Engine;
use base64::alphabet;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use image::imageops::FilterType;
use image::{ImageReader, Limits};

use crate::kitty_graphics::KittyGraphics;

pub const IMAGE_URI: &str = "brisa:image/";
const STORE_BUDGET: usize = 256 * 1024 * 1024;
pub(crate) const MAX_TEXTURE_SIDE: u32 = 4096;
const MAX_SOURCE_SIDE: u32 = 16_384;
const MAX_DECODE_BYTES: u64 = 256 * 1024 * 1024;
pub(crate) const MAX_RGBA_BYTES: u64 = 128 * 1024 * 1024;
pub(crate) const MAX_SCREENS_TALL: f32 = 4.0;

pub(crate) const LENIENT_BASE64: GeneralPurpose =
    GeneralPurpose::new(&alphabet::STANDARD, GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent));

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geometry {
    pub columns: usize,
    pub lines: usize,
    pub cell_width: f32,
    pub cell_height: f32,
    pub scale: f32,
}

pub struct StoredImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub columns: f32,
    pub rows: f32,
}

#[derive(Default)]
pub struct ImageStore {
    images: HashMap<u64, Arc<StoredImage>>,
    virtual_placements: HashMap<(u32, u32), u64>,
    order: VecDeque<u64>,
    bytes: usize,
    next_id: u64,
}

impl ImageStore {
    pub fn get(&self, id: u64) -> Option<Arc<StoredImage>> {
        self.images.get(&id).cloned()
    }

    pub fn contains(&self, id: u64) -> bool {
        self.images.contains_key(&id)
    }

    pub(crate) fn remove(&mut self, id: u64) {
        if let Some(removed) = self.images.remove(&id) {
            self.bytes -= removed.rgba.len();
            self.order.retain(|known| *known != id);
            self.virtual_placements.retain(|_, stored| *stored != id);
        }
    }

    pub(crate) fn set_virtual(&mut self, image: u32, placement: u32, id: u64) {
        if self.images.contains_key(&id) {
            self.virtual_placements.insert((image, placement), id);
        }
    }

    pub fn virtual_image(&self, image: u32, placement: u32) -> Option<u64> {
        if placement != 0 {
            return self.virtual_placements.get(&(image, placement)).copied();
        }
        self.virtual_placements.iter().filter(|((known, _), _)| *known == image).map(|(_, id)| *id).max()
    }

    pub(crate) fn replace(&mut self, id: u64, image: StoredImage) {
        if let Some(slot) = self.images.get_mut(&id) {
            self.bytes = self.bytes - slot.rgba.len() + image.rgba.len();
            *slot = Arc::new(image);
        }
    }

    pub(crate) fn insert(&mut self, image: StoredImage) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        self.bytes += image.rgba.len();
        self.images.insert(id, Arc::new(image));
        self.order.push_back(id);
        while self.bytes > STORE_BUDGET && self.order.len() > 1 {
            if let Some(oldest) = self.order.pop_front()
                && let Some(removed) = self.images.remove(&oldest)
            {
                self.bytes -= removed.rgba.len();
                self.virtual_placements.retain(|_, stored| *stored != oldest);
            }
        }
        id
    }
}

#[derive(Default)]
pub struct Images {
    pub store: ImageStore,
    kitty: KittyGraphics,
}

impl Images {
    pub fn kitty_command(&mut self, body: &[u8], geometry: &Geometry, output: &mut Vec<u8>) -> Option<Vec<u8>> {
        self.kitty.handle(body, geometry, &mut self.store, output)
    }

    pub fn take_kitty_changes(&mut self) -> bool {
        self.kitty.take_changed()
    }

    pub fn use_screen(&mut self, alternate: bool) {
        self.kitty.use_screen(alternate, &mut self.store);
    }

    pub fn reset(&mut self) {
        self.kitty.reset(&mut self.store);
    }

    pub fn next_frame(&self, now: Instant) -> Option<Instant> {
        self.kitty.next_frame(now)
    }

    pub fn animate(&mut self, now: Instant) -> bool {
        self.kitty.animate(now, &mut self.store)
    }

    pub fn delete_placements(&mut self, links: &[String], free: bool) {
        let ids: Vec<u64> = links.iter().filter_map(|link| link.strip_prefix(IMAGE_URI)?.strip_suffix('/')?.parse().ok()).collect();
        self.kitty.remove_placements(&ids, free, &mut self.store);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Dimension {
    Auto,
    Cells(f32),
    Pixels(f32),
    Percent(f32),
}

fn dimension(text: Option<&str>) -> Dimension {
    let Some(text) = text.map(str::trim).filter(|text| !text.is_empty() && *text != "auto") else {
        return Dimension::Auto;
    };
    let parse = |number: &str| number.parse::<f32>().ok().filter(|value| value.is_finite() && *value > 0.0);
    if let Some(number) = text.strip_suffix("px") {
        parse(number).map_or(Dimension::Auto, Dimension::Pixels)
    } else if let Some(number) = text.strip_suffix('%') {
        parse(number).map_or(Dimension::Auto, |value| Dimension::Percent(value.min(100.0)))
    } else {
        parse(text).map_or(Dimension::Auto, Dimension::Cells)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub columns: usize,
    pub rows: usize,
    pub width: f32,
    pub height: f32,
}

fn resolve(dimension: Dimension, cell: f32, available: f32, scale: f32) -> Option<f32> {
    match dimension {
        Dimension::Auto => None,
        Dimension::Cells(cells) => Some(cells * cell),
        Dimension::Pixels(pixels) => Some(pixels * scale),
        Dimension::Percent(percent) => Some(available * percent / 100.0),
    }
}

fn layout(natural: (u32, u32), width: Dimension, height: Dimension, preserve: bool, geometry: &Geometry) -> Placement {
    let available_width = geometry.columns as f32 * geometry.cell_width;
    let available_height = geometry.lines as f32 * geometry.cell_height;
    let natural_width = natural.0.max(1) as f32 * geometry.scale;
    let natural_height = natural.1.max(1) as f32 * geometry.scale;
    let aspect = natural_width / natural_height;

    let requested_width = resolve(width, geometry.cell_width, available_width, geometry.scale);
    let requested_height = resolve(height, geometry.cell_height, available_height, geometry.scale);
    let (mut width, mut height) = match (requested_width, requested_height) {
        (None, None) => (natural_width, natural_height),
        (Some(width), None) if preserve => (width, width / aspect),
        (None, Some(height)) if preserve => (height * aspect, height),
        (Some(width), None) => (width, natural_height),
        (None, Some(height)) => (natural_width, height),
        (Some(width), Some(height)) if preserve => {
            let fit = (width / natural_width).min(height / natural_height);
            (natural_width * fit, natural_height * fit)
        }
        (Some(width), Some(height)) => (width, height),
    };
    let tallest = geometry.lines.max(1) as f32 * geometry.cell_height * MAX_SCREENS_TALL;
    if !width.is_finite() {
        width = available_width;
    }
    if !height.is_finite() {
        height = tallest;
    }
    if width > available_width {
        let shrink = available_width / width;
        width = available_width;
        if preserve {
            height *= shrink;
        }
    }
    if height > tallest {
        let shrink = tallest / height;
        height = tallest;
        if preserve {
            width *= shrink;
        }
    }
    width = width.max(1.0);
    height = height.max(1.0);
    let most_rows = (geometry.lines.max(1) as f32 * MAX_SCREENS_TALL).ceil() as usize;
    Placement {
        columns: ((width / geometry.cell_width).ceil() as usize).clamp(1, geometry.columns.max(1)),
        rows: ((height / geometry.cell_height).ceil() as usize).clamp(1, most_rows),
        width,
        height,
    }
}

pub fn image_uri(id: u64, row: usize) -> String {
    format!("{IMAGE_URI}{id}/{row}")
}

pub fn parse_image_uri(uri: &str) -> Option<(u64, usize)> {
    let (id, row) = uri.strip_prefix(IMAGE_URI)?.split_once('/')?;
    Some((id.parse().ok()?, row.parse().ok()?))
}

fn reservation(id: u64, placement: &Placement, keep_cursor: bool) -> Vec<u8> {
    let mut bytes = Vec::new();
    if keep_cursor {
        bytes.extend_from_slice(b"\x1b7");
    }
    let blank = " ".repeat(placement.columns);
    for row in 0..placement.rows {
        bytes.extend_from_slice(format!("\x1b]8;id=brisa-image-{id}-{row};{}\x07", image_uri(id, row)).as_bytes());
        bytes.extend_from_slice(blank.as_bytes());
        bytes.extend_from_slice(b"\x1b]8;;\x07");
        if row + 1 < placement.rows {
            bytes.extend_from_slice(format!("\x1b[{}D\x1bD", placement.columns).as_bytes());
        }
    }
    if keep_cursor {
        bytes.extend_from_slice(b"\x1b8");
    }
    bytes
}

pub(crate) fn fits_in_memory(width: u32, height: u32) -> bool {
    width <= MAX_SOURCE_SIDE && height <= MAX_SOURCE_SIDE && u64::from(width) * u64::from(height) * 4 <= MAX_RGBA_BYTES
}

pub(crate) fn decode(bytes: &[u8]) -> Option<image::RgbaImage> {
    let (width, height) = ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?.into_dimensions().ok()?;
    if !fits_in_memory(width, height) {
        return None;
    }
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SOURCE_SIDE);
    limits.max_image_height = Some(MAX_SOURCE_SIDE);
    limits.max_alloc = Some(MAX_DECODE_BYTES);
    reader.limits(limits);
    Some(reader.decode().ok()?.to_rgba8())
}

#[derive(Debug, PartialEq, Eq)]
pub enum Inline {
    Shown(Vec<u8>),
    Unreadable,
}

pub fn handle_osc(body: &[u8], geometry: &Geometry, store: &mut ImageStore) -> Option<Inline> {
    let body = body.strip_prefix(b"File=")?;
    let separator = body.iter().position(|&byte| byte == b':')?;
    let arguments = std::str::from_utf8(&body[..separator]).ok()?;
    let payload = &body[separator + 1..];
    let argument =
        |key: &str| arguments.split(';').filter_map(|pair| pair.split_once('=')).find(|(name, _)| *name == key).map(|(_, value)| value);
    if argument("inline") != Some("1") {
        return None;
    }
    let data = LENIENT_BASE64.decode(payload).ok().or_else(|| {
        let compact: Vec<u8> = payload.iter().copied().filter(|byte| !byte.is_ascii_whitespace()).collect();
        LENIENT_BASE64.decode(compact).ok()
    });
    let Some(mut rgba) = data.as_deref().and_then(decode) else {
        return Some(Inline::Unreadable);
    };
    let placement = layout(
        rgba.dimensions(),
        dimension(argument("width")),
        dimension(argument("height")),
        argument("preserveAspectRatio") != Some("0"),
        geometry,
    );
    let target_width = (placement.width.round() as u32).clamp(1, MAX_TEXTURE_SIDE);
    let target_height = (placement.height.round() as u32).clamp(1, MAX_TEXTURE_SIDE);
    let oversized = rgba.width() > MAX_TEXTURE_SIDE || rgba.height() > MAX_TEXTURE_SIDE;
    if oversized || target_width < rgba.width() || target_height < rgba.height() {
        rgba = image::imageops::resize(&rgba, target_width, target_height, FilterType::Triangle);
    }
    let (width, height) = rgba.dimensions();
    let id = store.insert(StoredImage {
        width,
        height,
        rgba: rgba.into_raw(),
        columns: placement.width / geometry.cell_width,
        rows: placement.height / geometry.cell_height,
    });
    Some(Inline::Shown(reservation(id, &placement, argument("doNotMoveCursor") == Some("1"))))
}

#[cfg(test)]
mod tests {
    use super::*;

    const GEOMETRY: Geometry = Geometry { columns: 80, lines: 24, cell_width: 10.0, cell_height: 20.0, scale: 1.0 };

    fn png(width: u32, height: u32) -> Vec<u8> {
        let image = image::RgbaImage::from_pixel(width, height, image::Rgba([200, 30, 30, 255]));
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgba8(image).write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png).unwrap();
        bytes
    }

    #[test]
    fn parses_iterm_dimensions() {
        assert_eq!(dimension(None), Dimension::Auto);
        assert_eq!(dimension(Some("auto")), Dimension::Auto);
        assert_eq!(dimension(Some("12")), Dimension::Cells(12.0));
        assert_eq!(dimension(Some("300px")), Dimension::Pixels(300.0));
        assert_eq!(dimension(Some("50%")), Dimension::Percent(50.0));
        assert_eq!(dimension(Some("-3")), Dimension::Auto);
    }

    #[test]
    fn natural_size_becomes_whole_cells() {
        let placement = layout((95, 41), Dimension::Auto, Dimension::Auto, true, &GEOMETRY);
        assert_eq!((placement.columns, placement.rows), (10, 3));
        assert_eq!((placement.width, placement.height), (95.0, 41.0));
    }

    #[test]
    fn wide_images_shrink_to_the_terminal_keeping_aspect() {
        let placement = layout((1600, 400), Dimension::Auto, Dimension::Auto, true, &GEOMETRY);
        assert_eq!(placement.width, 800.0);
        assert_eq!(placement.height, 200.0);
        assert_eq!((placement.columns, placement.rows), (80, 10));
    }

    #[test]
    fn cell_width_keeps_aspect() {
        let placement = layout((200, 100), Dimension::Cells(10.0), Dimension::Auto, true, &GEOMETRY);
        assert_eq!((placement.width, placement.height), (100.0, 50.0));
    }

    #[test]
    fn huge_or_infinite_heights_stay_within_a_few_screens() {
        let most = (GEOMETRY.lines as f32 * MAX_SCREENS_TALL) as usize;
        for height in [Dimension::Cells(1e30), Dimension::Pixels(f32::MAX), Dimension::Percent(100.0), Dimension::Cells(f32::MAX)] {
            let placement = layout((1, 1), Dimension::Auto, height, false, &GEOMETRY);
            assert!(placement.rows <= most, "{height:?} {placement:?}");
            assert!(placement.height.is_finite());
        }
        let tall = layout((1, 16_384), Dimension::Percent(100.0), Dimension::Auto, true, &GEOMETRY);
        assert!(tall.rows <= most, "{tall:?}");
        assert!(tall.width <= 800.0);
        let wide = layout((1, 1), Dimension::Cells(f32::MAX), Dimension::Cells(f32::MAX), false, &GEOMETRY);
        assert!(wide.columns <= GEOMETRY.columns && wide.rows <= most, "{wide:?}");
    }

    #[test]
    fn huge_osc_height_reserves_a_bounded_number_of_rows() {
        let payload = base64::engine::general_purpose::STANDARD.encode(png(1, 1));
        let body = format!("File=inline=1;height=1e30;preserveAspectRatio=0:{payload}");
        let mut store = ImageStore::default();
        let Some(Inline::Shown(bytes)) = handle_osc(body.as_bytes(), &GEOMETRY, &mut store) else { panic!("image not placed") };
        assert!(String::from_utf8(bytes).unwrap().matches(IMAGE_URI).count() <= GEOMETRY.lines * 4);
    }

    #[test]
    fn images_too_large_to_decode_are_refused_before_decoding() {
        assert!(fits_in_memory(3840, 2160));
        assert!(!fits_in_memory(16_384, 16_384));
        assert!(!fits_in_memory(MAX_SOURCE_SIDE + 1, 1));
        let mut bytes = png(1, 1);
        bytes[16..24].copy_from_slice(&[0, 0, 0x40, 0, 0, 0, 0x40, 0]);
        let checksum = crc32(&bytes[12..29]);
        bytes[29..33].copy_from_slice(&checksum.to_be_bytes());
        let reader = ImageReader::new(Cursor::new(&bytes)).with_guessed_format().unwrap();
        assert_eq!(reader.into_dimensions().unwrap(), (16_384, 16_384));
        assert!(decode(&bytes).is_none());
    }

    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = u32::MAX;
        for byte in bytes {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = if crc & 1 == 1 { (crc >> 1) ^ 0xedb8_8320 } else { crc >> 1 };
            }
        }
        !crc
    }

    #[test]
    fn reservation_marks_every_row() {
        let placement = Placement { columns: 3, rows: 2, width: 30.0, height: 40.0 };
        let text = String::from_utf8(reservation(7, &placement, false)).unwrap();
        assert!(text.contains("brisa:image/7/0\x07   \x1b]8;;\x07\x1b[3D\x1bD"));
        assert!(text.ends_with("brisa:image/7/1\x07   \x1b]8;;\x07"));
        assert_eq!(parse_image_uri("brisa:image/7/1"), Some((7, 1)));
    }

    #[test]
    fn inline_png_is_stored_and_reserved() {
        let payload = base64::engine::general_purpose::STANDARD.encode(png(25, 30));
        let body = format!("File=inline=1;size=10:{payload}");
        let mut store = ImageStore::default();
        let Some(Inline::Shown(bytes)) = handle_osc(body.as_bytes(), &GEOMETRY, &mut store) else { panic!("image not placed") };
        let image = store.get(1).expect("stored");
        assert_eq!((image.width, image.height), (25, 30));
        assert_eq!(String::from_utf8(bytes).unwrap().matches(IMAGE_URI).count(), 2);
    }

    #[test]
    fn downloads_and_garbage_are_ignored() {
        let mut store = ImageStore::default();
        assert!(handle_osc(b"File=inline=0:AAAA", &GEOMETRY, &mut store).is_none());
        assert_eq!(handle_osc(b"File=inline=1:not-an-image", &GEOMETRY, &mut store), Some(Inline::Unreadable));
        assert_eq!(handle_osc(b"File=inline=1:aGVsbG8=", &GEOMETRY, &mut store), Some(Inline::Unreadable));
        assert!(!store.contains(1));
    }
}
