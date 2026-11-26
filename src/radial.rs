//! The geometry of the radial menu (the "donut" that opens on Alt): which sector the mouse is in
//! and the quads that draw a sector. Pure maths, tested on its own
//! (`rustc --edition 2024 --test src/radial.rs`).
//!
//! Sector 0 is centred straight up and the rest follow clockwise.

use std::f32::consts::TAU;

#[derive(Clone, Copy, Debug)]
pub struct Ring {
    pub center: [f32; 2],
    /// The hole in the middle: the mouse there picks nothing.
    pub inner: f32,
    pub outer: f32,
    pub count: usize,
}

impl Ring {
    fn width(&self) -> f32 {
        TAU / self.count.max(1) as f32
    }

    /// The sector the mouse is in, or `None` over the hole.
    pub fn hovered(&self, mouse: [f32; 2]) -> Option<usize> {
        let (dx, dy) = (mouse[0] - self.center[0], mouse[1] - self.center[1]);
        if dx.hypot(dy) < self.inner || self.count == 0 {
            return None;
        }
        // From straight up, clockwise (screen y grows downwards).
        let angle = dx.atan2(-dy).rem_euclid(TAU);
        Some(((angle + self.width() / 2.0) / self.width()) as usize % self.count)
    }

    fn point(&self, radius: f32, angle: f32) -> [f32; 2] {
        [self.center[0] + radius * angle.sin(), self.center[1] - radius * angle.cos()]
    }

    /// The quads that fill sector `i` between the two radii, `steps` along the arc, leaving
    /// `gap` radians between neighbours.
    pub fn quads(&self, i: usize, steps: usize, gap: f32) -> Vec<[[f32; 2]; 4]> {
        let w = self.width();
        let start = i as f32 * w - w / 2.0 + gap / 2.0;
        let span = w - gap;
        let n = steps.max(1);
        (0..n)
            .map(|s| {
                let a0 = start + span * s as f32 / n as f32;
                let a1 = start + span * (s + 1) as f32 / n as f32;
                [self.point(self.outer, a0), self.point(self.outer, a1), self.point(self.inner, a1), self.point(self.inner, a0)]
            })
            .collect()
    }

    /// Where the middle of sector `i` is, between the two radii.
    pub fn middle(&self, i: usize) -> [f32; 2] {
        self.point((self.inner + self.outer) / 2.0, i as f32 * self.width())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ring(count: usize) -> Ring {
        Ring { center: [100.0, 100.0], inner: 20.0, outer: 60.0, count }
    }

    #[test]
    fn the_sector_straight_up_is_the_first() {
        let r = ring(12);
        assert_eq!(r.hovered([100.0, 50.0]), Some(0));
        assert_eq!(r.hovered([150.0, 100.0]), Some(3), "right is a quarter turn clockwise");
        assert_eq!(r.hovered([100.0, 150.0]), Some(6));
        assert_eq!(r.hovered([50.0, 100.0]), Some(9));
    }

    #[test]
    fn the_hole_picks_nothing_and_far_out_still_does() {
        let r = ring(8);
        assert_eq!(r.hovered([105.0, 100.0]), None);
        assert_eq!(r.hovered([100.0, -500.0]), Some(0));
    }

    #[test]
    fn every_sector_is_found_at_its_own_middle() {
        for count in [7, 12] {
            let r = ring(count);
            for i in 0..count {
                assert_eq!(r.hovered(r.middle(i)), Some(i), "{count} sectors, sector {i}");
            }
        }
    }

    #[test]
    fn a_sector_is_drawn_as_quads_inside_the_ring() {
        let r = ring(12);
        let q = r.quads(0, 6, 0.04);
        assert_eq!(q.len(), 6);
        for quad in q {
            for p in quad {
                let d = (p[0] - 100.0).hypot(p[1] - 100.0);
                assert!((19.9..=60.1).contains(&d), "{d}");
            }
        }
    }
}
