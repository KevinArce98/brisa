use std::ops::RangeInclusive;

use alacritty_terminal::index::{Boundary, Direction, Point as TermPoint, Side as TermSide};
use alacritty_terminal::term::search::{RegexIter, RegexSearch};

use super::{Point, Screen, ScreenKind};

pub type Match = RangeInclusive<Point>;

pub struct Regex(RegexSearch);

impl Regex {
    pub fn new(pattern: &str) -> Option<Self> {
        RegexSearch::new(pattern).ok().map(Self)
    }
}

fn found(range: RangeInclusive<TermPoint>) -> Match {
    Point::from_term(*range.start())..=Point::from_term(*range.end())
}

impl Screen<'_> {
    pub fn search(&self, regex: &mut Regex, origin: Point, upward: bool) -> Option<Match> {
        let (direction, side) = if upward { (Direction::Left, TermSide::Right) } else { (Direction::Right, TermSide::Left) };
        match &self.0 {
            ScreenKind::Alacritty(term) => term.search_next(&mut regex.0, origin.to_term(), direction, side, None).map(found),
            ScreenKind::Native(..) => None,
        }
    }

    pub fn matches<'a>(&'a self, regex: &'a mut Regex, start: Point, end: Point) -> Box<dyn Iterator<Item = Match> + 'a> {
        match &self.0 {
            ScreenKind::Alacritty(term) => {
                Box::new(RegexIter::new(start.to_term(), end.to_term(), Direction::Right, &**term, &mut regex.0).map(found))
            }
            ScreenKind::Native(..) => Box::new(std::iter::empty()),
        }
    }

    pub fn next_point(&self, point: Point) -> Point {
        match &self.0 {
            ScreenKind::Alacritty(term) => Point::from_term(point.to_term().add(&**term, Boundary::None, 1)),
            ScreenKind::Native(..) => point,
        }
    }

    pub fn previous_point(&self, point: Point) -> Point {
        match &self.0 {
            ScreenKind::Alacritty(term) => Point::from_term(point.to_term().sub(&**term, Boundary::None, 1)),
            ScreenKind::Native(..) => point,
        }
    }
}
