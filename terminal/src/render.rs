use std::cell::OnceCell;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, Weak};

use bytemuck::{Pod, Zeroable};
use glyphon::cosmic_text::{Ellipsize, EllipsizeHeightLimit, Feature, FeatureTag, FontFeatures, fontdb};
use glyphon::{
    Attrs, Buffer, Cache, Color as TextColor, ColorMode, ContentType, CustomGlyph, Family, FontSystem, Metrics,
    RasterizeCustomGlyphRequest, RasterizedCustomGlyph, Resolution, Shaping, Style, SwashCache, TextArea, TextAtlas, TextBounds,
    TextRenderer, Viewport, Weight, Wrap,
};
use wgpu::util::DeviceExt;
use winit::window::Window;

use crate::config::Rgb;
use crate::frame::{CellMetrics, Frame, Rect, Row, Segment, TileSource};
use crate::images::{Images, StoredImage};
use crate::layout::{self, PaneId};

const EMBEDDED_FONTS: [&[u8]; 4] = [
    include_bytes!("../resources/fonts/DMMono-Regular.ttf"),
    include_bytes!("../resources/fonts/DMMono-Italic.ttf"),
    include_bytes!("../resources/fonts/DMMono-Bold.ttf"),
    include_bytes!("../resources/fonts/DMMono-BoldItalic.ttf"),
];

const FALLBACK_FAMILY: &str = "DM Mono";
const LINE_HEIGHT: f32 = 1.3;
const FONT_SIZE_PER_BOLD_PIXEL: f32 = 14.0;
const LIGATURE_FEATURES: [&[u8; 4]; 4] = [b"calt", b"liga", b"clig", b"dlig"];
const GRID_TOLERANCE: f32 = 0.25;

pub struct Fonts {
    pub system: FontSystem,
    pub swash: SwashCache,
    pub family: String,
    measured: HashMap<(String, u32), CellMetrics>,
    families: OnceCell<Vec<String>>,
    bold_faces: HashMap<String, bool>,
    features: FontFeatures,
}

pub fn parse_feature(text: &str) -> Option<Feature> {
    let text = text.trim();
    let (name, value) = match text.split_once('=') {
        Some((name, value)) => (name.trim(), value.trim().parse().ok()?),
        None => match text.strip_prefix('-') {
            Some(name) => (name, 0),
            None => (text.strip_prefix('+').unwrap_or(text), 1),
        },
    };
    let tag: [u8; 4] = name.as_bytes().try_into().ok()?;
    tag.iter().all(u8::is_ascii_graphic).then(|| Feature { tag: FeatureTag::new(&tag), value })
}

fn has_bold_face(db: &fontdb::Database, family: &str) -> bool {
    let wght = ttf_parser::Tag::from_bytes(b"wght");
    let bold = Weight::BOLD.0 as f32;
    db.faces().filter(|face| face.families.iter().any(|(name, _)| name == family)).any(|face| {
        face.weight == Weight::BOLD
            || db
                .with_face_data(face.id, |data, index| {
                    let Ok(parsed) = ttf_parser::Face::parse(data, index) else { return false };
                    parsed.variation_axes().into_iter().any(|axis| axis.tag == wght && axis.min_value <= bold && bold <= axis.max_value)
                })
                .unwrap_or(false)
    })
}

fn bold_offset(cell: CellMetrics) -> f32 {
    (cell.font_size / FONT_SIZE_PER_BOLD_PIXEL).round().max(1.0)
}

fn monospaced(db: &fontdb::Database, face: &fontdb::FaceInfo) -> bool {
    db.with_face_data(face.id, |data, index| {
        let Ok(parsed) = ttf_parser::Face::parse(data, index) else { return false };
        let advances: Vec<u16> = ['i', 'M', 'W', '.', '0']
            .into_iter()
            .filter_map(|character| parsed.glyph_index(character).and_then(|glyph| parsed.glyph_hor_advance(glyph)))
            .collect();
        advances.len() == 5 && advances[0] > 0 && advances.iter().all(|advance| *advance == advances[0])
    })
    .unwrap_or(false)
}

impl Fonts {
    pub fn new(requested: &str) -> Self {
        let mut system = FontSystem::new();
        for data in EMBEDDED_FONTS {
            system.db_mut().load_font_data(data.to_vec());
        }
        let family = Self::resolve(&system, requested);
        Self {
            system,
            swash: SwashCache::new(),
            family,
            measured: HashMap::new(),
            families: OnceCell::new(),
            bold_faces: HashMap::new(),
            features: FontFeatures::new(),
        }
    }

    pub fn set_features(&mut self, ligatures: bool, features: &[String]) {
        let mut list = FontFeatures::new();
        if !ligatures {
            for tag in LIGATURE_FEATURES {
                list.disable(FeatureTag::new(tag));
            }
        }
        for feature in features.iter().filter_map(|text| parse_feature(text)) {
            list.set(feature.tag, feature.value);
        }
        self.features = list;
    }

    pub fn lacks_bold(&mut self) -> bool {
        if let Some(has) = self.bold_faces.get(&self.family) {
            return !has;
        }
        let has = has_bold_face(self.system.db(), &self.family);
        self.bold_faces.insert(self.family.clone(), has);
        !has
    }

    fn drawn_by_family(&self, buffer: &Buffer) -> bool {
        let db = self.system.db();
        buffer
            .layout_runs()
            .flat_map(|run| run.glyphs.iter())
            .all(|glyph| db.face(glyph.font_id).is_some_and(|face| face.families.iter().any(|(name, _)| *name == self.family)))
    }

    fn available(system: &FontSystem, wanted: &str) -> bool {
        let db = system.db();
        let mut faces = db.faces().filter(|face| face.families.iter().any(|(name, _)| name == wanted)).peekable();
        faces.peek().is_some() && faces.all(|face| monospaced(db, face))
    }

    pub fn has_family(&self, wanted: &str) -> bool {
        Self::available(&self.system, wanted)
    }

    fn resolve(system: &FontSystem, requested: &str) -> String {
        let available = |wanted: &str| Self::available(system, wanted);
        if requested.is_empty() {
            let candidates: &[&str] = if cfg!(target_os = "macos") {
                &[".SF NS Mono", "SF Mono", "Menlo"]
            } else if cfg!(windows) {
                &["Cascadia Mono", "Consolas"]
            } else {
                &["DejaVu Sans Mono", "Noto Sans Mono", "Liberation Mono", "Ubuntu Mono"]
            };
            return candidates.iter().find(|name| available(name)).map_or(FALLBACK_FAMILY.to_string(), |name| name.to_string());
        }
        if available(requested) { requested.to_string() } else { FALLBACK_FAMILY.to_string() }
    }

