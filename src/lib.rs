//! Effortless Building (unofficial Horizon port).
//!
//! `/eb mode <line|wall|floor|cube|off>` picks a build mode; two right clicks with a block in hand
//! build the shape between the clicked spots. The block comes out as the game would place it
//! (stairs face you, logs lie along the clicked face), unless you choose a direction (`/eb facing`)
//! or a half (`/eb half`); any block works, other mods' included, as long as its item says which
//! block it places. Survival pays from the inventory. Particles preview the shape while you
//! aim, a chest menu (`/eb menu`) holds the settings, and the debug stick, used on a block of the
//! last build, changes the same property on all of that build's blocks of that kind.
//!
//! The geometry is in `shapes.rs`, the facing rules in `orient.rs`.
mod modes;
mod orient;
pub mod preview;
mod radial;
mod shapes;

use mod_api::{self, *};
use radial::Ring;
use orient::{Click, Dir, Facing, Half, candidates, mirror_props, parse_state, state_string};
use modes::{Aim, CubeFill, Fill, Kind, Options as ModeOptions, Session};
use shapes::{Array, MAX_BLOCKS, Mirror, Mode, expand, shape};
use std::collections::HashMap;
use std::sync::Mutex;

const ID: &str = "effortless_building";
/// Key mappings: (id, command it sends, default key).
const KEYS: [(&str, &str, &str); 4] = [
    ("open_menu", "eb menu", "key.keyboard.b"),
    ("next_mode", "eb mode next", "key.keyboard.r"),
    ("next_facing", "eb facing next", "key.keyboard.y"),
    ("undo", "eb undo", "key.keyboard.u"),
];
/// The radial menu: its key, and its sectors (icon, label, the command a pick sends).
const RADIAL_KEY: &str = "key.keyboard.left.alt";
const SECTORS: [(&str, &str, &str); 8] = [
    ("barrier", "Обычное строительство (выкл)", "eb mode off"),
    ("oak_planks", "Обычный + (зеркало и массив)", "eb mode single"),
    ("blaze_rod", "Линия", "eb mode line"),
    ("bricks", "Стена", "eb mode wall"),
    ("smooth_stone_slab", "Пол", "eb mode floor"),
    ("stone", "Куб", "eb mode cube"),
    ("clock", "Круг", "eb mode circle"),
    ("snowball", "Шар", "eb mode sphere"),
];
/// The buttons left of the ring, two rows of three (icon, label, command); they act and the menu stays.
const LEFT: [(&str, &str, &str); 6] = [
    ("debug_stick", "Все настройки (меню)", "eb menu"),
    ("tnt", "Отменить", "eb undo"),
    ("repeater", "Повторить", "eb redo"),
    ("glass_pane", "Зеркало", "eb mirror next"),
    ("compass", "Направление", "eb facing next"),
    ("oak_stairs", "Верх / низ", "eb half next"),
];
const FILL: [(&str, &str, &str); 2] = [("stone", "Заливка: полная", "eb fill full"), ("glass", "Заливка: полая", "eb fill hollow")];
const CUBE_FILL: [(&str, &str, &str); 3] =
    [("stone", "Куб: полный", "eb fill full"), ("glass", "Куб: полый", "eb fill hollow"), ("iron_bars", "Куб: каркас", "eb fill skeleton")];

/// The options a mode has, shown right of the ring while it is the one in view.
fn options_of(sector: usize) -> &'static [(&'static str, &'static str, &'static str)] {
    match sector {
        3 | 4 | 6 | 7 => &FILL,
        5 => &CUBE_FILL,
        _ => &[],
    }
}

/// What the radial menu's screen shares between the render, the mouse and the tick.
#[derive(Default)]
struct Radial {
    /// Alt was down when it opened: letting go picks the sector under the mouse.
    hold: bool,
    hover: Option<usize>,
    /// The sector whose options are shown on the right.
    options_for: Option<usize>,
    /// The side buttons as drawn last frame: where, and what they do.
    buttons: Vec<([f32; 4], &'static (&'static str, &'static str, &'static str))>,
    hover_button: Option<usize>,
    /// The screen is to close now, with this pick (if any).
    close: Option<Option<usize>>,
    /// Commands the side buttons asked for.
    send: Vec<&'static str>,
}

static RADIAL: Mutex<Radial> = Mutex::new(Radial { hold: false, hover: None, options_for: None, buttons: Vec::new(), hover_button: None, close: None, send: Vec::new() });

fn radial() -> std::sync::MutexGuard<'static, Radial> {
    RADIAL.lock().unwrap_or_else(|p| p.into_inner())
}

fn ours(host: &dyn ClientHost) -> bool {
    host.mod_screen() == Some(ID)
}

/// At most this many preview particles per refresh.
const PREVIEW_POINTS: usize = 80;
const DEBUG_STICK: &str = "minecraft:debug_stick";

/// How the shape is shown while you aim.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum PreviewMode {
    /// Translucent ghost blocks (drawn by the render mixin).
    #[default]
    Ghost,
    Particles,
    Off,
}

impl PreviewMode {
    fn next(self) -> PreviewMode {
        match self {
            PreviewMode::Ghost => PreviewMode::Particles,
            PreviewMode::Particles => PreviewMode::Off,
            PreviewMode::Off => PreviewMode::Ghost,
        }
    }

    fn word(self) -> &'static str {
        match self {
            PreviewMode::Ghost => "призраки",
            PreviewMode::Particles => "частицы",
            PreviewMode::Off => "выкл",
        }
    }
}

/// One player's settings and what they are in the middle of.
struct State {
    mode: Mode,
    hollow: bool,
    /// A cube of edges only.
    skeleton: bool,
    facing: Facing,
    half: Half,
    preview: PreviewMode,
    sync: bool,
    mirror: Option<Mirror>,
    array: Option<Array>,
    /// The clicks of a build in progress (line, floor, wall, cube, single).
    session: Session,
    /// Point A of a build in progress in the modes not carried over yet (circle, sphere).
    first: Option<([i32; 3], String)>,
    /// The last build, for `/eb undo` and the debug-stick sync.
    last: Option<Build>,
    /// What `/eb undo` took back, for `/eb redo`.
    redo: Option<Build>,
    /// A debug stick used on this block, with its state string before.
    stick: Option<([i32; 3], String)>,
    window: Option<i32>,
}

impl Default for State {
    fn default() -> Self {
        State {
            mode: Mode::Off,
            hollow: false,
            skeleton: false,
            facing: None,
            half: Half::Auto,
            preview: PreviewMode::Ghost,
            sync: true,
            mirror: None,
            array: None,
            session: Session::new(Kind::Single),
            first: None,
            last: None,
            redo: None,
            stick: None,
            window: None,
        }
    }
}

