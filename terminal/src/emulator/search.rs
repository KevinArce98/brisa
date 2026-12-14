use std::ops::RangeInclusive;

use alacritty_terminal::index::{Boundary, Direction, Point as TermPoint, Side as TermSide};
use alacritty_terminal::term::search::{RegexIter, RegexSearch};

use super::{Point, Screen, ScreenKind, vt};

pub type Match = RangeInclusive<Point>;

pub struct Regex {
    pattern: String,
    native: vt::search::RegexSearch,
    alacritty: Option<RegexSearch>,
}

impl Regex {
    pub fn new(pattern: &str) -> Option<Self> {
        Some(Self { pattern: pattern.to_string(), native: vt::search::RegexSearch::new(pattern)?, alacritty: None })
    }

    fn alacritty(&mut self) -> Option<&mut RegexSearch> {
        if self.alacritty.is_none() {
            self.alacritty = RegexSearch::new(&self.pattern).ok();
        }
        self.alacritty.as_mut()
    }
}

fn found(range: RangeInclusive<TermPoint>) -> Match {
    Point::from_term(*range.start())..=Point::from_term(*range.end())
}

impl Screen<'_> {
    pub fn search(&self, regex: &mut Regex, origin: Point, upward: bool) -> Option<Match> {
        let (direction, side) = if upward { (Direction::Left, TermSide::Right) } else { (Direction::Right, TermSide::Left) };
        match &self.0 {
            ScreenKind::Alacritty(term) => term.search_next(regex.alacritty()?, origin.to_term(), direction, side, None).map(found),
            ScreenKind::Native(terminal, _) => {
                let (direction, side) = if upward {
                    (vt::search::Direction::Left, super::Side::Right)
                } else {
                    (vt::search::Direction::Right, super::Side::Left)
                };
                vt::search::search_next(terminal, &mut regex.native, origin, direction, side, None)
            }
        }
    }

    pub fn matches<'a>(&'a self, regex: &'a mut Regex, start: Point, end: Point) -> Box<dyn Iterator<Item = Match> + 'a> {
        match &self.0 {
            ScreenKind::Alacritty(term) => match regex.alacritty() {
                Some(alacritty) => {
                    Box::new(RegexIter::new(start.to_term(), end.to_term(), Direction::Right, &**term, alacritty).map(found))
                }
                None => Box::new(std::iter::empty()),
            },
            ScreenKind::Native(terminal, _) => {
                Box::new(vt::search::Matches::new(terminal, &mut regex.native, start, end, vt::search::Direction::Right))
            }
        }
    }

    pub fn next_point(&self, point: Point) -> Point {
        match &self.0 {
            ScreenKind::Alacritty(term) => Point::from_term(point.to_term().add(&**term, Boundary::None, 1)),
            ScreenKind::Native(terminal, _) => vt::search::next_point(terminal, point),
        }
    }

    pub fn previous_point(&self, point: Point) -> Point {
        match &self.0 {
            ScreenKind::Alacritty(term) => Point::from_term(point.to_term().sub(&**term, Boundary::None, 1)),
            ScreenKind::Native(terminal, _) => vt::search::previous_point(terminal, point),
        }
    }
}