    pub fn families(&self) -> Vec<String> {
        self.families
            .get_or_init(|| {
                let mut names: Vec<String> = self
                    .system
                    .db()
                    .faces()
                    .filter_map(|face| face.families.first().map(|(name, _)| name.clone()))
                    .filter(|name| !name.starts_with('.'))
                    .collect();
                names.sort_by_key(|name| name.to_lowercase());
                names.dedup();
                names.retain(|name| Self::available(&self.system, name));
                names
            })
            .clone()
    }

    pub fn resolved(&self, requested: &str) -> String {
        Self::resolve(&self.system, requested)
    }

    pub fn attrs(&self) -> Attrs<'_> {
        Attrs::new().family(Family::Name(&self.family)).font_features(self.features.clone())
    }

    pub fn measure(&mut self, font_size: f32) -> CellMetrics {
        let key = (self.family.clone(), (font_size * 100.0).round() as u32);
        if let Some(cell) = self.measured.get(&key) {
            return *cell;
        }
        let cell = self.measure_now(font_size);
        self.measured.insert(key, cell);
        cell
    }

    fn measure_now(&mut self, font_size: f32) -> CellMetrics {
        let line_height = (font_size * LINE_HEIGHT).round();
        let mut buffer = Buffer::new(&mut self.system, Metrics::new(font_size, line_height));
        let sample = "0123456789";
        let attrs = Attrs::new().family(Family::Name(&self.family));
        buffer.set_text(sample, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.system, false);
        let width =
            buffer.layout_runs().next().map(|run| run.line_w / sample.len() as f32).filter(|width| *width > 0.0).unwrap_or(font_size * 0.6);
        CellMetrics { width, height: line_height, font_size }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct RectInstance {
    position: [f32; 2],
    size: [f32; 2],
    color: [f32; 4],
    radius: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ImageInstance {
    position: [f32; 2],
    size: [f32; 2],
    uv_origin: [f32; 2],
    uv_size: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniforms {
    screen: [f32; 2],
    padding: [f32; 2],
}

const RECT_SHADER: &str = r#"
struct Uniforms {
    screen: vec2<f32>,
    padding: vec2<f32>,
};

@group(0) @binding(0) var<uniform> uniforms: Uniforms;

struct Instance {
    @builtin(vertex_index) corner: u32,
    @location(0) position: vec2<f32>,
    @location(1) size: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) radius: f32,
};

struct Varyings {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) local: vec2<f32>,
    @location(2) half_size: vec2<f32>,
    @location(3) radius: f32,
};

@vertex
fn vs_main(instance: Instance) -> Varyings {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
    );
    let pixel = instance.position + corners[instance.corner] * instance.size;
    let clip = vec2<f32>(pixel.x / uniforms.screen.x * 2.0 - 1.0, 1.0 - pixel.y / uniforms.screen.y * 2.0);
    var out: Varyings;
    out.position = vec4<f32>(clip, 0.0, 1.0);
    out.color = instance.color;
    out.half_size = instance.size * 0.5;
    out.local = (corners[instance.corner] - vec2<f32>(0.5, 0.5)) * instance.size;
    out.radius = min(instance.radius, min(out.half_size.x, out.half_size.y));
    return out;
}

@fragment
fn fs_main(input: Varyings) -> @location(0) vec4<f32> {
    if (input.radius <= 0.0) {
        return input.color;
    }
    let q = abs(input.local) - input.half_size + vec2<f32>(input.radius, input.radius);
    let distance = length(max(q, vec2<f32>(0.0, 0.0))) + min(max(q.x, q.y), 0.0) - input.radius;
    let coverage = clamp(0.5 - distance, 0.0, 1.0);
    return input.color * coverage;
}
"#;

const IMAGE_SHADER: &str = r#"
struct Uniforms {
    screen: vec2<f32>,
    padding: vec2<f32>,
};

@group(0) @binding(0) var<uniform> uniforms: Uniforms;
@group(1) @binding(0) var image_texture: texture_2d<f32>;
@group(1) @binding(1) var image_sampler: sampler;

struct Instance {
    @builtin(vertex_index) corner: u32,
    @location(0) position: vec2<f32>,
    @location(1) size: vec2<f32>,
    @location(2) uv_origin: vec2<f32>,
    @location(3) uv_size: vec2<f32>,
};

struct Varyings {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(instance: Instance) -> Varyings {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
    );
    let corner = corners[instance.corner];
    let pixel = instance.position + corner * instance.size;
    let clip = vec2<f32>(pixel.x / uniforms.screen.x * 2.0 - 1.0, 1.0 - pixel.y / uniforms.screen.y * 2.0);
    var out: Varyings;
    out.position = vec4<f32>(clip, 0.0, 1.0);
    out.uv = instance.uv_origin + corner * instance.uv_size;
    return out;
}

@fragment
fn fs_main(input: Varyings) -> @location(0) vec4<f32> {
    let color = textureSample(image_texture, image_sampler, input.uv);
    return vec4<f32>(color.rgb * color.a, color.a);
}
"#;

pub struct Gpu {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub text_cache: Cache,
    pub format: wgpu::TextureFormat,
    rect_pipeline: wgpu::RenderPipeline,
    uniform_layout: wgpu::BindGroupLayout,
    image_pipeline: wgpu::RenderPipeline,
    image_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
}

impl Gpu {
    pub async fn new(instance: wgpu::Instance, surface: &wgpu::Surface<'static>) -> Result<Self, String> {
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                force_fallback_adapter: false,
                compatible_surface: Some(surface),
                ..wgpu::RequestAdapterOptions::default()
            })
            .await
            .map_err(|error| format!("no graphics adapter: {error}"))?;
        let (device, queue) =
            adapter.request_device(&wgpu::DeviceDescriptor::default()).await.map_err(|error| format!("no graphics device: {error}"))?;
        let capabilities = surface.get_capabilities(&adapter);
        let format = capabilities
            .formats
            .iter()
            .copied()
            .find(|format| !format.is_srgb())
            .or_else(|| capabilities.formats.first().copied())
            .ok_or("the window surface has no formats")?;

        let uniform_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("brisa rect uniforms"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("brisa rect layout"),
            bind_group_layouts: &[Some(&uniform_layout)],
            ..Default::default()
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("brisa rect shader"),
            source: wgpu::ShaderSource::Wgsl(RECT_SHADER.into()),
        });
        let rect_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("brisa rect pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<RectInstance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4, 3 => Float32],
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            cache: None,
            multiview_mask: None,
        });
        let image_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("brisa image texture"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        multisampled: false,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let image_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("brisa image layout"),
            bind_group_layouts: &[Some(&uniform_layout), Some(&image_layout)],
            ..Default::default()
        });
        let image_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("brisa image shader"),
            source: wgpu::ShaderSource::Wgsl(IMAGE_SHADER.into()),
        });
        let image_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("brisa image pipeline"),
            layout: Some(&image_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &image_shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<ImageInstance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x2, 3 => Float32x2],
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &image_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            cache: None,
            multiview_mask: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("brisa image sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let text_cache = Cache::new(&device);
        Ok(Self {
            instance,
            adapter,
            device,
            queue,
            text_cache,
            format,
            rect_pipeline,
            uniform_layout,
            image_pipeline,
            image_layout,
            sampler,
        })
    }
}