impl State {
    /// Drops a build in progress.
    fn cancel(&mut self) {
        self.first = None;
        self.session.reset();
    }

    fn options(&self) -> ModeOptions {
        ModeOptions {
            fill: if self.hollow { Fill::Hollow } else { Fill::Full },
            cube_fill: if self.skeleton {
                CubeFill::Skeleton
            } else if self.hollow {
                CubeFill::Hollow
            } else {
                CubeFill::Full
            },
        }
    }
}

/// The carried-over mode the player is in, if it is one.
fn kind_of(mode: Mode) -> Option<Kind> {
    match mode {
        Mode::Single => Some(Kind::Single),
        Mode::Line => Some(Kind::Line),
        Mode::Floor => Some(Kind::Floor),
        Mode::Wall => Some(Kind::Wall),
        Mode::Cube => Some(Kind::Cube),
        _ => None,
    }
}

struct Build {
    dimension: String,
    /// The block's name, `minecraft:piston`.
    block: String,
    /// The item that paid for it.
    item: String,
    positions: Vec<[i32; 3]>,
    /// The state each position was given, to build it again.
    states: Vec<BlockState>,
}

#[derive(Default)]
struct EffortlessBuilding {
    players: Mutex<HashMap<u128, State>>,
    tick: Mutex<u64>,
}

// ------------------------------------------------------------------ words

fn mode_word(m: Mode) -> &'static str {
    match m {
        Mode::Off => "выкл",
        Mode::Single => "обычный",
        Mode::Line => "линия",
        Mode::Wall => "стена",
        Mode::Floor => "пол",
        Mode::Cube => "куб",
        Mode::Circle => "круг",
        Mode::Sphere => "шар",
    }
}

fn dir_word(d: Dir) -> &'static str {
    match d {
        Dir::Up => "вверх",
        Dir::Down => "вниз",
        Dir::North => "север",
        Dir::South => "юг",
        Dir::East => "восток",
        Dir::West => "запад",
    }
}

fn facing_word(f: Facing) -> &'static str {
    f.map_or("авто", dir_word)
}

fn half_word(h: Half) -> &'static str {
    match h {
        Half::Auto => "авто",
        Half::Bottom => "низ",
        Half::Top => "верх",
    }
}

fn on_off(b: bool) -> &'static str {
    if b { "вкл" } else { "выкл" }
}

fn mirror_word(m: Option<Mirror>) -> String {
    m.map_or("выкл".to_string(), |m| format!("плоскость {} = {}", m.axis, m.at))
}

fn array_word(a: Option<Array>) -> String {
    a.map_or("выкл".to_string(), |a| format!("{} шт., шаг {} {} {}", a.count, a.offset[0], a.offset[1], a.offset[2]))
}

fn describe(s: &State) -> String {
    format!(
        "Режим: {} | куб/круг/шар: {} | направление: {} | верх/низ: {} | предпросмотр: {} | синхр. с палкой отладки: {} | зеркало: {} | массив: {}",
        mode_word(s.mode),
        if s.hollow { "полый" } else { "сплошной" },
        facing_word(s.facing),
        half_word(s.half),
        s.preview.word(),
        on_off(s.sync),
        mirror_word(s.mirror),
        array_word(s.array),
    )
}

const HELP: &str = "/eb menu, /eb mode <line|wall|floor|cube|circle|sphere|off|next>, /eb facing <auto|up|down|north|south|east|west|next>, \
/eb half <auto|bottom|top|next>, /eb mirror <x|y|z|off>, /eb array <число> <dx> <dy> <dz>, /eb array off, \
/eb fill <full|hollow|skeleton>, /eb undo, /eb redo, /eb preview, /eb sync, /eb undo, /eb cancel. Круг и шар: A — центр, B — край. \
Два клика правой кнопкой блоком в руке строят фигуру.";

// ------------------------------------------------------------------ helpers

fn say(host: &mut dyn ServerHost, player: PlayerRef, text: impl Into<String>) {
    let _ = player.action_bar(host, Text::literal(text));
}

fn reply(host: &mut dyn ServerHost, text: impl Into<String>) {
    let _ = host.commands().feedback(Text::literal(text));
}

fn icon(host: &dyn Host, id: &str, name: &str, lore: &[String]) -> Option<ItemStack> {
    let key = host.item_key(&Identifier::parse(id).ok()?)?;
    let mut stack = ItemStack::new(key, 1)?;
    let lines: Vec<Text> = lore.iter().map(|l| Text::literal(l.clone())).collect();
    stack.set_display(host, Some(&Text::literal(name)), &lines).ok()?;
    Some(stack)
}

fn nearest(current: Facing) -> Facing {
    let order = [None, Some(Dir::Up), Some(Dir::Down), Some(Dir::North), Some(Dir::South), Some(Dir::East), Some(Dir::West)];
    let at = order.iter().position(|d| *d == current).unwrap_or(0);
    order[(at + 1) % order.len()]
}

fn next_mode(m: Mode) -> Mode {
    let at = Mode::ALL.iter().position(|x| *x == m).unwrap_or(0);
    Mode::ALL[(at + 1) % Mode::ALL.len()]
}

fn face_dir(face: BlockFace) -> Dir {
    match face {
        BlockFace::Down => Dir::Down,
        BlockFace::Up => Dir::Up,
        BlockFace::North => Dir::North,
        BlockFace::South => Dir::South,
        BlockFace::West => Dir::West,
        _ => Dir::East,
    }
}

fn step(pos: [i32; 3], d: Dir) -> [i32; 3] {
    let n = match d {
        Dir::Down => [0, -1, 0],
        Dir::Up => [0, 1, 0],
        Dir::North => [0, 0, -1],
        Dir::South => [0, 0, 1],
        Dir::West => [-1, 0, 0],
        Dir::East => [1, 0, 0],
    };
    [pos[0] + n[0], pos[1] + n[1], pos[2] + n[2]]
}

/// Whether a block can be built over: air, fluids and plants that give way.
fn replaceable(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
    let Some(key) = level.block(host, pos) else { return false };
    matches!(
        key.id(host).as_str(),
        "minecraft:air"
            | "minecraft:cave_air"
            | "minecraft:void_air"
            | "minecraft:water"
            | "minecraft:lava"
            | "minecraft:short_grass"
            | "minecraft:tall_grass"
            | "minecraft:fern"
            | "minecraft:large_fern"
            | "minecraft:snow"
    )
}

