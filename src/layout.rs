//! Split layout of one tab: a binary tree of panes.

use egui::{Rect, pos2};

pub type PaneId = u64;

/// Width of the gap between two panes (the divider is drawn in it).
pub const GAP: f32 = 1.0;

#[derive(Clone, Debug)]
pub enum Layout {
    Leaf(PaneId),
    Split {
        /// `true`: `a` left, `b` right. `false`: `a` on top, `b` below.
        vertical: bool,
        a: Box<Layout>,
        b: Box<Layout>,
    },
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
            Layout::Split { vertical, a, b } => {
                if *vertical {
                    let mid = rect.center().x;
                    let left = Rect::from_min_max(rect.min, pos2(mid - GAP / 2.0, rect.max.y));
                    let right = Rect::from_min_max(pos2(mid + GAP / 2.0, rect.min.y), rect.max);
                    a.rects(left, out);
                    b.rects(right, out);
                } else {
                    let mid = rect.center().y;
                    let top = Rect::from_min_max(rect.min, pos2(rect.max.x, mid - GAP / 2.0));
                    let bottom = Rect::from_min_max(pos2(rect.min.x, mid + GAP / 2.0), rect.max);
                    a.rects(top, out);
                    b.rects(bottom, out);
                }
            }
        }
    }

    /// Divider lines (as thin rects) between the panes of this split tree.
    pub fn dividers(&self, rect: Rect, out: &mut Vec<Rect>) {
        if let Layout::Split { vertical, a, b } = self {
            if *vertical {
                let mid = rect.center().x;
                out.push(Rect::from_min_max(pos2(mid - GAP / 2.0, rect.min.y), pos2(mid + GAP / 2.0, rect.max.y)));
                a.dividers(Rect::from_min_max(rect.min, pos2(mid - GAP / 2.0, rect.max.y)), out);
                b.dividers(Rect::from_min_max(pos2(mid + GAP / 2.0, rect.min.y), rect.max), out);
            } else {
                let mid = rect.center().y;
                out.push(Rect::from_min_max(pos2(rect.min.x, mid - GAP / 2.0), pos2(rect.max.x, mid + GAP / 2.0)));
                a.dividers(Rect::from_min_max(rect.min, pos2(rect.max.x, mid - GAP / 2.0)), out);
                b.dividers(Rect::from_min_max(pos2(rect.min.x, mid + GAP / 2.0), rect.max), out);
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
            Layout::Split { vertical, a, b } => match (a.remove(target), b.remove(target)) {
                (None, None) => None,
                (Some(x), None) | (None, Some(x)) => Some(x),
                (Some(a), Some(b)) => Some(Layout::Split {
                    vertical,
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
}
