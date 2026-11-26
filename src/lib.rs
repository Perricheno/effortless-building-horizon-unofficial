//! Effortless Building (unofficial Horizon port).
//!
//! Pick a build mode with `/eb mode <line|wall|floor|cube|off>`, then right-click two blocks with
//! a block in hand: the first click sets point A, the second builds the shape from A to B in the
//! held block. Sneaking cancels a pending point and lets the click act as usual. Survival players
//! pay for what is placed from their inventory; `/eb undo` takes the last build back.
//!
//! Blocks go in with `setblock <pos> <item> keep`, so the held item's id is the block's id and
//! occupied spots are left alone. The geometry is in `shapes.rs`.
mod shapes;

use mod_api::{self, *};
use shapes::{MAX_BLOCKS, Mode, shape};
use std::collections::HashMap;
use std::sync::Mutex;

/// One player's settings and what they are in the middle of.
#[derive(Default)]
struct State {
    mode: Mode,
    hollow: bool,
    /// Point A of a build in progress, and the dimension it was set in.
    first: Option<([i32; 3], String)>,
    /// The last build, for `/eb undo`.
    last: Option<Undo>,
}

struct Undo {
    dimension: String,
    block: String,
    positions: Vec<[i32; 3]>,
}

#[derive(Default)]
struct EffortlessBuilding {
    players: Mutex<HashMap<u128, State>>,
}

fn say(host: &mut dyn ServerHost, player: PlayerRef, text: impl Into<String>) {
    let _ = player.action_bar(host, Text::literal(text));
}

fn reply(host: &mut dyn ServerHost, text: impl Into<String>) {
    let _ = host.commands().feedback(Text::literal(text));
}

fn describe(state: &State) -> String {
    let fill = if state.mode == Mode::Cube { if state.hollow { ", hollow" } else { ", filled" } } else { "" };
    format!("Effortless Building: mode {}{}", state.mode.name(), fill)
}

/// Builds `positions` with `block`, up to `allowed` blocks, and gives back the spots it filled.
fn place(host: &mut dyn ServerHost, dimension: &str, block: &str, positions: &[[i32; 3]], allowed: u32) -> Vec<[i32; 3]> {
    let mut placed = Vec::new();
    for &[x, y, z] in positions {
        if placed.len() as u32 >= allowed {
            break;
        }
        let command = format!("execute in {dimension} run setblock {x} {y} {z} {block} keep");
        if host.commands().run_command(&command) {
            placed.push([x, y, z]);
        }
    }
    placed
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

#[mod_api::horizon_mod]
impl Hooks for EffortlessBuilding {
    fn register_commands(&self, _: &mut dyn ServerHost, e: &mut RegisterCommandsEvent<'_>) {
        for c in [
            "eb", "eb mode off", "eb mode line", "eb mode wall", "eb mode floor", "eb mode cube", "eb hollow", "eb fill",
            "eb undo", "eb cancel",
        ] {
            e.commands.push(Command::new(c));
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
        let mut players = self.players.lock().unwrap_or_else(|p| p.into_inner());
        let state = players.entry(uuid).or_default();
        let text = match words.as_slice() {
            ["eb", "mode", name] => match Mode::parse(name) {
                Some(mode) => {
                    state.mode = mode;
                    state.first = None;
                    describe(state)
                }
                None => format!("Unknown mode {name}"),
            },
            ["eb", "hollow"] => {
                state.hollow = true;
                describe(state)
            }
            ["eb", "fill"] => {
                state.hollow = false;
                describe(state)
            }
            ["eb", "cancel"] => {
                state.first = None;
                "Point A cleared".to_string()
            }
            ["eb", "undo"] => match state.last.take() {
                Some(undo) => undo_build(host, player, undo),
                None => "Nothing to undo".to_string(),
            },
            _ => format!(
                "{}. /eb mode <line|wall|floor|cube|off>, /eb hollow, /eb fill, /eb undo, /eb cancel. Right-click two blocks with a block in hand.",
                describe(state)
            ),
        };
        drop(players);
        reply(host, text);
        Flow::Cancel
    }

    fn right_click_block(&self, host: HostSide<'_>, event: &mut RightClickBlockEvent<'_>) -> Flow {
        let HostSide::Server(host) = host else { return Flow::Continue };
        let click = event.click;
        if !matches!(click.side, LogicalSide::Server) || !matches!(click.hand, Hand::Main) {
            return Flow::Continue;
        }
        let uuid = click.player;
        let mut players = self.players.lock().unwrap_or_else(|p| p.into_inner());
        let Some(state) = players.get_mut(&uuid) else { return Flow::Continue };
        if state.mode == Mode::Off {
            return Flow::Continue;
        }
        let Some(player) = host.player(uuid) else { return Flow::Continue };
        let Some(stack) = click.stack else { return Flow::Continue };
        let item = stack.item().id(&*host);
        if player.entity().is_shift_key_down(&*host) == Some(true) {
            if state.first.take().is_some() {
                say(host, player, "Point A cleared");
            }
            return Flow::Continue;
        }
        let Some(dimension) = player.dimension(&*host).map(|d| d.to_string()) else { return Flow::Continue };
        let at = [
            click.pos[0] + click.hit.face[0],
            click.pos[1] + click.hit.face[1],
            click.pos[2] + click.hit.face[2],
        ];
        *event.cancellation_result = InteractionResult::Success;
        let first = match state.first.take() {
            Some((a, d)) if d == dimension => a,
            _ => {
                state.first = Some((at, dimension));
                say(host, player, format!("Point A {} {} {} - click point B", at[0], at[1], at[2]));
                return Flow::Cancel;
            }
        };
        let Some(positions) = shape(state.mode, first, at, state.hollow) else {
            say(host, player, format!("Too big: at most {MAX_BLOCKS} blocks"));
            return Flow::Cancel;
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
        let placed = place(host, &dimension, &item, &positions, in_hand);
        if placed.is_empty() {
            say(host, player, "Nothing placed: this item is not a block, or the spots are taken");
            return Flow::Cancel;
        }
        if !creative {
            take_items(host, player, &item, placed.len() as u32);
        }
        let n = placed.len();
        state.last = Some(Undo { dimension, block: item, positions: placed });
        let short = if n < positions.len() { format!(" of {}", positions.len()) } else { String::new() };
        say(host, player, format!("Placed {n}{short} blocks"));
        Flow::Cancel
    }
}

/// Breaks what the last build placed (only blocks still of that kind) and returns the items.
fn undo_build(host: &mut dyn ServerHost, player: PlayerRef, undo: Undo) -> String {
    let Some(level) = player.level(&*host) else { return "Undo is not available here".to_string() };
    let Some(name) = player.name(&*host) else { return "Undo is not available here".to_string() };
    let mut removed = 0u32;
    for [x, y, z] in undo.positions {
        let still = level.block(&*host, [x, y, z]).map(|k| k.id(&*host)).is_some_and(|id| id == undo.block);
        if still && host.commands().run_command(&format!("execute in {} run setblock {x} {y} {z} minecraft:air", undo.dimension)) {
            removed += 1;
        }
    }
    if removed > 0 && !matches!(player.game_mode(&*host), Some(GameMode::Creative)) {
        host.commands().run_command(&format!("give {name} {} {removed}", undo.block));
    }
    format!("Removed {removed} blocks")
}
