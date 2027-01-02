# Club VYB (Free Roam)

Brings Club VYB from the *Headliners* mission to life in free roam in GTA VI: the mission's party lights, the DJ and his sets, and a full crowd.

![Club VYB from the balcony during the party: lit pillars, red light over the dance floor](docs/party.jpg)

- **Show:** the light show of the mission's party, played by the game itself: pillars, ceiling, moving lamps, screens and stairs
- **Music:** the DJ's sets with controller haptics, another set on each visit, already under way at a random point
- **Crowd:** guests on the mission's own spots, the DJ at his desk, working bar staff
- **Room:** open doors, party furniture, video on the screens, two smoke machines
- **Map:** the club's icon with the game's own name and description
- **Rules:** no running, jumping or weapons inside

Since version 2.0.0 this is one native PengVIn mod. It needs no scripts, no VISE and no extracted music.

## Requirements

- Game version **1.0.2.1**. With any other version the mod stays off.
- [PengVIn](https://iris.radicle.network/z2K8fticzSEZb5PF9YDFk2GHY3V3b) on Linux, with mod ABI 1.2 or newer. Tested with build `1188c08fb99c`, on one computer.

## Install

1. Close the game.
2. **Coming from version 1.0.0?** First delete `club_vyb_freeroam.luau`, `club_vyb_rules.luau` and the folder `club_vyb_audio` from `.pengvin/data/vise/user-scripts` in PengVIn's mods folder, and the same names from `.pengvin/data/vise/scripts` if they are there. The old scripts and the new mod must not run together.
3. Get the ZIP from [Releases](https://github.com/olafix52/club-vyb-free-roam/releases) and copy its folder `club-vyb-screens` into PengVIn's mods folder (by default `~/.local/share/PengVIn/mods`).
4. Turn on **Club VYB (Free Roam)** on the **Mods** page of PengVIn, and start the game. The club is marked on the map.

To build it yourself, see [Development](docs/development.md).

## Settings

In the pause menu, under **Settings > PengVIn > Mods**, the mod has a switch for each part (doors, furniture, show, screens, smoke, crowd) and teleports. See the [player's guide](docs/guide.md#settings).

**Turn the mod off before you play the *Headliners* mission.** It has not been tested in the mission.

## Documentation

- [Player's guide](docs/guide.md): what happens in the club, settings, troubleshooting
- [The club](docs/club.md): rooms, doors, lights, screens and crowd in the game files
- [How it works](docs/how-it-works.md): what the mod does and how
- [Development](docs/development.md): building, testing, known traps, new game versions

## Known limits

- A full club is heavy: about 44 FPS on the test computer.
- The smoke itself is always pink. The lights of the show colour it, but it does not change with them.
- The performance at the start of the mission's party is left out on purpose; only the party with the DJ plays.

## Uninstall

Delete the folder `club-vyb-screens` from the mods folder. No game file is changed.

## License

GPL-3.0-or-later, see [LICENSE](LICENSE). How the DJ is created was learnt from [VISE](https://github.com/letilav0/VISE) by letilav0 (MIT), and `pengvin-mod/` is PengVIn's mod interface (MIT); see [THIRD-PARTY.md](THIRD-PARTY.md).

No game files are included. Unofficial fan project, not affiliated with Rockstar Games or Take-Two Interactive.
