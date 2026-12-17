const SAMPLES: usize = 4;

#[rustfmt::skip]
const LINES: [&str; 128] = [
    "0101", "0202", "1010", "2020", "0101", "0202", "1010", "2020", "0101", "0202", "1010", "2020", "0110", "0210", "0120", "0220",
    "0011", "0012", "0021", "0022", "1100", "1200", "2100", "2200", "1001", "1002", "2001", "2002", "1110", "1210", "2110", "1120",
    "2120", "2210", "1220", "2220", "1011", "1012", "2011", "1021", "2021", "2012", "1022", "2022", "0111", "0112", "0211", "0212",
    "0121", "0122", "0221", "0222", "1101", "1102", "1201", "1202", "2101", "2102", "2201", "2202", "1111", "1112", "1211", "1212",
    "2111", "1121", "2121", "2112", "2211", "1122", "1221", "2212", "1222", "2122", "2221", "2222", "0101", "0202", "1010", "2020",
    "0303", "3030", "0310", "0130", "0330", "0013", "0031", "0033", "1300", "3100", "3300", "1003", "3001", "3003", "1310", "3130",
    "3330", "1013", "3031", "3033", "0313", "0131", "0333", "1303", "3101", "3303", "1313", "3131", "3333", "0000", "0000", "0000",
    "0000", "0000", "0000", "0000", "0001", "1000", "0100", "0010", "0002", "2000", "0200", "0020", "0201", "1020", "0102", "2010",
];

pub fn is_drawn(character: char) -> bool {
    matches!(character, '\u{2500}'..='\u{259F}' | '\u{E0B0}'..='\u{E0BF}')
}

struct Canvas {
    width: usize,
    height: usize,
    light: usize,
    data: Vec<u8>,
}

#[derive(Clone, Copy)]
struct Span {
    start: usize,
    end: usize,
}

fn band(total: usize, thickness: usize) -> Span {
    let start = total.saturating_sub(thickness) / 2;
    Span { start, end: (start + thickness).min(total) }
}

fn distance_to_segment(point: (f32, f32), from: (f32, f32), to: (f32, f32)) -> f32 {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let length = dx * dx + dy * dy;
    let along = if length == 0.0 { 0.0 } else { (((point.0 - from.0) * dx + (point.1 - from.1) * dy) / length).clamp(0.0, 1.0) };
    let (x, y) = (from.0 + along * dx - point.0, from.1 + along * dy - point.1);
    (x * x + y * y).sqrt()
}

impl Canvas {
    fn new(width: usize, height: usize) -> Self {
        let light = (height as f32 / 16.0).round().max(1.0) as usize;
        Self { width, height, light, data: vec![0; width * height] }
    }

    fn thickness(&self, weight: u8) -> usize {
        match weight {
            2 => self.light * 2,
            _ => self.light,
        }
    }

    fn fill(&mut self, x: Span, y: Span, alpha: u8) {
        for row in y.start.min(self.height)..y.end.min(self.height) {
            for column in x.start.min(self.width)..x.end.min(self.width) {
                let pixel = &mut self.data[row * self.width + column];
                *pixel = (*pixel).max(alpha);
            }
        }
    }

    fn rect(&mut self, x0: usize, x1: usize, y0: usize, y1: usize) {
        self.fill(Span { start: x0, end: x1 }, Span { start: y0, end: y1 }, u8::MAX);
    }

    fn shape(&mut self, inside: impl Fn(f32, f32) -> bool) {
        let step = 1.0 / SAMPLES as f32;
        for row in 0..self.height {
            for column in 0..self.width {
                let mut hits = 0;
                for sample_y in 0..SAMPLES {
                    for sample_x in 0..SAMPLES {
                        let x = column as f32 + (sample_x as f32 + 0.5) * step;
                        let y = row as f32 + (sample_y as f32 + 0.5) * step;
                        hits += usize::from(inside(x, y));
                    }
                }
                let alpha = (hits * 255 / (SAMPLES * SAMPLES)) as u8;
                let pixel = &mut self.data[row * self.width + column];
                *pixel = (*pixel).max(alpha);
            }
        }
    }

