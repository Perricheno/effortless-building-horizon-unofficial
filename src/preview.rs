//! The ghost preview's data: the quads of the shape being aimed at, which the render side (the
//! mixin in `src/native/world_drawn.rs`) uploads and draws as translucent blocks. The server side
//! of the mod fills it every few ticks; both sides run in one process in a single-player world.
//!
//! The vertex layout and the way the scene is handed to the render side follow Blazematica's
//! overlay (MIT, by keksi2k, TheApple05 and selfmonoraque5): the vertex is the game's entity
//! vertex, and the render side keeps its GPU objects here as `Any`, since this crate has no wgpu.

use std::any::Any;
use std::collections::HashSet;
use std::sync::Mutex;

/// Bytes per vertex: position, uv, layer, colour, light, normal, glint uv.
pub const STRIDE: usize = 44;

/// What the render side draws.
pub struct Scene {
    /// Bumped on every change.
    pub revision: u64,
    /// Block position the vertex positions are relative to.
    pub anchor: [i32; 3],
    /// The vertices, `STRIDE` bytes each, four to a quad.
    pub bytes: Vec<u8>,
    pub quads: u32,
    /// Whoever filled it last: only they may clear it.
    pub owner: u128,
    signature: u64,
}

pub static SCENE: Mutex<Scene> = Mutex::new(Scene { revision: 0, anchor: [0; 3], bytes: Vec::new(), quads: 0, owner: 0, signature: 0 });

/// The render side's GPU objects (a type of its own).
pub static GPU: Mutex<Option<Box<dyn Any + Send>>> = Mutex::new(None);

/// Whether the render side needs the world's depth this frame (`render_needs`).
pub fn wants_world_depth() -> bool {
    SCENE.lock().unwrap_or_else(|e| e.into_inner()).quads > 0
}

/// The ghost blocks and the marked block's colours, RGBA.
pub const GHOST: [u8; 4] = [90, 220, 120, 110];
pub const MARK: [u8; 4] = [255, 210, 60, 150];

fn vertex(out: &mut Vec<u8>, pos: [f32; 3], color: [u8; 4]) {
    for v in pos {
        out.extend_from_slice(&v.to_le_bytes());
    }
    for v in [0.5f32, 0.5] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&color);
    out.extend_from_slice(&0xF0u32.to_le_bytes());
    // The normal's w is 0: no face is dropped as a back face.
    out.extend_from_slice(&[0, 0, 0, 0]);
    out.extend_from_slice(&[0u8; 8]);
}

const SIDES: [[i32; 3]; 6] = [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]];

/// The four corners of the face of the unit block at `lo` that looks along `side`, a little
/// proud of the block so that it doesn't fight the world's own faces.
fn face(lo: [f32; 3], side: [i32; 3]) -> [[f32; 3]; 4] {
    const E: f32 = 0.003;
    let (a, b) = (-E, 1.0 + E);
    let p = |x: f32, y: f32, z: f32| [lo[0] + x, lo[1] + y, lo[2] + z];
    match side {
        [1, 0, 0] => [p(b, a, a), p(b, b, a), p(b, b, b), p(b, a, b)],
        [-1, 0, 0] => [p(a, a, a), p(a, a, b), p(a, b, b), p(a, b, a)],
        [0, 1, 0] => [p(a, b, a), p(a, b, b), p(b, b, b), p(b, b, a)],
        [0, -1, 0] => [p(a, a, a), p(b, a, a), p(b, a, b), p(a, a, b)],
        [0, 0, 1] => [p(a, a, b), p(b, a, b), p(b, b, b), p(a, b, b)],
        _ => [p(a, a, a), p(a, b, a), p(b, b, a), p(b, a, a)],
    }
}

