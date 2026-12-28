use std::time::{Duration, Instant};

use crate::blocks::{self, ShellState};
use crate::emulator::Screen;
use crate::layout::Rect;

const REFRESH_INTERVAL: Duration = Duration::from_millis(250);
const WIDTH_POINTS: f32 = 8.0;
const SHORTEST_THUMB_POINTS: f32 = 16.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct View {
    pub topmost: i32,
    pub bottommost: i32,
    pub offset: usize,
    pub lines: usize,
}

impl View {
    pub fn of(term: &Screen) -> Self {
        Self { topmost: term.topmost_line(), bottommost: term.bottommost_line(), offset: term.display_offset(), lines: term.screen_lines() }
    }

    pub fn has_history(&self) -> bool {
        self.topmost < 0
    }

    fn total(&self) -> f32 {
        (self.bottommost - self.topmost + 1).max(1) as f32
    }

    pub fn line_y(&self, track: Rect, line: i32) -> f32 {
        track.y + (line - self.topmost) as f32 / self.total() * track.height
    }

    pub fn thumb(&self, track: Rect, scale: f32) -> Rect {
        let height = (self.lines as f32 / self.total() * track.height).max(SHORTEST_THUMB_POINTS * scale).min(track.height);
        let top = self.line_y(track, -(self.offset as i32)).min(track.bottom() - height);
        Rect::new(track.x, top, track.width, height)
    }

    pub fn offset_at(&self, track: Rect, y: f32) -> usize {
        let fraction = ((y - track.y) / track.height.max(1.0)).clamp(0.0, 1.0);
        let center = self.topmost as f32 + fraction * self.total();
        let top = (center - self.lines as f32 / 2.0).round() as i32;
        let lowest_top = self.bottommost - self.lines as i32 + 1;
        (-top.clamp(self.topmost, lowest_top.max(self.topmost))).max(0) as usize
    }
}

pub fn track(pane: Rect, scale: f32) -> Rect {
    let width = (WIDTH_POINTS * scale).round();
    Rect::new(pane.right() - width, pane.y, width, pane.height)
}

#[derive(Default)]
pub struct Marks {
    pub lines: Vec<(i32, bool)>,
    key: Option<(i32, u64, Option<u64>)>,
    refreshed: Option<Instant>,
    pub due: Option<Instant>,
}

impl Marks {
    pub fn refresh(&mut self, term: &Screen, shell: &ShellState, now: Instant) {
        let stamp = (0..term.screen_lines() as i32).filter_map(|line| term.line_stamp(line)).max().unwrap_or(0);
        let key = (term.topmost_line(), stamp, shell.last_finished);
        if self.key == Some(key) {
            self.due = None;
            return;
        }
        if let Some(next) = self.refreshed.map(|refreshed| refreshed + REFRESH_INTERVAL)
            && now < next
        {
            self.due = Some(next);
            return;
        }
        self.lines = blocks::prompt_marks(term, shell);
        self.key = Some(key);
        self.refreshed = Some(now);
        self.due = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRACK: Rect = Rect { x: 100.0, y: 0.0, width: 8.0, height: 100.0 };

    fn view(topmost: i32, offset: usize) -> View {
        View { topmost, bottommost: 9, offset, lines: 10 }
    }

    #[test]
    fn marks_left_behind_by_a_hidden_pane_ask_for_one_redraw() {
        let term = crate::emulator::Emulator::headless(80, 24);
        let shell = ShellState::default();
        let mut marks = Marks::default();
        let start = Instant::now();
        term.feed(b"one\r\n");
        marks.refresh(&term.lock(), &shell, start);
        term.feed(b"two\r\n");
        marks.refresh(&term.lock(), &shell, start);
        let due = marks.due.expect("output that keeps flowing postpones the marks");
        assert!(!crate::pane::elapsed(&mut marks.due, due - Duration::from_millis(1)));
        assert!(crate::pane::elapsed(&mut marks.due, due));
        assert!(!crate::pane::elapsed(&mut marks.due, due + Duration::from_secs(1)));
        marks.refresh(&term.lock(), &shell, due);
        assert_eq!(marks.due, None);
    }

    #[test]
    fn the_thumb_covers_the_visible_lines() {
        let bottom = view(-90, 0).thumb(TRACK, 0.5);
        assert_eq!((bottom.y, bottom.height), (90.0, 10.0));
        let top = view(-90, 90).thumb(TRACK, 0.5);
        assert_eq!((top.y, top.height), (0.0, 10.0));
        let short = view(-9990, 0).thumb(TRACK, 2.0);
        assert_eq!((short.y, short.height), (68.0, 32.0));
    }

    #[test]
    fn clicking_the_track_centers_that_part_of_the_history() {
        let history = view(-90, 0);
        assert_eq!(history.offset_at(TRACK, 0.0), 90);
        assert_eq!(history.offset_at(TRACK, 100.0), 0);
        assert_eq!(history.offset_at(TRACK, 50.0), 45);
        assert_eq!(history.offset_at(TRACK, -20.0), 90);
        assert_eq!(view(0, 0).offset_at(TRACK, 0.0), 0);
    }

    #[test]
    fn marks_sit_where_their_line_is() {
        let history = view(-90, 0);
        assert_eq!(history.line_y(TRACK, -90), 0.0);
        assert_eq!(history.line_y(TRACK, -40), 50.0);
        assert!(!view(0, 0).has_history());
        assert!(history.has_history());
    }
}
