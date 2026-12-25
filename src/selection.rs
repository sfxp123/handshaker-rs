use eframe::egui::{Pos2, Rect};
use std::collections::HashSet;

/// One pointer drag used to draw a marquee selection box.
#[derive(Clone, Debug)]
pub struct MarqueeDrag {
    pub start: Pos2,
    pub cur: Pos2,
    pub base: HashSet<String>,
    pub additive: bool,
    pub from_empty: bool,
    pub moved: bool,
}

/// Windows-style click selection over an ordered list of currently displayed paths.
/// - plain click: select only `clicked` (sets anchor)
/// - ctrl+click: toggle `clicked` (sets anchor)
/// - shift+click: select range from anchor to `clicked`; shift+ctrl+click unions the range
pub fn apply_click(
    selected: &mut HashSet<String>,
    anchor: &mut Option<String>,
    ordered: &[String],
    clicked: &str,
    ctrl: bool,
    shift: bool,
) {
    if shift {
        if let Some(anchor_path) = anchor.as_deref() {
            if let (Some(ai), Some(ci)) = (
                ordered.iter().position(|p| p == anchor_path),
                ordered.iter().position(|p| p == clicked),
            ) {
                let (lo, hi) = if ai <= ci { (ai, ci) } else { (ci, ai) };
                if !ctrl {
                    selected.clear();
                }
                for p in &ordered[lo..=hi] {
                    selected.insert(p.clone());
                }
                return;
            }
        }
        selected.clear();
        selected.insert(clicked.to_string());
        *anchor = Some(clicked.to_string());
        return;
    }

    if ctrl {
        if !selected.insert(clicked.to_string()) {
            selected.remove(clicked);
        }
        *anchor = Some(clicked.to_string());
    } else {
        selected.clear();
        selected.insert(clicked.to_string());
        *anchor = Some(clicked.to_string());
    }
}

/// Compute the next selection set from a marquee rectangle. Items intersecting `band` are
/// selected; when `additive` is true they are added to `base_selected` (Ctrl+drag).
pub fn apply_marquee(
    base_selected: &HashSet<String>,
    items: &[(String, Rect)],
    band: Rect,
    additive: bool,
) -> HashSet<String> {
    let mut out = if additive { base_selected.clone() } else { HashSet::new() };
    for (path, rect) in items {
        if rect.intersects(band) {
            out.insert(path.clone());
        }
    }
    out
}

/// Matches egui's default click distance tolerance so a click and a marquee never both fire.
pub fn marquee_moved(start: Pos2, cur: Pos2) -> bool {
    (cur.x - start.x).abs() > 6.0 || (cur.y - start.y).abs() > 6.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ordered() -> Vec<String> {
        (0..10).map(|i| format!("p{}", i)).collect()
    }

    fn set_of(v: &[&str]) -> HashSet<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn plain_and_ctrl_click_behave_like_explorer() {
        let order = ordered();
        let mut sel = HashSet::new();
        let mut anchor = None;
        apply_click(&mut sel, &mut anchor, &order, "p2", false, false);
        assert_eq!(sel, set_of(&["p2"]));
        assert_eq!(anchor.as_deref(), Some("p2"));
        // Plain click on already-selected item keeps it selected.
        apply_click(&mut sel, &mut anchor, &order, "p2", false, false);
        assert_eq!(sel, set_of(&["p2"]));
        // Ctrl toggles on and off and moves the anchor.
        apply_click(&mut sel, &mut anchor, &order, "p5", true, false);
        assert_eq!(sel, set_of(&["p2", "p5"]));
        assert_eq!(anchor.as_deref(), Some("p5"));
        apply_click(&mut sel, &mut anchor, &order, "p2", true, false);
        assert_eq!(sel, set_of(&["p5"]));
    }

    #[test]
    fn shift_range_uses_original_anchor_across_consecutive_shifts() {
        let order = ordered();
        let mut sel = HashSet::new();
        let mut anchor = None;
        apply_click(&mut sel, &mut anchor, &order, "p2", false, false);
        apply_click(&mut sel, &mut anchor, &order, "p6", false, true);
        assert_eq!(sel, set_of(&["p2", "p3", "p4", "p5", "p6"]));
        assert_eq!(anchor.as_deref(), Some("p2"), "shift-click must not move anchor");
        // Shift-click backwards from the same anchor shrinks/redirects the range.
        apply_click(&mut sel, &mut anchor, &order, "p4", false, true);
        assert_eq!(sel, set_of(&["p2", "p3", "p4"]));
        // Shift+ctrl unions a new range with existing items.
        apply_click(&mut sel, &mut anchor, &order, "p8", true, true);
        assert_eq!(sel, set_of(&["p2", "p3", "p4", "p5", "p6", "p7", "p8"]));
    }

    #[test]
    fn shift_without_anchor_selects_clicked_item() {
        let order = ordered();
        let mut sel = set_of(&["p0"]);
        let mut anchor = None;
        apply_click(&mut sel, &mut anchor, &order, "p3", false, true);
        assert_eq!(sel, set_of(&["p3"]));
        assert_eq!(anchor.as_deref(), Some("p3"));
    }

    #[test]
    fn marquee_replaces_or_adds_and_handles_partial_overlap() {
        let items = vec![
            ("a".into(), Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(20.0, 20.0))),
            ("b".into(), Rect::from_min_max(Pos2::new(30.0, 0.0), Pos2::new(50.0, 20.0))),
            ("c".into(), Rect::from_min_max(Pos2::new(60.0, 0.0), Pos2::new(80.0, 20.0))),
        ];
        // Band overlaps right half of a and left edge of b only.
        let band = Rect::from_min_max(Pos2::new(10.0, 5.0), Pos2::new(32.0, 15.0));
        let base = set_of(&["c"]);
        let replaced = apply_marquee(&base, &items, band, false);
        assert_eq!(replaced, set_of(&["a", "b"]));
        let added = apply_marquee(&base, &items, band, true);
        assert_eq!(added, set_of(&["a", "b", "c"]));
    }

    #[test]
    fn marquee_threshold_matches_click_tolerance() {
        let s = Pos2::new(100.0, 100.0);
        assert!(!marquee_moved(s, Pos2::new(105.0, 106.0)));
        assert!(marquee_moved(s, Pos2::new(107.0, 100.0)));
        assert!(marquee_moved(s, Pos2::new(100.0, 93.0)));
    }
}
