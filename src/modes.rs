//! The build modes of Effortless Building, carried over from the original's Java
//! (`buildmode/BuildModes`, `TwoClicksBuildMode`, `ThreeClicksBuildMode` and the modes `Line`,
//! `Floor`, `Wall`, `Cube`, `Single`), rule for rule: the first click is a block of the world,
//! every later point is where the player's look meets a plane through an earlier point, the
//! plane picked by the original's criteria.
//!
//! Original: https://github.com/Requios/effortless-building-multi (LGPL-3.0-only, Requios).
//! Pure maths (no game types), tested on its own: `rustc --edition 2024 --test src/modes.rs`.

pub type V3 = [f64; 3];
pub type P = [i32; 3];

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn len_sq(a: V3) -> f64 {
    dot(a, a)
}

fn atlas(p: P) -> V3 {
    [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])]
}

/// `BlockPos.containing(vec)`.
pub fn containing(v: V3) -> P {
    [v[0].floor() as i32, v[1].floor() as i32, v[2].floor() as i32]
}

/// Where the player's eye is and where it looks (`BuildPipeline.getPlayerLookVec`: no component
/// may be exactly 0 or ±1, or the plane maths divides by nothing), and how far it may reach.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aim {
    pub start: V3,
    pub look: V3,
    pub reach: f64,
}

impl Aim {
    pub fn new(eye: V3, look: V3, reach: f64) -> Aim {
        let fix = |v: f64| {
            if v.abs() < 0.0001 {
                0.0001
            } else if (v - 1.0).abs() < 0.0001 {
                0.9999
            } else if (v + 1.0).abs() < 0.0001 {
                -0.9999
            } else {
                v
            }
        };
        Aim { start: eye, look: [fix(look[0]), fix(look[1]), fix(look[2])], reach }
    }
}

/// `BuildModes.findXBound`: where the look meets the plane x = `x`.
pub fn find_x_bound(x: f64, a: &Aim) -> V3 {
    let t = (x - a.start[0]) / a.look[0];
    [x, t * a.look[1] + a.start[1], t * a.look[2] + a.start[2]]
}

pub fn find_y_bound(y: f64, a: &Aim) -> V3 {
    let t = (y - a.start[1]) / a.look[1];
    [t * a.look[0] + a.start[0], y, t * a.look[2] + a.start[2]]
}

pub fn find_z_bound(z: f64, a: &Aim) -> V3 {
    let t = (z - a.start[2]) / a.look[2];
    [t * a.look[0] + a.start[0], t * a.look[1] + a.start[1], z]
}

/// `BuildModes.isCriteriaValid` (the original always skips the ray trace here): the point is in
/// front of the player, not too close and within reach.
fn valid(a: &Aim, plane_bound: V3, dist_to_player_sq: f64) -> bool {
    dot(sub(plane_bound, a.start), a.look) > 0.0 && dist_to_player_sq > 2.0 && dist_to_player_sq < a.reach * a.reach
}

struct LineCriteria {
    plane_bound: V3,
    line_bound: V3,
    dist_to_line_sq: f64,
    dist_to_player_sq: f64,
}

impl LineCriteria {
    fn new(plane_bound: V3, first: P, start: V3) -> LineCriteria {
        let line_bound = to_longest_line(plane_bound, first);
        LineCriteria {
            plane_bound,
            line_bound,
            dist_to_line_sq: len_sq(sub(line_bound, plane_bound)),
            dist_to_player_sq: len_sq(sub(plane_bound, start)),
        }
    }
}

/// Makes a plane point into a point on a line through `first`: the axis it differs most on.
fn to_longest_line(bound_vec: V3, first: P) -> V3 {
    let bound = containing(bound_vec);
    let d = [(bound[0] - first[0]).abs(), (bound[1] - first[1]).abs(), (bound[2] - first[2]).abs()];
    let longest = d[0].max(d[1].max(d[2]));
    if longest == d[0] {
        [f64::from(bound[0]), f64::from(first[1]), f64::from(first[2])]
    } else if longest == d[1] {
        [f64::from(first[0]), f64::from(bound[1]), f64::from(first[2])]
    } else {
        [f64::from(first[0]), f64::from(first[1]), f64::from(bound[2])]
    }
}

