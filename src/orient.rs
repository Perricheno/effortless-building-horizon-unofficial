//! Which way a placed block faces. Pure rules (no game types), tested on their own:
//! `rustc --edition 2024 --test src/orient.rs`.
//!
//! The game's own placement picks a block's properties from the clicked face, where on it you
//! clicked and where you look. A build places many blocks from one click, so the same answer is
//! used for all of them, and the player can override the direction (`Facing`) and the half
//! (`Half`): that's the fix for pistons that come out pointing down while you build upwards.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    Down,
    Up,
    North,
    South,
    West,
    East,
}

impl Dir {
    pub const ALL: [Dir; 6] = [Dir::Up, Dir::Down, Dir::North, Dir::South, Dir::East, Dir::West];

    pub fn name(self) -> &'static str {
        match self {
            Dir::Down => "down",
            Dir::Up => "up",
            Dir::North => "north",
            Dir::South => "south",
            Dir::West => "west",
            Dir::East => "east",
        }
    }

    pub fn parse(name: &str) -> Option<Dir> {
        Dir::ALL.into_iter().find(|d| d.name() == name)
    }

    pub fn opposite(self) -> Dir {
        match self {
            Dir::Down => Dir::Up,
            Dir::Up => Dir::Down,
            Dir::North => Dir::South,
            Dir::South => Dir::North,
            Dir::West => Dir::East,
            Dir::East => Dir::West,
        }
    }

    pub fn axis(self) -> &'static str {
        match self {
            Dir::West | Dir::East => "x",
            Dir::Up | Dir::Down => "y",
            Dir::North | Dir::South => "z",
        }
    }

    pub fn horizontal(self) -> bool {
        !matches!(self, Dir::Up | Dir::Down)
    }

    /// The direction a unit normal (a clicked face) points.
    pub fn from_normal(n: [i32; 3]) -> Dir {
        match n {
            [1, ..] => Dir::East,
            [-1, ..] => Dir::West,
            [_, 1, _] => Dir::Up,
            [_, -1, _] => Dir::Down,
            [_, _, 1] => Dir::South,
            _ => Dir::North,
        }
    }

    /// The direction a view vector points mostly along (`getNearestLookingDirection`).
    pub fn from_look(v: [f64; 3]) -> Dir {
        let a = [v[0].abs(), v[1].abs(), v[2].abs()];
        if a[1] >= a[0] && a[1] >= a[2] {
            if v[1] >= 0.0 { Dir::Up } else { Dir::Down }
        } else if a[0] >= a[2] {
            if v[0] >= 0.0 { Dir::East } else { Dir::West }
        } else if v[2] >= 0.0 {
            Dir::South
        } else {
            Dir::North
        }
    }
}

/// The player's choice of direction: `None` = as the game's placement would.
pub type Facing = Option<Dir>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Half {
    #[default]
    Auto,
    Bottom,
    Top,
}

impl Half {
    pub fn next(self) -> Half {
        match self {
            Half::Auto => Half::Bottom,
            Half::Bottom => Half::Top,
            Half::Top => Half::Auto,
        }
    }
}

/// What the click and the player's look say.
#[derive(Clone, Copy, Debug)]
pub struct Click {
    /// The face that was clicked.
    pub face: Dir,
    /// How high in its block the click landed, 0 to 1.
    pub frac_y: f64,
    /// Where the player looks, the nearest of the six directions.
    pub look: Dir,
    /// The horizontal direction the player faces.
    pub look_h: Dir,
}

/// A block's properties as its state string gives them: `minecraft:piston[extended=false,facing=north]`.
pub fn parse_state(state: &str) -> (String, Vec<(String, String)>) {
    let Some((name, rest)) = state.split_once('[') else { return (state.to_string(), Vec::new()) };
    let props = rest
        .trim_end_matches(']')
        .split(',')
        .filter_map(|kv| kv.split_once('=').map(|(k, v)| (k.trim().to_string(), v.trim().to_string())))
        .collect();
    (name.to_string(), props)
}

