# Club VYB (Free Roam)

Opens Club VYB from the *Headliners* mission in free roam in GTA VI, with a crowd, a lightshow and DJ Stevie J's sets.

![The full dance floor of Club VYB in red light, pillars and stairs lit](docs/club-red.jpg)

- **Lights:** LED screens, stairs, pillars, ceiling, lamps and fog change colour together, as in the mission
- **Crowd:** guests on the mission's own spots, the DJ at his desk, working bar staff
- **Music:** about 40 minutes of DJ Stevie J, heard from the DJ booth (extracted from your own game files)
- **Map:** the club's icon with the game's own name and description
- **Rules:** no running, jumping or weapons inside

## Requirements

Developed and tested only with these versions, on one Linux computer:

| | |
|---|---|
| Game | 1.0.2.1 |
| [PengVIn](https://iris.radicle.network/z2K8fticzSEZb5PF9YDFk2GHY3V3b) | mod ABI 2.5 |
| VISE | 1.2.2-pengvin.2, turned on in PengVIn |
| For the music | [vicerpf](https://github.com/0x000NULL/vicerpf) 0.3.3 and ffmpeg with libopus |

The plugin uses fixed addresses of game version 1.0.2.1. With any other version it stays off, so the club stays dark; other versions are not supported.

## Install

1. Get the ZIP from Releases, or build it with `tools/build.sh` (needs Rust; the result is in `dist/`).
2. Close the game. Copy the contents of the ZIP's `mods` folder, including the hidden `.pengvin`, into PengVIn's mods folder (by default `~/.local/share/PengVIn/mods`).
3. Extract the music (in the ZIP the script lies next to this file):

   ```bash
   VICERPF=/path/to/vicerpf ./extract-music.sh "/path/to/your/game"
   ```

4. Start the game. The club is marked on the map.

Without step 3 everything works except the music. **No game files are included**; please do not share the extracted ones.

## Settings

VISE menu → **Club VYB (Free Roam)**: crowd size, light presets, brightness, music volume, next DJ set, and more.

**Before you play the *Headliners* mission, turn off "Headliners Party Guests".**

## Documentation

- [Player's guide](docs/guide.md): every menu item, the *Headliners* mission, troubleshooting
- [The club](docs/club.md): rooms, doors, lights, screens, crowd and music in the game files
- [How it works](docs/how-it-works.md): the scripts, the plugin and how they talk to each other
- [Development](docs/development.md): building, testing, known traps, new game versions

## Known limits

- A full club is heavy: about 43 FPS on the test computer.
- There is a gap of about 0.1 s between the one-minute parts of a set.

## Uninstall

Delete `club-vyb-screens` from the mods folder, and `club_vyb_freeroam.luau`, `club_vyb_rules.luau` and `club_vyb_audio` from `.pengvin/data/vise/user-scripts`.

## License

GPL-3.0-or-later, see [LICENSE](LICENSE). `plugin/src/abi.rs` mirrors the mod interface of PengVIn (GPL-3.0-or-later).

Unofficial fan project, not affiliated with Rockstar Games or Take-Two Interactive.