struct ShapedText {
    text: Vec<(f32, Buffer)>,
    overstrike: Vec<(f32, Buffer)>,
}

struct ShapedLabel {
    text: Buffer,
    overstrike: bool,
}

struct RowCache {
    row: std::sync::Arc<Row>,
    segments: Vec<ShapedText>,
}

struct PaneCache {
    metrics: CellMetrics,
    family: String,
    rows: Vec<RowCache>,
}

pub struct PaneDraw<'a> {
    pub id: PaneId,
    pub cell: CellMetrics,
    pub frame: &'a Frame,
    pub clip: layout::Rect,
    pub images: &'a Mutex<Images>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub text: String,
    pub color: Rgb,
    pub bold: bool,
}

#[derive(Default)]
pub struct Layer {
    pub rects: Vec<Rect>,
    pub labels: Vec<Label>,
    pub clip: Option<layout::Rect>,
}

pub struct Scene<'a> {
    pub background: Rgb,
    pub panes: Vec<PaneDraw<'a>>,
    pub chrome: Layer,
    pub body: Layer,
    pub overlay: Layer,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct LabelKey {
    text: String,
    color: Rgb,
    bold: bool,
    width: u32,
    size: u32,
    family: String,
}

impl LabelKey {
    fn of(label: &Label, cell: CellMetrics, family: &str) -> Self {
        Self {
            text: label.text.clone(),
            color: label.color,
            bold: label.bold,
            width: label.width.max(0.0).round() as u32,
            size: (cell.font_size * 100.0).round() as u32,
            family: family.to_string(),
        }
    }
}

pub struct WindowRenderer {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    premultiplied: bool,
    opacity: f32,
    viewport: Viewport,
    atlas: TextAtlas,
    text: TextRenderer,
    overlay_text: TextRenderer,
    uniforms: wgpu::Buffer,
    uniform_group: wgpu::BindGroup,
    rects: wgpu::Buffer,
    rect_capacity: usize,
    panes: HashMap<PaneId, PaneCache>,
    labels: HashMap<LabelKey, ShapedLabel>,
    textures: HashMap<(PaneId, u64), (wgpu::BindGroup, Weak<StoredImage>)>,
    image_instances: wgpu::Buffer,
    image_capacity: usize,
    window: Arc<Window>,
    reconfigure_pending: bool,
    last_frame_suboptimal: bool,
    blank: Option<Buffer>,
}

fn linear(channel: u8) -> f32 {
    let value = channel as f32 / 255.0;
    if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
}

fn scissor(clip: layout::Rect, width: u32, height: u32) -> Option<(u32, u32, u32, u32)> {
    let area = clip.intersection(&layout::Rect::new(0.0, 0.0, width as f32, height as f32))?;
    let x = area.x.floor() as u32;
    let y = area.y.floor() as u32;
    let right = (area.right().ceil() as u32).min(width);
    let bottom = (area.bottom().ceil() as u32).min(height);
    (right > x && bottom > y).then(|| (x, y, right - x, bottom - y))
}

fn bounds(rect: layout::Rect) -> TextBounds {
    TextBounds {
        left: rect.x.floor() as i32,
        top: rect.y.floor() as i32,
        right: rect.right().ceil() as i32,
        bottom: rect.bottom().ceil() as i32,
    }
}

fn shape_segment(fonts: &mut Fonts, segment: &Segment, cell: CellMetrics, synthetic_bold: bool, only_bold: bool) -> Buffer {
    let mut buffer = Buffer::new(&mut fonts.system, Metrics::new(cell.font_size, cell.height));
    buffer.set_size(None, Some(cell.height));
    let base = fonts.attrs();
    let spans = segment.spans.iter().map(|span| {
        let alpha = if only_bold && !span.bold { 0 } else { u8::MAX };
        let attrs = base
            .clone()
            .color(TextColor::rgba(span.color.r, span.color.g, span.color.b, alpha))
            .weight(if span.bold && !synthetic_bold { Weight::BOLD } else { Weight::NORMAL })
            .style(if span.italic { Style::Italic } else { Style::Normal });
        (span.text.as_str(), attrs)
    });
    buffer.set_rich_text(spans, &base, Shaping::Advanced, None);
    buffer.shape_until_scroll(&mut fonts.system, false);
    buffer
}

fn on_grid(buffer: &Buffer, cell: CellMetrics) -> bool {
    buffer.layout_runs().flat_map(|run| run.glyphs.iter()).all(|glyph| (glyph.x - glyph.start as f32 * cell.width).abs() < GRID_TOLERANCE)
}

fn cell_segments(segment: &Segment) -> Vec<(usize, Segment)> {
    segment
        .spans
        .iter()
        .flat_map(|span| span.text.chars().map(move |character| (character, span)))
        .enumerate()
        .filter(|(_, (character, _))| *character != ' ')
        .map(|(offset, (character, span))| {
            let spans = vec![crate::frame::Span { text: character.to_string(), ..span.clone() }];
            (offset, Segment { column: segment.column + offset, cells: 1, ascii: true, spans })
        })
        .collect()
}

fn shape_on_grid(fonts: &mut Fonts, segment: &Segment, cell: CellMetrics, synthetic_bold: bool, only_bold: bool) -> Vec<(f32, Buffer)> {
    let whole = shape_segment(fonts, segment, cell, synthetic_bold, only_bold);
    if !segment.ascii || on_grid(&whole, cell) {
        return vec![(0.0, whole)];
    }
    cell_segments(segment)
        .into_iter()
        .map(|(offset, piece)| (offset as f32 * cell.width, shape_segment(fonts, &piece, cell, synthetic_bold, only_bold)))
        .collect()
}

fn shape_row(fonts: &mut Fonts, row: &Row, cell: CellMetrics) -> Vec<ShapedText> {
    let synthetic_bold = fonts.lacks_bold();
    row.segments
        .iter()
        .map(|segment| {
            let text = shape_on_grid(fonts, segment, cell, synthetic_bold, false);
            let overstrike = if synthetic_bold && segment.spans.iter().any(|span| span.bold) {
                let pieces = shape_on_grid(fonts, segment, cell, true, true);
                if pieces.iter().all(|(_, buffer)| fonts.drawn_by_family(buffer)) { pieces } else { Vec::new() }
            } else {
                Vec::new()
            };
            ShapedText { text, overstrike }
        })
        .collect()
}

