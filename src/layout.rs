//! Split layout of one tab: a binary tree of panes.

use egui::{Rect, pos2};

pub type PaneId = u64;

/// Width of the gap between two panes (the divider is drawn in it).
pub const GAP: f32 = 8.0;

/// The smallest a pane can be dragged to, in points, along its split's direction.
pub const MIN_PANE: f32 = 80.0;

/// Share of the space `a` gets when a split is made.
pub const HALF: f32 = 0.5;

#[derive(Clone, Debug)]
pub enum Layout {
    Leaf(PaneId),
    Split {
        /// `true`: `a` left, `b` right. `false`: `a` on top, `b` below.
        vertical: bool,
        /// Share of the space (without the gap) that `a` gets, `0.0..=1.0`.
        ratio: f32,
        a: Box<Layout>,
        b: Box<Layout>,
    },
}

/// A split's divider: where its gap is, and the whole area the split fills.
#[derive(Clone, Copy, Debug)]
pub struct Divider {
    /// Position of the split in a pre-order walk of the tree (see `Layout::resize_split`).
    pub index: usize,
    pub vertical: bool,
    pub area: Rect,
    pub gap: Rect,
}

/// Rectangles of the first pane, the second pane and the gap between them.
pub fn split_rects(rect: Rect, vertical: bool, ratio: f32) -> (Rect, Rect, Rect) {
    if vertical {
        let first = (rect.width() - GAP).max(0.0) * ratio.clamp(0.0, 1.0);
        let mid = rect.min.x + first;
        let a = Rect::from_min_max(rect.min, pos2(mid, rect.max.y));
        let b = Rect::from_min_max(pos2(mid + GAP, rect.min.y), rect.max);
        let gap = Rect::from_min_max(pos2(mid, rect.min.y), pos2(mid + GAP, rect.max.y));
        (a, b, gap)
    } else {
        let first = (rect.height() - GAP).max(0.0) * ratio.clamp(0.0, 1.0);
        let mid = rect.min.y + first;
        let a = Rect::from_min_max(rect.min, pos2(rect.max.x, mid));
        let b = Rect::from_min_max(pos2(rect.min.x, mid + GAP), rect.max);
        let gap = Rect::from_min_max(pos2(rect.min.x, mid), pos2(rect.max.x, mid + GAP));
        (a, b, gap)
    }
}

/// The ratio after dragging a divider by `delta` points. Both panes stay at least `MIN_PANE`
/// along the split; a split too small for that keeps its ratio.
pub fn dragged_ratio(area: Rect, vertical: bool, ratio: f32, delta: f32) -> f32 {
    let total = (if vertical { area.width() } else { area.height() }) - GAP;
    if total <= 2.0 * MIN_PANE {
        return ratio;
    }
    let low = MIN_PANE / total;
    (ratio + delta / total).clamp(low, 1.0 - low)
}

impl Layout {
    pub fn panes(&self, out: &mut Vec<PaneId>) {
        match self {
            Layout::Leaf(id) => out.push(*id),
            Layout::Split { a, b, .. } => {
                a.panes(out);
                b.panes(out);
            }
        }
    }

    /// Rectangle of every pane inside `rect`, in reading order.
    pub fn rects(&self, rect: Rect, out: &mut Vec<(PaneId, Rect)>) {
        match self {
            Layout::Leaf(id) => out.push((*id, rect)),
            Layout::Split { vertical, ratio, a, b } => {
                let (first, second, _) = split_rects(rect, *vertical, *ratio);
                a.rects(first, out);
                b.rects(second, out);
            }
        }
    }

    /// Every divider inside `rect`, parents before children.
    pub fn dividers(&self, rect: Rect) -> Vec<Divider> {
        let mut out = Vec::new();
        let mut next = 0;
        self.collect_dividers(rect, &mut next, &mut out);
        out
    }

    fn collect_dividers(&self, rect: Rect, next: &mut usize, out: &mut Vec<Divider>) {
        if let Layout::Split { vertical, ratio, a, b } = self {
            let index = *next;
            *next += 1;
            let (first, second, gap) = split_rects(rect, *vertical, *ratio);
            out.push(Divider { index, vertical: *vertical, area: rect, gap });
            a.collect_dividers(first, next, out);
            b.collect_dividers(second, next, out);
        }
    }

