//! The shapes Effortless Building draws between two clicked points. Pure geometry: no game
//! types, so it is tested on its own (`rustc --edition 2024 --test src/shapes.rs`).

/// What two clicks build.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    /// Clicks place blocks as usual.
    #[default]
    Off,
    /// One block per click, through the mirror and the array.
    Single,
    /// A straight line from A to B.
    Line,
    /// A vertical rectangle: runs along the horizontal axis A and B differ most on, and from A's
    /// height to B's.
    Wall,
    /// A horizontal rectangle at A's height.
    Floor,
    /// The box with A and B as opposite corners; filled or hollow.
    Cube,
    /// A horizontal disc (or ring) around A through B, at A's height.
    Circle,
    /// A ball (or shell) around A through B.
    Sphere,
}

impl Mode {
    pub const ALL: [Mode; 8] = [Mode::Off, Mode::Single, Mode::Line, Mode::Wall, Mode::Floor, Mode::Cube, Mode::Circle, Mode::Sphere];

    pub fn name(self) -> &'static str {
        match self {
            Mode::Off => "off",
            Mode::Single => "single",
            Mode::Line => "line",
            Mode::Wall => "wall",
            Mode::Floor => "floor",
            Mode::Cube => "cube",
            Mode::Circle => "circle",
            Mode::Sphere => "sphere",
        }
    }

    pub fn parse(name: &str) -> Option<Mode> {
        Mode::ALL.into_iter().find(|m| m.name() == name)
    }
}

/// The most blocks one build may place (a typo in a click shouldn't fill a chunk).
pub const MAX_BLOCKS: usize = 50_000;

fn span(a: i32, b: i32) -> std::ops::RangeInclusive<i32> {
    a.min(b)..=a.max(b)
}

/// The blocks between `a` and `b` for `mode`, lowest layer first, then by x, then z. `None` when
/// the shape has more than [`MAX_BLOCKS`] blocks, or for [`Mode::Off`].
pub fn shape(mode: Mode, a: [i32; 3], b: [i32; 3], hollow: bool) -> Option<Vec<[i32; 3]>> {
    let mut out = match mode {
        Mode::Off | Mode::Single => return None,
        Mode::Line => line(a, b),
        Mode::Floor => {
            let mut v = Vec::new();
            for x in span(a[0], b[0]) {
                for z in span(a[2], b[2]) {
                    v.push([x, a[1], z]);
                }
            }
            v
        }
        Mode::Wall => {
            let along_x = (b[0] - a[0]).abs() >= (b[2] - a[2]).abs();
            let mut v = Vec::new();
            for y in span(a[1], b[1]) {
                if along_x {
                    v.extend(span(a[0], b[0]).map(|x| [x, y, a[2]]));
                } else {
                    v.extend(span(a[2], b[2]).map(|z| [a[0], y, z]));
                }
            }
            v
        }
        Mode::Circle | Mode::Sphere => round(mode == Mode::Sphere, a, b, hollow)?,
        Mode::Cube => {
            let (xs, ys, zs) = (span(a[0], b[0]), span(a[1], b[1]), span(a[2], b[2]));
            let count = (xs.clone().count()).saturating_mul(ys.clone().count()).saturating_mul(zs.clone().count());
            if count > MAX_BLOCKS * 64 {
                return None;
            }
            let mut v = Vec::new();
            for y in ys.clone() {
                for x in xs.clone() {
                    for z in zs.clone() {
                        let edge = x == *xs.start() || x == *xs.end() || y == *ys.start() || y == *ys.end() || z == *zs.start() || z == *zs.end();
                        if !hollow || edge {
                            v.push([x, y, z]);
                        }
                    }
                }
            }
            v
        }
    };
    if out.len() > MAX_BLOCKS {
        return None;
    }
    out.sort_by_key(|p| (p[1], p[0], p[2]));
    out.dedup();
    Some(out)
}


/// A disc or ball around `a` that reaches `b` (a circle stays at `a`'s height and measures across
/// the ground only); `hollow` keeps just the rim or shell.
fn round(ball: bool, a: [i32; 3], b: [i32; 3], hollow: bool) -> Option<Vec<[i32; 3]>> {
    let d = [f64::from(b[0] - a[0]), if ball { f64::from(b[1] - a[1]) } else { 0.0 }, f64::from(b[2] - a[2])];
    let r = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().round() as i32;
    if r > 64 {
        return None;
    }
    let rf = f64::from(r);
    let mut v = Vec::new();
    for dy in if ball { -r..=r } else { 0..=0 } {
        for dx in -r..=r {
            for dz in -r..=r {
                let dist = (f64::from(dx * dx + dy * dy + dz * dz)).sqrt();
                let inside = if hollow { (dist - rf).abs() < 0.5 } else { dist <= rf + 0.3 };
                if inside {
                    v.push([a[0] + dx, a[1] + dy, a[2] + dz]);
                }
            }
        }
    }
    Some(v)
}

