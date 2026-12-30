# How it works

- [The parts](#the-parts)
- [From the street to the party](#from-the-street-to-the-party)
- [Lights and colours](#lights-and-colours)
- [Crowd](#crowd)
- [Music](#music)
- [Rules and map icon](#rules-and-map-icon)
- [How the scripts talk to the plugin](#how-the-scripts-talk-to-the-plugin)
- [What the plugin does](#what-the-plugin-does)
- [What the mod leaves behind](#what-the-mod-leaves-behind)

Names and numbers of the objects mentioned here are in [The club](club.md).

## The parts

| Part | Runs in | Job |
|---|---|---|
| `scripts/club_vyb_freeroam.luau` | VISE | Doors, furniture, crowd, music, colours, menu |
| `scripts/club_vyb_rules.luau` | VISE | No running, jumping or weapons; map icon |
| `plugin/` (`libclub_vyb_screens.so`) | PengVIn | What scripts cannot reach: video on the screens, light meshes, the map card |

```mermaid
flowchart LR
    M[Main script] -->|game functions through VISE| G[Game]
    R[Rules script] -->|game functions through VISE| G
    M -.->|coded calls| P[Plugin]
    R -.->|coded calls| P
    P -->|hooks and memory| G
```

No game file is changed. Without the plugin the scripts still give you the crowd, music and rules, but screens, stairs, pillars and LED strips stay dark, and the map icon has no card.

## From the street to the party

The main script looks at the distance between the player and the middle of the club (1985, 1164, 4.5). The order matters:

1. **95 m:** it keeps both interiors loaded, switches the furniture sets and unlocks the doors.
2. **75 m and less:** video, music, lights and fog start.
3. **When the main hall is ready:** it *pins* the 37 light and screen objects, so that the game keeps them loaded and hands out references to them: 6 pillars, the ceiling, 16 arrays, 3 screens and 11 staircases.
4. **When all are pinned** (or after 15 seconds): colouring begins. The log says `Fixtures settled after ... 6/6 pillars`.
5. **Only then the crowd** (at 60 m, or after 25 seconds at the latest). If the mission's map states come first, the pillars cannot be pinned any more.

When you leave, the script stops the video, music, lights and fog, takes back the map states and lets the crowd go. Some things stay as they are until the game or the script is closed:

- the doors stay unlocked, the furniture stays, and both interiors stay loaded;
- the pillars, the booth and the pillar bases stay pinned. Once a pillar is released, the game does not let it be pinned again until it is restarted.

## Lights and colours

With the default preset, *Headliners Dark*, these layers make up the picture:

| Layer | Made by |
|---|---|
| Video on screens and stairs | script starts the video, plugin makes it visible |
| Pattern on pillars and ceiling | script asks for a lighting loadout, plugin switches it |
| Colour of screens, stairs, pillars, ceiling, LED strips and stage lamps | plugin, with colours from the script |
| 12 light sources, 4 of them wandering over the crowd | script, drawn every frame |
| 9 fog emitters | script |
| Base lighting | the game's own light controllers |

### Colour scenes

All of these share one clock. Four scenes repeat; each has eight steps of 3.22 seconds, so it lasts almost 26 seconds:

| Scene | LEDs switch between | Lamps, lights and fog | Pillars |
|---|---|---|---|
| 1 | violet (80, 0, 255) and orange (255, 77, 12) | the same | chevrons |
| 2 | orange-red (255, 56, 7) and blue (0, 159, 255) | red (255, 7, 69) and blue | triangles |
| 3 | mint (82, 255, 199) and pink-violet (224, 77, 255) | their own colours, mostly pink | chevrons |
| 4 | blue and orange-red | blue and red | triangles |

Colours change with every step, in a hard cut. In the sixth and seventh step they change four times as fast. Rhythm and colours were measured in the running mission. The order of the scenes and their length are ours.

The show is not synchronised with the sound. The five other presets run on a clock of 124 beats per minute, with their own palettes for lights and fog, up to 33 drawn lights and, except in *Deep Lounge*, a strobe.

## Crowd

*Native Club Crowd* lets the game do the work:

1. The script spawns one person itself: the DJ, with his animation.
2. It switches on the mission's eight map states. The mission's guests arrive with their own outfits and places. This is the largest part of the crowd: about 500 people when it was measured.
3. It creates its own scenario points. The list has 334: places from the mission and places we added on the upper level and along the sides. 258 of them are within a metre of a mission place and are left out while the mission's guests are on, which leaves 76, of them 61 in the hall.
4. It asks the game to fill up the area. The game does this in steps, so the script checks after five seconds and repeats up to four times per room if less than 85 % of the points are taken.
5. Points behind the DJ desk and in the back rooms are switched off, so that only a few people stand there, as in the mission.

The game allows 600 people in total. In a full club almost all places are taken, which is also why the frame rate drops.

Guests are never deleted by the script. When you leave, the points stop producing guests, and once the game has removed the last ones, the points are deleted too.

The other crowd sizes are lists of people with fixed places and animations, spawned three at a time. They stop at about 150, because the game does not create more than about 156 people for scripts.

## Music

VISE plays the files from `club_vyb_audio`. They are cut into parts of about a minute because VISE limits the size of one file; the next part starts when one ends, with a gap of about 0.1 seconds.

The volume depends on the distance to the DJ booth: full within 12 m, silent at 65 m. The direction is weakened to 20 %. Otherwise you would hear the music in only one ear when you stand sideways to the booth.

## Rules and map icon

The rules script checks every frame whether the player is inside the club and the script of the *Headliners* mission is not loaded. Then it blocks the buttons for jumping, sprinting and weapons, limits the speed to walking, and switches to empty hands if a weapon is out.

It also creates the icon. If the icon disappears, for example after loading a save, it makes a new one: after three failed checks in a row, with growing pauses, and at most five times.

The card with name and description belongs to the game's own place "VYB". When the map asks which place an icon belongs to, the plugin answers "VYB" for ours. Writing the icon into the game's list instead does not work: the game deletes it at once.

## How the scripts talk to the plugin

VISE scripts cannot call a plugin directly. They use a game function that the plugin watches anyway:

```lua
GRAPHICS::_UPDATE_BINK_MOVIE_ON_MAP_ENTITY(pin, command * 0x1000000 + value, -1)
```

The last argument would be a video; `-1` means none, so without the plugin the call has no visible effect.

| Command | Value (24 bits) | Meaning |
|---|---|---|
| `0xDE` | icon number, 0 = none | Icon that stands for VYB. Pin is always `0x565942` |
| `0xE0` | 0 | Give this object its original colours back |
| `0xE1` | colour | LED strips that are black in the game (booth outline, pillar frames) |
| `0xE2` | colour | LED strips with a colour of their own (speakers) |
| `0xE3`, `0xE4` | percent | Brightness for `0xE1` and `0xE2` |
| `0xE5` | palette index | Colour this object from the palette |
| `0xE6` | bit 23 = scene mode; the rest: milliseconds per colour | In scene mode the script changes the colours itself |
| `0xE7` | bits 0-7 number of colours, bits 8-23 percent | Palette length and brightness |
| `0xE8` to `0xEC` | colour | Palette: stairs, screens, pillars and ceiling, stage lamps, light bars |
| `0xEF` | bits 0-13 percent, bits 14-23 lamp level | Brightness of the big screens; the lamp level is not used (0) |

Colours are written as `0xBBGGRR`. The plugin stops colouring an object three seconds after its last command. `0xE0` also puts the original values back, which the script sends when you leave or switch the colours off.

## What the plugin does

At the start it compares the game's image size and time stamp with 1.0.2.1 and stays off if they differ. Then it installs 35 hooks. PengVIn checks the first bytes of each function before it places a hook; if they do not match, that hook is left out and shows as `SKIP` in the log.

The hooks that change something:

| Hook | Purpose |
|---|---|
| `UpdateBinkMapEnt` | Connects the video to a screen, and receives the commands above |
| `ForcePropState` | Switches the lighting loadout of pillars, ceiling and arrays |
| `BuildLightInst` | Sets the colour of light meshes right before they are drawn |
| `CreateMeshChild` | Swaps the half-covered staircase meshes for the full ones |
| `BlipPlace` | Answers "VYB" for the club's icon |

Most of the others only watch. They feed the developer log, which is off by default.

Why a plugin is needed for the colours: the game has the video surfaces in black and resets them to that between the script and the drawing. For most surfaces it is not enough to change the light itself; the plugin changes the *light attribute* the game resets it from, and puts the original value back afterwards.

## What the mod leaves behind

- Files of the game: nothing is changed.
- Save: the mod writes nothing into it on purpose. When the game saves by itself while you are in the club, it saves whatever it always saves.
- Network: neither the scripts nor the plugin send or receive anything.
- Files on disk: the VISE log, the plugin's log and, only if you ask for it, the developer log.