    /// Move the divider of split number `index` (as numbered by `dividers`) by `delta` points.
    /// `area` is that split's rectangle. Returns whether such a split exists.
    pub fn resize_split(&mut self, index: usize, area: Rect, delta: f32) -> bool {
        let mut next = 0;
        self.resize_walk(index, area, delta, &mut next)
    }

    fn resize_walk(&mut self, index: usize, area: Rect, delta: f32, next: &mut usize) -> bool {
        match self {
            Layout::Leaf(_) => false,
            Layout::Split { vertical, ratio, a, b } => {
                let mine = *next;
                *next += 1;
                if mine == index {
                    *ratio = dragged_ratio(area, *vertical, *ratio, delta);
                    return true;
                }
                let (first, second, _) = split_rects(area, *vertical, *ratio);
                a.resize_walk(index, first, delta, next) || b.resize_walk(index, second, delta, next)
            }
        }
    }

    /// Set the ratio of split number `index` (as numbered by `dividers`).
    #[cfg(test)]
    pub fn set_ratio(&mut self, index: usize, value: f32) -> bool {
        let mut next = 0;
        self.set_ratio_walk(index, value, &mut next)
    }

    #[cfg(test)]
    fn set_ratio_walk(&mut self, index: usize, value: f32, next: &mut usize) -> bool {
        match self {
            Layout::Leaf(_) => false,
            Layout::Split { ratio, a, b, .. } => {
                let mine = *next;
                *next += 1;
                if mine == index {
                    *ratio = value.clamp(0.0, 1.0);
                    return true;
                }
                a.set_ratio_walk(index, value, next) || b.set_ratio_walk(index, value, next)
            }
        }
    }

    /// Replace the leaf `target` with a split holding `target` and `new`.
    pub fn split(&mut self, target: PaneId, new: PaneId, vertical: bool) -> bool {
        match self {
            Layout::Leaf(id) if *id == target => {
                let old = std::mem::replace(self, Layout::Leaf(new));
                *self = Layout::Split {
                    vertical,
                    ratio: HALF,
                    a: Box::new(old),
                    b: Box::new(Layout::Leaf(new)),
                };
                true
            }
            Layout::Leaf(_) => false,
            Layout::Split { a, b, .. } => a.split(target, new, vertical) || b.split(target, new, vertical),
        }
    }

    /// Remove the leaf `target`. `None` when it was the only pane.
    pub fn remove(self, target: PaneId) -> Option<Layout> {
        match self {
            Layout::Leaf(id) if id == target => None,
            Layout::Leaf(id) => Some(Layout::Leaf(id)),
            Layout::Split { vertical, ratio, a, b } => match (a.remove(target), b.remove(target)) {
                (None, None) => None,
                (Some(x), None) | (None, Some(x)) => Some(x),
                (Some(a), Some(b)) => Some(Layout::Split {
                    vertical,
                    ratio,
                    a: Box::new(a),
                    b: Box::new(b),
                }),
            },
        }
    }
}