/// Picks among valid line criteria as the original does: the closest to its line, but when two
/// are both very close to it, the one closest to the player.
fn pick_line(mut list: Vec<LineCriteria>) -> Option<LineCriteria> {
    if list.is_empty() {
        return None;
    }
    let mut selected = list.remove(0);
    for c in list {
        if c.dist_to_line_sq < 2.0 && selected.dist_to_line_sq < 2.0 {
            if c.dist_to_player_sq < selected.dist_to_player_sq {
                selected = c;
            }
        } else if c.dist_to_line_sq < selected.dist_to_line_sq {
            selected = c;
        }
    }
    Some(selected)
}

/// `Line.findLine`.
pub fn find_line(a: &Aim, first: P) -> Option<P> {
    let list = [find_x_bound(f64::from(first[0]), a), find_y_bound(f64::from(first[1]), a), find_z_bound(f64::from(first[2]), a)]
        .into_iter()
        .map(|b| LineCriteria::new(b, first, a.start))
        .filter(|c| valid(a, c.plane_bound, c.dist_to_player_sq))
        .collect();
    pick_line(list).map(|c| containing(c.line_bound))
}

/// `Floor.findFloor`: the look meets the plane y = the first point's.
pub fn find_floor(a: &Aim, first: P) -> Option<P> {
    let bound = find_y_bound(f64::from(first[1]), a);
    let d = len_sq(sub(bound, a.start));
    valid(a, bound, d).then(|| containing(bound))
}

/// `Wall.findWall`: the plane x = or z = the first point's, whichever the look suits.
pub fn find_wall(a: &Aim, first: P) -> Option<P> {
    struct C {
        plane_bound: V3,
        dist_to_player_sq: f64,
        angle: f64,
    }
    let corner = atlas(first);
    let mut list: Vec<C> = [find_x_bound(f64::from(first[0]), a), find_z_bound(f64::from(first[2]), a)]
        .into_iter()
        .map(|b| {
            let wall = sub(b, corner);
            C { plane_bound: b, dist_to_player_sq: len_sq(sub(b, a.start)), angle: wall[0] * a.look[0] + wall[2] * a.look[2] }
        })
        .filter(|c| valid(a, c.plane_bound, c.dist_to_player_sq))
        .collect();
    if list.is_empty() {
        return None;
    }
    let mut selected = list.remove(0);
    for c in list {
        if c.dist_to_player_sq < selected.dist_to_player_sq && c.angle.abs() - selected.angle.abs() < 3.0 {
            selected = c;
        }
    }
    Some(containing(selected.plane_bound))
}

/// `ThreeClicksBuildMode.findHeight`: the third point of a cube, over the second.
pub fn find_height(a: &Aim, second: P) -> Option<P> {
    let list = [find_x_bound(f64::from(second[0]), a), find_z_bound(f64::from(second[2]), a)]
        .into_iter()
        .map(|plane_bound| {
            let bound = containing(plane_bound);
            let line_bound = [f64::from(second[0]), f64::from(bound[1]), f64::from(second[2])];
            LineCriteria {
                plane_bound,
                line_bound,
                dist_to_line_sq: len_sq(sub(line_bound, plane_bound)),
                dist_to_player_sq: len_sq(sub(plane_bound, a.start)),
            }
        })
        .filter(|c| valid(a, c.plane_bound, c.dist_to_player_sq))
        .collect();
    pick_line(list).map(|c| containing(c.line_bound))
}

