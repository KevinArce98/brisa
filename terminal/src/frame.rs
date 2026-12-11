use crate::blocks::{self, RowKind, ShellState};
use crate::config::{Rgb, Theme};
use crate::emulator::{Color, CursorShape, Match, Palette, Screen};
use crate::images::parse_image_uri;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub color: Rgb,
    pub alpha: f32,
    pub radius: f32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub color: Rgb,
    pub bold: bool,
    pub italic: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Segment {
    pub column: usize,
    pub cells: usize,
    pub ascii: bool,
    pub spans: Vec<Span>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    pub segments: Vec<Segment>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImageTile {
    pub id: u64,
    pub row: usize,
    pub x: f32,
    pub y: f32,
}

pub struct Frame {
    pub rects: Vec<Rect>,
    pub images: Vec<ImageTile>,
    pub rows: Vec<Row>,
    pub cursor_blinks: bool,
    pub cursor: Option<(usize, usize)>,
    pub text_origin: (f32, f32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CellMetrics {
    pub width: f32,
    pub height: f32,
    pub font_size: f32,
}

pub struct FrameInput<'a> {
    pub theme: &'a Theme,
    pub cell: CellMetrics,
    pub origin: (f32, f32),
    pub padding: f32,
    pub scale: f32,
    pub focused: bool,
    pub blink_visible: bool,
    pub shell: &'a ShellState,
    pub matches: &'a [Match],
    pub current_match: Option<&'a Match>,
}

pub fn indexed_color(index: usize, palette: &Palette, theme: &Theme) -> Rgb {
    if let Some(rgb) = palette.get(index) {
        return Rgb::new(rgb.r, rgb.g, rgb.b);
    }
    const CUBE: [u8; 6] = [0, 95, 135, 175, 215, 255];
    match index {
        0..=15 => theme.ansi[index],
        16..=231 => {
            let cube = index - 16;
            Rgb::new(CUBE[cube / 36], CUBE[(cube / 6) % 6], CUBE[cube % 6])
        }
        232..=255 => {
            let level = 8 + (index - 232) as u8 * 10;
            Rgb::new(level, level, level)
        }
        256 | 267 => theme.foreground,
        257 => theme.background,
        258 => theme.cursor,
        259..=266 => indexed_color(index - 259, palette, theme).mix(theme.background, 0.34),
        268 => theme.foreground.mix(theme.background, 0.34),
        _ => theme.foreground,
    }
}

fn resolve(color: Color, palette: &Palette, theme: &Theme) -> Rgb {
    match color {
        Color::Rgb(rgb) => Rgb::new(rgb.r, rgb.g, rgb.b),
        Color::Indexed(index) => indexed_color(index, palette, theme),
    }
}

struct RowBuilder {
    row: Row,
    open: Option<usize>,
}

impl RowBuilder {
    fn new() -> Self {
        Self { row: Row::default(), open: None }
    }

    fn push(&mut self, column: usize, width: usize, text: String, color: Rgb, bold: bool, italic: bool) {
        let ascii = text.len() == 1 && text.is_ascii();
        let blank = text == " ";
        if ascii {
            if let Some(index) = self.open {
                let segment = &mut self.row.segments[index];
                if segment.column + segment.cells == column {
                    segment.cells += 1;
                    match segment.spans.last_mut() {
                        Some(span) if blank || (span.color == color && span.bold == bold && span.italic == italic) => {
                            span.text.push_str(&text)
                        }
                        _ => segment.spans.push(Span { text, color, bold, italic }),
                    }
                    return;
                }
            }
            if blank {
                self.open = None;
                return;
            }
            self.row.segments.push(Segment {
                column,
                cells: 1,
                ascii: true,
                spans: vec![Span { text, color, bold, italic }],
            });
            self.open = Some(self.row.segments.len() - 1);
        } else {
            self.row.segments.push(Segment {
                column,
                cells: width,
                ascii: false,
                spans: vec![Span { text, color, bold, italic }],
            });
            self.open = None;
        }
    }

    fn finish(mut self) -> Row {
        for segment in &mut self.row.segments {
            while let Some(span) = segment.spans.last_mut() {
                let trimmed = span.text.trim_end_matches(' ').len();
                let removed = span.text.len() - trimmed;
                span.text.truncate(trimmed);
                segment.cells -= removed.min(segment.cells);
                if span.text.is_empty() {
                    segment.spans.pop();
                } else {
                    break;
                }
            }
        }
        self.row.segments.retain(|segment| !segment.spans.is_empty());
        self.row
    }
}

fn push_background(rects: &mut Vec<Rect>, x: f32, y: f32, width: f32, height: f32, color: Rgb) {
    if let Some(last) = rects.last_mut() {
        if last.y == y && last.height == height && last.color == color && (last.x + last.width - x).abs() < 0.01 {
            last.width += width;
            return;
        }
    }
    rects.push(Rect { x, y, width, height, color, alpha: 1.0, radius: 0.0 });
}

pub fn build(term: &Screen, input: &FrameInput) -> Frame {
    let theme = input.theme;
    let cell = input.cell;
    let left = input.origin.0 + input.padding;
    let top = input.origin.1 + input.padding;
    let content = term.renderable();
    let offset = content.display_offset;
    let palette = &content.palette;
    let lines = term.screen_lines();
    let thickness = (input.scale * 1.0).round().max(1.0);

    let cursor = content.cursor;
    let cursor_shape = cursor.shape;
    let cursor_point = cursor.viewport;
    let cursor_visible = cursor_shape != CursorShape::Hidden && (!cursor.blinking || !input.focused || input.blink_visible);
    let solid_block = cursor_visible && input.focused && cursor_shape == CursorShape::Block;

    let mut backgrounds = Vec::new();
    let mut decorations = Vec::new();
    let mut images: Vec<ImageTile> = Vec::new();
    let mut last_tile = None;
    let mut builders: Vec<RowBuilder> = (0..lines).map(|_| RowBuilder::new()).collect();

    for visible in content.cells {
        let (line, column) = (visible.line, visible.column);
        let grid_cell = visible.cell;
        if grid_cell.is_spacer() {
            continue;
        }
        let width = if grid_cell.is_wide() { 2 } else { 1 };
        let mut foreground = resolve(grid_cell.foreground(), palette, theme);
        let mut background = resolve(grid_cell.background(), palette, theme);
        if grid_cell.dim() {
            foreground = foreground.mix(background, 0.34);
        }
        if grid_cell.inverse() {
            std::mem::swap(&mut foreground, &mut background);
        }
        if input.current_match.is_some_and(|found| found.contains(&visible.point)) {
            background = theme.ansi[3];
            foreground = theme.background;
        } else if input.matches.iter().any(|found| found.contains(&visible.point)) {
            background = theme.ansi[3].mix(theme.background, 0.6);
        }
        if visible.selected {
            background = theme.selection;
        }
        let at_cursor = cursor_point == Some((line, column));
        if solid_block && at_cursor {
            background = theme.cursor;
            foreground = theme.background;
        }

        let x = left + column as f32 * cell.width;
        let y = top + line as f32 * cell.height;
        let cell_width = cell.width * width as f32;
        if let Some((id, row)) = grid_cell.hyperlink().and_then(|link| parse_image_uri(link.uri())) {
            if last_tile != Some((line, id, row)) {
                last_tile = Some((line, id, row));
                images.push(ImageTile { id, row, x, y });
            }
        }
        if background != theme.background {
            push_background(&mut backgrounds, x, y, cell_width, cell.height, background);
        }
        if grid_cell.underlined() {
            let color = grid_cell.underline_color().map(|color| resolve(color, palette, theme)).unwrap_or(foreground);
            let top = y + cell.height - thickness * 2.0;
            decorations.push(Rect { x, y: top, width: cell_width, height: thickness, color, alpha: 1.0, radius: 0.0 });
            if grid_cell.double_underline() {
                decorations.push(Rect { x, y: top - thickness * 2.0, width: cell_width, height: thickness, color, alpha: 1.0, radius: 0.0 });
            }
        }
        if grid_cell.strikeout() {
            let top = y + (cell.height * 0.55).round();
            decorations.push(Rect { x, y: top, width: cell_width, height: thickness, color: foreground, alpha: 1.0, radius: 0.0 });
        }

        let character = grid_cell.character();
        let mut text = if grid_cell.hidden() || character == '\0' || character == '\t' {
            " ".to_string()
        } else {
            character.to_string()
        };
        text.extend(grid_cell.zerowidth().iter());
        builders[line].push(column, width, text, foreground, grid_cell.bold(), grid_cell.italic());
    }

    let mut rects = backgrounds;
    if input.shell.has_failures() {
        let first_line = -(offset as i32);
        let last_line = lines as i32 - 1 - offset as i32;
        let gutter = (input.scale * 2.0).round().max(1.0);
        let x = input.origin.0 + (input.padding - (input.scale * 5.0).round()).max(1.0);
        for (line, kind) in blocks::classify(term, first_line, last_line) {
            if let RowKind::Output(block) = kind {
                if input.shell.failed(block) {
                    let y = top + (line + offset as i32) as f32 * cell.height;
                    rects.push(Rect { x, y, width: gutter, height: cell.height, color: theme.ansi[1], alpha: 1.0, radius: 0.0 });
                }
            }
        }
    }
    if let Some((line, column)) = cursor_point.filter(|_| cursor_visible) {
        let x = left + column as f32 * cell.width;
        let y = top + line as f32 * cell.height;
        let bar = (input.scale * 2.0).round().max(1.0);
        let color = theme.cursor;
        let shape = if input.focused { cursor_shape } else { CursorShape::HollowBlock };
        match shape {
            CursorShape::Beam => rects.push(Rect { x, y, width: bar, height: cell.height, color, alpha: 1.0, radius: 0.0 }),
            CursorShape::Underline => rects.push(Rect { x, y: y + cell.height - bar, width: cell.width, height: bar, color, alpha: 1.0, radius: 0.0 }),
            CursorShape::HollowBlock => {
                rects.push(Rect { x, y, width: cell.width, height: thickness, color, alpha: 1.0, radius: 0.0 });
                rects.push(Rect { x, y: y + cell.height - thickness, width: cell.width, height: thickness, color, alpha: 1.0, radius: 0.0 });
                rects.push(Rect { x, y, width: thickness, height: cell.height, color, alpha: 1.0, radius: 0.0 });
                rects.push(Rect { x: x + cell.width - thickness, y, width: thickness, height: cell.height, color, alpha: 1.0, radius: 0.0 });
            }
            CursorShape::Block | CursorShape::Hidden => {}
        }
    }
    rects.extend(decorations);

    Frame {
        rects,
        images,
        rows: builders.into_iter().map(RowBuilder::finish).collect(),
        cursor_blinks: cursor.blinking && cursor_shape != CursorShape::Hidden,
        cursor: cursor_point,
        text_origin: (left, top),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::builtin_themes;

    #[test]
    fn ascii_runs_merge_and_trailing_spaces_drop() {
        let color = Rgb::new(1, 2, 3);
        let mut builder = RowBuilder::new();
        for (column, character) in "ls  -la   ".chars().enumerate() {
            builder.push(column, 1, character.to_string(), color, false, false);
        }
        let row = builder.finish();
        assert_eq!(row.segments.len(), 1);
        assert_eq!(row.segments[0].spans[0].text, "ls  -la");
        assert_eq!(row.segments[0].cells, 7);
    }

    #[test]
    fn non_ascii_cells_get_their_own_segment() {
        let color = Rgb::new(1, 2, 3);
        let mut builder = RowBuilder::new();
        builder.push(0, 1, "a".into(), color, false, false);
        builder.push(1, 2, "界".into(), color, false, false);
        builder.push(3, 1, "b".into(), color, false, false);
        let row = builder.finish();
        let columns: Vec<_> = row.segments.iter().map(|segment| segment.column).collect();
        assert_eq!(columns, vec![0, 1, 3]);
        assert!(!row.segments[1].ascii);
    }

    #[test]
    fn style_changes_split_spans_inside_a_run() {
        let mut builder = RowBuilder::new();
        builder.push(0, 1, "a".into(), Rgb::new(1, 1, 1), false, false);
        builder.push(1, 1, "b".into(), Rgb::new(2, 2, 2), true, false);
        let row = builder.finish();
        assert_eq!(row.segments.len(), 1);
        assert_eq!(row.segments[0].spans.len(), 2);
    }

    #[test]
    fn palette_covers_the_256_color_cube() {
        let theme = builtin_themes().remove(0);
        let palette = Palette::default();
        assert_eq!(indexed_color(1, &palette, &theme), theme.ansi[1]);
        assert_eq!(indexed_color(16, &palette, &theme), Rgb::new(0, 0, 0));
        assert_eq!(indexed_color(231, &palette, &theme), Rgb::new(255, 255, 255));
        assert_eq!(indexed_color(232, &palette, &theme), Rgb::new(8, 8, 8));
        assert_eq!(indexed_color(257, &palette, &theme), theme.background);
    }
}
