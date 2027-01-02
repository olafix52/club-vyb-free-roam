# Development

- [Building](#building)
- [Trying out changes](#trying-out-changes)
- [Logs](#logs)
- [Test list](#test-list)
- [Traps](#traps)
- [A new game version](#a-new-game-version)
- [Ideas](#ideas)

Read [How it works](how-it-works.md) first.

## Building

You need [Rust](https://rustup.rs); `rust-toolchain.toml` names the version, and rustup fetches it by itself. `tools/build.sh` also needs Python 3 for packing.

```bash
cargo build --release --locked   # the library alone: target/release/libclub_vyb_screens.so
tools/build.sh                   # the ZIP for a release, in dist/
```

`tools/build.sh` also keeps your local paths out of the library. There are no dependencies to download: `pengvin-mod/` is a copy of PengVIn's mod interface from PengVIn 0.3.3. The mod asks for mod ABI 1.2.

Before you commit:

```bash
cargo fmt --check
cargo clippy --release --locked -- -D warnings
cargo test --release --locked
```

When you release a version, change the number in `Cargo.toml` and `mod.toml`, and run `cargo build` once so that `Cargo.lock` follows. Use a new tag for every build. `mod.toml` stays at `enabled = false`, as players turn mods on themselves.

## Trying out changes

Close the game, copy `libclub_vyb_screens.so` and `mod.toml` into `club-vyb-screens` in PengVIn's mods folder, and start the game. Keep a copy of the last version that worked.

Judge lights and screens only after a full restart. A running game keeps pinned objects and hides mistakes.

## Logs

`.pengvin/logs/club-vyb-screens.log` in the mods folder. A good visit looks like this (shortened):

```
club-vyb-screens v2.1.0: installed 4/4 hooks | BlipPlace=OK UpdateMovie=OK NewMeshLight=OK DrawMeshLight=OK
[VYB-MAP] club icon 173057
[VYB-ROOM] screens pinned 14/14 (try 1)
[VYB-ROOM] ready for the show
[VYB-SHOW] Off -> Loading after 168016 ms
[VYB-SCREEN] pin=422 ... bound                     (14 such lines)
[VYB-DJ] at his desk (made by the plugin)
[VYB-CROWD] map states of the party on: 8/8
[VYB-CROWD] 76 of 334 points ready: 76 own, 0 of others; 0 own to go
[VYB-SHOW] DJ set: Main Club Set
[VYB-SHOW] Loading -> Party after 12162 ms
[VYB-SHOW] the set goes on from 7:42 of 20:04
[VYB-SHOW] 30 s after its start the set is at 8:10 (from 7:42)
```

Fewer guests in the foyer on the second look (`0 of 15 places taken`) are normal: the game empties the zone you cannot see.

## Test list

Before a release, on a **fresh start of the game**:

1. The log says `4/4 hooks`.
2. The icon is on the map, with its card.
3. Walk in through the front door, and in another run use the teleport: 14/14 screens both times.
4. Screens, stairs, pillars and ceiling follow the show. Take several screenshots: in a single one the lights may be in their dark moment.
5. There is one DJ, he moves, and the hall and the upper level are full.
6. Running, jumping and weapons are blocked inside and work again outside.
7. Go at least 100 m away, wait for `own points deleted, 0 in use, 0 still to go` in the log, come back: everything starts again, with the other set, from another point of it, and one DJ.
8. Turn the guests off and on in the settings, and *Headliners guests* too, once quickly and once slowly. The log must never count more than 334 own points.

Restart and repeat. Some mistakes show only on some starts.

## Traps

Each of these cost us a crash or a long search.

**Crashes**

- Do not delete guests that the game created (`DELETE_PED`): the game stops with an internal error.
- Do not go through all entries of object pool 2 and read their coordinates.
- `TASK::_DELETE_SCENARIO_POINT` and `PED::DELETE_PED` take a pointer to the handle, not the handle.

**Show**

- Hold the object of every anim scene, or the scene ends after two seconds.
- While the show runs, leave the emitters of screens and stairs alone. Between a colour change and the game's own recolouring they read white for a moment; that is not a mistake.
- Other mods hook the function that creates scenes, so its first bytes can be a jump. Compare the bytes after them.
- Calls into the show and the doors' records need the game's script lock. Make them inside a game function, not from the mod's tick.

**Screens**

- Pin first, guests second. After the mission's map states are on, a fixture can no longer be pinned.
- Do not call game functions inside the `BlipPlace` hook. One harmless-looking lookup there kept the pillars from being pinned in 4 of 4 fresh starts; without it all was well in 4 of 4. The reason is unknown. The mod reads the table itself.
- The game has 40 render target slots. Use a slot again instead of taking a new one each time.

**People and animations**

- If a clip does not exist but its dictionary does, the person stands in a T-pose.
- Headings are in radians in this version.
- Without `INSTANTLY_FILL_PED_POPULATION` after the refresh, the hall fills up only slowly or not at all.
- Delete only scenario points that the mod has made, and never forget one that still exists.
- About 386 scenario points can exist at the same time. Further ones are silently not created.

**Lights**

- `_SET_LIGHTS_GROUP_STATE` takes the ID of a state, not the hash of its name.
- *Managed lights* (`_ACTIVATE_SCRIPT_LIGHTS`) pause the whole game.

## A new game version

After an update the mod stays off, on purpose. **Do not just change the version check.** Hooks and some of the called functions are protected by a comparison of their first bytes, but not the others, nor the offsets: with wrong addresses the game can crash or misbehave.

What has to be found again or checked:

1. `src/lib.rs`: `GAME_BUILD`, the hooked functions with their first bytes, and `PLACES`.
2. `src/screens.rs`: all functions at the top, and the offsets of emitters and attributes.
3. `src/show.rs`: the functions (`Code`), `HOLD_TABLES` and `CREATE`.
4. `src/dj.rs`: `PIN`, `UNPIN`, the thread's data (`TLS_INDEX`, `BLOCK_...`) and the layout of the program's task list.
5. `src/doors.rs`: `FIND` and the door record.

Everything else uses names and hashes, so more of it should survive an update. Check anyway: coordinates, map states, entity sets and scenes.

## Ideas

- Let the smoke's own colour, now always pink, follow the show.
- Try the mod in the *Headliners* mission.

Contributions are welcome under the license of the project, GPL-3.0-or-later. Please do not add game files, music or keys.