/// The quads of the outside of `positions` (faces between two ghost blocks aren't drawn), then
/// of the `mark` block, as vertex bytes relative to `anchor`.
pub fn build(positions: &[[i32; 3]], mark: Option<[i32; 3]>, anchor: [i32; 3]) -> (Vec<u8>, u32) {
    let set: HashSet<[i32; 3]> = positions.iter().copied().collect();
    let mut bytes = Vec::new();
    let mut quads = 0u32;
    let mut cube = |pos: [i32; 3], color: [u8; 4], inside: &dyn Fn([i32; 3]) -> bool| {
        let lo = [0, 1, 2].map(|k| (pos[k] - anchor[k]) as f32);
        for side in SIDES {
            if inside([pos[0] + side[0], pos[1] + side[1], pos[2] + side[2]]) {
                continue;
            }
            for corner in face(lo, side) {
                vertex(&mut bytes, corner, color);
            }
            quads += 1;
        }
    };
    for &p in positions {
        cube(p, GHOST, &|q| set.contains(&q));
    }
    if let Some(m) = mark {
        cube(m, MARK, &|_| false);
    }
    (bytes, quads)
}

fn signature(positions: &[[i32; 3]], mark: Option<[i32; 3]>) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    positions.hash(&mut h);
    mark.hash(&mut h);
    h.finish()
}

/// Shows `positions` (and a marked block) as ghosts, for `owner`.
pub fn set(owner: u128, positions: &[[i32; 3]], mark: Option<[i32; 3]>) {
    let sig = signature(positions, mark);
    let mut s = SCENE.lock().unwrap_or_else(|e| e.into_inner());
    if s.owner == owner && s.signature == sig && s.quads > 0 {
        return;
    }
    let anchor = positions.first().copied().or(mark).unwrap_or([0; 3]);
    let (bytes, quads) = build(positions, mark, anchor);
    *s = Scene { revision: s.revision + 1, anchor, bytes, quads, owner, signature: sig };
}

/// Stops showing what `owner` showed.
pub fn clear(owner: u128) {
    let mut s = SCENE.lock().unwrap_or_else(|e| e.into_inner());
    if s.owner == owner && s.quads > 0 {
        *s = Scene { revision: s.revision + 1, anchor: [0; 3], bytes: Vec::new(), quads: 0, owner, signature: 0 };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lone_block_has_six_faces_and_two_touching_have_ten() {
        let (b, q) = build(&[[0, 0, 0]], None, [0, 0, 0]);
        assert_eq!(q, 6);
        assert_eq!(b.len(), 6 * 4 * STRIDE);
        assert_eq!(build(&[[0, 0, 0], [1, 0, 0]], None, [0, 0, 0]).1, 10);
        assert_eq!(build(&[[0, 0, 0], [5, 0, 0]], None, [0, 0, 0]).1, 12);
    }

    #[test]
    fn a_filled_cube_shows_only_its_skin() {
        let all: Vec<[i32; 3]> = (0..3).flat_map(|x| (0..3).flat_map(move |y| (0..3).map(move |z| [x, y, z]))).collect();
        assert_eq!(build(&all, None, [0; 3]).1, 6 * 9);
    }

    #[test]
    fn the_mark_is_always_drawn_whole() {
        assert_eq!(build(&[[0, 0, 0]], Some([1, 0, 0]), [0; 3]).1, 12);
    }

    #[test]
    fn vertex_positions_are_relative_to_the_anchor() {
        let (b, _) = build(&[[10, 20, 30]], None, [10, 20, 30]);
        let x = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        assert!(x.abs() < 1.1, "{x}");
    }

    #[test]
    fn setting_the_same_scene_twice_changes_nothing_and_clearing_is_the_owners() {
        // The statics are shared by the tests: one test, in order.
        set(7, &[[0, 0, 0]], None);
        let r = SCENE.lock().unwrap().revision;
        set(7, &[[0, 0, 0]], None);
        assert_eq!(SCENE.lock().unwrap().revision, r);
        assert!(wants_world_depth());
        clear(8);
        assert!(wants_world_depth(), "someone else's clear changes nothing");
        clear(7);
        assert!(!wants_world_depth());
    }
}