/// A mirror: the plane `axis` (x, y or z) = `at`, through the middle of block `at`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mirror {
    pub axis: char,
    pub at: i32,
}

impl Mirror {
    pub fn bit(self) -> u8 {
        1
    }

    fn reflect(self, p: [i32; 3]) -> [i32; 3] {
        let mut q = p;
        let k = match self.axis {
            'x' => 0,
            'y' => 1,
            _ => 2,
        };
        q[k] = 2 * self.at - p[k];
        q
    }
}

/// `count` copies of a shape, each moved `offset` further than the one before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Array {
    pub count: u32,
    pub offset: [i32; 3],
}

/// The shape with its array copies and mirror image; each block comes with `1` when it is a
/// reflection (its facing has to be mirrored too) or `0`. `None` when that is more than
/// [`MAX_BLOCKS`] blocks.
pub fn expand(base: &[[i32; 3]], array: Option<Array>, mirror: Option<Mirror>) -> Option<Vec<([i32; 3], u8)>> {
    let copies = array.map_or(1, |a| a.count.clamp(1, 64)) as usize;
    if base.len().saturating_mul(copies).saturating_mul(2) > MAX_BLOCKS * 4 {
        return None;
    }
    let mut out: Vec<([i32; 3], u8)> = Vec::new();
    for i in 0..copies {
        let shift = array.map_or([0; 3], |a| [a.offset[0] * i as i32, a.offset[1] * i as i32, a.offset[2] * i as i32]);
        for p in base {
            let q = [p[0] + shift[0], p[1] + shift[1], p[2] + shift[2]];
            out.push((q, 0));
            if let Some(m) = mirror {
                out.push((m.reflect(q), m.bit()));
            }
        }
    }
    out.sort_by_key(|(p, mask)| (p[1], p[0], p[2], *mask));
    out.dedup_by_key(|(p, _)| *p);
    (out.len() <= MAX_BLOCKS).then_some(out)
}