pub fn state_string(name: &str, props: &[(String, String)]) -> String {
    if props.is_empty() {
        return name.to_string();
    }
    let list: Vec<String> = props.iter().map(|(k, v)| format!("{k}={v}")).collect();
    format!("{name}[{}]", list.join(","))
}

/// The values to try for property `prop` of block `name`, best first; `None` when the click
/// doesn't decide it (the default stays). The caller keeps the first value the block accepts.
pub fn candidates(name: &str, prop: &str, click: &Click, facing: Facing, half: Half) -> Option<Vec<String>> {
    let s = |d: Dir| d.name().to_string();
    let top_or_bottom = |top: bool| (if top { "top" } else { "bottom" }).to_string();
    let auto_top = match click.face {
        Dir::Down => true,
        Dir::Up => false,
        _ => click.frac_y > 0.5,
    };
    let pick_top = match half {
        Half::Auto => auto_top,
        Half::Bottom => false,
        Half::Top => true,
    };
    match prop {
        "facing" => {
            let mut v = Vec::new();
            if let Some(d) = facing {
                v.push(s(d));
            }
            if name.ends_with("_stairs") {
                v.push(s(click.look_h));
            } else if name.ends_with("hopper") {
                v.push(s(if click.face == Dir::Down { Dir::Down } else { click.face.opposite() }));
            } else {
                v.push(s(click.look.opposite()));
                v.push(s(click.look_h.opposite()));
            }
            Some(v)
        }
        "axis" => Some(vec![facing.map_or(click.face, |d| d).axis().to_string()]),
        "half" | "type" => Some(vec![top_or_bottom(pick_top)]),
        _ => None,
    }
}


