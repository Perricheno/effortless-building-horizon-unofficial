//! The shapes Effortless Building draws between two clicked points. Pure geometry: no game
//! types, so it is tested on its own (`rustc --edition 2024 --test src/shapes.rs`).

/// What two clicks build.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    /// Clicks place blocks as usual.
    #[default]
    Off,
    /// A straight line from A to B.
    Line,
    /// A vertical rectangle: runs along the horizontal axis A and B differ most on, and from A's
    /// height to B's.
    Wall,
    /// A horizontal rectangle at A's height.
    Floor,
    /// The box with A and B as opposite corners; filled or hollow.
    Cube,
}

impl Mode {
    pub const ALL: [Mode; 5] = [Mode::Off, Mode::Line, Mode::Wall, Mode::Floor, Mode::Cube];

    pub fn name(self) -> &'static str {
        match self {
            Mode::Off => "off",
            Mode::Line => "line",
            Mode::Wall => "wall",
            Mode::Floor => "floor",
            Mode::Cube => "cube",
        }
    }

    pub fn parse(name: &str) -> Option<Mode> {
        Mode::ALL.into_iter().find(|m| m.name() == name)
    }
}

/// The most blocks one build may place (a typo in a click shouldn't fill a chunk).
pub const MAX_BLOCKS: usize = 8192;

fn span(a: i32, b: i32) -> std::ops::RangeInclusive<i32> {
    a.min(b)..=a.max(b)
}

/// The blocks between `a` and `b` for `mode`, lowest layer first, then by x, then z. `None` when
/// the shape has more than [`MAX_BLOCKS`] blocks, or for [`Mode::Off`].
pub fn shape(mode: Mode, a: [i32; 3], b: [i32; 3], hollow: bool) -> Option<Vec<[i32; 3]>> {
    let mut out = match mode {
        Mode::Off => return None,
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
        assert!(shape(Mode::Floor, [0, 0, 0], [200, 0, 200], false).is_none());
        assert!(shape(Mode::Off, [0, 0, 0], [1, 1, 1], false).is_none());
        assert!(shape(Mode::Cube, [0, 0, 0], [100_000, 100_000, 100_000], true).is_none());
    }

    #[test]
    fn modes_round_trip_by_name() {
        for m in Mode::ALL {
            assert_eq!(Mode::parse(m.name()), Some(m));
        }
        assert_eq!(Mode::parse("circle"), None);
    }
}