/// The state a held item places, set by the click and the player's choices: the default state
/// of the item's block, each property the rules decide given the first value the block accepts.
/// Also the block's name, and the item's.
fn build_state(host: &dyn Host, item: &str, click: &Click, facing: Facing, half: Half) -> Option<(BlockState, String, Vec<(String, String)>)> {
    let key = host.item_key(&Identifier::parse(item).ok()?)?;
    let block = host.item_block(key)?;
    let default = host.block_state_default(block)?;
    let (name, mut props) = parse_state(&host.block_state_string(default)?);
    for i in 0..props.len() {
        let Some(values) = candidates(&name, &props[i].0, click, facing, half) else { continue };
        for value in values {
            let mut tried = props.clone();
            tried[i].1 = value.clone();
            let Some(state) = host.block_state_id(&state_string(&name, &tried)) else { continue };
            // A host that bends an unknown value to a known one would pass the test above.
            let back = host.block_state_string(state).map(|s| parse_state(&s).1).unwrap_or_default();
            if back.iter().any(|(k, v)| *k == tried[i].0 && *v == value) {
                props = tried;
                break;
            }
        }
    }
    let state = host.block_state_id(&state_string(&name, &props))?;
    Some((state, name, props))
}

/// The state of the mirror image of a block with these properties, across plane `axis`.
fn mirrored_state(host: &dyn Host, name: &str, props: &[(String, String)], axis: char) -> Option<BlockState> {
    let mut mirrored = props.to_vec();
    mirror_props(&mut mirrored, axis);
    host.block_state_id(&state_string(name, &mirrored))
}

/// Takes `count` of `item` out of the player's inventory.
fn take_items(host: &mut dyn ServerHost, player: PlayerRef, item: &str, count: u32) {
    let Some(slots) = player.inventory_slots(&*host) else { return };
    let mut left = count;
    for (slot, mut stack) in slots {
        if left == 0 {
            break;
        }
        if stack.item().id(&*host) != item {
            continue;
        }
        let take = left.min(stack.count());
        left -= take;
        let rest = stack.count() - take;
        let next = if rest == 0 {
            None
        } else {
            let _ = stack.set_count(rest);
            Some(stack)
        };
        let _ = player.set_inventory_slot(host, slot, next);
    }
}

/// Breaks what `build` placed (only blocks still of that kind) and gives the items back.
/// Returns the build, for `redo`, with the blocks that really went.
fn undo_build(host: &mut dyn ServerHost, player: PlayerRef, build: Build) -> (String, Option<Build>) {
    let Some(level) = player.level(&*host) else { return ("Отмена здесь недоступна".to_string(), None) };
    let Some(name) = player.name(&*host) else { return ("Отмена здесь недоступна".to_string(), None) };
    let mut removed = Vec::new();
    let mut states = Vec::new();
    for (i, &[x, y, z]) in build.positions.iter().enumerate() {
        let still = level.block(&*host, [x, y, z]).map(|k| k.id(&*host)).is_some_and(|id| id == build.block);
        if still && host.commands().run_command(&format!("execute in {} run setblock {x} {y} {z} minecraft:air", build.dimension)) {
            removed.push([x, y, z]);
            states.extend(build.states.get(i).copied());
        }
    }
    let n = removed.len();
    if n > 0 && !matches!(player.game_mode(&*host), Some(GameMode::Creative)) {
        host.commands().run_command(&format!("give {name} {} {n}", build.item));
    }
    let text = format!("Убрано блоков: {n}");
    let redo = (n > 0 && states.len() == n).then(|| Build { positions: removed, states, ..build });
    (text, redo)
}

/// Builds `build` again, as it was.
fn redo_build(host: &mut dyn ServerHost, player: PlayerRef, build: Build) -> (String, Option<Build>) {
    let Some(level) = player.level(&*host) else { return ("Повтор здесь недоступен".to_string(), None) };
    let creative = matches!(player.game_mode(&*host), Some(GameMode::Creative));
    let in_hand: u32 = if creative {
        u32::MAX
    } else {
        player
            .inventory_slots(&*host)
            .map(|slots| slots.iter().filter(|(_, s)| s.item().id(&*host) == build.item).map(|(_, s)| s.count()).sum())
            .unwrap_or(0)
    };
    let mut positions = Vec::new();
    let mut states = Vec::new();
    for (i, &pos) in build.positions.iter().enumerate() {
        if positions.len() as u32 >= in_hand {
            break;
        }
        let Some(&st) = build.states.get(i) else { break };
        if replaceable(&*host, level, pos) && player.place_block(host, level, pos, st, true).is_ok() {
            positions.push(pos);
            states.push(st);
        }
    }
    if positions.is_empty() {
        return ("Повторять нечего: места заняты или не хватает блоков".to_string(), None);
    }
    if !creative {
        take_items(host, player, &build.item, positions.len() as u32);
    }
    (format!("Поставлено блоков: {}", positions.len()), Some(Build { positions, states, ..build }))
}

/// Copies the properties the debug stick changed on `at` to every block of the last build.
fn sync_stick(host: &mut dyn ServerHost, player: PlayerRef, state: &State, at: [i32; 3], before: &str) -> Option<String> {
    let level = player.level(&*host)?;
    let build = state.last.as_ref()?;
    let now = host.block_state_string(level.block_state(&*host, at)?)?;
    if now == before {
        return None;
    }
    let (name, was) = parse_state(before);
    let (now_name, is) = parse_state(&now);
    if name != now_name || name != build.block {
        return None;
    }
    let changed: Vec<(String, String)> = is.iter().filter(|p| !was.contains(p)).cloned().collect();
    let mut done = 0u32;
    for &pos in &build.positions {
        if pos == at {
            continue;
        }
        let Some(current) = level.block_state(&*host, pos).and_then(|s| host.block_state_string(s)) else { continue };
        let (n, mut props) = parse_state(&current);
        if n != name {
            continue;
        }
        for (k, v) in &changed {
            if let Some(p) = props.iter_mut().find(|(pk, _)| pk == k) {
                p.1 = v.clone();
            }
        }
        let Some(target) = host.block_state_id(&state_string(&n, &props)) else { continue };
        if player.place_block(host, level, pos, target, true).is_ok() {
            done += 1;
        }
    }
    let list: Vec<String> = changed.iter().map(|(k, v)| format!("{k}={v}")).collect();
    Some(format!("Палка отладки: {} применено к {done} блокам постройки", list.join(", ")))
}

// ------------------------------------------------------------------ clicks

/// Where a first click puts the start of a build: the clicked block when it gives way
/// (grass), else the block beside it (`BuildPipelineClient.resolveFirstClickPos`).
fn first_click_pos(host: &dyn Host, level: LevelRef, clicked: [i32; 3], face: Dir) -> Option<[i32; 3]> {
    Some(if replaceable(host, level, clicked) { clicked } else { step(clicked, face) })
}

