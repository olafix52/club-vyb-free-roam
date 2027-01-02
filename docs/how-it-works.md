# How it works

- [The parts](#the-parts)
- [From the street to the party](#from-the-street-to-the-party)
- [The show](#the-show)
- [Screens and stairs](#screens-and-stairs)
- [The DJ](#the-dj)
- [Crowd](#crowd)
- [Rules and map icon](#rules-and-map-icon)
- [Hooks](#hooks)
- [What the mod leaves behind](#what-the-mod-leaves-behind)

Names and numbers of the objects mentioned here are in [The club](club.md).

## The parts

The mod is one library, `libclub_vyb_screens.so`, loaded by PengVIn. It changes no game file.

| File | Job |
|---|---|
| `src/lib.rs` | Start, version check and the four hooks |
| `src/drive.rs` | Runs every frame: where the player is, and what has to run there |
| `src/show.rs` | The mission's party lights and the DJ's sets |
| `src/screens.rs` | Video on the screens and stairs |
| `src/room.rs` | Furniture, light groups, pinning of the screens, smoke |
| `src/dj.rs` | The DJ at his desk |
| `src/crowd.rs`, `src/crowd_points.rs` | The guests and their places |
| `src/crowd_places.rs` | Which of those places the mod has made, and what becomes of them |
| `src/doors.rs`, `src/door_ids.rs` | Unlocks the doors |
| `src/rules.rs` | No running, jumping or weapons; the map icon |
| `src/menu.rs` | Settings page and teleports |
| `src/abi.rs`, `pengvin-mod/` | PengVIn's mod interface |

Most of the work is done with the game's own script functions, which PengVIn finds by name. Only the show, the screens, the doors' state and the DJ also need fixed addresses of game version 1.0.2.1.

## From the street to the party

The mod measures the distance between the player and the middle of the club (1985, 1164, 4.5). The order matters:

1. **95 m:** the furniture sets are switched and the doors unlocked.
2. **92 m:** the 14 screens and stairs are *pinned*, so that the game keeps them loaded and hands out references to them, and the light groups are put at rest. The log says `ready for the show`.
3. **Then the show loads**, but shows nothing yet.
4. **60 m:** the DJ is made first, as the guests take nearly all places the game has for people. Then come the mission's map states and the scenario points. If the map states came before the screens, the screens could not be pinned any more.
5. **Inside for a second:** the lights and the DJ's set start together.

Going away undoes it in turn: the show ends a few steps outside, the smoke at 75 m, the video at 90 m, the DJ and guests at 95 m, and the screens are let go at 100 m. The furniture and the unlocked doors stay until the game loads them anew.

While the mission's script (`clublaunchparty`) is loaded, everything except the map icon stops. The mod takes its requests for map states back under its own name, so those of the mission stay.

## The show

The mission keeps its light show in *anim scenes*: recorded timelines for lights, loadouts and sound. The mod creates the same scenes as the mission, with the same settings and in the same order, and the game plays them.

| Scene | Content |
|---|---|
| `0xA45612A8`, `0x691F2D97`, `0x479797B5` | Lights of the party |
| `0xE536A561` | The DJ: music and controller haptics |
| `0xF1B97A3B`, `0xF000E3D9` | The performance before the party. Not used |

The DJ scene's variable `0x30809168` chooses the set: `0xF79A210E` *Main Club Set*, `0x44B5BB44` *Party Mix*. A third value, `0x256874AA`, ends at once.

The first set of a visit goes on from a random second. The game has a function for the time of a scene (`0x24A770`; it takes a handle and a number of seconds) and two script methods that tell it (`0x4BFF230` seconds, `0x4BFF160` the part from 0 to 1, which together give the length). The time is set as soon as the scene plays. Setting it before the start moves the scene but not the music: in our test the set then played from its beginning. PengVIn's guarded call only passes whole numbers, so two small functions in the mod hand the fractions over. If any of this does not fit the game, the set starts at its beginning and the rest of the show is not affected. The lights are scenes of their own and are not moved.

A scene ends about two seconds after the game has collected its object, so the mod holds each object in the game's table of script objects, and releases it when the show ends. If the lights reach their end, they are loaded again while the DJ plays on. If they end within a minute, something is wrong, and the show stays off until you leave and come back.

These calls are made inside one of the game's own functions, because there the game holds its script lock. The mod calls `_UPDATE_BINK_MOVIE_ON_MAP_ENTITY` with a reference that belongs to nothing (`0x565942`), and its own hook on that function does the work. The state of the doors is read in the same way.

In a comparison of the running mission with free roam, the pillars, the ceiling, the three big screens and three of the staircases had the same colours and timing in the game's memory. The other eight staircases and the smoke were not compared.

## Screens and stairs

Each surface is a 1 cm holder object whose visible mesh is a child light. `screens.rs` makes the calls the game makes for its own screens: it starts the video, reserves a render target, connects both to the holder and its child, and makes them visible.

Without the show the surfaces are authored in black, and the game puts that black back just before drawing. So the mod lights them in white right before they are drawn. While the show runs it does nothing there: the scenes give each surface its colour. At the change, the mod takes back only values that are still its own.

Eight staircases are authored with a mesh on which the video covers one half only. When the game creates them, the mod passes the mesh that covers the whole staircase. It gives the game a copy of all its data with only the mesh changed, as the game also reads flags from there.

## The DJ

The game makes a person for a script in a task, and wants the number that this kind of task has in the calling script's program. The mod has no such program. It therefore watches the game's scripts, through PengVIn's script observer, until one runs that knows the task, and starts, checks and ends the task from there. Everything else, such as loading, placing and the animation, happens in the mod's own tick.

A DJ who turns up only after the time for the task is over could be somebody else's. The mod uses him, but never removes him.

If it fails twice, the log says `no DJ this time`, and the desk stays empty until the next start of the game. The music does not depend on it.

## Crowd

The game itself makes, moves and removes the guests:

1. The mod switches on the mission's eight map states. The mission's guests arrive with their own outfits and places: about 500 people when it was measured.
2. It creates its own scenario points. The list has 334: places from the mission and places we added on the upper level and along the sides. 258 of them are close to a mission place and are left out while the mission's guests are on, which leaves 76, of them 61 in the hall.
3. It asks the game to fill the area. The game does this in steps, so the mod looks again and repeats it up to four times per room if less than 85 % of the points are taken.
4. Points behind the DJ desk are switched off, as in the mission.

The game allows 600 people in total. In a full club almost all places are taken, which is also why the frame rate drops.

Guests are never deleted by the mod. When you leave, the points stop producing guests, and once the game has removed the last ones, the points are deleted too.

The mod keeps a list of the points it has made and deletes only those. If a point of the same kind is already at a place, it is counted but not changed. An own point leaves the list only when the game says that it no longer has it; if the game does not answer, nothing is forgotten, deleted or made. So if the guests are switched off and on again quickly, the same points are used again, and those no longer needed are deleted as soon as nobody is at them.

## Rules and map icon

Every frame, while the player is inside and the mission is not loaded, the mod blocks the buttons for jumping, sprinting and weapons, limits the speed to walking, and switches to empty hands if a weapon is out.

It also creates the icon. If the icon disappears, for example after loading a save, it makes a new one: after three failed checks in a row, with growing pauses, and at most five times.

The card with name and description belongs to the game's own place "VYB". When the map asks which place an icon belongs to, the mod answers "VYB" for ours. Writing the icon into the game's list instead does not work: the game deletes it at once.

## Hooks

At the start the mod compares the game's image size and time stamp with 1.0.2.1 and stays off if they differ. PengVIn also checks the first bytes of each function before it places a hook; if they do not match, that hook is left out and shows as `SKIP` in the log.

| Hook | Purpose |
|---|---|
| `BlipPlace` | Answers "VYB" for the club's icon |
| `UpdateMovie` | Connects the video to a screen; runs the show and reads doors inside the game's script lock |
| `NewMeshLight` | Swaps the half-covered staircase meshes for the full ones |
| `DrawMeshLight` | Lights the screens and stairs right before they are drawn, while the show is off |

## What the mod leaves behind

- Files of the game: nothing is changed.
- Save: the mod writes nothing into it on purpose. When the game saves by itself while you are in the club, it saves whatever it always saves. The mission's map states are taken back when you leave the club, but not if you close the game inside.
- Network: the mod sends and receives nothing.
- Files on disk: PengVIn's log and the saved settings of the mod.