    fn stroke(&mut self, points: &[(f32, f32)], thickness: f32) {
        let half = thickness / 2.0;
        self.shape(|x, y| points.windows(2).any(|pair| distance_to_segment((x, y), pair[0], pair[1]) <= half));
    }

    fn lines(&mut self, arms: [u8; 4]) {
        let [up, right, down, left] = arms;
        let light = self.light;
        let (width, height) = (self.width, self.height);
        let single = |weight: u8| if weight == 1 || weight == 2 { self.thickness(weight) } else { 0 };
        let vertical_single = band(width, single(up).max(single(down)));
        let horizontal_single = band(height, single(left).max(single(right)));
        let vertical_double = up == 3 || down == 3;
        let horizontal_double = left == 3 || right == 3;
        let has_vertical = up != 0 || down != 0;
        let has_horizontal = left != 0 || right != 0;
        let double_v = band(width, light * 3);
        let double_h = band(height, light * 3);
        let (near_v, far_v) = (double_v.start, double_v.start + light * 2);
        let (near_h, far_h) = (double_h.start, double_h.start + light * 2);

        let right_start = |near_side: u8, far_side: u8| {
            if vertical_double {
                if near_side == 3 && far_side == 3 { far_v } else { near_v }
            } else if has_vertical {
                vertical_single.start
            } else {
                width / 2
            }
        };
        let left_end = |near_side: u8, far_side: u8| {
            if vertical_double {
                if near_side == 3 && far_side == 3 { near_v + light } else { far_v + light }
            } else if has_vertical {
                vertical_single.end
            } else {
                width / 2
            }
        };
        let down_start = |near_side: u8, far_side: u8| {
            if horizontal_double {
                if near_side == 3 && far_side == 3 { far_h } else { near_h }
            } else if has_horizontal {
                horizontal_single.start
            } else {
                height / 2
            }
        };
        let up_end = |near_side: u8, far_side: u8| {
            if horizontal_double {
                if near_side == 3 && far_side == 3 { near_h + light } else { far_h + light }
            } else if has_horizontal {
                horizontal_single.end
            } else {
                height / 2
            }
        };

        match right {
            0 => {}
            3 => {
                let top = right_start(if up == 3 { 3 } else { 0 }, 3);
                let bottom = right_start(if down == 3 { 3 } else { 0 }, 3);
                self.rect(top, width, near_h, near_h + light);
                self.rect(bottom, width, far_h, far_h + light);
            }
            weight => {
                let line = band(height, self.thickness(weight));
                self.rect(right_start(up, down), width, line.start, line.end);
            }
        }
        match left {
            0 => {}
            3 => {
                let top = left_end(if up == 3 { 3 } else { 0 }, 3);
                let bottom = left_end(if down == 3 { 3 } else { 0 }, 3);
                self.rect(0, top, near_h, near_h + light);
                self.rect(0, bottom, far_h, far_h + light);
            }
            weight => {
                let line = band(height, self.thickness(weight));
                self.rect(0, left_end(up, down), line.start, line.end);
            }
        }
        match down {
            0 => {}
            3 => {
                let first = down_start(if left == 3 { 3 } else { 0 }, 3);
                let second = down_start(if right == 3 { 3 } else { 0 }, 3);
                self.rect(near_v, near_v + light, first, height);
                self.rect(far_v, far_v + light, second, height);
            }
            weight => {
                let line = band(width, self.thickness(weight));
                self.rect(line.start, line.end, down_start(left, right), height);
            }
        }
        match up {
            0 => {}
            3 => {
                let first = up_end(if left == 3 { 3 } else { 0 }, 3);
                let second = up_end(if right == 3 { 3 } else { 0 }, 3);
                self.rect(near_v, near_v + light, 0, first);
                self.rect(far_v, far_v + light, 0, second);
            }
            weight => {
                let line = band(width, self.thickness(weight));
                self.rect(line.start, line.end, 0, up_end(left, right));
            }
        }
    }

    fn dashes(&mut self, horizontal: bool, weight: u8, count: usize) {
        let thickness = self.thickness(weight);
        let length = if horizontal { self.width } else { self.height };
        let across = if horizontal { band(self.height, thickness) } else { band(self.width, thickness) };
        let slot = length as f32 / count as f32;
        for index in 0..count {
            let start = (index as f32 * slot + slot * 0.25).round() as usize;
            let end = ((index as f32 * slot + slot * 0.75).round() as usize).max(start + 1);
            let along = Span { start, end };
            if horizontal { self.fill(along, across, u8::MAX) } else { self.fill(across, along, u8::MAX) }
        }
    }