/// The limits the original keeps in its server config: reach, blocks along an axis and blocks
/// placed at once, for creative and for survival.
fn limits(creative: bool) -> (f64, i32, usize) {
    if creative { (200.0, 1000, 50_000) } else { (32.0, 64, 2000) }
}

/// The player's eye and look as the build modes want them.
fn aim_of(host: &dyn Host, player: PlayerRef, reach: f64) -> Option<Aim> {
    let entity = player.entity();
    Some(Aim::new(entity.eye_position(host)?, entity.view_vector(host)?, reach))
}

/// A click in one of the modes carried over from the original. `target` is the block position
/// the first click starts on (`None` for the later clicks, which need no block).
#[allow(clippy::too_many_arguments)]
fn new_click(
    host: &mut dyn ServerHost,
    player: PlayerRef,
    state: &mut State,
    item: &str,
    target: Option<[i32; 3]>,
    face: Dir,
    frac_y: f64,
    dimension: String,
) {
    let creative = matches!(player.game_mode(&*host), Some(GameMode::Creative));
    let (reach, axis_limit, max_placed) = limits(creative);
    let Some(aim) = aim_of(&*host, player, reach) else { return };
    let first = state.session.is_first_click();
    let clicked = if first {
        match target {
            Some(t) => t,
            None => return,
        }
    } else {
        player.entity().block_position(&*host).unwrap_or([0, 0, 0])
    };
    let build_now = state.session.on_click(clicked, &aim);
    if !build_now {
        let text = match (state.session.kind, state.session.clicks) {
            (_, 1) => format!("Точка A: {} {} {}. Целься и кликни ещё раз", clicked[0], clicked[1], clicked[2]),
            (Kind::Cube, 2) => "Основание задано. Подними или опусти взгляд для высоты и кликни".to_string(),
            _ => "Не получилось: смотри на место перед собой, не слишком близко и не слишком далеко".to_string(),
        };
        say(host, player, text);
        return;
    }
    let mut blocks = state.session.coordinates(&aim, &state.options(), axis_limit);
    state.session.reset();
    if blocks.is_empty() {
        say(host, player, "Нечего строить: взгляд не попадает в нужную плоскость");
        return;
    }
    // The nearest blocks first, and no more than a build may place at once.
    let eye = aim.start;
    let dist = |p: &[i32; 3]| (0..3).map(|k| (f64::from(p[k]) + 0.5 - eye[k]).powi(2)).sum::<f64>();
    blocks.sort_by(|a, b| dist(a).partial_cmp(&dist(b)).unwrap_or(std::cmp::Ordering::Equal));
    blocks.truncate(max_placed);
    let Some(positions) = expand(&blocks, state.array, state.mirror) else {
        say(host, player, format!("Слишком большая постройка: не больше {MAX_BLOCKS} блоков"));
        return;
    };
    finish_build(host, player, state, item, positions, face, frac_y, dimension);
}

/// Builds `positions` with the held item, for the click that finished the shape.
#[allow(clippy::too_many_arguments)]
fn finish_build(
    host: &mut dyn ServerHost,
    player: PlayerRef,
    state: &mut State,
    item: &str,
    positions: Vec<([i32; 3], u8)>,
    face: Dir,
    frac_y: f64,
    dimension: String,
) {
    let Some(level) = player.level(&*host) else { return };
    let entity = player.entity();
    let ctx = Click {
        face,
        frac_y,
        look: Dir::from_look(entity.view_vector(&*host).unwrap_or([0.0, 0.0, 1.0])),
        look_h: entity.direction(&*host).and_then(Dir::parse).unwrap_or(Dir::North),
    };
    let Some((block_state, block, props)) = build_state(&*host, item, &ctx, state.facing, state.half) else {
        say(host, player, "Этот предмет не ставится как блок");
        return;
    };
    let creative = matches!(player.game_mode(&*host), Some(GameMode::Creative));
    let in_hand: u32 = if creative {
        u32::MAX
    } else {
        player
            .inventory_slots(&*host)
            .map(|slots| slots.iter().filter(|(_, s)| s.item().id(&*host) == item).map(|(_, s)| s.count()).sum())
            .unwrap_or(0)
    };
    // A reflected block faces the mirrored way; one that can't be mirrored is placed as it is.
    let mirror_state = state.mirror.and_then(|m| mirrored_state(&*host, &block, &props, m.axis));
    let mut placed = Vec::new();
    let mut states = Vec::new();
    for &(pos, mirrored) in &positions {
        if placed.len() as u32 >= in_hand {
            break;
        }
        let chosen = if mirrored != 0 { mirror_state.unwrap_or(block_state) } else { block_state };
        if replaceable(&*host, level, pos) && player.place_block(host, level, pos, chosen, true).is_ok() {
            placed.push(pos);
            states.push(chosen);
        }
    }
    if placed.is_empty() {
        say(host, player, "Ничего не поставлено: места заняты или не хватает блоков");
        return;
    }
    if !creative {
        take_items(host, player, item, placed.len() as u32);
    }
    let n = placed.len();
    state.redo = None;
    state.last = Some(Build { dimension, block, item: item.to_string(), positions: placed, states });
    let of = if n < positions.len() { format!(" из {}", positions.len()) } else { String::new() };
    say(host, player, format!("Поставлено блоков: {n}{of}"));
}

// ------------------------------------------------------------------ menu

