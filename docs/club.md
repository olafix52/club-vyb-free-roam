# The club

What Club VYB consists of in game version 1.0.2.1. In the game files the club is called `sb01_clb_1`.

- [Place and rooms](#place-and-rooms)
- [Doors](#doors)
- [Party furniture](#party-furniture)
- [Screens and stairs](#screens-and-stairs)
- [Pillars, ceiling and stage lights](#pillars-ceiling-and-stage-lights)
- [Light groups](#light-groups)
- [Crowd](#crowd)
- [Music](#music)
- [Map](#map)

Coordinates are world coordinates in metres: x grows to the east, y to the north, z up.

## Place and rooms

The club takes up about x 1938 to 2040, y 1122 to 1202, z -1 to 18. It is made of two interiors:

| Interior | In this mod | Anchor (x, y, z) | Contains |
|---|---|---|---|
| `sb01_clb_1_gfb_bespoke` | GFB_Foyer | 1956.73, 1152.35, 5.00 | Entrances and foyer |
| `sb01_clb_1_gfa_bespoke` | GFA_MainHall | 2009.82, 1167.94, 2.50 | Dance floor, DJ booth, bars, VIP areas, balconies |

You enter from the west and walk east. In the main hall:

| Place | About where |
|---|---|
| Dance floor | 2010, 1169.6, floor at z 1.15 |
| DJ booth | 2022, 1169.6 |
| Upper level | floor at z 4.2 to 4.75 |
| Bars | upper west 2000.7, 1155.5; upper north 2017.1, 1185.0; lower south 2014.5, 1155.0 |

In the unmodded game the building is there in free roam, but the doors are locked and the hall has no party crowd, no show and no music.

## Doors

| Doors | Position (x, y, z) |
|---|---|
| Main entrance, four leaves | 1941.93, 1152.40 to 1156.61, 4.17 |
| From the hotel, two leaves | 1969.43 and 1971.43, 1125.30, 6.05 |
| North exit, two leaves | 1956.88 and 1958.88, 1193.15, 7.05 |
| Foyer to main hall, two leaves | 1975.46, 1161.63 and 1163.63, 4.71 |
| Main hall | 1979.15, 1189.49, 4.12; 2013.51 and 2015.51, 1198.19, 4.72 |

The doors are held shut by several flags at once: locked (bit 0), barred (bit 10), stuck (bit 21), and bits 20 and 24, whose meaning is *unknown*.

## Party furniture

Furniture is grouped in entity sets that can be switched on and off. The labels are ours; only the hashes come from the game.

| Room | Hash | Our label | Mod |
|---|---|---|---|
| Hall | `0x967FDDAB` | party bar props | on |
| Hall | `0xF203D909` | DJ booth | on |
| Hall | `0x75B52FBC` | VIP champagne table | on |
| Hall | `0x683502BD` | VIP bottle service | on |
| Hall | `0xECE2D21A` | upstairs VIP lounge | on |
| Hall | `0x3390B5CE` | party stanchions | on |
| Hall | `0x2FAC059E` | wet-floor signs | off |
| Hall | `0x4A8455CF` | stepladder on the dance floor | off |
| Hall | `0xD9446287` | rope barrier | off |
| Foyer | `0xB3FEA5D2` | foyer lounge | on |
| Foyer | `0xA458ACFB` | event easel | on |

The hall has seven more sets. They look like bottles and glasses and are left as they are.

## Screens and stairs

Screens and staircases show video. Each one is a small holder object, `light_spo` (`0xFE298E86D51474D6`), with the visible surface as its child. All use the render target `0x0C98E4B0`.

| Surface | Model | Holder position (x, y, z) |
|---|---|---|
| Big rear screen, about 14 x 5 m | `le_z_sb01_screen_01` | 2032.16, 1169.62, 8.55 |
| Curved screen in the west, 8.5 x 2.3 m | `le_z_sb01_screen_curved_01` | 1999.06, 1169.62, 3.16 |
| Curved screen at the DJ booth, 4.4 x 1.7 m | `le_z_sb01_screen_curved_02` | 2024.00, 1169.61, 4.78 |
| 11 staircase fronts | `le_z_sb01_stairs_*` | see `CLUB_LIGHT_SPO_COORDS` in the script |

There are also two lobby screens (`le_z_sb01_screen_lobby_01`, `_02`) and `le_z_sb01_screen_vip_01`.

In free roam eight of the staircases use a variant of the mesh ending in `_vu_high`, where the video covers only one half. The plugin puts in the full-size variant without that ending.

| Video | Name in the game | Length |
|---|---|---|
| Real Dimez | `design_content_exclusive/SB01_CLB_1_DMZ_MAIN` | 13.33 s |
| Club VYB B&W | `design_content_exclusive/SB01_CLB_1_GEN_MAIN_BW` | 10 s |
| Club Main | `set_dressing/dn03b_clb_1_main` | played for 15 s |
| Club DJ | `set_dressing/dn03b_clb_1_dj` | played for 15 s |

The last two belong to another nightclub of the game.

## Pillars, ceiling and stage lights

| Fixture | Model | Count | Off state |
|---|---|---|---|
| Pillar | `prop_am_club_pillar_01a` | 6 | `0xC140012B` |
| Three-ring ceiling | `prop_am_club_ceiling_01a` | 1 | `0x91782A20` |
| Stage light array | `prop_am_stage_light_array_01a` | 16 | `0x2976B356` |

Free roam leaves them in the off state. These hashes are *lighting loadouts*: each one stands for a whole set of light meshes, not just a brightness.

| Look | Pillars | Ceiling | Arrays |
|---|---|---|---|
| Real Dimez | `0x59B06786`, `0xFD016EB8` | `0xCFA737D7`, `0xE21D0971` | `0xBF25A76D`, `0x2D26839A` |
| B&W | `0x8BE17CA4` chevrons, `0x8BC04185` triangles | `0x4701C2FF`, `0xBB573268` | `0x9F05C742`, `0x677F8850` |

The pillars stand in two rows, at x 2003.46, 2010.46 and 2017.46, y 1162.15 and 1177.12. The centre of the ceiling is at 2010.47, 1169.64, 11.61.

The outline of the DJ booth and the frames at the foot of the pillars are LED strips. The game has them in black, so in free roam they look switched off.

## Light groups

The game has three light controllers for the club, in `lightgridcontrollers.zmt`:

| Controller | ID | Groups | State used by the mod |
|---|---|---|---|
| `sb01_clb_1_general` | `0xA30718DD` | 17 | `0xB4D01E77` (6 groups on); on leaving `0x82CC2B78`, day |
| `sb01_clb_1_mainroom` | `0x08CF3FCC` | 40 | `0x89924217`, default |
| `sb01_clb_1_lightshow` | `0x30E75084` | 10 | off with *Headliners Dark*; the other presets step through five states |

The hall's own colour grade is the timecycle modifier `SB01_CLB_1_MAIN`.

## Crowd

Free-roam clubs of the game, such as The Vault or NINE1NINE, are populated through *scenario points*: marked places where the game puts people who dance, lean or sit. For VYB's hall the free-roam files have none, which is why it is empty.

The mission fills it in two ways: with people placed one by one, and with party points that belong to eight *map states* it switches on. The game's name for the mission script is `clublaunchparty`.

| Group | State | Priority used by the mod |
|---|---|---|
| `0x103CB752` | `0x36CE4642` | 2147483000 |
| `0xE5DD4428` | `0x1E63D969` | 3000000 |
| `0x31876B1A` | `0x3EA03EE2` | 3000000 |
| `0x3A0FE429` | `0x88F29488` | 3000000 |
| `0xBE7E1BEE` | `0xDDFB47D1` | 3000000 |
| `0x91EF71F8` | `0xD978B73F` | 3000000 |
| `0x84C6D7A7` | `0x88F29488` | 3000000 |
| `0x9F2A8C6E` | `0xD978B73F` | 3000000 |

For the first group a lower priority has no effect in free roam. The names behind the hashes are *unknown*.

## Music

DJ Stevie J's sets are in `audio.rpf/sfx/core.radiostation.club_vyb_stevie_j.rpf`. Each set is stored as three stereo streams: one with music and two with crowd noise. The mod uses the music only.

| Set | Stream | Part used | Length | Files |
|---|---|---|---|---|
| Set 03 | `01ae6157` | all | 5:03 | 5 |
| Warmup P3 | `0dbfce2a` | from 2.2 s | 2:09 | 2 |
| Party Mix | `0582dfac` | up to 781.4 s; the rest repeats Set 03 | 13:01 | 13 |
| Main Club Set | `16b32680` | from 6 s | 20:01 | 20 |

Altogether about 40 minutes.

## Map

The game already has VYB in its list of places, as `0x9864A5FC`, with a name, a description and features in every language, but its icon is switched off. The logo is `blip_location_nightclub_vyb`, and `0x92C1A9E3` is the icon style all nightclubs share.
