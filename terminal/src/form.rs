use crate::config::{Rgb, Theme};
use crate::frame::{self, CellMetrics};
use crate::layout::Rect;
use crate::render::{Label, Layer};

#[derive(Clone, Debug, PartialEq)]
pub enum Field {
    Toggle(bool),
    Choice { options: Vec<String>, selected: usize },
    Number { value: f32, min: f32, max: f32, step: f32, decimals: usize, suffix: String },
    Text { value: String, placeholder: String },
    Color(Rgb),
    Button(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Line<K> {
    Heading(String),
    Note(String),
    Row { key: K, label: String, field: Field },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Page<K> {
    pub title: String,
    pub lines: Vec<Line<K>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Hit<K> {
    Page(usize),
    Toggle(K, bool),
    Choice(K, Rect),
    Step(K, f32),
    Text(K),
    Button(K),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Flag(bool),
    Index(usize),
    Number(f32),
    Text(String),
    Press,
}

pub struct Style<'a> {
    pub theme: &'a Theme,
    pub cell: CellMetrics,
    pub scale: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

fn rect(area: Rect, color: Rgb, alpha: f32) -> frame::Rect {
    rounded(area, color, alpha, 0.0)
}

fn rounded(area: Rect, color: Rgb, alpha: f32, radius: f32) -> frame::Rect {
    frame::Rect { x: area.x, y: area.y, width: area.width, height: area.height, color, alpha, radius }
}

fn grow(area: Rect, by: f32) -> Rect {
    Rect::new(area.x - by, area.y - by, area.width + by * 2.0, area.height + by * 2.0)
}

fn muted(theme: &Theme, amount: f32) -> Rgb {
    theme.foreground.mix(theme.background, amount)
}

pub fn format_number(value: f32, decimals: usize, suffix: &str) -> String {
    format!("{value:.decimals$}{suffix}")
}

pub struct Drawn<K> {
    pub hits: Vec<(Rect, Hit<K>)>,
    pub content_height: f32,
}

#[allow(clippy::too_many_arguments)]
pub fn draw<K: Clone + PartialEq>(
    style: &Style,
    pages: &[Page<K>],
    selected: usize,
    scroll: f32,
    editing: Option<(&K, &str)>,
    pointer: (f32, f32),
    layer: &mut Layer,
    body: &mut Layer,
) -> Drawn<K> {
    let theme = style.theme;
    let cell = style.cell;
    let scale = style.scale;
    let inset = (20.0 * scale).round();
    let gap = (8.0 * scale).round();
    let mut hits = Vec::new();
    let strip_height = (cell.height + 16.0 * scale).round();
    let mut tab_x = inset;
    let strip_y = style.top + (8.0 * scale).round();
    for (index, page) in pages.iter().enumerate() {
        let width = frame::text_width(&page.title, cell) + gap * 3.0;
        let area = Rect::new(tab_x, strip_y, width, strip_height);
        let active = index == selected;
        let hovered = area.contains(pointer.0, pointer.1);
        if active || hovered {
            layer.rects.push(rounded(area, theme.foreground, if active { 0.12 } else { 0.05 }, (8.0 * scale).round()));
        }
        layer.labels.push(Label {
            x: tab_x + gap * 1.5,
            y: strip_y + ((strip_height - cell.height) / 2.0).round(),
            width,
            text: page.title.clone(),
            color: if active { theme.foreground } else { muted(theme, 0.4) },
            bold: active,
        });
        hits.push((area, Hit::Page(index)));
        tab_x += width + gap / 2.0;
    }
    let body_top = strip_y + strip_height + gap * 1.5;
    let border = scale.round().max(1.0);
    layer.rects.push(rect(Rect::new(0.0, body_top - gap, style.width, border), muted(theme, 0.88), 1.0));
    let clip_top = body_top - gap + border;
    let clip = Rect::new(0.0, clip_top, style.width, (style.height - clip_top).max(0.0));
    body.clip = Some(clip);
    let Some(page) = pages.get(selected) else { return Drawn { hits, content_height: 0.0 } };
    let layer = body;
    let mut content_hits = Vec::new();
    let row_height = (cell.height + 18.0 * scale).round();
    let control_width = (260.0 * scale).min(style.width * 0.5).round();
    let control_x = style.width - inset - control_width;
    let control_height = (cell.height + 10.0 * scale).round();
    let mut y = body_top - scroll;
    let start = y;
    let visible = |top: f32, height: f32| top + height > clip_top && top < style.height;
    for line in &page.lines {
        match line {
            Line::Heading(text) => {
                y += gap;
                if visible(y, cell.height) {
                    layer.labels.push(Label {
                        x: inset,
                        y,
                        width: style.width - inset * 2.0,
                        text: text.clone(),
                        color: theme.cursor,
                        bold: true,
                    });
                }
                y += cell.height + gap;
            }
            Line::Note(text) => {
                if visible(y, cell.height) {
                    layer.labels.push(Label {
                        x: inset,
                        y,
                        width: style.width - inset * 2.0,
                        text: text.clone(),
                        color: muted(theme, 0.5),
                        bold: false,
                    });
                }
                y += cell.height + gap;
            }
            Line::Row { key, label, field } => {
                let top = y;
                y += row_height;
                if !visible(top, row_height) {
                    continue;
                }
                let text_y = top + ((row_height - cell.height) / 2.0).round();
                let label_end = match field {
                    Field::Toggle(_) => style.width - inset - (40.0 * scale).round(),
                    Field::Button(text) => style.width - inset - frame::text_width(text, cell) - (20.0 * scale).round(),
                    _ => control_x,
                };
                layer.labels.push(Label {
                    x: inset,
                    y: text_y,
                    width: (label_end - inset - gap * 2.0).max(cell.width * 4.0),
                    text: label.clone(),
                    color: theme.foreground,
                    bold: false,
                });
                let control_y = top + ((row_height - control_height) / 2.0).round();
                draw_field(
                    style,
                    key,
                    field,
                    editing,
                    pointer,
                    Rect::new(control_x, control_y, control_width, control_height),
                    layer,
                    &mut content_hits,
                );
                layer.rects.push(rect(
                    Rect::new(inset, top + row_height - border, style.width - inset * 2.0, border),
                    muted(theme, 0.93),
                    1.0,
                ));
            }
        }
    }
    hits.extend(content_hits.into_iter().filter_map(|(area, hit)| area.intersection(&clip).map(|area| (area, hit))));
    Drawn { hits, content_height: y - start + inset }
}

#[allow(clippy::too_many_arguments)]
fn draw_field<K: Clone + PartialEq>(
    style: &Style,
    key: &K,
    field: &Field,
    editing: Option<(&K, &str)>,
    pointer: (f32, f32),
    area: Rect,
    layer: &mut Layer,
    hits: &mut Vec<(Rect, Hit<K>)>,
) {
    let theme = style.theme;
    let cell = style.cell;
    let scale = style.scale;
    let pad = (10.0 * scale).round();
    let text_y = area.y + ((area.height - cell.height) / 2.0).round();
    let hovered = area.contains(pointer.0, pointer.1);
    let border = scale.round().max(1.0);
    let corner = (8.0 * scale).round();
    let boxed = |layer: &mut Layer, area: Rect, focused: bool| {
        let edge = if focused { theme.cursor } else { muted(theme, 0.82) };
        layer.rects.push(rounded(grow(area, border), edge, 1.0, corner + border));
        layer.rects.push(rounded(area, theme.background.mix(theme.foreground, if hovered { 0.08 } else { 0.04 }), 1.0, corner));
    };
    match field {
        Field::Toggle(on) => {
            let width = (40.0 * scale).round();
            let height = (22.0 * scale).round();
            let track = Rect::new(area.right() - width, area.y + ((area.height - height) / 2.0).round(), width, height);
            let fill = if *on { theme.cursor } else { muted(theme, if hovered { 0.7 } else { 0.78 }) };
            layer.rects.push(rounded(track, fill, 1.0, height / 2.0));
            let inset = (2.0 * scale).round();
            let knob = height - inset * 2.0;
            let knob_x = if *on { track.right() - knob - inset } else { track.x + inset };
            let knob_color = theme.foreground.mix(Rgb::new(255, 255, 255), 0.5);
            layer.rects.push(rounded(Rect::new(knob_x, track.y + inset, knob, knob), knob_color, 1.0, knob / 2.0));
            let reach = Rect::new(area.x, area.y, area.width, area.height);
            hits.push((reach, Hit::Toggle(key.clone(), !*on)));
        }
        Field::Choice { options, selected } => {
            boxed(layer, area, false);
            layer.labels.push(Label {
                x: area.x + pad,
                y: text_y,
                width: area.width - pad * 2.0 - cell.width * 2.0,
                text: options.get(*selected).cloned().unwrap_or_default(),
                color: theme.foreground,
                bold: false,
            });
            layer.labels.push(Label {
                x: area.right() - pad - cell.width,
                y: text_y,
                width: cell.width * 1.5,
                text: "▾".to_string(),
                color: muted(theme, 0.4),
                bold: false,
            });
            hits.push((area, Hit::Choice(key.clone(), area)));
        }
        Field::Number { value, min, max, step, decimals, suffix } => {
            boxed(layer, area, false);
            let button = area.height;
            let minus = Rect::new(area.x, area.y, button, area.height);
            let plus = Rect::new(area.right() - button, area.y, button, area.height);
            for (button_area, sign, enabled) in [(minus, "−", value > min), (plus, "+", value < max)] {
                if enabled && button_area.contains(pointer.0, pointer.1) {
                    layer.rects.push(rounded(
                        grow(button_area, -(3.0 * scale).round()),
                        theme.foreground,
                        0.1,
                        corner - (3.0 * scale).round(),
                    ));
                }
                layer.labels.push(Label {
                    x: button_area.x + ((button_area.width - cell.width) / 2.0).round(),
                    y: text_y,
                    width: cell.width * 1.5,
                    text: sign.to_string(),
                    color: if enabled { theme.foreground } else { muted(theme, 0.7) },
                    bold: true,
                });
            }
            let text = format_number(*value, *decimals, suffix);
            let text_width = frame::text_width(&text, cell);
            layer.labels.push(Label {
                x: area.x + ((area.width - text_width) / 2.0).round(),
                y: text_y,
                width: text_width + cell.width,
                text,
                color: theme.foreground,
                bold: false,
            });
            if value > min {
                hits.push((minus, Hit::Step(key.clone(), (value - step).max(*min))));
            }
            if value < max {
                hits.push((plus, Hit::Step(key.clone(), (value + step).min(*max))));
            }
        }
        Field::Text { value, placeholder } => {
            let active = editing.filter(|(editing_key, _)| *editing_key == key);
            boxed(layer, area, active.is_some());
            let shown = active.map(|(_, text)| text.to_string()).unwrap_or_else(|| value.clone());
            let (text, color) = if shown.is_empty() && active.is_none() {
                (placeholder.clone(), muted(theme, 0.55))
            } else {
                (shown.clone(), theme.foreground)
            };
            let room = area.width - pad * 2.0;
            layer.labels.push(Label { x: area.x + pad, y: text_y, width: room, text, color, bold: false });
            if active.is_some() {
                let caret = (area.x + pad + frame::text_width(&shown, cell)).min(area.right() - pad);
                layer.rects.push(rect(Rect::new(caret, text_y, (2.0 * scale).round().max(1.0), cell.height), theme.cursor, 1.0));
            }
            hits.push((area, Hit::Text(key.clone())));
        }
        Field::Color(color) => {
            let active = editing.filter(|(editing_key, _)| *editing_key == key);
            let width = (cell.width * 12.0 + pad * 2.0).min(area.width);
            let field = Rect::new(area.right() - width, area.y, width, area.height);
            boxed(layer, field, active.is_some());
            let swatch = (area.height - pad).max(4.0);
            let swatch_area = Rect::new(field.x + (pad / 2.0).round(), field.y + (pad / 2.0).round(), swatch, swatch);
            let shown = active.map(|(_, text)| text.to_string()).unwrap_or_else(|| color.hex());
            let preview = Rgb::parse(&shown).unwrap_or(*color);
            layer.rects.push(rounded(swatch_area, preview, 1.0, swatch / 2.0));
            let text_x = swatch_area.right() + pad / 2.0;
            layer.labels.push(Label {
                x: text_x,
                y: text_y,
                width: field.right() - text_x - pad / 2.0,
                text: shown.clone(),
                color: theme.foreground,
                bold: false,
            });
            if active.is_some() {
                let caret = (text_x + frame::text_width(&shown, cell)).min(field.right() - pad / 2.0);
                layer.rects.push(rect(Rect::new(caret, text_y, (2.0 * scale).round().max(1.0), cell.height), theme.cursor, 1.0));
            }
            hits.push((field, Hit::Text(key.clone())));
        }
        Field::Button(label) => {
            let width = (frame::text_width(label, cell) + pad * 2.0).min(area.width);
            let button = Rect::new(area.right() - width, area.y, width, area.height);
            layer.rects.push(rounded(button, theme.foreground, if button.contains(pointer.0, pointer.1) { 0.14 } else { 0.08 }, corner));
            layer.labels.push(Label { x: button.x + pad, y: text_y, width, text: label.clone(), color: theme.foreground, bold: false });
            hits.push((button, Hit::Button(key.clone())));
        }
    }
}

pub fn hit<K: Clone>(hits: &[(Rect, Hit<K>)], x: f32, y: f32) -> Option<Hit<K>> {
    hits.iter().rev().find(|(area, _)| area.contains(x, y)).map(|(_, hit)| hit.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::builtin_themes;

    fn style(theme: &Theme) -> Style<'_> {
        Style { theme, cell: CellMetrics { width: 8.0, height: 16.0, font_size: 13.0 }, scale: 1.0, top: 0.0, width: 640.0, height: 480.0 }
    }

    #[test]
    fn rows_report_their_controls() {
        let theme = builtin_themes().remove(0);
        let pages = vec![
            Page {
                title: "General".to_string(),
                lines: vec![Line::Row { key: 1, label: "Copy".to_string(), field: Field::Toggle(false) }],
            },
            Page {
                title: "Text".to_string(),
                lines: vec![
                    Line::Heading("Font".to_string()),
                    Line::Row {
                        key: 2,
                        label: "Size".to_string(),
                        field: Field::Number { value: 13.0, min: 6.0, max: 72.0, step: 1.0, decimals: 0, suffix: " pt".to_string() },
                    },
                ],
            },
        ];
        let drawn = draw(&style(&theme), &pages, 0, 0.0, None, (0.0, 0.0), &mut Layer::default(), &mut Layer::default());
        assert!(drawn.hits.iter().any(|(_, hit)| *hit == Hit::Page(1)));
        let (area, _) = drawn.hits.iter().find(|(_, hit)| matches!(hit, Hit::Toggle(1, true))).unwrap();
        assert_eq!(hit(&drawn.hits, area.x + 2.0, area.y + 2.0), Some(Hit::Toggle(1, true)));

        let drawn = draw(&style(&theme), &pages, 1, 0.0, None, (0.0, 0.0), &mut Layer::default(), &mut Layer::default());
        let steps: Vec<f32> =
            drawn.hits.iter().filter_map(|(_, hit)| if let Hit::Step(2, value) = hit { Some(*value) } else { None }).collect();
        assert_eq!(steps, vec![12.0, 14.0]);
        assert!(format_number(0.78, 2, "").starts_with("0.78"));

        for scroll in (0..80).step_by(5) {
            let mut body = Layer::default();
            let drawn = draw(&style(&theme), &pages, 0, scroll as f32, None, (0.0, 0.0), &mut Layer::default(), &mut body);
            let clip = body.clip.unwrap();
            let strip = drawn.hits.iter().filter(|(_, hit)| matches!(hit, Hit::Page(_))).map(|(area, _)| area.bottom()).fold(0.0, f32::max);
            assert!(clip.y >= strip);
            assert!(drawn.hits.iter().filter(|(_, hit)| !matches!(hit, Hit::Page(_))).all(|(area, _)| area.y >= clip.y));
        }
    }
}