fn menu_items(host: &dyn Host, s: &State) -> Vec<Option<ItemStack>> {
    let mut items: Vec<Option<ItemStack>> = vec![None; 27];
    let mark = |on: bool| if on { vec!["✔ выбрано".to_string()] } else { Vec::new() };
    let modes = [
        (10, Mode::Off, "barrier", "Выкл: блоки ставятся как обычно"),
        (11, Mode::Line, "blaze_rod", "Линия"),
        (12, Mode::Wall, "bricks", "Стена"),
        (13, Mode::Floor, "smooth_stone_slab", "Пол"),
        (14, Mode::Cube, "stone", "Куб"),
        (16, Mode::Circle, "clock", "Круг (A — центр, B — край)"),
        (17, Mode::Sphere, "snowball", "Шар (A — центр, B — край)"),
    ];
    for (slot, mode, id, name) in modes {
        items[slot] = icon(host, &format!("minecraft:{id}"), name, &mark(s.mode == mode));
    }
    items[15] = icon(
        host,
        if s.hollow { "minecraft:glass" } else { "minecraft:cobblestone" },
        &format!("Куб, круг, шар: {}", if s.hollow { "полые" } else { "сплошные" }),
        &["Клик: переключить".to_string()],
    );
    items[19] = icon(
        host,
        "minecraft:compass",
        &format!("Направление: {}", facing_word(s.facing)),
        &["Клик: следующее. Поршни, наблюдатели, колонны".to_string(), "и ступени повернутся так, как выбрано.".to_string()],
    );
    items[20] = icon(
        host,
        "minecraft:oak_stairs",
        &format!("Верх/низ: {}", half_word(s.half)),
        &["Клик: следующее. Ступени, плиты, люки".to_string()],
    );
    items[21] = icon(host, "minecraft:spyglass", &format!("Предпросмотр: {}", s.preview.word()), &["Клик: призраки, частицы, выкл".to_string()]);
    items[22] = icon(
        host,
        "minecraft:debug_stick",
        &format!("Синхронизация с палкой отладки: {}", on_off(s.sync)),
        &["Палка, применённая к блоку последней".to_string(), "постройки, меняет все такие блоки.".to_string()],
    );
    items[23] = icon(host, "minecraft:tnt", "Отменить последнюю постройку", &[]);
    items[24] = icon(
        host,
        "minecraft:glass_pane",
        &format!("Зеркало: {}", mirror_word(s.mirror)),
        &["Клик: x, y, z, выкл. Плоскость проходит".to_string(), "через блок, на котором ты стоишь.".to_string()],
    );
    items[25] = icon(
        host,
        "minecraft:piston",
        &format!("Массив: {}", array_word(s.array)),
        &["Задаётся командой:".to_string(), "/eb array <число> <dx> <dy> <dz>".to_string(), "Клик: выключить".to_string()],
    );
    items[26] = icon(host, "minecraft:arrow", "Закрыть", &[]);
    items
}

fn open_menu(host: &mut dyn ServerHost, uuid: u128, s: &mut State) {
    let items = menu_items(&*host, s);
    if let Ok(Some(window)) = host.open_menu(uuid, 3, Text::literal("Effortless Building"), items, MenuReplace::CloseFirst) {
        s.window = Some(window);
    }
}

// ------------------------------------------------------------------ hooks

#[mod_api::horizon_mod]
impl Hooks for EffortlessBuilding {
    // ---- client: the keys
    fn register(&self, r: &mut dyn Registrar, _cx: &RegistrationContext) {
        for (id, _, key) in KEYS {
            let mut k = KeyRegistration::new(id, key);
            k.label = format!("{ID}.key.{id}");
            r.register_key_mapping(k);
        }
        let mut k = KeyRegistration::new("radial", RADIAL_KEY);
        k.label = format!("{ID}.key.radial");
        r.register_key_mapping(k);
    }

    fn client_tick_post(&self, host: &mut dyn ClientHost, _event: &mut ClientTickPostEvent) {
        if !host.playing() {
            return;
        }
        for (id, command, _) in KEYS {
            if host.consume_click(ID, id) {
                eprintln!("[effortless_building] key {id} -> /{command}");
                let _ = host.send_chat(&format!("/{command}"));
            }
        }
        if host.consume_click(ID, "radial") && !ours(&*host) {
            eprintln!("[effortless_building] radial menu key pressed");
            radial().hold = host.is_key_down(RADIAL_KEY);
            radial().close = None;
            host.mod_screen_open(ID);
        }
        if ours(&*host) {
            // Letting go of Alt picks what the mouse is over.
            let released = radial().hold && !host.is_key_down(RADIAL_KEY);
            if released {
                let hover = radial().hover;
                radial().close = Some(hover);
            }
        }
        let queued: Vec<&'static str> = std::mem::take(&mut radial().send);
        for command in queued {
            let _ = host.send_chat(&format!("/{command}"));
        }
        let closing = radial().close.take();
        if let Some(pick) = closing {
            host.mod_screen_close(ID);
            if let Some((_, _, command)) = pick.and_then(|i| SECTORS.get(i)) {
                eprintln!("[effortless_building] radial pick -> /{command}");
                let _ = host.send_chat(&format!("/{command}"));
            }
        }
    }

