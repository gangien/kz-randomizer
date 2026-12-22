# Public beta plan

One plan for each open item in the README's Public Beta list. Items 1 to 5, 7 and 12 are done. Items 6, 10 and 11 are built, but nobody has played them yet. Items 8 and 9 are skipped for now, and item 13 hasn't been started. The in-map CS2 timer has moved to V2, and its plan is [near the end](#v2-cs2-timer).

Files are named without their folder, because no two have the same name. [Item 4](#4-separate-crates) says which crate each one is in. Line numbers are from 22 December 2026 and will drift.

| # | README item | Size | Needs first |
|---|---|---|---|
| [1](#1-generate-map-il) | Well defined steps: Generate Map IL | Done | |
| [2](#2-build-target) | Well defined steps: Build Target | Done | 1 |
| [3](#3-temporary-directory-with-cleanup) | Use Temporary Directory with cleanup | Done | 2 |
| [4](#4-separate-crates) | Code Cleanup: separate crates? | Done | 1–3 |
| [5](#5-generators-select-game-type) | Map Generation: Generators select game type | Done | 1 |
| [6](#6-some-sort-of-strafing-required) | Map Generation: Some sort of strafing required | Built, not played | 5 |
| [7](#7-levels-with-a-tp-trigger) | Map Generation: Levels with a tp trigger | Done | 5 |
| [8](#8-column) | Map Generation: Column | Skipped | 7 |
| [9](#9-maze) | Map Generation: Maze | Skipped | 5 |
| [10](#10-ladder-practice-room) | Practice Rooms: Ladder | Built, not played | |
| [11](#11-cs2-kz) | CS2 KZ | Built, not played | |
| [12](#12-version-in-the-program) | Version is included in bin somehow | Done | |
| [13](#13-code-inspection) | Code Cleanup: Code Inspection? | S | the rest |

S is one small change, M is a few commits.

## Order

1. Commit the UI work that's in the working tree now, so everything below starts clean.
2. Items 1, 2 and 3. They change how every build runs, and they make the later items easier to test.
3. Item 4, before any new generator is started, because it moves most of the files.
4. Item 5, then 6 and 7. Items 8 and 9 would come next, but they're skipped for now.
5. Items 10 and 11 fit anywhere after item 2.
6. Item 12 any time before the release. It made the version bump below a one-line change.
7. Item 13 last. The other items delete or move much of what it would clean.

Items 6 and 7 changed which map a seed gives, and item 11 did the same for CS2 KZ. A change like that needs a new version, or an old settings string silently builds a different map, even with "Match build version" on. Item 12 took the version from 0.0.0 to 0.1.0, which covers all three. If items 8 and 9 come back, raise it again in `Cargo.toml`.

## Open decisions

Each has a default, so none of them blocks a start.

1. **What is a Column?** Only matters if item 8 comes back. *Default: a room where you climb round one big pillar.* If you meant hopping across the tops of pillars, the unused `basic_generator.rs` already builds that, and the job is to finish it instead.
2. **Where does a fall in a level take you?** *Built with the default: back to the start of that level, not of the room.*

**Decided**
- The in-map CS2 timer is V2. In the beta, CS2 KZ's zones (item 11) are the only CS2 timer.
- The version goes in the program (item 12), not in the map file.
- The code is split into crates (item 4).

---

## 1. Generate Map IL

**Done** on 22 December 2026.

- `generate` in `pipeline.rs` turns settings and a seed into a checked `MapIL`, without any config, files or compilers. `build_map` calls it.
- When generation fails, the UI and the CLI say why (`BuildError::Generate`) instead of "the build stopped unexpectedly".
- `map_check.rs` checks every map before it's written: teleporters lead somewhere, their names are unique, rooms don't overlap, and everything is inside its room and the world.
- `a_seed_keeps_giving_the_same_map` in `pipeline.rs` compares one map per game with a saved number. When a change is meant to alter maps, as in items 6, 7 and 11, raise the version in `Cargo.toml` and save the new number the test prints.

The change itself altered no maps: 900 from before and after it, across all three games, were identical.

## 2. Build Target

**Done** on 22 December 2026.

- Every build takes the same steps: check, generate, write, compile, install. `build_for` in `pipeline.rs` runs them.
- `compile.rs` has a `Target` trait with one implementation per engine, `GoldSrc` and `Source2`. CSS in V2 becomes a third.
- A game only needs its own paths: `CS2_DIR` for CS2, the other three for CS 1.6.
- The check comes first, so a missing tool or folder is reported before anything is generated or written.
- `build_map` returns the installed file. The UI and the CLI say where it is and what to type in the game's console.

Targets return `TargetError`, and `pipeline.rs` wraps it in `BuildError`. That keeps item 4 free of a circular dependency.

## 3. Temporary directory with cleanup

**Done** on 22 December 2026. A build leaves the finished map and nothing else.

- **CS 1.6** builds in the system's temporary folder. The WAD is part of the program now, so `MAP_DIR` is gone.
- **CS2** builds in an addon called `kz_randomizer_tmp_<random>`, because the compiler skips maps that aren't in an addon. It still exits as if it worked, so the build also checks that the `.vpk` exists. The compiler's own temporary files go in there too.
- **When a build fails**, the error ends with the last lines the tool printed, and says where the files are. They're kept for a day, and the next build after that deletes them. The same goes for builds that were cut off (`build_dir.rs`).
- **Other people's maps are safe.** `%LOCALAPPDATA%\KZRandomizer\installed_maps.txt` lists the maps we've installed, and a build refuses to replace any other (`installed_maps.rs`).

Two things differ from the plan. The WAD stays in the repo root, because `make_dev_wad.py` writes it there and the map editor's files point to it. And maps installed before this change aren't on the list, so they have to be deleted by hand before their names can be used again.

## 4. Separate crates

**Done** on 22 December 2026. `core` is now three libraries plus the pipeline that joins them.

| Crate | Folder | Has |
|---|---|---|
| `kz-map-il` | `crates/map_il` | `geometry.rs`, `map_il.rs` |
| `kz-generators` | `crates/generators` | `rng.rs`, `segment.rs`, `settings.rs`, `map_il_generator.rs`, `map_check.rs`, `jump_generators/` |
| `kz-targets` | `crates/targets` | `output/`, `compile.rs`, `build_dir.rs`, `installed_maps.rs`, `config.rs`, `progress.rs`, the timer map |
| `kz-randomizer-core` | `crates/core` | `pipeline.rs`, plus re-exports of what the CLI and UI use |

- Generators and targets both use the map IL and don't know about each other. Cargo enforces that, so a new generator can't come to depend on a compiler or a game's folders.
- The writers in `output/` are plain functions now, such as `goldsrc::write_map(w, &map_il)`. Rust doesn't allow `impl MapIL` outside the crate that defines it.

The split changed no maps: 900 from before and after it were identical.

## 5. Generators select game type

**Done** on 22 December 2026. The answer to the README's question is yes: the default is all games.

- A generator says which games it can make rooms for (`game_types()`), how big a room it needs (`room()`), and where the exit goes (what `generate_jumps` returns). Only the games have a default.
- `ALL` in `jump_generators.rs` lists the generators in use. Each room picks one at random from those that allow the game. To add one, write it and put it in that list.
- While only one fits, no random number is drawn. That's why today's maps stay the same: 900 from before and after were identical. A second generator changes the maps of every game it allows.
- New generators can share the jump maths (`jump_physics.rs`), and `generate_text_blocks` and `add_teleporter` on `JumpContext`.
- `every_exit_is_on_solid_ground` checks each generator in the list, for each of its games. All three Wander tests now use both games' rules.

The V2 line "Jump Generators have specific Game types allowed" was this item, so it's gone from the README.

## 6. Some sort of strafing required

**Built** on 22 December 2026. It's done once someone has made the jump in both games.

Every Wander room now has one jump with a wall in the way (`walled_block` in `wander_generator.rs`).
- The two blocks are level, equally wide and 144 apart. The wall between them sticks out 8 or 12 past them on one side, and runs into the side of the room on the other. So every straight line between the blocks hits it.
- It can be any jump but the first and the last two. Its height and place are planned from the start, so CS 1.6 finds a room in 1.9 tries on average and CS2 in 1.3. Over 100,000 seeds, the worst were 17 and 8 of the 1,000 allowed.
- You can't get past it over the top, along the side of the room, or by dropping to the floor: every block behind it is too high to reach from there. The 48 units beside it are always free.

A simulated player who turns between 90° and 180° a second gets round every wall tried, in both games. A slower turn fails at some of them.

This changes the maps, so the test in `pipeline.rs` has new saved numbers. Version 0.1.0 covers this change (item 12).

**Left to do:** make the jump once in CS 1.6 and once in CS2, then tick the README box. If it's too hard or too easy, change `sticks_out` in `walled_block`: every 4 units more needs a sharper turn.

## 7. Levels with a tp trigger

**Done** on 22 December 2026. About half the jump rooms now have two levels (`level_generator.rs`). The others are plain Wander rooms, as before.

- Each level is a Wander path with its own wall to strafe around. Players start on a pad 16 high, and the rest of the floor is a trigger 8 high that takes them back to it.
- The teleporter at the end of the first level is the only way up. Unlike in a plain room, not one jump can be skipped, because nobody can walk along the floor.
- `Segment::level(i)` treats a level as a room of its own, so any generator can fill one. `JumpContext::add_trigger_floor` makes the trigger and the pad, and `start()` on a generator says where players arrive.
- The longest fall is 185 units, and about 200 counting the drop onto the pad. CS 1.6 resets your speed when it teleports you. CS2 probably keeps it, as other Source games do, but CS:GO's fall damage only starts at about 214. Nobody has checked this in CS2.
- A map with levels in all 24 rooms and every flag on uses 55 of the 64 lightmap blocks in CS 1.6.

To send falls on the second level back to the start of the room (decision 2), use `level_start_name(…, 0)` for its trigger floor.

## 8. Column

**Skipped** for now, on 22 December 2026. Nothing was built. The plan is kept in case it comes back.

**Assumed meaning:** one big pillar, and you climb round it (decision 1).

**Layout:** a 1x1 room, two segments high.
- The pillar is 160 square, from floor to ceiling.
- The blocks follow a square ring 160 from the centre: one on each corner, and one between that moves up to 48 along its side. They're 64 to 96 wide.
- Each block is exactly the safe rise above the last: 32 in CS 1.6, 40 in CS2. Two rises (64 and 80) are more than a duck jump (63 and 66), so no block can be skipped.

Tried for 300 seeds in both games: 300 different layouts, about 26 blocks in CS 1.6 and 20 in CS2, and at least 192 units of headroom where a jump needs 117 (248 and 129 in CS2). Placing blocks at random distances round the ring did *not* work. They either cut the corners and lost the headroom, or couldn't get past them.

**Steps**
1. Write `column_generator.rs`, with a `room()` of 1x1x2.
2. Take `Ring` from `basic_generator.rs:266`. It already turns a distance along the ring into a position.
3. Draw the direction, block sizes and shifts from `ctx.rng`. Keep gaps between 48 and the safe limit. The player stands on the starting corner, so the first block is the one after it.
4. Add the pillar as a `BlockType::Structure` block.
5. Take falls back to the start with `JumpContext::add_trigger_floor`, and return `start_on_pad` from `start()`. In CS 1.6 a fall from near the top would kill, but the teleport resets your speed.
6. Add it to `ALL` in `jump_generators.rs`.

**Check first:** in CS2 you probably keep your falling speed, so a fall of more than about 214 units would still hurt on arrival. If it does, CS2 needs something else, such as a trigger every 200 units on the way down.

**Done when** the Wander tests pass on Column too, plus one for headroom.

## 9. Maze

**Skipped** for now, on 22 December 2026. Nothing was built. The plan is kept in case it comes back.

**Today:** `maze_generator.rs` is empty.

**Layout:** a 2x2 room of 6 x 6 cells, 128 wide with 32 between them. It takes the same space as a normal 1x4 room, which would only be 3 cells across. The walls reach the ceiling, so nobody can climb over.

**Steps**
1. Carve the maze with a depth-first walk that uses `ctx.rng`. That leaves exactly one route between any two cells.
2. Start in the cell at `player_start`, and put the exit in the cell that's the longest walk away. Over 300 seeds that walk was 28 of the 36 cells on average, and never under 20.
3. Put a low wall across the route every few cells, as high as the game's safe rise (32 or 40), so there's something to jump.
4. Join straight runs of wall into one block (25 at most in the test), and add them to `blocks` rather than `jump_blocks`. That uses slightly less of the lightmap limit.

The limit to watch is lightmap space (`AllocBlock` in the RAD log). A test map with 24 mazes compiled at 46 of 64. The heaviest map today, with levels in every room, uses 55, and about 7 of those are the practice rooms and the timer, so a full map of mazes with everything on should still fit.

**Done when**, for 300 seeds, every cell can be reached and there's one route to the exit, and a 25-segment map of only mazes with every flag on compiles.

## 10. Ladder practice room

**Built** on 22 December 2026, but nobody has played it yet. Tick "Ladder room" to get it. It's reached from the start room, between LJs and Strafe.

- Ten rows, each with a ladder 152 high facing a block 128 lower. The gap is written on the wall and grows from 160 to 196, 4 at a time (`generate_ladder_segment`).
- Jumping off a ladder pushes you straight out at 270 units a second with no lift. That's enough for the first six gaps. The last four, from 184, also need ducking, strafing or both. The planned gaps of 100 to 190 with a block 64 lower wouldn't have worked: even played perfectly, about 170 is the limit there in CS 1.6 and 157 in CS2.
- Missing doesn't hurt. Falls start to hurt at 156 units.
- Every ladder is its own `func_ladder` in CS 1.6, because the game works out which way it faces from the middle of the entity. In CS2 it's a mesh with the game's invisible ladder material.
- `kz_randomizer.wad` has a new `KZ_LADDER` texture, and `make_dev_wad.py` can draw it. The other textures in it are unchanged. CS2 has no ladder picture yet: the ladder is the side of a grey block that faces the gap.
- Settings strings without the new flag give the same maps as before.

**Still to check:** climb and jump the rows in both games. The CS2 ladders should be climbable: in the compiled map they have exactly the same collision settings as the ladders in de_nuke.

## 11. CS2 KZ

**Built** on 22 December 2026, but nobody has run it with the plugin yet. A CS2 KZ map now has what the CS2KZ plugin looks for:

| Entity | Name | Where | What it does |
|---|---|---|---|
| `trigger_multiple` | `timer_startzone` | first jump room, where players arrive | leaving it starts the run |
| `trigger_multiple` | `timer_endzone` | end room, where players arrive | entering it ends the run |
| `info_teleport_destination` | `timer_start` | in the start zone | where `!r` takes you |
| `info_teleport_destination` | `timer_jumpstat_area` | long jump room, if it's on | the plugin's jump stats spot |

- The start zone isn't in the start room, because the plugin doesn't start a run for someone who was teleported less than 0.05 seconds ago.
- The start zone is 96 x 96 and 4 high. At 128 wide, a block overlapped it in 32 of 4,000 test rooms.
- The end zone is 32 high rather than 4, so it stops the timer the moment you arrive. Players arrive 16 above the floor, and a fast one could leave a flat zone before landing.
- Both zones have a pad on the floor, green for the start and red for the end. The pads aren't solid.
- Entering the start zone again stops the run. In a room with levels, a fall on the first level does that, and leaving the zone starts a new one.
- CS2 KZ needs at least 2 segments, because a 1-segment map has no jump room to start in. The UI's slider starts at 2, and a settings string with fewer is refused.
- The UI only shows the Timer option for CS 1.6. CS2 KZ always gets its zones, and CS2 Vanilla has no timer until V2.
- Jumps are made for the plugin's Classic mode (`JumpRules::cs2kz()`). They can also be made in its Vanilla mode, and a test checks that.

**Still to check:** a local server with Metamod and CS2KZ. Neither is installed here. Walking off the green pad should start the timer, arriving in the end room should stop it and show a time, and `!r` should take you back to the first jump room.

**Not in the beta:** stages and split times. They need the plugin's mapping API, which is at version 2 and expected to move to 3, and a map with the wrong version is rejected.

**Good to know:** CS2 servers can only send maps to players through the Workshop, and the KZ team usually turns box rooms down for global records. These maps are for local and private servers for now.

**Done when** a run on that server starts, stops and shows a time, and `!r` returns you to the first jump room.

## 12. Version in the program

**Done** on 22 December 2026. The `version` in the top `Cargo.toml` is now the only one, and it's 0.1.0. It shows up in:
- `kz-randomizer --version` (or `-V`)
- the UI, next to the name
- the file properties of both `.exe` files
- the wall of the start room
- settings strings

To release a new version, change that one line and build.

- **Old settings strings** with "Match build version" on are refused, because they were made by 0.0.0. The message names both versions. Strings without it still work.
- **The wall** shows the version that made the map. It used to show the one in the settings string, which can be older.
- **In the UI**, changing any option of an old string moves it to the current version.
- **The file properties** come from a small `build.rs` in `crates/cli` and `crates/ui`, with the `winresource` crate. It needs `rc.exe` from the Windows SDK.
- **Betas need their own number.** A settings string only holds the numbers, so "Match build version" can't tell `0.2.0-beta.1` from `0.2.0-beta.2`. Each number has to be below 256, and the build stops if one isn't.
- `VER_BUILD`, the fourth number in a settings string, stays 0 and isn't shown anywhere.

## 13. Code inspection

**Assumed meaning:** clear the warnings from clippy and your IDE's Inspect Code, and delete what nothing uses.

**Today:** clippy gives 27 warnings (15 in the generators, 7 in the targets, 5 in the CLI) and no errors. It can fix 16 of them itself.

**Steps**
1. Run `cargo clippy --fix`, do the rest by hand, then run Inspect Code.
2. Delete what isn't used:
   - `basic_generator.rs`. Its `Ring` is only useful for Column, so keep that part if item 8 might come back.
   - `MapType`, and the `map_type` and `difficulty` that `InputSettings::new` ignores (`settings.rs:112`). Difficulty can come back with V2.
   - the second `SegmentPoint::add` (`segment.rs:97`), and the texture scales `Face::new` ignores (`goldsrc.rs:91`)
3. Make the CLI stop on an unknown argument. Today it prints a line and builds anyway (`crates/cli/src/main.rs:57`). It should also trim the settings string, as the UI does: a stray line ending goes on the start room's wall, and SDHLT then stops with "texture KZ_CHR_D not found".
4. Decide on `cargo fmt`. 212 places differ from its style. If you want it, run it once, at the very end, in its own commit.
5. Clear the old TODO block at the bottom of the README. It repeats item 3, and the random procedure and game type enum are done.
6. Before each release, run `cargo clippy --workspace -- -D warnings` to keep it at zero.

**Done when** the compiler and clippy give no warnings.

---

## Not on the list, but in the way of a public beta

1. **Nobody else can run it yet.** The UI's command box says `cargo run …` (`crates/ui/src/app.rs:262`), paths are typed into `.env` by hand, SDHLT has to be found separately, and the README has no install steps. At the least it needs a download with an `.exe`, a place in the UI to set the paths, and a short install guide.
2. **A placeholder link is on the wall of every start room:** `http://github.com/INSERTR HERE` (`map_il_generator.rs:499`).
3. **The textures aren't ready to ship.**
   - Ours are stand-ins. `dev_textures/make_dev_wad.py` says "Replace these textures before shipping".
   - The timer's (`VEGAS1`, `WOODFLOOR01_512`, the buttons and the digits) aren't in any other WAD in the CS 1.6 install here. Find out who made them and whether you may include them.
4. **There's no licence.** Without one, others have no right to use or change the code.
5. **`.gitignore` misses `out.*`, `.idea/` and `*.un~`**, so `git add .` would commit build output.

## V2: CS2 timer

Moved out of the beta. It needs item 3 first, and the check below decides how half of it is built.

**Goal:** start and stop buttons and a clock for CS2 without a plugin, like CS 1.6 has.

**Today:** ticking Timer does nothing in CS2. `MapIL` holds the clock and button positions (`map_il.rs:90-92`), but the CS2 writer ignores them, and the start button's post is left out (`map_il_generator.rs:114-122`).

**Check first**, because steps 3 and 4 depend on it. Make a tiny map with a script that prints one line, and find out:
- whether compiling the map also compiles its script
- whether the game loads the script from `game/csgo/maps/scripts`, or needs it packed into the map's `.vpk`

Valve's own demo map keeps its scripts outside the `.vpk`, so copying only the `.vpk`, as `compile.rs:173` does, would probably leave ours behind.

**Steps**
1. Add a `func_button` on a post at `timer_start` and at `timer_end`.
2. Add a named `point_worldtext` at `timer_clock`.
3. Add a `point_script` entity with a script embedded in our program. It remembers when each player pressed start, shows their name and time when they press stop, and forgets players who leave.
4. Compile the script and install it with the map. Include it in item 3's cleanup and list of installed maps.
5. Bring back the Timer option for CS2 Vanilla, which item 11 hides.

**If scripts don't work out:** `logic_timer` and `math_counter` can make one clock in whole seconds that everyone shares. The CS2 writer would first have to learn entity connections, which it leaves empty today (`source2.rs:156`).

**Done when** two players on one server each get their own time.

## What was checked, and what wasn't

**Checked** on this PC, with every experiment on a copy outside the repo:
- All 48 tests pass after item 12. After item 7, the ones for Wander also passed with 1,500 seeds for each kind of room and game instead of 300.
- After item 7, CS 1.6 maps with 2 and 25 segments compile, and so does a CS2 map with two rooms of levels.
- After item 10, 900 maps without the ladder room are the same as before it. With the room, CS 1.6 maps with 1, 3 and 25 segments compile, and so does a CS2 map with 3.
- After item 11, 720 maps for CS 1.6 and CS2 Vanilla are the same as before it. CS2 KZ maps with 2 and 3 segments compile, and the zones in the compiled files have the right names, places and settings.
- After item 3, real CS 1.6 and CS2 builds leave nothing behind, work twice with the same name, refuse `de_dust2`, and explain a failure. They went into scratch folders, not the games.
- CS 1.6 maps with 1 and 25 segments compile, and so does a map of 24 mazes.
- The strafe jump, levels and column were tried as geometry with both games' rules, 300 seeds each.
- After item 12, 960 maps for all three games are the same as before it, apart from the version on the wall. With only the version changed in a copy, `--version` and the file properties followed and every test still passed. The UI was drawn without a window, and shows it too.
- How CS 1.6 handles ladders, falls and teleporters, and how CS2KZ finds its zones, comes from reading their source code.

**Not checked**
- Nothing was played in either game.
- How far a turn clears the wall in item 6, and how far a ladder jump goes in item 10, come from simple simulations, so a person has to confirm them.
- The "Still to check" lines in items 10 and 11, what item 7 says about falling in CS2, and the "Check first" lines in the V2 timer's plan.

## Sources

- CS2KZ mapping API: https://github.com/KZGlobalTeam/cs2kz-metamod/wiki/Mapping-API
- CS2KZ plugin source: https://github.com/KZGlobalTeam/cs2kz-metamod
- CS2KZ mapping guide, for what gets rejected as a global map: https://docs.cs2kz.org/mapping/guide
- Running CS2KZ on a local server, and why maps come from the Workshop: https://docs.cs2kz.org/servers/lan
- Setup and test scripts for CS2KZ maps: https://github.com/zer0k-z/cs2kz-mapping
- CS 1.6 game code: https://github.com/rehlds/ReGameDLL_CS
- `winresource` crate: https://docs.rs/winresource