    fn arc(&mut self, character: char) {
        let light = self.light;
        let (width, height) = (self.width as f32, self.height as f32);
        let x = band(self.width, light);
        let y = band(self.height, light);
        let center = ((x.start + x.end) as f32 / 2.0, (y.start + y.end) as f32 / 2.0);
        let (toward_x, toward_y) = match character {
            '╭' => (width, height),
            '╮' => (0.0, height),
            '╯' => (0.0, 0.0),
            _ => (width, 0.0),
        };
        let radius = (toward_x - center.0).abs().min((toward_y - center.1).abs());
        let sign_x = if toward_x > center.0 { 1.0 } else { -1.0 };
        let sign_y = if toward_y > center.1 { 1.0 } else { -1.0 };
        let pivot = (center.0 + sign_x * radius, center.1 + sign_y * radius);
        let mut points = vec![(center.0, toward_y + sign_y * light as f32)];
        for step in 0..=16 {
            let angle = step as f32 / 16.0 * std::f32::consts::FRAC_PI_2;
            points.push((pivot.0 - sign_x * radius * angle.cos(), pivot.1 - sign_y * radius * angle.sin()));
        }
        points.push((toward_x + sign_x * light as f32, center.1));
        self.stroke(&points, light as f32);
    }

    fn diagonal(&mut self, rising: bool, falling: bool) {
        let (width, height) = (self.width as f32, self.height as f32);
        let thickness = self.light as f32;
        let (dx, dy) = (width / height * thickness, thickness);
        if rising {
            self.stroke(&[(width + dx, -dy), (-dx, height + dy)], thickness);
        }
        if falling {
            self.stroke(&[(-dx, -dy), (width + dx, height + dy)], thickness);
        }
    }

    fn block(&mut self, character: char) {
        let (width, height) = (self.width, self.height);
        let eighths = |total: usize, count: usize| (total * count + 4) / 8;
        let (middle_x, middle_y) = (width / 2, height / 2);
        match character {
            '▀' => self.rect(0, width, 0, middle_y),
            '▁'..='▇' => {
                let count = character as usize - '▀' as usize;
                self.rect(0, width, height - eighths(height, count), height);
            }
            '█' => self.rect(0, width, 0, height),
            '▉'..='▏' => {
                let count = '▐' as usize - character as usize;
                self.rect(0, eighths(width, count), 0, height);
            }
            '▐' => self.rect(middle_x, width, 0, height),
            '░' | '▒' | '▓' => {
                let alpha = (character as usize - '░' as usize + 1) * 64;
                self.fill(Span { start: 0, end: width }, Span { start: 0, end: height }, alpha.min(255) as u8);
            }
            '▔' => self.rect(0, width, 0, eighths(height, 1)),
            '▕' => self.rect(width - eighths(width, 1), width, 0, height),
            _ => {
                let quadrants: [bool; 4] = match character {
                    '▖' => [false, false, true, false],
                    '▗' => [false, false, false, true],
                    '▘' => [true, false, false, false],
                    '▙' => [true, false, true, true],
                    '▚' => [true, false, false, true],
                    '▛' => [true, true, true, false],
                    '▜' => [true, true, false, true],
                    '▝' => [false, true, false, false],
                    '▞' => [false, true, true, false],
                    _ => [false, true, true, true],
                };
                let areas = [
                    (0, middle_x, 0, middle_y),
                    (middle_x, width, 0, middle_y),
                    (0, middle_x, middle_y, height),
                    (middle_x, width, middle_y, height),
                ];
                for (filled, (x0, x1, y0, y1)) in quadrants.into_iter().zip(areas) {
                    if filled {
                        self.rect(x0, x1, y0, y1);
                    }
                }
            }
        }
    }