fn shape_label(fonts: &mut Fonts, label: &Label, cell: CellMetrics) -> ShapedLabel {
    let synthetic_bold = fonts.lacks_bold();
    let mut buffer = Buffer::new(&mut fonts.system, Metrics::new(cell.font_size, cell.height));
    buffer.set_wrap(Wrap::None);
    buffer.set_ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(1)));
    buffer.set_size(Some(label.width.max(1.0)), Some(cell.height));
    let attrs = fonts.attrs().color(TextColor::rgb(label.color.r, label.color.g, label.color.b)).weight(if label.bold && !synthetic_bold {
        Weight::BOLD
    } else {
        Weight::NORMAL
    });
    buffer.set_text(&label.text, &attrs, Shaping::Advanced, None);
    buffer.shape_until_scroll(&mut fonts.system, false);
    let overstrike = label.bold && synthetic_bold && fonts.drawn_by_family(&buffer);
    ShapedLabel { text: buffer, overstrike }
}

fn text_area(buffer: &Buffer, left: f32, top: f32, bounds: TextBounds, default_color: TextColor) -> TextArea<'_> {
    TextArea { buffer, left, top, scale: 1.0, bounds, default_color, custom_glyphs: &[] }
}

fn cell_glyphs(frame: &Frame, cell: CellMetrics) -> Vec<CustomGlyph> {
    let (left, top) = frame.text_origin;
    frame
        .rows
        .iter()
        .enumerate()
        .flat_map(|(line, row)| {
            row.glyphs.iter().map(move |glyph| {
                let x = (left + glyph.column as f32 * cell.width).round();
                let right = (left + (glyph.column + 1) as f32 * cell.width).round();
                let y = (top + line as f32 * cell.height).round();
                let bottom = (top + (line + 1) as f32 * cell.height).round();
                CustomGlyph {
                    id: glyph.character as u32 as u16,
                    left: x,
                    top: y,
                    width: right - x,
                    height: bottom - y,
                    color: Some(TextColor::rgb(glyph.color.r, glyph.color.g, glyph.color.b)),
                    snap_to_physical_pixel: true,
                    metadata: 0,
                }
            })
        })
        .collect()
}

fn rasterize_cell_glyph(request: RasterizeCustomGlyphRequest) -> Option<RasterizedCustomGlyph> {
    let character = char::from_u32(request.id as u32)?;
    let data = crate::boxdraw::rasterize(character, request.width as usize, request.height as usize)?;
    Some(RasterizedCustomGlyph { data, content_type: ContentType::Mask })
}

fn prepare_text<'a>(
    renderer: &mut TextRenderer,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    fonts: &mut Fonts,
    atlas: &mut TextAtlas,
    viewport: &Viewport,
    areas: impl IntoIterator<Item = TextArea<'a>>,
) {
    if let Err(error) =
        renderer.prepare_with_custom(device, queue, &mut fonts.system, atlas, viewport, areas, &mut fonts.swash, rasterize_cell_glyph)
    {
        eprintln!("brisa: {error}");
    }
}

impl WindowRenderer {
    pub fn new(gpu: &Gpu, window: Arc<Window>, surface: wgpu::Surface<'static>, opacity: f32) -> Self {
        let size = window.inner_size();
        let capabilities = surface.get_capabilities(&gpu.adapter);
        let wants_transparency = opacity < 1.0;
        let alpha_mode = [wgpu::CompositeAlphaMode::PreMultiplied, wgpu::CompositeAlphaMode::PostMultiplied]
            .into_iter()
            .find(|mode| wants_transparency && capabilities.alpha_modes.contains(mode))
            .unwrap_or(capabilities.alpha_modes[0]);
        let premultiplied = alpha_mode == wgpu::CompositeAlphaMode::PreMultiplied;
        let opacity = if alpha_mode == wgpu::CompositeAlphaMode::PreMultiplied || alpha_mode == wgpu::CompositeAlphaMode::PostMultiplied {
            opacity
        } else {
            1.0
        };
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: gpu.format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode,
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
            color_space: wgpu::SurfaceColorSpace::Auto,
        };
        surface.configure(&gpu.device, &config);