// ---------------------------------------------------------------- the blocks

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fill {
    Full,
    Hollow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CubeFill {
    Full,
    Hollow,
    Skeleton,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    pub fill: Fill,
    pub cube_fill: CubeFill,
}

impl Default for Options {
    fn default() -> Self {
        Options { fill: Fill::Full, cube_fill: CubeFill::Full }
    }
}

/// `for (l = a; a < b ? l <= b : l >= b; l += a < b ? 1 : -1)`.
fn run(a: i32, b: i32) -> Vec<i32> {
    if a < b { (a..=b).collect() } else { (b..=a).rev().collect() }
}

pub fn add_x_line(list: &mut Vec<P>, x1: i32, x2: i32, y: i32, z: i32) {
    list.extend(run(x1, x2).into_iter().map(|x| [x, y, z]));
}

pub fn add_y_line(list: &mut Vec<P>, y1: i32, y2: i32, x: i32, z: i32) {
    list.extend(run(y1, y2).into_iter().map(|y| [x, y, z]));
}

pub fn add_z_line(list: &mut Vec<P>, z1: i32, z2: i32, x: i32, y: i32) {
    list.extend(run(z1, z2).into_iter().map(|z| [x, y, z]));
}

/// `Line.getLineBlocks`.
pub fn line_blocks(p1: P, p2: P) -> Vec<P> {
    let mut v = Vec::new();
    if p1[0] != p2[0] {
        add_x_line(&mut v, p1[0], p2[0], p1[1], p1[2]);
    } else if p1[1] != p2[1] {
        add_y_line(&mut v, p1[1], p2[1], p1[0], p1[2]);
    } else {
        add_z_line(&mut v, p1[2], p2[2], p1[0], p1[1]);
    }
    v
}

pub fn add_floor(list: &mut Vec<P>, x1: i32, x2: i32, y: i32, z1: i32, z2: i32) {
    for l in run(x1, x2) {
        for n in run(z1, z2) {
            list.push([l, y, n]);
        }
    }
}

pub fn add_hollow_floor(list: &mut Vec<P>, x1: i32, x2: i32, y: i32, z1: i32, z2: i32) {
    add_x_line(list, x1, x2, y, z1);
    add_x_line(list, x1, x2, y, z2);
    add_z_line(list, z1, z2, x1, y);
    add_z_line(list, z1, z2, x2, y);
}

/// `Floor.getFloorBlocks`.
pub fn floor_blocks(p1: P, p2: P, fill: Fill) -> Vec<P> {
    let mut v = Vec::new();
    match fill {
        Fill::Full => add_floor(&mut v, p1[0], p2[0], p1[1], p1[2], p2[2]),
        Fill::Hollow => add_hollow_floor(&mut v, p1[0], p2[0], p1[1], p1[2], p2[2]),
    }
    v
}

pub fn add_x_wall(list: &mut Vec<P>, x: i32, y1: i32, y2: i32, z1: i32, z2: i32) {
    for z in run(z1, z2) {
        for y in run(y1, y2) {
            list.push([x, y, z]);
        }
    }
}

pub fn add_z_wall(list: &mut Vec<P>, x1: i32, x2: i32, y1: i32, y2: i32, z: i32) {
    for x in run(x1, x2) {
        for y in run(y1, y2) {
            list.push([x, y, z]);
        }
    }
}

fn add_x_hollow_wall(list: &mut Vec<P>, x: i32, y1: i32, y2: i32, z1: i32, z2: i32) {
    add_z_line(list, z1, z2, x, y1);
    add_z_line(list, z1, z2, x, y2);
    add_y_line(list, y1, y2, x, z1);
    add_y_line(list, y1, y2, x, z2);
}

fn add_z_hollow_wall(list: &mut Vec<P>, x1: i32, x2: i32, y1: i32, y2: i32, z: i32) {
    add_x_line(list, x1, x2, y1, z);
    add_x_line(list, x1, x2, y2, z);
    add_y_line(list, y1, y2, x1, z);
    add_y_line(list, y1, y2, x2, z);
}

/// `Wall.getWallBlocks`: an x wall when both points share x, else a z wall.
pub fn wall_blocks(p1: P, p2: P, fill: Fill) -> Vec<P> {
    let mut v = Vec::new();
    match (p1[0] == p2[0], fill) {
        (true, Fill::Full) => add_x_wall(&mut v, p1[0], p1[1], p2[1], p1[2], p2[2]),
        (true, Fill::Hollow) => add_x_hollow_wall(&mut v, p1[0], p1[1], p2[1], p1[2], p2[2]),
        (false, Fill::Full) => add_z_wall(&mut v, p1[0], p2[0], p1[1], p2[1], p1[2]),
        (false, Fill::Hollow) => add_z_hollow_wall(&mut v, p1[0], p2[0], p1[1], p2[1], p1[2]),
    }
    v
}

/// `Cube.getCubeBlocks`.
pub fn cube_blocks(p1: P, p2: P, fill: CubeFill) -> Vec<P> {
    let (x1, y1, z1, x2, y2, z2) = (p1[0], p1[1], p1[2], p2[0], p2[1], p2[2]);
    let mut v = Vec::new();
    match fill {
        CubeFill::Full => {
            for l in run(x1, x2) {
                for n in run(z1, z2) {
                    for m in run(y1, y2) {
                        v.push([l, m, n]);
                    }
                }
            }
        }
        CubeFill::Hollow => {
            add_x_wall(&mut v, x1, y1, y2, z1, z2);
            add_x_wall(&mut v, x2, y1, y2, z1, z2);
            add_z_wall(&mut v, x1, x2, y1, y2, z1);
            add_z_wall(&mut v, x1, x2, y1, y2, z2);
            add_floor(&mut v, x1, x2, y1, z1, z2);
            add_floor(&mut v, x1, x2, y2, z1, z2);
        }
        CubeFill::Skeleton => {
            for (y, z) in [(y1, z1), (y1, z2), (y2, z1), (y2, z2)] {
                add_x_line(&mut v, x1, x2, y, z);
            }
            for (x, z) in [(x1, z1), (x1, z2), (x2, z1), (x2, z2)] {
                add_y_line(&mut v, y1, y2, x, z);
            }
            for (x, y) in [(x1, y1), (x1, y2), (x2, y1), (x2, y2)] {
                add_z_line(&mut v, z1, z2, x, y);
            }
        }
    }
    v
}

// ---------------------------------------------------------------- clicks

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Single,
    Line,
    Floor,
    Wall,
    Cube,
}