    fn powerline(&mut self, character: char) {
        let (width, height) = (self.width as f32, self.height as f32);
        let middle = height / 2.0;
        let light = self.light as f32;
        let mirror = |x: f32| if matches!(character, '\u{E0B2}' | '\u{E0B3}' | '\u{E0B6}' | '\u{E0B7}') { width - x } else { x };
        match character {
            '\u{E0B0}' | '\u{E0B2}' => self.shape(|x, y| {
                let x = mirror(x);
                x <= width * (1.0 - (y - middle).abs() / middle)
            }),
            '\u{E0B1}' | '\u{E0B3}' => {
                let points = [(mirror(0.0), -light), (mirror(width - light / 2.0), middle), (mirror(0.0), height + light)];
                self.stroke(&points, light);
            }
            '\u{E0B4}' | '\u{E0B6}' => self.shape(|x, y| {
                let x = mirror(x);
                (x / width).powi(2) + ((y - middle) / middle).powi(2) <= 1.0
            }),
            '\u{E0B5}' | '\u{E0B7}' => {
                let points: Vec<(f32, f32)> = (0..=32)
                    .map(|step| {
                        let angle = (step as f32 / 32.0 - 0.5) * std::f32::consts::PI;
                        (mirror((width - light / 2.0) * angle.cos()), middle + (middle - light / 2.0) * angle.sin())
                    })
                    .collect();
                self.stroke(&points, light);
            }
            '\u{E0B8}' => self.shape(|x, y| x / width <= y / height),
            '\u{E0BA}' => self.shape(|x, y| x / width >= 1.0 - y / height),
            '\u{E0BC}' => self.shape(|x, y| x / width <= 1.0 - y / height),
            '\u{E0BE}' => self.shape(|x, y| x / width >= y / height),
            '\u{E0B9}' | '\u{E0BF}' => self.diagonal(false, true),
            _ => self.diagonal(true, false),
        }
    }
}