/// The properties of a block's mirror image across the plane `axis` (x, y or z): directions
/// across it swap, a stair or slab turns over for y, and a left/right (stair corners, door
/// hinges) flips for the two horizontal axes.
pub fn mirror_props(props: &mut [(String, String)], axis: char) {
    let flip = |v: &str, a: &str, b: &str| -> Option<String> {
        if v == a { Some(b.to_string()) } else if v == b { Some(a.to_string()) } else { None }
    };
    for (k, v) in props.iter_mut() {
        let new = match (k.as_str(), axis) {
            ("facing", 'x') => flip(v, "east", "west"),
            ("facing", 'z') => flip(v, "north", "south"),
            ("facing", 'y') => flip(v, "up", "down"),
            ("half" | "type", 'y') => flip(v, "top", "bottom"),
            ("hinge", 'x' | 'z') => flip(v, "left", "right"),
            ("shape", 'x' | 'z') => {
                if v.ends_with("_left") {
                    Some(v.replace("_left", "_right"))
                } else if v.ends_with("_right") {
                    Some(v.replace("_right", "_left"))
                } else {
                    None
                }
            }
            _ => None,
        };
        if let Some(n) = new {
            *v = n;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn click(face: Dir, frac_y: f64, look: Dir, look_h: Dir) -> Click {
        Click { face, frac_y, look, look_h }
    }

    #[test]
    fn states_round_trip() {
        let (n, p) = parse_state("minecraft:piston[extended=false,facing=north]");
        assert_eq!(n, "minecraft:piston");
        assert_eq!(p, vec![("extended".into(), "false".into()), ("facing".into(), "north".into())]);
        assert_eq!(state_string(&n, &p), "minecraft:piston[extended=false,facing=north]");
        assert_eq!(parse_state("minecraft:stone"), ("minecraft:stone".to_string(), vec![]));
        assert_eq!(state_string("minecraft:stone", &[]), "minecraft:stone");
    }

    #[test]
    fn a_chosen_direction_comes_first_then_the_games_own() {
        let c = click(Dir::Up, 0.0, Dir::Down, Dir::North);
        let v = candidates("minecraft:piston", "facing", &c, Some(Dir::Up), Half::Auto).unwrap();
        assert_eq!(v, ["up", "up", "south"]);
        let auto = candidates("minecraft:piston", "facing", &c, None, Half::Auto).unwrap();
        assert_eq!(auto, ["up", "south"], "looking down: a piston faces the player, which is up");
    }

    #[test]
    fn stairs_face_the_way_the_player_does_and_hoppers_away_from_the_clicked_face() {
        let c = click(Dir::East, 0.2, Dir::North, Dir::North);
        assert_eq!(candidates("minecraft:oak_stairs", "facing", &c, None, Half::Auto).unwrap(), ["north"]);
        assert_eq!(candidates("minecraft:hopper", "facing", &c, None, Half::Auto).unwrap(), ["west"]);
    }

    #[test]
    fn pillars_follow_the_clicked_face_or_the_chosen_direction() {
        let c = click(Dir::East, 0.5, Dir::North, Dir::North);
        assert_eq!(candidates("minecraft:oak_log", "axis", &c, None, Half::Auto).unwrap(), ["x"]);
        assert_eq!(candidates("minecraft:oak_log", "axis", &c, Some(Dir::Up), Half::Auto).unwrap(), ["y"]);
    }

    #[test]
    fn halves_follow_the_click_unless_chosen() {
        let high = click(Dir::North, 0.8, Dir::North, Dir::North);
        assert_eq!(candidates("minecraft:oak_slab", "type", &high, None, Half::Auto).unwrap(), ["top"]);
        assert_eq!(candidates("minecraft:oak_stairs", "half", &high, None, Half::Bottom).unwrap(), ["bottom"]);
        let floor = click(Dir::Up, 0.0, Dir::Down, Dir::North);
        assert_eq!(candidates("minecraft:oak_slab", "type", &floor, None, Half::Auto).unwrap(), ["bottom"]);
        let ceiling = click(Dir::Down, 0.0, Dir::Up, Dir::North);
        assert_eq!(candidates("minecraft:oak_slab", "type", &ceiling, None, Half::Auto).unwrap(), ["top"]);
    }

    #[test]
    fn other_properties_are_left_alone() {
        let c = click(Dir::Up, 0.0, Dir::Down, Dir::North);
        assert!(candidates("minecraft:piston", "extended", &c, None, Half::Auto).is_none());
    }

    #[test]
    fn directions_from_normals_and_looks() {
        assert_eq!(Dir::from_normal([0, 1, 0]), Dir::Up);
        assert_eq!(Dir::from_normal([-1, 0, 0]), Dir::West);
        assert_eq!(Dir::from_normal([0, 0, -1]), Dir::North);
        assert_eq!(Dir::from_look([0.1, -0.9, 0.2]), Dir::Down);
        assert_eq!(Dir::from_look([0.9, 0.1, 0.2]), Dir::East);
        assert_eq!(Dir::from_look([0.1, 0.2, -0.9]), Dir::North);
        for d in Dir::ALL {
            assert_eq!(Dir::parse(d.name()), Some(d));
            assert_eq!(d.opposite().opposite(), d);
        }
    }

    #[test]
    fn mirror_images_swap_directions_across_their_plane() {
        let mut p = vec![("facing".to_string(), "east".to_string()), ("half".to_string(), "bottom".to_string()), ("shape".to_string(), "inner_left".to_string())];
        mirror_props(&mut p, 'x');
        assert_eq!(p[0].1, "west");
        assert_eq!(p[1].1, "bottom", "an x mirror does not turn a stair over");
        assert_eq!(p[2].1, "inner_right");
        mirror_props(&mut p, 'y');
        assert_eq!(p[1].1, "top");
        assert_eq!(p[0].1, "west", "a y mirror leaves a horizontal facing alone");
        let mut v = vec![("facing".to_string(), "up".to_string())];
        mirror_props(&mut v, 'y');
        assert_eq!(v[0].1, "down");
        let mut z = vec![("facing".to_string(), "north".to_string()), ("axis".to_string(), "z".to_string())];
        mirror_props(&mut z, 'z');
        assert_eq!((z[0].1.as_str(), z[1].1.as_str()), ("south", "z"));
    }
}