impl Kind {
    pub const ALL: [Kind; 5] = [Kind::Single, Kind::Line, Kind::Floor, Kind::Wall, Kind::Cube];

    pub fn name(self) -> &'static str {
        match self {
            Kind::Single => "single",
            Kind::Line => "line",
            Kind::Floor => "floor",
            Kind::Wall => "wall",
            Kind::Cube => "cube",
        }
    }

    pub fn parse(s: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.name() == s)
    }

    fn three_clicks(self) -> bool {
        self == Kind::Cube
    }
}

/// One build in progress: the clicks so far (`BaseBuildMode`, `TwoClicksBuildMode`,
/// `ThreeClicksBuildMode`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Session {
    pub kind: Kind,
    pub clicks: u8,
    pub first: Option<P>,
    pub second: Option<P>,
}

/// The points limited to `limit` blocks along each axis from the first (the original's clamp).
fn clamp_to(first: P, p: P, limit: i32) -> P {
    let mut q = p;
    for k in 0..3 {
        if p[k] - first[k] >= limit {
            q[k] = first[k] + limit - 1;
        }
        if first[k] - p[k] >= limit {
            q[k] = first[k] - limit + 1;
        }
    }
    q
}

impl Session {
    pub fn new(kind: Kind) -> Session {
        Session { kind, clicks: 0, first: None, second: None }
    }

    pub fn reset(&mut self) {
        *self = Session::new(self.kind);
    }

    pub fn is_first_click(&self) -> bool {
        self.clicks == 0
    }

    fn find_second(&self, a: &Aim, first: P) -> Option<P> {
        match self.kind {
            Kind::Single => None,
            Kind::Line => find_line(a, first),
            Kind::Floor | Kind::Cube => find_floor(a, first),
            Kind::Wall => find_wall(a, first),
        }
    }

    /// A click, on `clicked` for the first one (a block of the world), anywhere for the rest.
    /// `true` when the shape is to be built now.
    pub fn on_click(&mut self, clicked: P, a: &Aim) -> bool {
        if self.kind == Kind::Single {
            self.first = Some(clicked);
            return true;
        }
        self.clicks += 1;
        if self.clicks == 1 {
            self.first = Some(clicked);
            return false;
        }
        if !self.kind.three_clicks() {
            return true;
        }
        if self.clicks == 2 {
            match self.first.and_then(|f| self.find_second(a, f)) {
                Some(s) => self.second = Some(s),
                None => self.clicks = 1,
            }
            return false;
        }
        true
    }

