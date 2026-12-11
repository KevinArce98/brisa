use std::ops::RangeInclusive;

use alacritty_terminal::index::{Boundary, Direction, Point as TermPoint, Side as TermSide};
use alacritty_terminal::term::search::{RegexIter, RegexSearch};

use super::{Point, Screen};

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
        self.0.search_next(&mut regex.0, origin.to_term(), direction, side, None).map(found)
    }

    pub fn matches<'a>(&'a self, regex: &'a mut Regex, start: Point, end: Point) -> impl Iterator<Item = Match> + 'a {
        RegexIter::new(start.to_term(), end.to_term(), Direction::Right, &*self.0, &mut regex.0).map(found)
    }

    pub fn next_point(&self, point: Point) -> Point {
        Point::from_term(point.to_term().add(&*self.0, Boundary::None, 1))
    }

    pub fn previous_point(&self, point: Point) -> Point {
        Point::from_term(point.to_term().sub(&*self.0, Boundary::None, 1))
    }
}