        let viewport = Viewport::new(&gpu.device, &gpu.text_cache);
        let color_mode = if gpu.format.is_srgb() { ColorMode::Accurate } else { ColorMode::Web };
        let mut atlas = TextAtlas::with_color_mode(&gpu.device, &gpu.queue, &gpu.text_cache, gpu.format, color_mode);
        let text = TextRenderer::new(&mut atlas, &gpu.device, wgpu::MultisampleState::default(), None);
        let overlay_text = TextRenderer::new(&mut atlas, &gpu.device, wgpu::MultisampleState::default(), None);
        let uniforms = gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("brisa rect uniforms"),
            contents: bytemuck::bytes_of(&Uniforms { screen: [1.0, 1.0], padding: [0.0, 0.0] }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let uniform_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("brisa rect uniforms"),
            layout: &gpu.uniform_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniforms.as_entire_binding() }],
        });
        let rect_capacity = 1024;
        let rects = Self::rect_buffer(gpu, rect_capacity);
        let image_capacity = 64;
        let image_instances = Self::image_buffer(gpu, image_capacity);
        Self {
            surface,
            config,
            premultiplied,
            opacity,
            viewport,
            atlas,
            text,
            overlay_text,
            uniforms,
            uniform_group,
            rects,
            rect_capacity,
            panes: HashMap::new(),
            labels: HashMap::new(),
            textures: HashMap::new(),
            image_instances,
            image_capacity,
            window,
            reconfigure_pending: false,
            last_frame_suboptimal: false,
            blank: None,
        }
    }

    fn rect_buffer(gpu: &Gpu, capacity: usize) -> wgpu::Buffer {
        gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("brisa rects"),
            size: (capacity * std::mem::size_of::<RectInstance>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    fn image_buffer(gpu: &Gpu, capacity: usize) -> wgpu::Buffer {
        gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("brisa image instances"),
            size: (capacity * std::mem::size_of::<ImageInstance>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    fn upload_image(gpu: &Gpu, image: &StoredImage) -> wgpu::BindGroup {
        let size = wgpu::Extent3d { width: image.width, height: image.height, depth_or_array_layers: 1 };
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("brisa image"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: if gpu.format.is_srgb() { wgpu::TextureFormat::Rgba8UnormSrgb } else { wgpu::TextureFormat::Rgba8Unorm },
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        gpu.queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            &image.rgba,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * image.width), rows_per_image: Some(image.height) },
            size,
        );
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("brisa image"),
            layout: &gpu.image_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&gpu.sampler) },
            ],
        })
    }

    pub fn clear_text(&mut self) {
        self.panes.clear();
        self.labels.clear();
    }

    pub fn set_opacity(&mut self, opacity: f32) {
        if self.config.alpha_mode != wgpu::CompositeAlphaMode::Opaque && self.config.alpha_mode != wgpu::CompositeAlphaMode::Auto {
            self.opacity = opacity.clamp(0.2, 1.0);
        }
        self.window.request_redraw();
    }

    pub fn resize(&mut self, gpu: &Gpu, width: u32, height: u32) {
        self.config.width = width.max(1);
        self.config.height = height.max(1);
        self.surface.configure(&gpu.device, &self.config);
    }

    fn color(&self, rgb: Rgb, alpha: f32) -> [f32; 4] {
        let channels = if self.config.format.is_srgb() {
            [linear(rgb.r), linear(rgb.g), linear(rgb.b)]
        } else {
            [rgb.r as f32 / 255.0, rgb.g as f32 / 255.0, rgb.b as f32 / 255.0]
        };
        [channels[0] * alpha, channels[1] * alpha, channels[2] * alpha, alpha]
    }

    fn update_panes(&mut self, fonts: &mut Fonts, scene: &Scene) {
        self.panes.retain(|id, _| scene.panes.iter().any(|pane| pane.id == *id));
        for pane in &scene.panes {
            let cell = pane.cell;
            let cache =
                self.panes.entry(pane.id).or_insert_with(|| PaneCache { metrics: cell, family: fonts.family.clone(), rows: Vec::new() });
            if cache.metrics != cell || cache.family != fonts.family {
                cache.metrics = cell;
                cache.family = fonts.family.clone();
                cache.rows.clear();
            }
            cache.rows.truncate(pane.frame.rows.len());
            for (index, row) in pane.frame.rows.iter().enumerate() {
                if cache.rows.get(index).is_some_and(|cached| &cached.row == row) {
                    continue;
                }
                let entry = RowCache { row: row.clone(), segments: shape_row(fonts, row, cell) };
                if index < cache.rows.len() {
                    cache.rows[index] = entry;
                } else {
                    cache.rows.push(entry);
                }
            }
        }
    }

    fn update_labels(&mut self, fonts: &mut Fonts, scene: &Scene, cell: CellMetrics) {
        let labels = || scene.chrome.labels.iter().chain(&scene.body.labels).chain(&scene.overlay.labels);
        let wanted: Vec<LabelKey> = labels().map(|label| LabelKey::of(label, cell, &fonts.family)).collect();
        self.labels.retain(|key, _| wanted.contains(key));
        for label in labels() {
            let key = LabelKey::of(label, cell, &fonts.family);
            self.labels.entry(key).or_insert_with(|| shape_label(fonts, label, cell));
        }
    }

    fn image_draws(&mut self, gpu: &Gpu, scene: &Scene) -> Vec<((PaneId, u64), ImageInstance)> {
        let mut draws = Vec::new();
        let mut alive = Vec::new();
        for pane in &scene.panes {
            let cell = pane.cell;
            let Ok(images) = pane.images.lock() else { continue };
            let store = &images.store;
            for tile in &pane.frame.images {
                let (id, column) = match tile.source {
                    TileSource::Mark(id) => (id, None),
                    TileSource::Placeholder { image, placement, column } => {
                        let Some(id) = store.virtual_image(image, placement) else { continue };
                        (id, Some(column))
                    }
                };
                let Some(image) = store.get(id) else { continue };
                let total_width = image.columns * cell.width;
                let total_height = image.rows * cell.height;
                let top = tile.row as f32 * cell.height;
                let left = column.map_or(0.0, |column| column as f32 * cell.width);
                if top >= total_height || left >= total_width || total_width <= 0.0 {
                    continue;
                }
                let height = (total_height - top).min(cell.height);
                let width = if column.is_some() { (total_width - left).min(cell.width) } else { total_width - left };
                let visible = width.min(pane.clip.right() - tile.x).max(0.0);
                let key = (pane.id, id);
                let current = self.textures.get(&key).is_some_and(|(_, shown)| Weak::ptr_eq(shown, &Arc::downgrade(&image)));
                if !current {
                    self.textures.insert(key, (Self::upload_image(gpu, &image), Arc::downgrade(&image)));
                }
                alive.push(key);
                draws.push((
                    key,
                    ImageInstance {
                        position: [tile.x, tile.y],
                        size: [visible, height],
                        uv_origin: [left / total_width, top / total_height],
                        uv_size: [visible / total_width, height / total_height],
                    },
                ));
            }
            alive.extend(self.textures.keys().filter(|(owner, id)| *owner == pane.id && store.contains(*id)).copied().collect::<Vec<_>>());
        }
        self.textures.retain(|key, _| alive.contains(key));
        draws
    }

    fn acquire_frame(&mut self, gpu: &Gpu) -> Option<wgpu::SurfaceTexture> {
        if std::mem::take(&mut self.reconfigure_pending) {
            self.surface.configure(&gpu.device, &self.config);
        }
        match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(texture) => {
                self.last_frame_suboptimal = false;
                Some(texture)
            }
            wgpu::CurrentSurfaceTexture::Suboptimal(texture) => {
                if !self.last_frame_suboptimal {
                    self.window.request_redraw();
                }
                self.last_frame_suboptimal = true;
                self.reconfigure_pending = true;
                Some(texture)
            }
            wgpu::CurrentSurfaceTexture::Occluded => None,
            wgpu::CurrentSurfaceTexture::Timeout => {
                self.window.request_redraw();
                None
            }
            wgpu::CurrentSurfaceTexture::Outdated => {
                self.surface.configure(&gpu.device, &self.config);
                self.window.request_redraw();
                None
            }
            wgpu::CurrentSurfaceTexture::Lost => {
                if let Ok(surface) = gpu.instance.create_surface(self.window.clone()) {
                    self.surface = surface;
                    self.surface.configure(&gpu.device, &self.config);
                }
                self.window.request_redraw();
                None
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                eprintln!("brisa: surface validation error");
                None
            }
        }
    }

    pub fn render(&mut self, gpu: &Gpu, fonts: &mut Fonts, scene: &Scene, cell: CellMetrics) {
        let Some(frame_texture) = self.acquire_frame(gpu) else { return };
        self.update_panes(fonts, scene);
        self.update_labels(fonts, scene, cell);
        let width = self.config.width;
        let height = self.config.height;

        gpu.queue.write_buffer(
            &self.uniforms,
            0,
            bytemuck::bytes_of(&Uniforms { screen: [width as f32, height as f32], padding: [0.0, 0.0] }),
        );
        let instance = |rect: &Rect| RectInstance {
            position: [rect.x, rect.y],
            size: [rect.width, rect.height],
            color: self.color(rect.color, rect.alpha),
            radius: rect.radius,
        };
        let mut instances: Vec<RectInstance> =
            scene.panes.iter().flat_map(|pane| pane.frame.rects.iter()).chain(&scene.chrome.rects).map(instance).collect();
        let chrome_count = instances.len() as u32;
        instances.extend(scene.body.rects.iter().map(instance));
        let base_count = instances.len() as u32;
        instances.extend(scene.overlay.rects.iter().map(instance));
        let total_count = instances.len() as u32;
        if instances.len() > self.rect_capacity {
            self.rect_capacity = instances.len().next_power_of_two();
            self.rects = Self::rect_buffer(gpu, self.rect_capacity);
        }
        if !instances.is_empty() {
            gpu.queue.write_buffer(&self.rects, 0, bytemuck::cast_slice(&instances));
        }

        let image_draws = self.image_draws(gpu, scene);
        if image_draws.len() > self.image_capacity {
            self.image_capacity = image_draws.len().next_power_of_two();
            self.image_instances = Self::image_buffer(gpu, self.image_capacity);
        }
        if !image_draws.is_empty() {
            let data: Vec<ImageInstance> = image_draws.iter().map(|(_, instance)| *instance).collect();
            gpu.queue.write_buffer(&self.image_instances, 0, bytemuck::cast_slice(&data));
        }

        self.viewport.update(&gpu.queue, Resolution { width, height });
        let default_color = TextColor::rgb(scene.background.r, scene.background.g, scene.background.b);
        let blank = &*self.blank.get_or_insert_with(|| Buffer::new(&mut fonts.system, Metrics::new(1.0, 1.0)));
        let glyph_sets: Vec<(TextBounds, Vec<CustomGlyph>)> =
            scene.panes.iter().map(|pane| (bounds(pane.clip), cell_glyphs(pane.frame, pane.cell))).collect();
        let mut areas: Vec<TextArea> = glyph_sets
            .iter()
            .filter(|(_, glyphs)| !glyphs.is_empty())
            .map(|(bounds, glyphs)| TextArea {
                buffer: blank,
                left: 0.0,
                top: 0.0,
                scale: 1.0,
                bounds: *bounds,
                default_color,
                custom_glyphs: glyphs,
            })
            .collect();
        for pane in &scene.panes {
            let Some(cache) = self.panes.get(&pane.id) else { continue };
            let (left, top) = pane.frame.text_origin;
            let pane_cell = pane.cell;
            let pane_bounds = bounds(pane.clip);
            let pane_offset = bold_offset(pane_cell);
            for (line, (row, cached)) in pane.frame.rows.iter().zip(&cache.rows).enumerate() {
                for (segment, shaped) in row.segments.iter().zip(&cached.segments) {
                    let x = left + segment.column as f32 * pane_cell.width;
                    let y = top + line as f32 * pane_cell.height;
                    for (offset, buffer) in &shaped.text {
                        areas.push(text_area(buffer, x + offset, y, pane_bounds, default_color));
                    }
                    for (offset, buffer) in &shaped.overstrike {
                        areas.push(text_area(buffer, x + offset + pane_offset, y, pane_bounds, default_color));
                    }
                }
            }
        }
        let family = fonts.family.clone();
        let label_offset = bold_offset(cell);
        let label_areas = |label: &Label, clip: Option<layout::Rect>| -> Vec<TextArea<'_>> {
            let Some(shaped) = self.labels.get(&LabelKey::of(label, cell, &family)) else { return Vec::new() };
            let area = layout::Rect::new(label.x, label.y, label.width, cell.height);
            let Some(area) = clip.map_or(Some(area), |clip| area.intersection(&clip)) else { return Vec::new() };
            let mut drawn = vec![text_area(&shaped.text, label.x, label.y, bounds(area), default_color)];
            if shaped.overstrike {
                drawn.push(text_area(&shaped.text, label.x + label_offset, label.y, bounds(area), default_color));
            }
            drawn
        };
        for layer in [&scene.chrome, &scene.body] {
            areas.extend(layer.labels.iter().flat_map(|label| label_areas(label, layer.clip)));
        }
        let overlay_areas: Vec<TextArea> = scene.overlay.labels.iter().flat_map(|label| label_areas(label, scene.overlay.clip)).collect();
        prepare_text(&mut self.text, &gpu.device, &gpu.queue, fonts, &mut self.atlas, &self.viewport, areas);
        prepare_text(&mut self.overlay_text, &gpu.device, &gpu.queue, fonts, &mut self.atlas, &self.viewport, overlay_areas);

        let view = frame_texture.texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("brisa frame") });
        {
            let [r, g, b, a] = self.color(scene.background, self.opacity);
            let clear = if self.premultiplied {
                wgpu::Color { r: r as f64, g: g as f64, b: b as f64, a: a as f64 }
            } else {
                let alpha = a.max(f32::EPSILON);
                wgpu::Color { r: (r / alpha) as f64, g: (g / alpha) as f64, b: (b / alpha) as f64, a: a as f64 }
            };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("brisa frame"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(clear), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if chrome_count > 0 {
                pass.set_pipeline(&gpu.rect_pipeline);
                pass.set_bind_group(0, &self.uniform_group, &[]);
                pass.set_vertex_buffer(0, self.rects.slice(..));
                pass.draw(0..6, 0..chrome_count);
            }
            if base_count > chrome_count {
                let scissor = scene.body.clip.map(|clip| scissor(clip, width, height));
                if scissor != Some(None) {
                    if let Some(Some((x, y, w, h))) = scissor {
                        pass.set_scissor_rect(x, y, w, h);
                    }
                    pass.set_pipeline(&gpu.rect_pipeline);
                    pass.set_bind_group(0, &self.uniform_group, &[]);
                    pass.set_vertex_buffer(0, self.rects.slice(..));
                    pass.draw(0..6, chrome_count..base_count);
                    pass.set_scissor_rect(0, 0, width, height);
                }
            }
            if !image_draws.is_empty() {
                pass.set_pipeline(&gpu.image_pipeline);
                pass.set_bind_group(0, &self.uniform_group, &[]);
                pass.set_vertex_buffer(0, self.image_instances.slice(..));
                for (index, (key, _)) in image_draws.iter().enumerate() {
                    if let Some((group, _)) = self.textures.get(key) {
                        pass.set_bind_group(1, group, &[]);
                        let instance = index as u32;
                        pass.draw(0..6, instance..instance + 1);
                    }
                }
            }
            if let Err(error) = self.text.render(&self.atlas, &self.viewport, &mut pass) {
                eprintln!("brisa: {error}");
            }
            if total_count > base_count {
                pass.set_pipeline(&gpu.rect_pipeline);
                pass.set_bind_group(0, &self.uniform_group, &[]);
                pass.set_vertex_buffer(0, self.rects.slice(..));
                pass.draw(0..6, base_count..total_count);
            }
            if let Err(error) = self.overlay_text.render(&self.atlas, &self.viewport, &mut pass) {
                eprintln!("brisa: {error}");
            }
        }
        gpu.queue.submit(Some(encoder.finish()));
        gpu.queue.present(frame_texture);
        self.atlas.trim();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_width_fonts_without_the_flag_still_count() {
        let fonts = Fonts::new("");
        let face = fonts.system.db().faces().find(|face| face.families.iter().any(|(name, _)| name == "DM Mono")).map(|face| face.id);
        let Some(id) = face else { return };
        let families = fonts.families();
        assert!(families.iter().any(|name| name == "DM Mono"));
        let info = fonts.system.db().face(id).unwrap().clone();
        assert!(monospaced(fonts.system.db(), &fontdb::FaceInfo { monospaced: false, ..info }));
        if std::path::Path::new("/System/Library/Fonts/Monaco.ttf").is_file() {
            assert!(families.iter().any(|name| name == "Monaco"));
            assert!(fonts.has_family("Monaco"));
            assert_eq!(Fonts::new("Monaco").family, "Monaco");
        }
    }

    fn add_face(fonts: &mut Fonts, family: &str, source: fontdb::Source, index: u32) {
        let template = dm_mono(fonts);
        fonts.system.db_mut().push_face_info(fontdb::FaceInfo {
            source,
            index,
            families: vec![(family.to_string(), fontdb::Language::English_UnitedStates)],
            post_script_name: family.replace(' ', ""),
            monospaced: true,
            ..template
        });
    }

    fn dm_mono(fonts: &Fonts) -> fontdb::FaceInfo {
        fonts.system.db().faces().find(|face| face.post_script_name == "DMMono-Regular").unwrap().clone()
    }

    #[test]
    fn faces_without_readable_glyphs_do_not_count_even_with_the_fixed_pitch_flag() {
        let mut fonts = Fonts::new("DM Mono");
        add_face(&mut fonts, "Bitmap Only", fontdb::Source::Binary(std::sync::Arc::new(vec![0u8; 64])), 0);
        assert!(!fonts.has_family("Bitmap Only"));
        assert!(!fonts.families().iter().any(|name| name == "Bitmap Only"));
        assert!(fonts.families().iter().any(|name| name == "DM Mono"));
    }

    #[test]
    fn families_with_a_proportional_face_are_not_offered() {
        let mut fonts = Fonts::new("DM Mono");
        let proportional = fonts
            .system
            .db()
            .faces()
            .find(|face| face.families.iter().any(|(name, _)| ["Helvetica", "Arial", "DejaVu Sans", "Segoe UI"].contains(&name.as_str())))
            .cloned();
        let Some(proportional) = proportional else { return };
        let mono = dm_mono(&fonts);
        add_face(&mut fonts, "Mixed Mono", mono.source, mono.index);
        assert!(fonts.has_family("Mixed Mono"));
        add_face(&mut fonts, "Mixed Mono", proportional.source, proportional.index);
        assert!(!fonts.has_family("Mixed Mono"));
        assert!(!fonts.families().iter().any(|name| name == "Mixed Mono"));
    }

    #[test]
    fn system_families_that_draw_with_another_face_fall_back() {
        let fonts = Fonts::new("");
        let present = |postscript: &str| fonts.system.db().faces().any(|face| face.post_script_name == postscript);
        let families = fonts.families();
        if present("Osaka") && present("Osaka-Mono") {
            assert!(!families.iter().any(|name| name == "Osaka"));
            assert_eq!(Fonts::new("Osaka").family, FALLBACK_FAMILY);
        }
        if present("GB18030Bitmap") {
            assert!(!families.iter().any(|name| name == "GB18030 Bitmap"));
            assert_eq!(Fonts::new("GB18030 Bitmap").family, FALLBACK_FAMILY);
        }
    }

    fn prompt_row() -> Row {
        let span = |text: &str, bold| crate::frame::Span { text: text.to_string(), color: Rgb::new(200, 90, 90), bold, italic: false };
        Row {
            segments: vec![Segment { column: 0, cells: 11, ascii: true, spans: vec![span("claud", true), span(" plain", false)] }],
            glyphs: Vec::new(),
        }
    }

    fn glyphs(buffer: &Buffer) -> Vec<glyphon::LayoutGlyph> {
        buffer.layout_runs().flat_map(|run| run.glyphs.iter().cloned()).collect()
    }

    #[test]
    fn families_with_a_bold_face_draw_bold_once() {
        let mut fonts = Fonts::new("DM Mono");
        let cell = fonts.measure(14.0);
        assert!(!fonts.lacks_bold());
        let shaped = shape_row(&mut fonts, &prompt_row(), cell);
        assert!(shaped[0].overstrike.is_empty());
        assert_eq!(shaped[0].text.len(), 1);
        assert!(fonts.drawn_by_family(&shaped[0].text[0].1));
        let weights: Vec<Weight> =
            glyphs(&shaped[0].text[0].1).iter().map(|glyph| fonts.system.db().face(glyph.font_id).unwrap().weight).collect();
        assert_eq!(weights.first(), Some(&Weight::BOLD));
        assert_eq!(weights.last(), Some(&Weight::NORMAL));
    }

    #[test]
    fn families_without_a_bold_face_keep_their_glyphs_and_draw_bold_twice() {
        if !std::path::Path::new("/System/Library/Fonts/Monaco.ttf").is_file() {
            return;
        }
        let mut fonts = Fonts::new("Monaco");
        let cell = fonts.measure(14.0);
        assert!(fonts.lacks_bold());
        let shaped = shape_row(&mut fonts, &prompt_row(), cell);
        assert!(fonts.drawn_by_family(&shaped[0].text[0].1));
        let (_, overstrike) = shaped[0].overstrike.first().expect("bold spans get a second pass");
        assert!(fonts.drawn_by_family(overstrike));
        let text = glyphs(&shaped[0].text[0].1);
        let second = glyphs(overstrike);
        assert_eq!(text.iter().map(|glyph| glyph.x).collect::<Vec<_>>(), second.iter().map(|glyph| glyph.x).collect::<Vec<_>>());
        let alphas: Vec<u8> = second.iter().map(|glyph| glyph.color_opt.map_or(u8::MAX, |color| color.a())).collect();
        assert!(alphas[..5].iter().all(|alpha| *alpha == u8::MAX));
        assert!(alphas[5..].iter().all(|alpha| *alpha == 0));

        let label = |text: &str| Label { x: 0.0, y: 0.0, width: 400.0, text: text.to_string(), color: Rgb::new(255, 255, 255), bold: true };
        assert!(shape_label(&mut fonts, &label("brisa"), cell).overstrike);
        assert!(!shape_label(&mut fonts, &label("brisa 🙂"), cell).overstrike);
    }

    #[test]
    fn cell_glyphs_cover_whole_pixels_without_gaps_or_overlap() {
        let cell = CellMetrics { width: 8.4, height: 17.0, font_size: 13.0 };
        let glyph = |column| crate::frame::CellGlyph { column, character: '─', color: Rgb::new(1, 2, 3) };
        let row = Row { segments: Vec::new(), glyphs: (0..5).map(glyph).collect() };
        let frame = Frame {
            rects: Vec::new(),
            images: Vec::new(),
            rows: vec![Arc::new(Row::default()), Arc::new(row)],
            cursor_blinks: false,
            cursor: None,
            text_origin: (3.3, 4.6),
        };
        let glyphs = cell_glyphs(&frame, cell);
        assert_eq!(glyphs.len(), 5);
        for pair in glyphs.windows(2) {
            assert_eq!(pair[0].left + pair[0].width, pair[1].left);
        }
        assert!(
            glyphs.iter().all(|glyph| glyph.left.fract() == 0.0 && glyph.width.fract() == 0.0 && glyph.top == 22.0 && glyph.height == 17.0)
        );
        assert!(glyphs.iter().all(|glyph| glyph.width == 8.0 || glyph.width == 9.0));
        let request = RasterizeCustomGlyphRequest {
            id: '┼' as u16,
            width: 9,
            height: 17,
            x_bin: glyphon::cosmic_text::SubpixelBin::Zero,
            y_bin: glyphon::cosmic_text::SubpixelBin::Zero,
            scale: 1.0,
        };
        assert_eq!(rasterize_cell_glyph(request).map(|glyph| glyph.data.len()), Some(9 * 17));
        assert!(rasterize_cell_glyph(RasterizeCustomGlyphRequest { id: 'a' as u16, ..request }).is_none());
    }

    #[test]
    fn features_parse_from_names_signs_and_values() {
        let feature = |text: &str| parse_feature(text).map(|feature| (feature.tag, feature.value));
        assert_eq!(feature("ss01"), Some((FeatureTag::new(b"ss01"), 1)));
        assert_eq!(feature("+calt"), Some((FeatureTag::new(b"calt"), 1)));
        assert_eq!(feature(" -liga "), Some((FeatureTag::new(b"liga"), 0)));
        assert_eq!(feature("cv05=2"), Some((FeatureTag::new(b"cv05"), 2)));
        assert_eq!(feature("toolong"), None);
        assert_eq!(feature("cv05=x"), None);
        assert_eq!(feature("a b "), None);
        let mut fonts = Fonts::new("DM Mono");
        fonts.set_features(false, &["ss01".to_string(), "bad".to_string()]);
        let tags: Vec<_> = fonts.attrs().font_features.features.iter().map(|feature| (feature.tag, feature.value)).collect();
        assert_eq!(tags.len(), 5);
        assert!(tags.contains(&(FeatureTag::new(b"calt"), 0)) && tags.contains(&(FeatureTag::new(b"ss01"), 1)));
    }

    #[test]
    fn runs_that_drift_off_the_cell_grid_are_drawn_cell_by_cell() {
        let mut fonts = Fonts::new("DM Mono");
        let cell = fonts.measure(14.0);
        let shaped = shape_row(&mut fonts, &prompt_row(), cell);
        assert_eq!(shaped[0].text.len(), 1);
        assert!(on_grid(&shaped[0].text[0].1, cell));

        let wider = CellMetrics { width: cell.width + 1.5, ..cell };
        let shaped = shape_row(&mut fonts, &prompt_row(), wider);
        let offsets: Vec<f32> = shaped[0].text.iter().map(|(offset, _)| *offset).collect();
        let expected: Vec<f32> = [0, 1, 2, 3, 4, 6, 7, 8, 9, 10].iter().map(|column| *column as f32 * wider.width).collect();
        assert_eq!(offsets, expected);
        assert!(shaped[0].text.iter().all(|(_, buffer)| on_grid(buffer, wider)));
    }

    #[test]
    fn overlay_text_can_grow_an_atlas_that_holds_cell_glyphs() {
        let instance = wgpu::Instance::default();
        let Ok(adapter) = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())) else { return };
        let Ok((device, queue)) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())) else { return };
        let mut fonts = Fonts::new("DM Mono");
        let cache = Cache::new(&device);
        let mut viewport = Viewport::new(&device, &cache);
        viewport.update(&queue, Resolution { width: 4096, height: 4096 });
        let mut atlas = TextAtlas::new(&device, &queue, &cache, wgpu::TextureFormat::Rgba8Unorm);
        let mut text = TextRenderer::new(&mut atlas, &device, wgpu::MultisampleState::default(), None);
        let mut overlay = TextRenderer::new(&mut atlas, &device, wgpu::MultisampleState::default(), None);
        let everywhere = TextBounds { left: 0, top: 0, right: 4096, bottom: 4096 };
        let color = TextColor::rgb(255, 255, 255);

        let blank = Buffer::new(&mut fonts.system, Metrics::new(1.0, 1.0));
        let powerline: Vec<CustomGlyph> = ['\u{E0B0}', '\u{2500}', '\u{2588}']
            .into_iter()
            .enumerate()
            .map(|(index, character)| CustomGlyph {
                id: character as u32 as u16,
                left: index as f32 * 40.0,
                top: 0.0,
                width: 40.0,
                height: 80.0,
                color: None,
                snap_to_physical_pixel: true,
                metadata: 0,
            })
            .collect();
        let cells = TextArea {
            buffer: &blank,
            left: 0.0,
            top: 0.0,
            scale: 1.0,
            bounds: everywhere,
            default_color: color,
            custom_glyphs: &powerline,
        };
        prepare_text(&mut text, &device, &queue, &mut fonts, &mut atlas, &viewport, [cells]);

        let mut menu = Buffer::new(&mut fonts.system, Metrics::new(96.0, 120.0));
        menu.set_size(Some(4096.0), Some(4096.0));
        let characters: String = ('!'..='~').chain('À'..='ÿ').collect();
        menu.set_text(&characters, &fonts.attrs().weight(Weight::BOLD), Shaping::Advanced, None);
        menu.shape_until_scroll(&mut fonts.system, false);
        let labels =
            TextArea { buffer: &menu, left: 0.0, top: 200.0, scale: 1.0, bounds: everywhere, default_color: color, custom_glyphs: &[] };
        prepare_text(&mut overlay, &device, &queue, &mut fonts, &mut atlas, &viewport, [labels]);
    }
}
