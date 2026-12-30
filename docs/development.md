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

You need Rust 1.88 or newer and Python 3 for packing.

```bash
tools/build.sh
```

This makes `dist/club-vyb-free-roam.zip`, laid out like PengVIn's mods folder, and removes your local paths from the binary. The plugin has no dependencies. `plugin/src/abi.rs` is a copy of the part of PengVIn's mod interface (ABI 2.5) that it needs.

When you release a version, change the number in `plugin/Cargo.toml` and `plugin/mod.toml`, and in the header and the last line of the script. Then run `cargo build` once so that `Cargo.lock` follows.

## Trying out changes

| Changed | How to load it |
|---|---|
| Rules script | Save it in `user-scripts`; VISE reloads it at once |
| Main script | The same, but **only while you are outside the club**, or with the game closed |
| Plugin | Restart the game |

Whoever works on lights or pillars should judge the result only after a full restart. A running game keeps pinned objects and hides mistakes.

Two limits of the main script: it is about 257 KB, and VISE accepts at most 262144 bytes when it is sent for checking. It is also close to Luau's limit of 200 local variables at the top level, so put new things into an existing table such as `Led` or `Native`.

## Logs

All in `.pengvin/logs` in the mods folder:

| File | Contents |
|---|---|
| `vise.log` | Both scripts, `[ClubVYB]` and `[VYBRules]` |
| `club-vyb-screens.log` | Start of the plugin, list of hooks |

A good visit looks like this (shortened):

```
[VYBRules] map card on
[VYBRules] rules on
[ClubVYB] Playing 'Set 03 (1/5)' (...)
[ClubVYB] Fixtures settled after 0.5 s: 6/6 pillars
[ClubVYB] Mission guests on: 8 of 8 map states
[ClubVYB] Native crowd: 76 of 334 scenario points ready
[ClubVYB] Native crowd (hall): 57 of 61 points occupied (refresh 1)
```

For everything the hooks see, start the game with the environment variable `CLUB_VYB_CAPTURE_LOG` set to a file name. The file grows quickly.

## Test list

Before a release, on a **fresh start of the game**:

1. The plugin log says `35/35 hooks`.
2. The icon is on the map, with its card.
3. Walk in through the front door, and in another run use the teleport: 6/6 pillars both times.
4. Screens, stairs, pillars, ceiling, booth and fog change colour together. Take several screenshots: in a single one the lights may be in their dark moment.
5. The DJ moves, and the hall and the upper level are full.
6. Running, jumping and weapons are blocked inside and work again outside.
7. Go at least 100 m away, wait for `Native crowd gone` in the log, come back: everything starts again, with 6/6 pillars.
8. No `ERROR` in `vise.log` from the two scripts.

Restart and repeat. Some mistakes show only on some starts.

## Traps

Each of these cost us a crash or a long search.

**Crashes**

- Do not delete guests that the game created (`DELETE_PED`): the game stops with an internal error.
- Do not go through all entries of object pool 2 and read their coordinates.
- `TASK::_DELETE_SCENARIO_POINT` takes a pointer to the handle, not the handle. After such a mistake VISE blocks the function until the next start.

**Pillars**

- Do not call game functions inside the `BlipPlace` hook. One harmless-looking lookup there kept the pillars from being pinned in 4 of 4 fresh starts; without it all was well in 4 of 4. The reason is unknown. The plugin now reads the table itself.
- Pin first, colour second, crowd third.
- Never unpin a pillar.

**Animations**

- If a clip does not exist but its dictionary does, the person stands in a T-pose, while `vise.anim.is_playing` still says `true`.
- `GET_ENTITY_HEADING` returns radians in this version.

**Lights**

- `_SET_LIGHTS_GROUP_STATE` takes the ID of a state, not the hash of its name.
- The big screens cast light. Above a few percent of brightness they turn the hall white.
- *Managed lights* (`_ACTIVATE_SCRIPT_LIGHTS`) pause the whole game.

**Crowd**

- Without `INSTANTLY_FILL_PED_POPULATION` after the refresh, the hall fills up only slowly or not at all. With a population density of zero it never does.
- About 386 scenario points can exist at the same time. Further ones are silently not created.

## A new game version

After an update the plugin stays off, on purpose. **Do not just change the version check.** The hooks are protected by a comparison of their first bytes, but the game functions the plugin calls and the offsets it reads are not: with wrong addresses the game can crash or misbehave.

What has to be found again or checked, all in `plugin/src/lib.rs`:

1. `GAME_BUILD`: image size and time stamp of the new version.
2. The `RVA_...` addresses of hooked functions, each with its first bytes in `PRO_...`.
3. The `RVA_...` addresses without `PRO_...`: called functions and tables.
4. The offsets in structures: `EM_...`, `ATTR_...`, `EMITTER_STRIDE`, `LIGHTS_LOADOUT`, `PLACE_...`.

The scripts use names and hashes instead of addresses, so more of them should survive an update. Check anyway: coordinates, loadout hashes, map states and entity sets. `extract-music.sh` finds the sets by their stream numbers and stops with a message if they have changed.

## Ideas

- Save the menu settings.
- Notice the *Headliners* mission in the main script and switch everything off, as the rules script does.
- A show that follows the music.
- The mission's moving lamps. In free roam they are dark and share their settings with others, so they cannot be lit one by one.

Contributions are welcome under the license of the project, GPL-3.0-or-later. Please do not add game files, extracted music or keys.