    // ---- client: the radial menu's screen
    fn screen_render_post(&self, host: &dyn ClientHost, event: &mut ScreenRenderPostEvent<'_>) {
        if !ours(host) {
            return;
        }
        let mouse = event.screen.mouse;
        let size = event.draw.size();
        let center = [size[0] / 2.0, size[1] / 2.0];
        let ring = Ring { center, inner: 38.0, outer: 104.0, count: SECTORS.len() };
        // The side buttons: the left block (two rows of three) and, on the right, the options of
        // the mode in view.
        let cell = 30.0;
        let gap = 4.0;
        let mut buttons: Vec<([f32; 4], &'static (&'static str, &'static str, &'static str))> = Vec::new();
        for (i, b) in LEFT.iter().enumerate() {
            let x = center[0] - ring.outer - 22.0 - 3.0 * cell - 2.0 * gap + (i % 3) as f32 * (cell + gap);
            let y = center[1] - cell - gap / 2.0 + (i / 3) as f32 * (cell + gap);
            buttons.push(([x, y, cell, cell], b));
        }
        let options_for = {
            let r = radial();
            r.options_for
        };
        let shown = options_for.map_or(&[][..], options_of);
        for (i, b) in shown.iter().enumerate() {
            let x = center[0] + ring.outer + 22.0;
            let y = center[1] - shown.len() as f32 * (cell + gap) / 2.0 + i as f32 * (cell + gap);
            buttons.push(([x, y, cell, cell], b));
        }
        let hover_button = buttons.iter().position(|(r, _)| mouse[0] >= r[0] && mouse[0] < r[0] + r[2] && mouse[1] >= r[1] && mouse[1] < r[1] + r[3]);
        let hover = if hover_button.is_some() { None } else { ring.hovered(mouse) };
        {
            let mut r = radial();
            r.hover = hover;
            if let Some(h) = hover
                && !options_of(h).is_empty()
            {
                r.options_for = Some(h);
            }
            r.hover_button = hover_button;
            r.buttons = buttons.clone();
        }
        let draw = &mut *event.draw;
        for (i, (item, _, _)) in SECTORS.iter().enumerate() {
            let color = if hover == Some(i) { 0xF04A8DF0 } else { 0xC0303848 };
            for quad in ring.quads(i, 8, 0.045) {
                draw.quad(quad, color);
            }
            if let Some(key) = Identifier::parse(&format!("minecraft:{item}")).ok().and_then(|id| host.item_key(&id)) {
                let at = ring.middle(i);
                draw.item(key, [at[0] - 14.0, at[1] - 14.0], 28.0);
            }
        }
        for (i, (rect, (item, _, _))) in buttons.iter().enumerate() {
            let color = if hover_button == Some(i) { 0xF04A8DF0 } else { 0xC0303848 };
            draw.fill(*rect, color);
            if let Some(key) = Identifier::parse(&format!("minecraft:{item}")).ok().and_then(|id| host.item_key(&id)) {
                draw.item(key, [rect[0] + 5.0, rect[1] + 5.0], 20.0);
            }
        }
        let label = hover
            .and_then(|i| SECTORS.get(i))
            .map(|(_, name, _)| *name)
            .or_else(|| hover_button.and_then(|i| buttons.get(i)).map(|(_, (_, name, _))| *name))
            .unwrap_or("Effortless Building");
        let width = draw.text_width(label);
        draw.text(label, [center[0] - width / 2.0, center[1] - 4.0], 0xFFFFFFFF, true);
    }

    fn screen_mouse_button_pressed_pre(&self, host: &dyn ClientHost, event: &mut ScreenMouseButtonPressedPreEvent<'_>) -> Flow {
        if !ours(host) {
            return Flow::Continue;
        }
        let mut r = radial();
        if event.button == 0 {
            if let Some(i) = r.hover_button {
                if let Some((_, (_, _, command))) = r.buttons.get(i).copied() {
                    r.send.push(command);
                    // The chest menu opens over this screen: leave it.
                    if *command == "eb menu" {
                        r.close = Some(None);
                    }
                }
            } else {
                r.close = Some(r.hover);
            }
        }
        Flow::Cancel
    }

    fn screen_closing(&self, host: &dyn ClientHost, _event: &mut ScreenClosingEvent<'_>) {
        if ours(host) {
            *radial() = Radial::default();
        }
    }

    // ---- server: commands
    fn register_commands(&self, _: &mut dyn ServerHost, e: &mut RegisterCommandsEvent<'_>) {
        let mut all: Vec<String> = ["eb", "eb menu", "eb hollow", "eb fill", "eb fill full", "eb fill hollow", "eb fill skeleton", "eb redo", "eb preview", "eb sync", "eb undo", "eb cancel"]
            .map(String::from)
            .to_vec();
        for m in Mode::ALL {
            all.push(format!("eb mode {}", m.name()));
        }
        all.push("eb mode next".into());
        for d in Dir::ALL {
            all.push(format!("eb facing {}", d.name()));
        }
        all.extend(["eb mirror x", "eb mirror y", "eb mirror z", "eb mirror off", "eb mirror next", "eb array off", "eb shell"].map(String::from));
        all.push("eb array <count:integer> <dx:integer> <dy:integer> <dz:integer>".to_string());
        all.extend(["eb facing auto", "eb facing next", "eb half auto", "eb half bottom", "eb half top", "eb half next"].map(String::from));
        for c in all {
            e.commands.push(Command::new(&c));
        }
    }

    fn run_mod_command(&self, host: &mut dyn ServerHost, e: &mut RunModCommandEvent<'_>) -> Flow {
        if e.command.literals.first().map(String::as_str) != Some("eb") {
            return Flow::Continue;
        }
        let CommandSource::Player { player, .. } = e.source else { return Flow::Cancel };
        let player = *player;
        let uuid = player.uuid();
        let words: Vec<&str> = e.command.literals.iter().map(String::as_str).collect();
        eprintln!("[effortless_building] command {words:?}");
        let mut players = self.players.lock().unwrap_or_else(|p| p.into_inner());
        let state = players.entry(uuid).or_default();
        let text = match words.as_slice() {
            ["eb", "menu"] => {
                open_menu(host, uuid, state);
                return Flow::Cancel;
            }
            ["eb", "mode", "next"] => {
                state.mode = next_mode(state.mode);
                state.cancel();
                format!("Режим: {}", mode_word(state.mode))
            }
            ["eb", "mode", name] => match Mode::parse(name) {
                Some(mode) => {
                    state.mode = mode;
                    state.cancel();
                    format!("Режим: {}", mode_word(mode))
                }
                None => format!("Неизвестный режим: {name}"),
            },
            ["eb", "facing", "next"] => {
                state.facing = nearest(state.facing);
                format!("Направление: {}", facing_word(state.facing))
            }
            ["eb", "facing", "auto"] => {
                state.facing = None;
                "Направление: авто".to_string()
            }
            ["eb", "facing", name] => match Dir::parse(name) {
                Some(d) => {
                    state.facing = Some(d);
                    format!("Направление: {}", dir_word(d))
                }
                None => format!("Неизвестное направление: {name}"),
            },
            ["eb", "half", name] => {
                state.half = match *name {
                    "next" => state.half.next(),
                    "bottom" => Half::Bottom,
                    "top" => Half::Top,
                    _ => Half::Auto,
                };
                format!("Верх/низ: {}", half_word(state.half))
            }
            ["eb", "shell"] => {
                state.hollow = !state.hollow;
                format!("Куб, круг и шар: {}", if state.hollow { "полые" } else { "сплошные" })
            }
            ["eb", "mirror", "next"] => {
                let here = player.entity().block_position(&*host).unwrap_or([0, 0, 0]);
                state.mirror = match state.mirror.map(|m| m.axis) {
                    None => Some(Mirror { axis: 'x', at: here[0] }),
                    Some('x') => Some(Mirror { axis: 'y', at: here[1] }),
                    Some('y') => Some(Mirror { axis: 'z', at: here[2] }),
                    _ => None,
                };
                format!("Зеркало: {}", mirror_word(state.mirror))
            }
            ["eb", "mirror", name] => match *name {
                "off" => {
                    state.mirror = None;
                    "Зеркало: выкл".to_string()
                }
                axis @ ("x" | "y" | "z") => {
                    let here = player.entity().block_position(&*host).unwrap_or([0, 0, 0]);
                    let k = match axis {
                        "x" => 0,
                        "y" => 1,
                        _ => 2,
                    };
                    let m = Mirror { axis: axis.chars().next().unwrap_or('x'), at: here[k] };
                    state.mirror = Some(m);
                    format!("Зеркало: {}", mirror_word(state.mirror))
                }
                other => format!("Неизвестная ось: {other}"),
            },
            ["eb", "array", "off"] => {
                state.array = None;
                "Массив: выкл".to_string()
            }
            ["eb", "array"] => {
                let arg = |name: &str| match e.command.argument(name) {
                    Some(CommandArgumentValue::Integer(n)) => Some(*n as i64),
                    _ => None,
                };
                match (arg("count"), arg("dx"), arg("dy"), arg("dz")) {
                    (Some(c), Some(x), Some(y), Some(z)) if (1..=64).contains(&c) => {
                        state.array = Some(Array { count: c as u32, offset: [x as i32, y as i32, z as i32] });
                        format!("Массив: {}", array_word(state.array))
                    }
                    _ => "Массив: число копий от 1 до 64, затем шаг по x, y, z".to_string(),
                }
            }
            ["eb", "fill", kind] => {
                state.hollow = matches!(*kind, "hollow" | "skeleton");
                state.skeleton = *kind == "skeleton";
                format!("Заливка: {}", match *kind { "hollow" => "полая", "skeleton" => "каркас", _ => "полная" })
            }
            ["eb", "hollow"] => {
                state.hollow = true;
                state.skeleton = false;
                "Заливка: полая".to_string()
            }
            ["eb", "fill"] => {
                state.hollow = false;
                state.skeleton = false;
                "Заливка: полная".to_string()
            }
            ["eb", "preview"] => {
                state.preview = state.preview.next();
                format!("Предпросмотр: {}", state.preview.word())
            }
            ["eb", "sync"] => {
                state.sync = !state.sync;
                format!("Синхронизация с палкой отладки: {}", on_off(state.sync))
            }
            ["eb", "cancel"] => {
                state.cancel();
                "Точка A сброшена".to_string()
            }
            ["eb", "undo"] => match state.last.take() {
                Some(build) => {
                    let (text, redo) = undo_build(host, player, build);
                    state.redo = redo;
                    text
                }
                None => "Отменять нечего".to_string(),
            },
            ["eb", "redo"] => match state.redo.take() {
                Some(build) => {
                    let (text, last) = redo_build(host, player, build);
                    state.last = last;
                    text
                }
                None => "Повторять нечего".to_string(),
            },
            _ => format!("{}\n{HELP}", describe(state)),
        };
        drop(players);
        reply(host, text);
        Flow::Cancel
    }

    // ---- server: the clicks
    fn right_click_block(&self, host: HostSide<'_>, event: &mut RightClickBlockEvent<'_>) -> Flow {
        let HostSide::Server(host) = host else { return Flow::Continue };
        let click = event.click;
        if !matches!(click.side, LogicalSide::Server) || !matches!(click.hand, Hand::Main) {
            return Flow::Continue;
        }
        let uuid = click.player;
        let mut players = self.players.lock().unwrap_or_else(|p| p.into_inner());
        let Some(state) = players.get_mut(&uuid) else {
            eprintln!("[effortless_building] right click ignored: no settings yet (use /eb first)");
            return Flow::Continue;
        };
        eprintln!("[effortless_building] right click at {:?}, mode {}", click.pos, state.mode.name());
        let Some(player) = host.player(uuid) else { return Flow::Continue };
        let Some(stack) = click.stack else { return Flow::Continue };
        let item = stack.item().id(&*host);

        // The debug stick: remember the block, the tick after compares it.
        if item == DEBUG_STICK {
            if state.sync && state.last.as_ref().is_some_and(|b| b.positions.contains(&click.pos)) {
                if let Some(level) = player.level(&*host)
                    && let Some(text) = level.block_state(&*host, click.pos).and_then(|s| host.block_state_string(s))
                {
                    state.stick = Some((click.pos, text));
                }
            }
            return Flow::Continue;
        }

        if state.mode == Mode::Off {
            return Flow::Continue;
        }
        if player.entity().is_shift_key_down(&*host) == Some(true) {
            if state.first.take().is_some() || !state.session.is_first_click() {
                state.cancel();
                say(host, player, "Постройка отменена");
            }
            return Flow::Continue;
        }
        let Some(dimension) = player.dimension(&*host).map(|d| d.to_string()) else { return Flow::Continue };
        let Some(level) = player.level(&*host) else { return Flow::Continue };
        let face = Dir::from_normal(click.hit.face);
        let frac_y = click.hit.point[1] - click.hit.point[1].floor();
        *event.cancellation_result = InteractionResult::Success;

        // The modes carried over from the original: the first click is a block of the world,
        // the rest go by the look.
        if let Some(kind) = kind_of(state.mode) {
            let first = state.session.kind != kind || state.session.is_first_click();
            if state.session.kind != kind {
                state.session = Session::new(kind);
            }
            let target = if first { first_click_pos(&*host, level, click.pos, face) } else { None };
            new_click(host, player, state, &item, target, face, frac_y, dimension);
            return Flow::Cancel;
        }

        // Circle and sphere are still my own: A is the centre, B the block aimed at.
        let at = step(click.pos, face);
        let first = match state.first.take() {
            Some((a, d)) if d == dimension => a,
            _ => {
                state.first = Some((at, dimension));
                say(host, player, format!("Точка A: {} {} {} — кликни точку B", at[0], at[1], at[2]));
                return Flow::Cancel;
            }
        };
        let Some(positions) = shape(state.mode, first, at, state.hollow).and_then(|p| expand(&p, state.array, state.mirror)) else {
            say(host, player, format!("Слишком большая постройка: не больше {MAX_BLOCKS} блоков"));
            return Flow::Cancel;
        };
        finish_build(host, player, state, &item, positions, face, frac_y, dimension);
        Flow::Cancel
    }

    /// A click in the air: the second and third clicks of a build go by the look, not a block.
    fn right_click_item(&self, host: HostSide<'_>, event: &mut RightClickItemEvent<'_>) -> Flow {
        let HostSide::Server(host) = host else { return Flow::Continue };
        let click = event.click;
        if !matches!(click.side, LogicalSide::Server) || !matches!(click.hand, Hand::Main) {
            return Flow::Continue;
        }
        let uuid = click.player;
        let mut players = self.players.lock().unwrap_or_else(|p| p.into_inner());
        let Some(state) = players.get_mut(&uuid) else { return Flow::Continue };
        let Some(kind) = kind_of(state.mode) else { return Flow::Continue };
        if state.session.kind != kind || state.session.is_first_click() {
            return Flow::Continue;
        }
        let Some(player) = host.player(uuid) else { return Flow::Continue };
        let item = click.stack.item().id(&*host);
        if item == DEBUG_STICK || player.entity().is_shift_key_down(&*host) == Some(true) {
            return Flow::Continue;
        }
        let Some(dimension) = player.dimension(&*host).map(|d| d.to_string()) else { return Flow::Continue };
        *event.cancellation_result = InteractionResult::Success;
        new_click(host, player, state, &item, None, Dir::Up, 0.0, dimension);
        Flow::Cancel
    }

    fn menu_clicked(&self, host: &mut dyn ServerHost, e: &mut MenuClickedEvent) {
        let mut players = self.players.lock().unwrap_or_else(|p| p.into_inner());
        let Some(state) = players.get_mut(&e.uuid) else { return };
        if state.window != Some(e.window) {
            return;
        }
        let mut message = None;
        match e.slot {
            10 => state.mode = Mode::Off,
            11 => state.mode = Mode::Line,
            12 => state.mode = Mode::Wall,
            13 => state.mode = Mode::Floor,
            14 => state.mode = Mode::Cube,
            16 => state.mode = Mode::Circle,
            17 => state.mode = Mode::Sphere,
            24 => {
                let here = host.player(e.uuid).and_then(|p| p.entity().block_position(&*host)).unwrap_or([0, 0, 0]);
                let next = |axis: char, k: usize| Some(Mirror { axis, at: here[k] });
                state.mirror = match state.mirror.map(|m| m.axis) {
                    None => next('x', 0),
                    Some('x') => next('y', 1),
                    Some('y') => next('z', 2),
                    _ => None,
                };
            }
            25 => state.array = None,
            15 => state.hollow = !state.hollow,
            19 => state.facing = nearest(state.facing),
            20 => state.half = state.half.next(),
            21 => state.preview = state.preview.next(),
            22 => state.sync = !state.sync,
            23 => {
                if let (Some(build), Some(player)) = (state.last.take(), host.player(e.uuid)) {
                    let (text, redo) = undo_build(host, player, build);
                    state.redo = redo;
                    message = Some(text);
                } else {
                    message = Some("Отменять нечего".to_string());
                }
            }
            26 => {
                host.close_menu(e.uuid);
                return;
            }
            _ => return,
        }
        if matches!(e.slot, 10..=14 | 16 | 17) {
            state.cancel();
        }
        let items = menu_items(&*host, state);
        let _ = host.menu_set_items(e.uuid, e.window, items);
        drop(players);
        if let (Some(text), Some(player)) = (message, host.player(e.uuid)) {
            say(host, player, text);
        }
    }

    // ---- server: the preview and the debug stick, every tick
    fn server_tick(&self, host: &mut dyn ServerHost, event: &mut ServerTickEvent<'_>) {
        if !matches!(event.phase, ServerTickPhase::ServerTickEnd { .. }) {
            return;
        }
        let tick = {
            let mut t = self.tick.lock().unwrap_or_else(|p| p.into_inner());
            *t += 1;
            *t
        };
        let mut players = self.players.lock().unwrap_or_else(|p| p.into_inner());
        for (&uuid, state) in players.iter_mut() {
            let Some(player) = host.player(uuid) else { continue };
            if let Some((at, before)) = state.stick.take()
                && let Some(text) = sync_stick(host, player, state, at, &before)
            {
                say(host, player, text);
            }
            // Ghosts follow the aim every other tick, particles are sent less often.
            let due = match state.preview {
                PreviewMode::Ghost => tick % 2 == 0,
                PreviewMode::Particles => tick % 5 == 0,
                PreviewMode::Off => false,
            };
            if state.preview != PreviewMode::Ghost {
                preview::clear(uuid);
            }
            if !due {
                continue;
            }
            let held = LivingRef::new(player.entity()).hand_item(&*host, Hand::Main).map(|h| h.item().id(&*host));
            if state.mode == Mode::Off || held.is_none_or(|h| h == DEBUG_STICK) {
                preview::clear(uuid);
                continue;
            }
            let (Some(level), Some(dim), Some(name)) = (player.level(&*host), player.dimension(&*host).map(|d| d.to_string()), player.name(&*host)) else {
                continue;
            };
            let creative = matches!(player.game_mode(&*host), Some(GameMode::Creative));
            let (reach, axis_limit, _) = limits(creative);
            let Some(aim) = aim_of(&*host, player, reach) else { continue };
            let mut all: Vec<[i32; 3]>;
            let mut mark = None;
            if let Some(kind) = kind_of(state.mode) {
                // The carried-over modes: after the first click the shape follows the look.
                if state.session.kind != kind {
                    state.session = Session::new(kind);
                }
                if state.session.is_first_click() {
                    let end = [aim.start[0] + aim.look[0] * aim.reach, aim.start[1] + aim.look[1] * aim.reach, aim.start[2] + aim.look[2] * aim.reach];
                    let hit = level.clip(&*host, aim.start, end, ClipBlock::Outline, ClipFluid::None).filter(|h| !h.miss);
                    let Some(hit) = hit else {
                        preview::clear(uuid);
                        continue;
                    };
                    all = first_click_pos(&*host, level, hit.block, face_dir(hit.face)).map_or_else(Vec::new, |t| vec![t]);
                } else {
                    let blocks = state.session.coordinates(&aim, &state.options(), axis_limit);
                    all = expand(&blocks, state.array, state.mirror).map_or(blocks, |v| v.into_iter().map(|(p, _)| p).collect());
                    mark = state.session.first;
                }
            } else {
                // Circle and sphere: A is the centre, B the block aimed at.
                let end = [aim.start[0] + aim.look[0] * aim.reach, aim.start[1] + aim.look[1] * aim.reach, aim.start[2] + aim.look[2] * aim.reach];
                let hit = level.clip(&*host, aim.start, end, ClipBlock::Outline, ClipFluid::None).filter(|h| !h.miss);
                let Some(hit) = hit else {
                    preview::clear(uuid);
                    continue;
                };
                let target = step(hit.block, face_dir(hit.face));
                all = vec![target];
                if let Some((a, d)) = &state.first
                    && *d == dim
                {
                    mark = Some(*a);
                    if let Some(built) = shape(state.mode, *a, target, state.hollow).and_then(|p| expand(&p, state.array, state.mirror)) {
                        all = built.into_iter().map(|(p, _)| p).collect();
                    }
                }
            }
            match state.preview {
                PreviewMode::Ghost => preview::set(uuid, &all, mark),
                PreviewMode::Particles => {
                    let stride = all.len().div_ceil(PREVIEW_POINTS).max(1);
                    if let Some([x, y, z]) = mark {
                        host.commands().run_command(&format!(
                            "execute in {dim} run particle minecraft:happy_villager {} {} {} 0 0 0 0 3 force {name}",
                            f64::from(x) + 0.5,
                            f64::from(y) + 0.5,
                            f64::from(z) + 0.5
                        ));
                    }
                    for [x, y, z] in all.into_iter().step_by(stride) {
                        host.commands().run_command(&format!(
                            "execute in {dim} run particle minecraft:end_rod {} {} {} 0 0 0 0 1 force {name}",
                            f64::from(x) + 0.5,
                            f64::from(y) + 0.5,
                            f64::from(z) + 0.5
                        ));
                    }
                }
                PreviewMode::Off => {}
            }
        }
    }
}