    /// The blocks of the shape as it stands, for the preview and for building.
    pub fn coordinates(&self, a: &Aim, options: &Options, axis_limit: i32) -> Vec<P> {
        let Some(first) = self.first else { return Vec::new() };
        let mut out = Vec::new();
        let mut push = |list: Vec<P>| {
            for p in list {
                if !out.contains(&p) {
                    out.push(p);
                }
            }
        };
        match self.kind {
            Kind::Single => push(vec![first]),
            _ if self.clicks == 0 => {}
            Kind::Line | Kind::Floor | Kind::Wall => {
                let Some(s) = self.find_second(a, first) else { return Vec::new() };
                let s = clamp_to(first, s, axis_limit);
                push(match self.kind {
                    Kind::Line => line_blocks(first, s),
                    Kind::Floor => floor_blocks(first, s, options.fill),
                    _ => wall_blocks(first, s, options.fill),
                });
            }
            Kind::Cube => {
                if self.clicks == 1 {
                    let Some(s) = find_floor(a, first) else { return Vec::new() };
                    let s = clamp_to(first, s, axis_limit);
                    // Cube.getIntermediateBlocks: the floor, in the cube's fill.
                    push(match options.cube_fill {
                        CubeFill::Skeleton => floor_blocks(first, s, Fill::Hollow),
                        _ => floor_blocks(first, s, Fill::Full),
                    });
                } else {
                    let Some(second) = self.second else { return Vec::new() };
                    let Some(third) = find_height(a, second) else { return Vec::new() };
                    let third = clamp_to(first, third, axis_limit);
                    push(cube_blocks(first, third, options.cube_fill));
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn aim(eye: V3, look: V3) -> Aim {
        Aim::new(eye, look, 32.0)
    }

    /// A unit vector along `v`.
    fn unit(v: V3) -> V3 {
        let n = len_sq(v).sqrt();
        [v[0] / n, v[1] / n, v[2] / n]
    }

    #[test]
    fn a_look_with_a_zero_or_unit_component_is_nudged() {
        let a = Aim::new([0.0; 3], [0.0, -1.0, 1.0], 32.0);
        assert_eq!(a.look, [0.0001, -0.9999, 0.9999]);
    }

    #[test]
    fn the_look_meets_a_plane_where_the_maths_says() {
        let a = aim([0.5, 65.6, 0.5], [0.6, -0.5, 0.2]);
        let b = find_y_bound(64.0, &a);
        assert!((b[1] - 64.0).abs() < 1e-9);
        assert!((b[0] - (0.5 + 0.6 * 3.2)).abs() < 1e-9 && (b[2] - (0.5 + 0.2 * 3.2)).abs() < 1e-9);
        let x = find_x_bound(4.0, &a);
        assert!((x[0] - 4.0).abs() < 1e-9);
    }

    #[test]
    fn a_floor_is_where_the_look_meets_the_first_blocks_height() {
        let a = aim([0.5, 65.6, 0.5], [0.6, -0.5, 0.2]);
        assert_eq!(find_floor(&a, [0, 64, 0]), Some([2, 64, 1]));
        // Looking up at a plane below: nothing, and a plane too close is no good either.
        assert_eq!(find_floor(&aim([0.5, 65.6, 0.5], [0.6, 0.5, 0.2]), [0, 64, 0]), None);
        assert_eq!(find_floor(&aim([0.5, 65.0, 0.5], [0.0, -1.0, 0.0]), [0, 64, 0]), None, "1 block away is too close");
    }

    #[test]
    fn nothing_beyond_reach_counts() {
        let look = unit([0.95, -0.03, 0.3]);
        let a = Aim::new([0.5, 65.6, 0.5], look, 32.0);
        assert_eq!(find_floor(&a, [0, 64, 0]), None, "that plane is about 53 blocks away");
        assert!(find_floor(&Aim::new([0.5, 65.6, 0.5], look, 200.0), [0, 64, 0]).is_some());
    }

    #[test]
    fn a_line_goes_along_the_axis_the_look_points_down() {
        // Looking steeply at a spot on the x line through (0,64,0): the line runs along x.
        let a = aim([-4.2, 70.0, -12.7], unit([9.5, -6.0, 13.0]));
        assert_eq!(find_line(&a, [0, 64, 0]), Some([5, 64, 0]));
        // Looking at a spot on the z line instead.
        let b = aim([-12.7, 70.0, -4.2], unit([13.0, -6.0, 9.5]));
        assert_eq!(find_line(&b, [0, 64, 0]), Some([0, 64, 5]));
    }

    #[test]
    fn two_planes_both_close_to_the_line_go_to_the_one_nearer_the_player() {
        // The original's rule (`distToLineSq < 2` for both): the closer plane wins.
        let a = aim([-4.5, 66.0, -5.5], unit([9.5, -2.0, 6.0]));
        assert_eq!(find_line(&a, [0, 64, 0]), Some([0, 64, -3]));
    }

    #[test]
    fn a_wall_stands_on_the_plane_the_player_faces() {
        // Facing +z, the wall from (0,64,0) is the z plane... the original picks x= or z= by the
        // angle and the distance; here both planes are in front, the nearer one wins.
        let a = aim([0.5, 65.6, -6.5], [0.2, -0.1, 0.97]);
        let p = find_wall(&a, [0, 64, 0]).unwrap();
        assert!(p[2] == 0 || p[0] == 0, "{p:?}");
    }

    #[test]
    fn the_third_point_of_a_cube_is_over_the_second() {
        let a = aim([5.5, 65.6, -6.5], [-0.3, 0.2, 0.9]);
        let t = find_height(&a, [3, 64, 4]).unwrap();
        assert_eq!((t[0], t[2]), (3, 4));
    }

    #[test]
    fn shapes_list_the_blocks_in_the_originals_order() {
        assert_eq!(line_blocks([0, 0, 0], [0, 0, -2]), vec![[0, 0, 0], [0, 0, -1], [0, 0, -2]]);
        assert_eq!(floor_blocks([0, 5, 0], [1, 5, 1], Fill::Full), vec![[0, 5, 0], [0, 5, 1], [1, 5, 0], [1, 5, 1]]);
        assert_eq!(floor_blocks([0, 5, 0], [2, 5, 2], Fill::Hollow).len(), 3 + 3 + 3 + 3);
        assert_eq!(wall_blocks([0, 0, 0], [0, 1, 2], Fill::Full).len(), 6, "same x: an x wall");
        assert_eq!(wall_blocks([0, 0, 0], [3, 1, 0], Fill::Full).len(), 8, "else a z wall");
        assert_eq!(cube_blocks([0, 0, 0], [2, 2, 2], CubeFill::Full).len(), 27);
        assert_eq!(cube_blocks([0, 0, 0], [2, 2, 2], CubeFill::Skeleton).len(), 12 * 3);
    }

    #[test]
    fn a_two_click_mode_waits_for_the_second_click() {
        let a = aim([0.5, 65.6, 0.5], [0.6, -0.5, 0.2]);
        let mut s = Session::new(Kind::Floor);
        assert!(!s.on_click([0, 64, 0], &a));
        assert_eq!(s.coordinates(&a, &Options::default(), 64), floor_blocks([0, 64, 0], [2, 64, 1], Fill::Full));
        assert!(s.on_click([9, 9, 9], &a), "the second click builds, wherever it is");
    }

    #[test]
    fn a_cube_takes_three_clicks_and_a_bad_second_one_does_not_count() {
        let low = aim([0.5, 65.6, 0.5], [0.6, -0.5, 0.2]);
        let mut s = Session::new(Kind::Cube);
        assert!(!s.on_click([0, 64, 0], &low));
        assert!(!s.on_click([0, 0, 0], &Aim::new([0.5, 65.6, 0.5], [0.6, 0.5, 0.2], 32.0)), "looking up: no floor point");
        assert_eq!(s.clicks, 1, "the click is taken back");
        assert!(!s.on_click([0, 0, 0], &low));
        assert_eq!(s.second, Some([2, 64, 1]));
        assert!(s.on_click([0, 0, 0], &low), "the third click builds");
    }

    #[test]
    fn the_axis_limit_cuts_a_long_shape() {
        let far = Aim::new([0.5, 65.6, 0.5], [0.99, -0.01, 0.0], 500.0);
        let mut s = Session::new(Kind::Line);
        s.on_click([0, 64, 0], &far);
        let blocks = s.coordinates(&far, &Options::default(), 10);
        assert!(blocks.len() <= 10, "{}", blocks.len());
    }

    #[test]
    fn a_single_click_builds_one_block() {
        let a = aim([0.5, 65.6, 0.5], [0.6, -0.5, 0.2]);
        let mut s = Session::new(Kind::Single);
        assert!(s.on_click([3, 64, 3], &a));
        assert_eq!(s.coordinates(&a, &Options::default(), 64), vec![[3, 64, 3]]);
    }
}