pub fn rasterize(character: char, width: usize, height: usize) -> Option<Vec<u8>> {
    if !is_drawn(character) || width == 0 || height == 0 {
        return None;
    }
    let mut canvas = Canvas::new(width, height);
    match character {
        '┄' | '┅' | '┈' | '┉' | '╌' | '╍' => {
            let count = match character {
                '┄' | '┅' => 3,
                '╌' | '╍' => 2,
                _ => 4,
            };
            canvas.dashes(true, if matches!(character, '┅' | '┉' | '╍') { 2 } else { 1 }, count);
        }
        '┆' | '┇' | '┊' | '┋' | '╎' | '╏' => {
            let count = match character {
                '┆' | '┇' => 3,
                '╎' | '╏' => 2,
                _ => 4,
            };
            canvas.dashes(false, if matches!(character, '┇' | '┋' | '╏') { 2 } else { 1 }, count);
        }
        '╭' | '╮' | '╯' | '╰' => canvas.arc(character),
        '╱' => canvas.diagonal(true, false),
        '╲' => canvas.diagonal(false, true),
        '╳' => canvas.diagonal(true, true),
        '\u{2500}'..='\u{257F}' => {
            let code = LINES[character as usize - 0x2500].as_bytes();
            canvas.lines([code[0] - b'0', code[1] - b'0', code[2] - b'0', code[3] - b'0']);
        }
        '\u{2580}'..='\u{259F}' => canvas.block(character),
        _ => canvas.powerline(character),
    }
    Some(canvas.data)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draw(character: char, width: usize, height: usize) -> Vec<u8> {
        rasterize(character, width, height).unwrap()
    }

    fn column(data: &[u8], width: usize, x: usize) -> Vec<u8> {
        data.chunks(width).map(|row| row[x]).collect()
    }

    fn edge_runs(pixels: &[u8]) -> Vec<usize> {
        pixels.iter().enumerate().filter(|(_, alpha)| **alpha == u8::MAX).map(|(index, _)| index).collect()
    }

    #[test]
    fn only_the_box_block_and_powerline_ranges_are_drawn() {
        assert!(is_drawn('─') && is_drawn('▟') && is_drawn('\u{E0B0}') && is_drawn('\u{E0BF}'));
        assert!(!is_drawn('a') && !is_drawn('\u{25A0}') && !is_drawn('\u{E0C0}'));
        assert_eq!(rasterize('a', 8, 16), None);
        assert_eq!(rasterize('─', 0, 16), None);
    }

    #[test]
    fn every_glyph_fills_its_cell_mask_at_any_size() {
        let characters = ('\u{2500}'..='\u{259F}').chain('\u{E0B0}'..='\u{E0BF}');
        for character in characters {
            for (width, height) in [(1, 1), (7, 17), (8, 18), (16, 34), (9, 40)] {
                let data = draw(character, width, height);
                assert_eq!(data.len(), width * height, "{character}");
                if width >= 7 {
                    assert!(data.iter().any(|alpha| *alpha > 0), "{character} {width}x{height} is empty");
                }
            }
        }
    }

    #[test]
    fn lines_meet_the_cell_edges_at_the_same_place_in_every_glyph() {
        let (width, height) = (9, 19);
        let horizontal = edge_runs(&column(&draw('─', width, height), width, 0));
        let vertical = edge_runs(&draw('│', width, height)[..width]);
        for character in ['┼', '├', '┤', '┬', '┴', '┌', '┐', '└', '┘', '╴', '╶', '╭', '╮', '╯', '╰'] {
            let data = draw(character, width, height);
            for (x, reaches) in [(0, "╴┼┤┬┴┐┘╮╯"), (width - 1, "╶┼├┬┴┌└╭╰")] {
                let expected = if reaches.contains(character) { horizontal.clone() } else { Vec::new() };
                assert_eq!(edge_runs(&column(&data, width, x)), expected, "{character} at x={x}");
            }
            for (y, reaches) in [(0, "┼├┤┴└┘╯╰"), (height - 1, "┼├┤┬┌┐╭╮")] {
                let expected = if reaches.contains(character) { vertical.clone() } else { Vec::new() };
                assert_eq!(edge_runs(&data[y * width..(y + 1) * width]), expected, "{character} at y={y}");
            }
        }
        let heavy = edge_runs(&column(&draw('━', width, height), width, 0));
        assert_eq!(heavy.len(), horizontal.len() * 2);
        assert_eq!(edge_runs(&column(&draw('┝', width, height), width, width - 1)), heavy);
    }

    #[test]
    fn double_corners_close_on_the_outside_and_open_on_the_inside() {
        let (width, height) = (12, 24);
        let data = draw('╔', width, height);
        let light = 2;
        let double = band(width, light * 3);
        let rows = band(height, light * 3);
        let at = |x: usize, y: usize| data[y * width + x];
        assert_eq!(at(double.start, rows.start), u8::MAX);
        assert_eq!(at(double.start + light, rows.start + light), 0);
        assert_eq!(at(double.start + light * 2, rows.start + light * 2), u8::MAX);
        assert_eq!(at(double.start, height - 1), u8::MAX);
        assert_eq!(at(width - 1, rows.start), u8::MAX);
        let cross = draw('╬', width, height);
        assert_eq!(cross[(rows.start + light) * width + double.start + light], 0);
        assert_eq!(cross[rows.start * width + double.start + light], 0);
        assert_eq!(cross[rows.start * width + double.start], u8::MAX);
        assert_eq!(cross[rows.start * width], u8::MAX);
    }

    #[test]
    fn blocks_and_shades_cover_their_fraction() {
        let (width, height) = (8, 16);
        let filled = |character| draw(character, width, height).iter().filter(|alpha| **alpha == u8::MAX).count();
        assert_eq!(filled('█'), 128);
        assert_eq!(filled('▄'), 64);
        assert_eq!(filled('▀'), 64);
        assert_eq!(filled('▁'), 16);
        assert_eq!(filled('▏'), 16);
        assert_eq!(filled('▚'), 64);
        assert_eq!(filled('▟'), 96);
        assert!(draw('▒', width, height).iter().all(|alpha| *alpha == 128));
    }

    #[test]
    fn powerline_triangles_touch_the_full_height_and_point_to_the_middle() {
        let (width, height) = (10, 20);
        let right = draw('\u{E0B0}', width, height);
        assert!(column(&right, width, 0).iter().filter(|alpha| **alpha == u8::MAX).count() >= height - 2);
        let tip = column(&right, width, width - 1);
        assert!(tip[height / 2] > 0 && tip[0] == 0 && tip[height - 1] == 0);
        let left = draw('\u{E0B2}', width, height);
        for row in 0..height {
            for x in 0..width {
                assert_eq!(left[row * width + x], right[row * width + width - 1 - x]);
            }
        }
    }
}
