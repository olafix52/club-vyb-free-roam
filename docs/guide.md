# Player's guide

For requirements and installation see the [README](../README.md).

- [A visit to the club](#a-visit-to-the-club)
- [The menu](#the-menu)
- [The *Headliners* mission](#the-headliners-mission)
- [Troubleshooting](#troubleshooting)
- [Reporting a bug](#reporting-a-bug)

## A visit to the club

Club VYB is in the Doigt d'Or hotel. Find its icon on the map: the card next to it shows the game's own name and description in the language of your game.

Everything starts by itself when you come close, and stops when you leave:

| What | Starts at about | Stops at about |
|---|---|---|
| Doors unlock, party furniture appears | 95 m | stays |
| Screens | 75 m | 90 m |
| Music | 70 m | 85 m |
| Lights and fog | 65 m | 75 m |
| Crowd | 60 m | 95 m |

Distances are measured from the middle of the club. The music gets quieter with the distance to the DJ booth and is silent 65 m from it, so you hear it only inside, although it already plays when you arrive.

The first time you walk in, give the crowd 10 to 15 seconds: the game fills the hall in steps. The foyer and the main hall are filled separately, so guests may still be arriving when you go from one to the other.

Inside you cannot run, jump or draw a weapon, and a weapon in your hand is put away. This ends as soon as you step out.

Pillars, screens and stairs go dark for a moment in the rhythm of the show. That is intended.

## The menu

Open the VISE menu (**Insert**, or **RB + D-pad left**, unless you changed it) and choose **Club VYB (Free Roam)**. Changes work at once. They are not saved: after a restart of the game everything is back to the defaults below.

### Switches

All are on by default.

| Item | What it does |
|---|---|
| Unlock VYB Doors | Unlocks the club's doors and lets them swing open as you approach |
| Party Props & DJ Booth | DJ booth, bar and VIP furniture; removes the ladder, wet-floor signs and rope barrier |
| Club Optimization (Mission Mode) | Less traffic and fewer passers-by outside while you are in the club, for a better frame rate |
| Club Staff & Crowd | The DJ, staff and guests |
| Club Music (DJ Stevie J) | The DJ sets. Needs the music files, see the README |
| Club Lightshow | All lights the mod controls |
| B&W in Mission Colours | Colours the black-and-white visuals like the mission does. Off: they stay white |
| Headliners Party Guests | Adds the mission's own guests in their outfits. Works only with the *Native Club Crowd*. **Turn off before you play *Headliners*** |
| Club Timecycle (SB01_CLB_1_MAIN) | The hall's own exposure and colour grade |
| Stage Smoke Machines | Fog |
| DJ Stage Screen Visuals | Videos on the screens and stairs |

### Choices

Each press moves to the next option. **Bold** is the default.

| Item | Options |
|---|---|
| Cycle Crowd Density | **Native Club Crowd**, Headliners Packed (132), Headliners Full (125), Headliners (52), Mission Crowd (120), Packed (60), Medium (34) |
| Cycle Lightshow Preset | **Headliners Dark**, Real Dimez Red, Vice Neon, Miami Sunset, Cyber Rave, Deep Lounge |
| Cycle Light Brightness | Built-in Only (0.0x), **Mission Dark (0.30x)**, Balanced (0.60x), Bright (1.00x) |
| EO Fixture Show Mode | Pattern on pillars and ceiling: Real Dimez (Mission), **Club VYB B&W (135L)**, Real Dimez Static |
| Switch Stage Visuals | Video: Real Dimez, **Club VYB B&W**, Club Main (DN03B), Club DJ (DN03B) |
| Cycle Music Volume | 0.20, **0.40**, 0.65, 0.95, 1.30 |
| Next DJ Track | Jumps to the next set: **Set 03** (5 min), Warmup P3 (2 min), Party Mix (13 min), Main Club Set (20 min) |

Good to know:

- *Native Club Crowd* is the fullest and the only one in which the game itself moves the guests. The numbered crowds are placed by the script, at fixed spots. They are lighter, so try them if the club is too slow for you.
- The menu label still says "359 points" for the native crowd; the list now has 334.
- With *Headliners Dark*, the modes *Real Dimez (Mission)* and *Real Dimez Static* look the same: the second Real Dimez pattern would flood the crowd with light, so it is left out.
- With the other five presets, the B&W screens, stairs, pillars and ceiling keep the colours of the mission; only the lights and fog around them follow the preset. The LED strips on the booth and pillars are off.
- The colours change only with the B&W visuals. The Real Dimez visuals have colours of their own.
- *Headliners Dark* is modelled on the mission. The other five presets are the mod's own.

### Actions

| Item | What it does |
|---|---|
| Teleport: VYB Entrance / Dancefloor / Upper Bar | Takes you there |
| Force Open Entrance Doors | Try it if a door stays shut |
| Re-pin & Refresh Show | Try it if some lights or screens stay dark |
| Log VYB Status | Writes the state of everything into the VISE log, for a bug report |

## The *Headliners* mission

This version has not been tested in the mission.

- **Before the mission, turn off "Headliners Party Guests"**, away from the club. The mod asks for the party with a higher priority than the mission does, so the two could get in each other's way.
- The rules (no running, jumping, weapons) switch themselves off while the mission is loaded. The rest of the mod does not notice the mission.
- The safest way is to play it without the mod: close the game and move `club_vyb_freeroam.luau` and `club_vyb_rules.luau` out of `user-scripts`, and the folder `club-vyb-screens` out of the mods folder, until you have finished.

## Troubleshooting

| Problem | What to do |
|---|---|
| The club is dark, screens are black, but people and music are there | The plugin is off. Look into `.pengvin/logs/club-vyb-screens.log` in the mods folder: it must say `installed 35/35 hooks`. If it says `this is not game version 1.0.2.1`, your game version is not supported |
| No "Club VYB (Free Roam)" in the VISE menu | Check that VISE is turned on in PengVIn and that both `.luau` files are in `.pengvin/data/vise/user-scripts`. The folder `.pengvin` is hidden: file managers may have skipped it when you copied the ZIP |
| No music | Run `extract-music.sh` (README, step 3). The VISE log then no longer says `No club music` |
| `Set ... not found: a different game version?` from `extract-music.sh` | The script reads the files of 1.0.2.1 only |
| Pillars stay dark for longer than a few seconds | Go at least 100 m away from the club, wait a few seconds and come back. Stepping out of the door is not enough. If that does not help, restart the game |
| The club is half empty | Wait 15 seconds inside. Then check that *Club Staff & Crowd* and *Headliners Party Guests* are on and that the crowd is *Native Club Crowd* |
| Low frame rate | Choose a smaller crowd, for example *Headliners (52)*, or turn off *Headliners Party Guests* |
| The bar offers only a greeting | Come back after a moment. Seen once during testing; the cause is not known |
| No club icon on the map | It appears a few seconds after loading. After loading another save it can take about 10 seconds |

## Reporting a bug

Open an [issue](https://github.com/olafix52/club-vyb-free-roam/issues) with:

1. the versions of the game, PengVIn, VISE and the mod,
2. what you did and what you saw, with a screenshot if it is something visible,
3. the lines with `[ClubVYB]` and `[VYBRules]` from `.pengvin/logs/vise.log`, after using **Log VYB Status** in the club,
4. the file `.pengvin/logs/club-vyb-screens.log`.

Look through the logs before you post them: file paths can contain your user name. Please do not attach game files or the extracted music.