/// Every block a straight line from `a` to `b` passes, the way a 3D Bresenham walks: step along
/// the longest axis, rounding the other two.
pub fn line(a: [i32; 3], b: [i32; 3]) -> Vec<[i32; 3]> {
    let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let steps = d.iter().map(|v| v.abs()).max().unwrap_or(0);
    if steps == 0 {
        return vec![a];
    }
    (0..=steps)
        .map(|i| {
            let t = f64::from(i) / f64::from(steps);
            [0, 1, 2].map(|k| (f64::from(a[k]) + f64::from(d[k]) * t).round() as i32)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_has_one_block_per_step_and_both_ends() {
        let l = shape(Mode::Line, [0, 0, 0], [5, 0, 0], false).unwrap();
        assert_eq!(l.len(), 6);
        assert_eq!((l[0], l[5]), ([0, 0, 0], [5, 0, 0]));
        let d = shape(Mode::Line, [0, 0, 0], [4, 4, 4], false).unwrap();
        assert_eq!(d.len(), 5);
        assert!(d.contains(&[2, 2, 2]));
    }

    #[test]
    fn a_line_backwards_covers_the_same_blocks() {
        let mut f = shape(Mode::Line, [0, 0, 0], [7, 3, 2], false).unwrap();
        let mut r = shape(Mode::Line, [7, 3, 2], [0, 0, 0], false).unwrap();
        f.sort();
        r.sort();
        assert_eq!(f.len(), r.len());
        assert_eq!((f[0], f[f.len() - 1]), (r[0], r[r.len() - 1]));
    }

    #[test]
    fn a_floor_is_flat_at_the_first_height() {
        let f = shape(Mode::Floor, [2, 10, 5], [-1, 99, 7], false).unwrap();
        assert_eq!(f.len(), 4 * 3);
        assert!(f.iter().all(|p| p[1] == 10));
    }

    #[test]
    fn a_wall_runs_along_the_longer_horizontal_axis() {
        let w = shape(Mode::Wall, [0, 0, 0], [5, 2, 1], false).unwrap();
        assert_eq!(w.len(), 6 * 3);
        assert!(w.iter().all(|p| p[2] == 0));
        let n = shape(Mode::Wall, [0, 0, 0], [1, 2, -6], false).unwrap();
        assert_eq!(n.len(), 7 * 3);
        assert!(n.iter().all(|p| p[0] == 0));
    }

    #[test]
    fn a_cube_fills_or_hollows() {
        assert_eq!(shape(Mode::Cube, [0, 0, 0], [3, 3, 3], false).unwrap().len(), 64);
        assert_eq!(shape(Mode::Cube, [0, 0, 0], [3, 3, 3], true).unwrap().len(), 64 - 8);
        assert_eq!(shape(Mode::Cube, [3, 3, 3], [0, 0, 0], true).unwrap().len(), 56);
    }

    #[test]
    fn shapes_come_lowest_layer_first_without_repeats() {
        let c = shape(Mode::Cube, [1, 5, 1], [3, 7, 3], false).unwrap();
        assert!(c.windows(2).all(|w| w[0][1] <= w[1][1]));
        let mut u = c.clone();
        u.dedup();
        assert_eq!(u.len(), c.len());
    }

    #[test]
    fn too_big_and_off_give_nothing() {
        assert!(shape(Mode::Floor, [0, 0, 0], [300, 0, 300], false).is_none());
        assert!(shape(Mode::Off, [0, 0, 0], [1, 1, 1], false).is_none());
        assert!(shape(Mode::Cube, [0, 0, 0], [100_000, 100_000, 100_000], true).is_none());
    }


    #[test]
    fn a_circle_is_flat_and_round() {
        let disc = shape(Mode::Circle, [0, 5, 0], [3, 9, 0], false).unwrap();
        assert!(disc.iter().all(|p| p[1] == 5), "a circle stays at the height of its centre");
        assert!(disc.contains(&[0, 5, 0]) && disc.contains(&[3, 5, 0]) && disc.contains(&[0, 5, -3]));
        assert!(!disc.contains(&[3, 5, 3]), "the corner is beyond the radius");
        let ring = shape(Mode::Circle, [0, 5, 0], [3, 5, 0], true).unwrap();
        assert!(ring.len() < disc.len() && !ring.contains(&[0, 5, 0]) && ring.contains(&[3, 5, 0]));
    }

    #[test]
    fn a_sphere_has_height_and_a_hollow_shell() {
        let ball = shape(Mode::Sphere, [0, 0, 0], [0, 4, 0], false).unwrap();
        assert!(ball.contains(&[0, 4, 0]) && ball.contains(&[0, -4, 0]) && ball.contains(&[0, 0, 0]));
        let shell = shape(Mode::Sphere, [0, 0, 0], [0, 4, 0], true).unwrap();
        assert!(shell.len() < ball.len() && !shell.contains(&[0, 0, 0]) && shell.contains(&[4, 0, 0]));
        assert!(shape(Mode::Sphere, [0, 0, 0], [0, 100, 0], false).is_none());
    }

    #[test]
    fn arrays_repeat_a_shape_by_the_offset() {
        let base = [[0, 0, 0], [1, 0, 0]];
        let out = expand(&base, Some(Array { count: 3, offset: [0, 2, 0] }), None).unwrap();
        assert_eq!(out.len(), 6);
        assert!(out.iter().any(|(p, _)| *p == [1, 4, 0]));
        assert!(out.iter().all(|(_, m)| *m == 0));
    }

    #[test]
    fn mirrors_reflect_across_the_plane_and_mark_the_copies() {
        let out = expand(&[[2, 0, 0]], None, Some(Mirror { axis: 'x', at: 0 })).unwrap();
        assert_eq!(out, vec![([-2, 0, 0], 1), ([2, 0, 0], 0)]);
        let on_plane = expand(&[[0, 0, 0]], None, Some(Mirror { axis: 'x', at: 0 })).unwrap();
        assert_eq!(on_plane.len(), 1, "a block on the plane is its own reflection");
        let z = expand(&[[0, 0, 3]], None, Some(Mirror { axis: 'z', at: 1 })).unwrap();
        assert!(z.contains(&([0, 0, -1], 1)));
    }

    #[test]
    fn expanding_too_much_gives_nothing() {
        let big: Vec<[i32; 3]> = (0..5000).map(|i| [i, 0, 0]).collect();
        assert!(expand(&big, Some(Array { count: 10, offset: [0, 1, 0] }), Some(Mirror { axis: 'x', at: 0 })).is_none());
    }

    #[test]
    fn modes_round_trip_by_name() {
        for m in Mode::ALL {
            assert_eq!(Mode::parse(m.name()), Some(m));
        }
        assert_eq!(Mode::parse("triangle"), None);
    }
}
