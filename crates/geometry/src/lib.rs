//! Pure rectangle geometry — a Rust port of Vimium's `lib/rect.js`.
//!
//! Vimium uses these rect operations to compute element visibility and to lay
//! out hint markers without overlap. The maths is pure and deterministic, so it
//! lives in the Rust core (`AGENTS.md` §3). Coordinates are in `f64` screen
//! pixels, matching the floating-point values a host would read from
//! `getBoundingClientRect()`.
//!
//! This crate performs no I/O, touches no DOM, and has no wasm dependency
//! (decision 0007). It is unit-testable under a plain `cargo test`.

#![forbid(unsafe_code)]

/// An axis-aligned rectangle, stored as its edges (like Vimium's rect objects).
///
/// Invariant for a "normal" rect: `left <= right` and `top <= bottom`, with the
/// y-axis pointing down (screen coordinates). `width`/`height` are derived.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

impl Rect {
    /// Create a rect from its top-left (`x1`, `y1`) and bottom-right
    /// (`x2`, `y2`) corners. Mirrors `Rect.create`.
    #[inline]
    pub fn create(x1: f64, y1: f64, x2: f64, y2: f64) -> Self {
        Rect { left: x1, top: y1, right: x2, bottom: y2 }
    }

    #[inline]
    pub fn width(&self) -> f64 {
        self.right - self.left
    }

    #[inline]
    pub fn height(&self) -> f64 {
        self.bottom - self.top
    }

    /// Translate by `x` horizontally and `y` vertically. Mirrors
    /// `Rect.translate`.
    #[inline]
    pub fn translate(&self, x: f64, y: f64) -> Rect {
        Rect {
            left: self.left + x,
            top: self.top + y,
            right: self.right + x,
            bottom: self.bottom + y,
        }
    }

    /// Whether two rects overlap with positive area. Mirrors `Rect.intersects`
    /// (strict inequalities: edge-only contact does **not** count).
    #[inline]
    pub fn intersects(&self, other: &Rect) -> bool {
        self.right > other.left
            && self.left < other.right
            && self.bottom > other.top
            && self.top < other.bottom
    }

    /// Whether two rects overlap, counting 0-width contact at borders. Mirrors
    /// `Rect.intersectsStrict` (named for Vimium parity; note it is the *looser*
    /// test despite the name).
    #[inline]
    pub fn intersects_strict(&self, other: &Rect) -> bool {
        self.right >= other.left
            && self.left <= other.right
            && self.bottom >= other.top
            && self.top <= other.bottom
    }

    /// The intersection rect (may be degenerate / inverted if they don't
    /// overlap). Mirrors `Rect.intersect`.
    #[inline]
    pub fn intersect(&self, other: &Rect) -> Rect {
        Rect::create(
            self.left.max(other.left),
            self.top.max(other.top),
            self.right.min(other.right),
            self.bottom.min(other.bottom),
        )
    }

    /// Subtract `other` from `self`, returning the (up to 8) sub-rects that are
    /// in `self` but not `other`, each with positive area. Mirrors
    /// `Rect.subtract` — used by Vimium to find the visible fragments of a
    /// partially-occluded element.
    pub fn subtract(&self, other: &Rect) -> Vec<Rect> {
        // Bound `other` by `self`.
        let o = Rect::create(
            self.left.max(other.left),
            self.top.max(other.top),
            self.right.min(other.right),
            self.bottom.min(other.bottom),
        );

        // If bounding made width/height negative, self does not contain other.
        if o.width() < 0.0 || o.height() < 0.0 {
            return vec![*self];
        }

        // The 8 candidate rects around the inner rect `o`:
        //   +-+-+-+
        //   |1|2|3|
        //   +-+-+-+
        //   |4| |5|
        //   +-+-+-+
        //   |6|7|8|
        //   +-+-+-+
        let candidates = [
            // Top row.
            Rect::create(self.left, self.top, o.left, o.top),
            Rect::create(o.left, self.top, o.right, o.top),
            Rect::create(o.right, self.top, self.right, o.top),
            // Middle row.
            Rect::create(self.left, o.top, o.left, o.bottom),
            Rect::create(o.right, o.top, self.right, o.bottom),
            // Bottom row.
            Rect::create(self.left, o.bottom, o.left, self.bottom),
            Rect::create(o.left, o.bottom, o.right, self.bottom),
            Rect::create(o.right, o.bottom, self.right, self.bottom),
        ];

        candidates
            .into_iter()
            .filter(|r| r.height() > 0.0 && r.width() > 0.0)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_and_dims() {
        let r = Rect::create(10.0, 20.0, 40.0, 60.0);
        assert_eq!(r.width(), 30.0);
        assert_eq!(r.height(), 40.0);
    }

    #[test]
    fn translate_moves_all_edges() {
        let r = Rect::create(0.0, 0.0, 10.0, 10.0).translate(5.0, -3.0);
        assert_eq!(r, Rect::create(5.0, -3.0, 15.0, 7.0));
    }

    #[test]
    fn intersects_is_strict_on_edges() {
        let a = Rect::create(0.0, 0.0, 10.0, 10.0);
        let touching = Rect::create(10.0, 0.0, 20.0, 10.0); // shares right edge
        let overlapping = Rect::create(5.0, 5.0, 15.0, 15.0);
        assert!(!a.intersects(&touching));
        assert!(a.intersects_strict(&touching));
        assert!(a.intersects(&overlapping));
    }

    #[test]
    fn intersect_clips() {
        let a = Rect::create(0.0, 0.0, 10.0, 10.0);
        let b = Rect::create(5.0, 5.0, 20.0, 20.0);
        assert_eq!(a.intersect(&b), Rect::create(5.0, 5.0, 10.0, 10.0));
    }

    #[test]
    fn subtract_disjoint_returns_whole() {
        let a = Rect::create(0.0, 0.0, 10.0, 10.0);
        let far = Rect::create(100.0, 100.0, 110.0, 110.0);
        assert_eq!(a.subtract(&far), vec![a]);
    }

    #[test]
    fn subtract_center_hole_yields_eight_ring_rects() {
        let a = Rect::create(0.0, 0.0, 30.0, 30.0);
        let hole = Rect::create(10.0, 10.0, 20.0, 20.0);
        let parts = a.subtract(&hole);
        // A fully-interior hole leaves all 8 surrounding rects (4 edges + 4
        // corners), each with positive area — matching Vimium's decomposition.
        assert_eq!(parts.len(), 8);
        // No returned part overlaps the hole, and parts are pairwise
        // non-overlapping (a clean tiling of the ring).
        for (i, p) in parts.iter().enumerate() {
            assert!(!p.intersects(&hole), "part {p:?} overlaps hole");
            for q in &parts[i + 1..] {
                assert!(!p.intersects(q), "parts {p:?} and {q:?} overlap");
            }
        }
        // Areas sum to the outer area minus the hole area.
        let area: f64 = parts.iter().map(|r| r.width() * r.height()).sum();
        assert_eq!(area, 30.0 * 30.0 - 10.0 * 10.0);
    }

    #[test]
    fn subtract_corner_overlap() {
        let a = Rect::create(0.0, 0.0, 10.0, 10.0);
        let corner = Rect::create(5.0, 5.0, 15.0, 15.0);
        let parts = a.subtract(&corner);
        let area: f64 = parts.iter().map(|r| r.width() * r.height()).sum();
        // Removed the 5x5 overlap from the 10x10.
        assert_eq!(area, 100.0 - 25.0);
    }
}
