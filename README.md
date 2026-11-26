# Effortless Building (unofficial Horizon port)

An **unofficial** port of [Effortless Building](https://github.com/Requios/effortless-building-multi)
(by Requios) to [Horizon](https://playhorizon.dev) 26.3, as a native Rust mod. It is not made,
endorsed or supported by the original author. Licence: **LGPL-3.0-only**, as the original.

**Status:** version 0.1.0 compiles against Horizon's SDK and its geometry is unit-tested, but it has not been tried in a running game yet. Expect rough edges.

This is a first slice, not the whole mod. What it does:

- **Build modes** with two clicks: `line`, `wall`, `floor`, `cube` (filled or hollow).
- Right-click two blocks with a block in hand: the first sets point **A**, the second builds from A to B.
- **Survival** pays for the blocks from your inventory (you can't build more than you carry); creative is free.
- **Undo** the last build with `/eb undo`. **Sneak** cancels a pending point and lets the click act as usual.
- At most 8192 blocks per build.

| Command | What it does |
| --- | --- |
| `/eb` | Shows the mode and the commands |
| `/eb mode <line\|wall\|floor\|cube\|off>` | Picks the build mode (`off` = normal placing) |
| `/eb hollow` / `/eb fill` | Hollow or filled cubes |
| `/eb undo` | Takes the last build back (items returned in survival) |
| `/eb cancel` | Clears point A |

Blocks go in with `setblock … keep`, so the held item's id is the block's id (items whose id differs
from their block's can't be built) and occupied spots are skipped. Placed blocks have the default
state: no stair or slab orientation yet.

**Not there yet:** mirror and array, circles and spheres, build preview, replace/break modes,
the in-game menu and key bindings, other mods' blocks that need a state.

## Install

Horizon runs native mods built by its launcher:

1. Put this folder next to your other native mods as `effortless_building.hmod` (a zip of this
   folder's files: `Cargo.toml`, `Cargo.lock`, `horizon-mod.toml`, `LICENSE`, `NOTICE`, `src/`)
   in your instance's `horizon-native-mods/`, and turn it on in the launcher.
2. Build all of the instance's native mods: `horizon-launcher native-build --instance <name> --trust-native-code`
   (give no folder, so the build keeps every mod of the instance).

Native mods are not sandboxed: they run with your rights. Read the code first.

## Development

The geometry in `src/shapes.rs` needs no SDK: `rustc --edition 2024 --test src/shapes.rs -o /tmp/t && /tmp/t`.

---

## По-русски

**Неофициальный** порт [Effortless Building](https://github.com/Requios/effortless-building-multi)
(автор Requios) на Horizon 26.3. Автор оригинала к нему не причастен. Лицензия — LGPL-3.0-only, как у оригинала.

**Статус:** версия 0.1.0 компилируется с SDK Horizon, геометрия покрыта тестами, но в запущенной игре ещё не проверялась.

Это первая часть, а не весь мод: режимы строительства двумя кликами (`line` — линия, `wall` — стена,
`floor` — пол, `cube` — куб, залитый или полый), оплата блоков из инвентаря в выживании, отмена
`/eb undo`. Команды: `/eb mode <line|wall|floor|cube|off>`, `/eb hollow`, `/eb fill`, `/eb undo`,
`/eb cancel`. Первый клик правой кнопкой блоком в руке ставит точку A, второй строит фигуру до B;
шифт отменяет точку. Пока нет: зеркала, массива, окружностей, предпросмотра, меню и клавиш.
