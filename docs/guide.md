# Player's guide

For requirements and installation see the [README](../README.md).

- [A visit to the club](#a-visit-to-the-club)
- [Settings](#settings)
- [The *Headliners* mission](#the-headliners-mission)
- [Troubleshooting](#troubleshooting)
- [Reporting a bug](#reporting-a-bug)

## A visit to the club

Club VYB is in the Doigt d'Or hotel. Find its icon on the map: the card next to it shows the game's own name and description in the language of your game.

Everything starts by itself when you come close, and stops when you leave:

| What | Starts | Stops |
|---|---|---|
| Doors unlock, party furniture appears | at about 95 m | stays |
| The show loads, still dark and silent | near the building | when you are away |
| Video on screens and stairs | at 75 m | at 90 m |
| Smoke machines | at 65 m | at 75 m |
| DJ and guests | at 60 m | at 95 m |
| Lights, music and haptics | about a second after you walk in, once loaded | a few steps outside the door |

Distances are measured from the middle of the club.

The DJ has two sets, *Main Club Set* and *Party Mix*. Each visit plays the other one. The first visit after starting the game begins with the *Main Club Set*.

You come into a party that is already going: the first set of a visit goes on from a random point, with at least five minutes left. For a moment you may hear its beginning. If you stay until it ends, the next set plays from its start.

Give the crowd 10 to 15 seconds: the game fills the hall in steps. The foyer and the main hall are filled separately, so guests may still be arriving when you go from one to the other.

Inside you cannot run, jump or draw a weapon, and a weapon in your hand is put away. This ends as soon as you step out.

Pillars, screens and stairs go dark for a moment in the rhythm of the show. That is intended.

## Settings

The switches are in the pause menu: **Settings > PengVIn > Mods**. All are on by default, and PengVIn saves them.

| Switch | What it does |
|---|---|
| Unlock the doors | Keeps the club's doors unlocked. Turning it off does not lock them again at once |
| Party props and DJ booth | DJ booth, bar, VIP tables and lounge; removes the ladder, wet-floor signs and rope barrier |
| Light show | The party lights, the DJ's music and the haptics |
| Screens and stairs | The club's video on the screens and stairs |
| Smoke machines | Fog from the two machines at the DJ booth |
| Guests and DJ | The crowd, and the DJ at his desk |
| Headliners guests | Adds the mission's own guests in their outfits, the largest part of the crowd |

| Button | What it does |
|---|---|
| Go to the entrance | Teleports you to the street in front of the club |
| Go to the dance floor, Go to the upper bar | Teleports you inside. From outside there is a stop of 7 seconds at the lobby bar: without it the bar staff in the hall do not serve you |
| Swing the doors open | Unlocks all doors again and opens them. Try it if a door stays shut |

## The *Headliners* mission

This version has not been tested in the mission.

**Turn the mod off on PengVIn's Mods page before you play it**, and on again afterwards. While the mission is loaded, the mod stops its show, DJ, screens, smoke, rules and guests by itself, but nobody has yet seen how that goes in the mission.

## Troubleshooting

The log is `.pengvin/logs/club-vyb-screens.log` in PengVIn's mods folder. The folder `.pengvin` is hidden.

| Problem | What to do |
|---|---|
| Nothing happens, no icon on the map | Check that the mod is turned on on the Mods page. The log must say `installed 4/4 hooks`. If it says `this is not game version 1.0.2.1`, your game version is not supported |
| Two DJs, double music or wrong colours after an update | The scripts of version 1.0.0 are still there. Delete them as described in the [README](../README.md#install) |
| No show and no music | Check the switch *Light show*. Go at least 100 m away, wait a few seconds and come back |
| No DJ | Look for `[VYB-DJ] no DJ this time` in the log. The mod then tries again only after a restart of the game |
| The club is half empty | Wait 15 seconds inside. Then check that *Guests and DJ* and *Headliners guests* are on |
| Low frame rate | Turn off *Headliners guests*; they are the largest part of the crowd |
| The bar offers only a greeting | Go to the bar in the lobby first, then back to the hall |
| No club icon on the map | It appears a few seconds after loading. After loading another save it can take about 10 seconds |

## Reporting a bug

Open an [issue](https://github.com/olafix52/club-vyb-free-roam/issues) with:

1. the versions of the game, PengVIn and the mod, and the other mods you use,
2. what you did and what you saw, with a screenshot if it is something visible,
3. the file `.pengvin/logs/club-vyb-screens.log`.

Look through the log before you post it. Please do not attach game files.