/// The pane next to `current` in direction `(dx, dy)`, if any.
pub fn neighbour(rects: &[(PaneId, Rect)], current: PaneId, dx: f32, dy: f32) -> Option<PaneId> {
    let (_, cur) = rects.iter().find(|(id, _)| *id == current)?;
    let c = cur.center();
    rects
        .iter()
        .filter(|(id, _)| *id != current)
        .filter(|(_, r)| {
            let p = r.center();
            (p.x - c.x) * dx + (p.y - c.y) * dy > 0.0
        })
        .min_by(|(_, a), (_, b)| {
            let da = (a.center() - c).length();
            let db = (b.center() - c).length();
            da.total_cmp(&db)
        })
        .map(|(id, _)| *id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Rect, pos2};

    fn screen() -> Rect {
        Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 50.0))
    }

    fn wide() -> Rect {
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1000.0, 500.0))
    }

    #[test]
    fn split_then_rects_cover_both_halves() {
        let mut l = Layout::Leaf(1);
        assert!(l.split(1, 2, true));
        let mut out = Vec::new();
        l.rects(screen(), &mut out);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].0, 1);
        assert!(out[0].1.max.x < out[1].1.min.x, "left pane ends before right starts");
    }

    #[test]
    fn split_unknown_target_changes_nothing() {
        let mut l = Layout::Leaf(1);
        assert!(!l.split(9, 2, false));
        let mut ids = Vec::new();
        l.panes(&mut ids);
        assert_eq!(ids, vec![1]);
    }

    #[test]
    fn remove_collapses_split_and_last_pane_gives_none() {
        let mut l = Layout::Leaf(1);
        l.split(1, 2, false);
        l.split(2, 3, true);
        let l = l.remove(2).expect("tab still has panes");
        let mut ids = Vec::new();
        l.panes(&mut ids);
        assert_eq!(ids, vec![1, 3]);
        let l = l.remove(1).unwrap().remove(3);
        assert!(l.is_none(), "removing the last pane empties the tab");
    }

    #[test]
    fn neighbour_moves_in_direction() {
        let mut l = Layout::Leaf(1);
        l.split(1, 2, true);
        let mut rects = Vec::new();
        l.rects(screen(), &mut rects);
        assert_eq!(neighbour(&rects, 1, 1.0, 0.0), Some(2));
        assert_eq!(neighbour(&rects, 2, -1.0, 0.0), Some(1));
        assert_eq!(neighbour(&rects, 1, 0.0, 1.0), None);
    }

    #[test]
    fn new_split_is_half_and_ratio_moves_the_gap() {
        let mut l = Layout::Leaf(1);
        l.split(1, 2, true);
        let d = l.dividers(wide());
        assert_eq!(d.len(), 1);
        assert!((d[0].gap.center().x - 500.0).abs() < 1.0);
        assert!(l.set_ratio(0, 0.25));
        let d = l.dividers(wide());
        // 0.25 of (1000 - GAP) = 248, then the gap: its centre sits at 248 + GAP / 2.
        assert!((d[0].gap.center().x - 252.0).abs() < 1.0);
    }

    #[test]
    fn drag_moves_divider_and_keeps_minimum_pane_size() {
        let mut l = Layout::Leaf(1);
        l.split(1, 2, true);
        assert!(l.resize_split(0, wide(), 100.0));
        let d = l.dividers(wide());
        assert!((d[0].gap.center().x - 600.0).abs() < 1.0);
        // Dragging far past the edge stops at MIN_PANE from it.
        assert!(l.resize_split(0, wide(), 10_000.0));
        let d = l.dividers(wide());
        assert!(d[0].gap.center().x >= 1000.0 - MIN_PANE - GAP);
    }

    #[test]
    fn nested_splits_are_numbered_in_pre_order() {
        let mut l = Layout::Leaf(1);
        l.split(1, 2, true);
        l.split(2, 3, false);
        let d = l.dividers(wide());
        assert_eq!(d.iter().map(|x| (x.index, x.vertical)).collect::<Vec<_>>(), vec![(0, true), (1, false)]);
        // Drag the inner (horizontal) divider down; the outer one stays where it was.
        let before = d[0].gap.center().x;
        assert!(l.resize_split(1, d[1].area, 50.0));
        let after = l.dividers(wide());
        assert!((after[0].gap.center().x - before).abs() < 0.01);
        assert!(after[1].gap.center().y > d[1].gap.center().y);
    }

    #[test]
    fn remove_keeps_the_ratio_of_surviving_split() {
        let mut l = Layout::Leaf(1);
        l.split(1, 2, true);
        l.set_ratio(0, 0.3);
        l.split(2, 3, true);
        let l = l.remove(3).expect("panes remain");
        let d = l.dividers(wide());
        // 0.3 of (1000 - GAP) = 297.6, then the gap: centre at 301.6.
        assert!((d[0].gap.center().x - 301.6).abs() < 1.0);
    }
}
