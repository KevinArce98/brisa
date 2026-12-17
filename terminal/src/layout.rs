pub type PaneId = u64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Horizontal,
    Vertical,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

impl Direction {
    fn axis(self) -> Axis {
        match self {
            Direction::Left | Direction::Right => Axis::Horizontal,
            Direction::Up | Direction::Down => Axis::Vertical,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self { x, y, width, height }
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }

    pub fn right(&self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.height
    }

    pub fn intersection(&self, other: &Rect) -> Option<Rect> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let right = self.right().min(other.right());
        let bottom = self.bottom().min(other.bottom());
        (right > x && bottom > y).then(|| Rect::new(x, y, right - x, bottom - y))
    }

    fn split(&self, axis: Axis, ratio: f32, gap: f32) -> (Rect, Rect) {
        match axis {
            Axis::Horizontal => {
                let first = ((self.width - gap) * ratio).round().max(0.0);
                let second = (self.width - gap - first).max(0.0);
                (Rect::new(self.x, self.y, first, self.height), Rect::new(self.x + first + gap, self.y, second, self.height))
            }
            Axis::Vertical => {
                let first = ((self.height - gap) * ratio).round().max(0.0);
                let second = (self.height - gap - first).max(0.0);
                (Rect::new(self.x, self.y, self.width, first), Rect::new(self.x, self.y + first + gap, self.width, second))
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Leaf(PaneId),
    Split { axis: Axis, ratio: f32, first: Box<Node>, second: Box<Node> },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Divider {
    pub path: Vec<bool>,
    pub axis: Axis,
    pub rect: Rect,
    pub area: Rect,
}

const MIN_RATIO: f32 = 0.08;

impl Node {
    pub fn panes(&self) -> Vec<PaneId> {
        let mut panes = Vec::new();
        self.collect(&mut panes);
        panes
    }

    fn collect(&self, panes: &mut Vec<PaneId>) {
        match self {
            Node::Leaf(id) => panes.push(*id),
            Node::Split { first, second, .. } => {
                first.collect(panes);
                second.collect(panes);
            }
        }
    }

    pub fn split(&mut self, target: PaneId, new: PaneId, axis: Axis) -> bool {
        match self {
            Node::Leaf(id) if *id == target => {
                *self = Node::Split { axis, ratio: 0.5, first: Box::new(Node::Leaf(target)), second: Box::new(Node::Leaf(new)) };
                true
            }
            Node::Leaf(_) => false,
            Node::Split { first, second, .. } => first.split(target, new, axis) || second.split(target, new, axis),
        }
    }

    fn path_to(&self, target: PaneId) -> Option<Vec<bool>> {
        match self {
            Node::Leaf(id) => (*id == target).then(Vec::new),
            Node::Split { first, second, .. } => {
                if let Some(mut path) = first.path_to(target) {
                    path.insert(0, false);
                    return Some(path);
                }
                let mut path = second.path_to(target)?;
                path.insert(0, true);
                Some(path)
            }
        }
    }

    fn node_at_mut(&mut self, path: &[bool]) -> &mut Node {
        match (path.split_first(), self) {
            (Some((false, rest)), Node::Split { first, .. }) => first.node_at_mut(rest),
            (Some((true, rest)), Node::Split { second, .. }) => second.node_at_mut(rest),
            (_, node) => node,
        }
    }

    fn segments(&self, axis: Axis) -> usize {
        match self {
            Node::Split { axis: own, first, second, .. } if *own == axis => first.segments(axis) + second.segments(axis),
            _ => 1,
        }
    }

    fn equalize_run(&mut self, axis: Axis) {
        if let Node::Split { axis: own, ratio, first, second } = self
            && *own == axis
        {
            let (left, right) = (first.segments(axis), second.segments(axis));
            *ratio = left as f32 / (left + right) as f32;
            first.equalize_run(axis);
            second.equalize_run(axis);
        }
    }

    pub fn equalize_around(&mut self, target: PaneId, axis: Axis) {
        let Some(path) = self.path_to(target) else { return };
        let mut start = None;
        let mut node: &Node = self;
        for (depth, step) in path.iter().enumerate() {
            let Node::Split { axis: own, first, second, .. } = node else { break };
            if *own == axis {
                start.get_or_insert(depth);
            } else {
                start = None;
            }
            node = if *step { second } else { first };
        }
        if let Some(depth) = start {
            self.node_at_mut(&path[..depth]).equalize_run(axis);
        }
    }

    pub fn equalize(&mut self) {
        if let Node::Split { axis, ratio, first, second } = self {
            let (left, right) = (first.segments(*axis), second.segments(*axis));
            *ratio = left as f32 / (left + right) as f32;
            first.equalize();
            second.equalize();
        }
    }

    pub fn swap(&mut self, a: PaneId, b: PaneId) -> bool {
        if a == b || !self.contains(a) || !self.contains(b) {
            return false;
        }
        self.exchange(a, b);
        true
    }

    fn exchange(&mut self, a: PaneId, b: PaneId) {
        match self {
            Node::Leaf(id) if *id == a => *id = b,
            Node::Leaf(id) if *id == b => *id = a,
            Node::Leaf(_) => {}
            Node::Split { first, second, .. } => {
                first.exchange(a, b);
                second.exchange(a, b);
            }
        }
    }

    pub fn remove(self, target: PaneId) -> Option<Node> {
        match self {
            Node::Leaf(id) if id == target => None,
            Node::Leaf(id) => Some(Node::Leaf(id)),
            Node::Split { axis, ratio, first, second } => match (first.remove(target), second.remove(target)) {
                (Some(first), Some(second)) => Some(Node::Split { axis, ratio, first: Box::new(first), second: Box::new(second) }),
                (Some(only), None) | (None, Some(only)) => Some(only),
                (None, None) => None,
            },
        }
    }

    pub fn layout(&self, area: Rect, gap: f32) -> Vec<(PaneId, Rect)> {
        let mut placed = Vec::new();
        self.place(area, gap, &mut placed);
        placed
    }

    fn place(&self, area: Rect, gap: f32, placed: &mut Vec<(PaneId, Rect)>) {
        match self {
            Node::Leaf(id) => placed.push((*id, area)),
            Node::Split { axis, ratio, first, second } => {
                let (a, b) = area.split(*axis, *ratio, gap);
                first.place(a, gap, placed);
                second.place(b, gap, placed);
            }
        }
    }

    pub fn dividers(&self, area: Rect, gap: f32) -> Vec<Divider> {
        let mut dividers = Vec::new();
        self.find_dividers(area, gap, Vec::new(), &mut dividers);
        dividers
    }

    fn find_dividers(&self, area: Rect, gap: f32, path: Vec<bool>, dividers: &mut Vec<Divider>) {
        if let Node::Split { axis, ratio, first, second } = self {
            let (a, b) = area.split(*axis, *ratio, gap);
            let rect = match axis {
                Axis::Horizontal => Rect::new(a.right(), area.y, gap, area.height),
                Axis::Vertical => Rect::new(area.x, a.bottom(), area.width, gap),
            };
            dividers.push(Divider { path: path.clone(), axis: *axis, rect, area });
            let mut left = path.clone();
            left.push(false);
            first.find_dividers(a, gap, left, dividers);
            let mut right = path;
            right.push(true);
            second.find_dividers(b, gap, right, dividers);
        }
    }

    pub fn set_ratio(&mut self, path: &[bool], value: f32) {
        match (self, path.split_first()) {
            (Node::Split { ratio, .. }, None) => *ratio = value.clamp(MIN_RATIO, 1.0 - MIN_RATIO),
            (Node::Split { first, second, .. }, Some((go_second, rest))) => {
                if *go_second {
                    second.set_ratio(rest, value);
                } else {
                    first.set_ratio(rest, value);
                }
            }
            _ => {}
        }
    }

    fn contains(&self, target: PaneId) -> bool {
        match self {
            Node::Leaf(id) => *id == target,
            Node::Split { first, second, .. } => first.contains(target) || second.contains(target),
        }
    }

    pub fn resize(&mut self, target: PaneId, direction: Direction, step: f32) -> bool {
        let Node::Split { axis, ratio, first, second } = self else { return false };
        let in_first = first.contains(target);
        if !in_first && !second.contains(target) {
            return false;
        }
        let child_handled = if in_first { first.resize(target, direction, step) } else { second.resize(target, direction, step) };
        if child_handled || *axis != direction.axis() {
            return child_handled;
        }
        let grow = matches!(direction, Direction::Right | Direction::Down);
        *ratio = (*ratio + if grow { step } else { -step }).clamp(MIN_RATIO, 1.0 - MIN_RATIO);
        true
    }
}

pub fn neighbor(placed: &[(PaneId, Rect)], from: PaneId, direction: Direction) -> Option<PaneId> {
    let (_, origin) = placed.iter().find(|(id, _)| *id == from)?;
    let overlap = |a0: f32, a1: f32, b0: f32, b1: f32| (a1.min(b1) - a0.max(b0)).max(0.0);
    placed
        .iter()
        .filter(|(id, _)| *id != from)
        .filter_map(|(id, rect)| {
            let (distance, shared) = match direction {
                Direction::Left => (origin.x - rect.right(), overlap(origin.y, origin.bottom(), rect.y, rect.bottom())),
                Direction::Right => (rect.x - origin.right(), overlap(origin.y, origin.bottom(), rect.y, rect.bottom())),
                Direction::Up => (origin.y - rect.bottom(), overlap(origin.x, origin.right(), rect.x, rect.right())),
                Direction::Down => (rect.y - origin.bottom(), overlap(origin.x, origin.right(), rect.x, rect.right())),
            };
            (distance >= -1.0 && shared > 0.0).then_some((*id, distance, shared))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1).then(b.2.total_cmp(&a.2)))
        .map(|(id, _, _)| id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree() -> Node {
        let mut node = Node::Leaf(1);
        node.split(1, 2, Axis::Horizontal);
        node.split(2, 3, Axis::Vertical);
        node
    }

    #[test]
    fn splits_place_panes_side_by_side_and_stacked() {
        let placed = tree().layout(Rect::new(0.0, 0.0, 101.0, 51.0), 1.0);
        assert_eq!(placed[0], (1, Rect::new(0.0, 0.0, 50.0, 51.0)));
        assert_eq!(placed[1], (2, Rect::new(51.0, 0.0, 50.0, 25.0)));
        assert_eq!(placed[2], (3, Rect::new(51.0, 26.0, 50.0, 25.0)));
    }

    #[test]
    fn splitting_again_shares_the_space_equally() {
        let mut root = Node::Leaf(1);
        root.split(1, 2, Axis::Horizontal);
        root.split(2, 3, Axis::Horizontal);
        root.equalize_around(3, Axis::Horizontal);
        let widths: Vec<f32> = root.layout(Rect::new(0.0, 0.0, 300.0, 100.0), 0.0).iter().map(|(_, rect)| rect.width).collect();
        assert_eq!(widths, vec![100.0, 100.0, 100.0]);
        root.split(3, 4, Axis::Vertical);
        root.equalize_around(4, Axis::Vertical);
        let widths: Vec<f32> = root.layout(Rect::new(0.0, 0.0, 300.0, 100.0), 0.0).iter().map(|(_, rect)| rect.width).collect();
        assert_eq!(widths, vec![100.0, 100.0, 100.0, 100.0]);
    }

    #[test]
    fn removing_a_pane_collapses_its_split() {
        let node = tree().remove(2).unwrap();
        assert_eq!(node.panes(), vec![1, 3]);
        assert!(Node::Leaf(1).remove(1).is_none());
    }

    #[test]
    fn neighbors_follow_geometry() {
        let placed = tree().layout(Rect::new(0.0, 0.0, 101.0, 51.0), 1.0);
        assert_eq!(neighbor(&placed, 1, Direction::Right), Some(2));
        assert_eq!(neighbor(&placed, 3, Direction::Up), Some(2));
        assert_eq!(neighbor(&placed, 3, Direction::Left), Some(1));
        assert_eq!(neighbor(&placed, 1, Direction::Left), None);
    }

    #[test]
    fn resizing_moves_the_matching_divider() {
        let mut node = tree();
        assert!(node.resize(3, Direction::Left, 0.1));
        let Node::Split { ratio, .. } = &node else { panic!() };
        assert!((ratio - 0.4).abs() < 1e-6);
        assert!(!Node::Leaf(1).resize(1, Direction::Left, 0.1));
    }

    #[test]
    fn equalizing_shares_every_run_of_splits_evenly() {
        let mut root = Node::Leaf(1);
        root.split(1, 2, Axis::Horizontal);
        root.split(2, 3, Axis::Horizontal);
        root.split(3, 4, Axis::Vertical);
        root.split(4, 5, Axis::Vertical);
        root.resize(1, Direction::Right, 0.3);
        root.resize(4, Direction::Down, 0.2);
        root.equalize();
        let placed = root.layout(Rect::new(0.0, 0.0, 300.0, 300.0), 0.0);
        let widths: Vec<f32> = placed.iter().map(|(_, rect)| rect.width).collect();
        let heights: Vec<f32> = placed.iter().map(|(_, rect)| rect.height).collect();
        assert_eq!(widths, vec![100.0, 100.0, 100.0, 100.0, 100.0]);
        assert_eq!(heights, vec![300.0, 300.0, 100.0, 100.0, 100.0]);
    }

    #[test]
    fn swapping_exchanges_places_and_keeps_the_shape() {
        let mut node = tree();
        node.resize(1, Direction::Right, 0.2);
        let before = node.layout(Rect::new(0.0, 0.0, 101.0, 51.0), 1.0);
        assert!(node.swap(1, 3));
        assert_eq!(node.panes(), vec![3, 2, 1]);
        let after = node.layout(Rect::new(0.0, 0.0, 101.0, 51.0), 1.0);
        assert_eq!(after[0].1, before[0].1);
        assert_eq!(after[2].1, before[2].1);
        assert!(!node.swap(1, 1));
        assert!(!node.swap(1, 9));
        assert_eq!(node.panes(), vec![3, 2, 1]);
    }

    #[test]
    fn dividers_report_paths_for_dragging() {
        let mut node = tree();
        let dividers = node.dividers(Rect::new(0.0, 0.0, 101.0, 51.0), 1.0);
        assert_eq!(dividers.len(), 2);
        assert_eq!(dividers[1].path, vec![true]);
        node.set_ratio(&dividers[1].path, 0.99);
        let Node::Split { second, .. } = &node else { panic!() };
        let Node::Split { ratio, .. } = second.as_ref() else { panic!() };
        assert!((ratio - (1.0 - MIN_RATIO)).abs() < 1e-6);
    }
}
