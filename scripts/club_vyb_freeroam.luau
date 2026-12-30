--!strict
-- Club VYB (Free Roam) v6.38 — "Real Dimez Mission Edition" for GTA VI 1.0.2.1 (PengVIn)
--
-- Features:
--   * Full Club VYB MLO door unlock clearing bit24 + STUCK + bit20 + BARRED + LOCKED flags,
--     resetting AccessType/AccessGroup and enabling auto-swing on approach
--   * Pins both MLO interiors (sb01_clb_1_gfa_bespoke & sb01_clb_1_gfb_bespoke) and enables
--     curated non-overlapping party, DJ booth, VIP bottle service & lounge entity sets
--   * Pins all 37 verified Club VYB lightshow & screen fixtures (6 pillars, 3-tier ceiling,
--     16 stage arrays, 14 light_spo screens/stairs), switches EO visual states out of OFF
--     defaults into Real Dimez Red / B&W 135L patterns, and binds Bink directly per-entity
--     (paired with the club-vyb-screens plugin: exact AllocRtSlot + PlayBinkByHash + Bink propagation for 0x0C98E4B0 1024x1024)
--   * Applies Club VYB's official SB01_CLB_1_MAIN timecycle modifier while inside MainHall
--   * Headliners party crowd from the mission layout + Club Optimization (Mission Mode)
--   * Native Club Crowd: every Headliners position as a scenario point that the game itself populates
--   * Spawns up to 120 3D-verified non-clipping animated NPCs via a staggered spawn queue
--   * Streams real Club VYB DJ Stevie J 48 kHz stereo .opus sets spatially (0.40 default)
--   * Drives all 3 built-in Club VYB lightgrid controllers strictly via verified <ID> hashes
--     plus Real Dimez Red / Vice Neon / Miami Sunset / Cyber Rave / Deep Lounge
--   * Exposes "Club VYB (Free Roam)" submenu in VISE Menu (Insert / RB + D-Pad Left)
--
-- Placed in .pengvin/data/vise/user-scripts/ so VISE updates keep it intact.

local function safe_require(name: string): any
    local ok, mod = pcall(require, name)
    if ok and type(mod) == "table" then
        return mod
    end
    if vise and type(vise.log) == "function" then
        pcall(vise.log, "[ClubVYB] optional helper '" .. name .. "' unavailable: " .. tostring(mod))
    end
    return nil
end

local Door = safe_require("door_helpers")
local MenuBridge = safe_require("menu_bridge")
local ViseHelpers = safe_require("vise_helpers")
local NpcDirector = safe_require("npc_director")

local function log_msg(msg: string)
    if vise and type(vise.log) == "function" then
        pcall(vise.log, "[ClubVYB] " .. msg)
    end
end

local function has_native(name: string): boolean
    if not vise or not vise.native or type(vise.native.available) ~= "function" then
        return false
    end
    local ok_av, av = pcall(vise.native.available)
    if not ok_av or not av then
        return false
    end
    if type(vise.native.has) == "function" then
        local ok_h, h = pcall(vise.native.has, name)
        return ok_h and h == true
    end
    return true
end

local function joaat(str: string): number
    local s = string.lower(str)
    local h = 0
    for i = 1, #s do
        h = bit32.band(h + string.byte(s, i), 0xFFFFFFFF)
        h = bit32.band(h + bit32.band(bit32.lshift(h, 10), 0xFFFFFFFF), 0xFFFFFFFF)
        h = bit32.bxor(h, bit32.rshift(h, 6))
    end
    h = bit32.band(h + bit32.band(bit32.lshift(h, 3), 0xFFFFFFFF), 0xFFFFFFFF)
    h = bit32.bxor(h, bit32.rshift(h, 11))
    h = bit32.band(h + bit32.band(bit32.lshift(h, 15), 0xFFFFFFFF), 0xFFFFFFFF)
    return h
end

local function dist3(x1: number, y1: number, z1: number, x2: number, y2: number, z2: number): number
    local dx = x1 - x2
    local dy = y1 - y2
    local dz = z1 - z2
    return math.sqrt(dx * dx + dy * dy + dz * dz)
end

-- ---------------------------------------------------------------------------
-- Verified Club VYB world data (sb01_clb_1.ztyp, zmaps, anim.rpf, audio.rpf)
-- ---------------------------------------------------------------------------

local VYB_CENTER = { x = 1985.0, y = 1164.0, z = 4.5 }
local UNLOCK_RANGE = 95.0
local CROWD_SPAWN_RANGE = 60.0
local CROWD_DESPAWN_RANGE = 95.0
local MAX_INFLIGHT_SPAWNS = 8 -- safely under libvise.so's 32-slot VISE::_CREATE_PED ring
local SPAWNS_PER_TICK = 3 -- spawns 120 NPCs smoothly in ~3-4s
-- The pool has 600 slots, but the engine creates no more than 156 peds. Requests beyond that hang and
-- turn up later as orphans, so stop at 150.
local MIN_FREE_PED_SLOTS_FOR_SPAWN = 450
local OPT_ACTIVE_RANGE = 55.0
local OPT_STOP_RANGE = 60.0
local MUSIC_START_RANGE = 70.0
local MUSIC_STOP_RANGE = 85.0
local SCREEN_START_RANGE = 75.0
local SCREEN_STOP_RANGE = 90.0
local MAX_BINK_RETRIES = 2
local LIGHTS_ACTIVE_RANGE = 65.0
local LIGHTS_STOP_RANGE = 75.0
local LIGHTSHOW_BPM = 124.0
local LIGHTSHOW_BEAT_SEC = 60.0 / LIGHTSHOW_BPM
local UPDATE_INTERVAL = 0.75
local ANIM_WATCHDOG_INTERVAL = 1.5
local ANIM_WATCHDOG_BATCH = 20 -- round-robin: checks all 120 peds every ~9s, zero spikes
local MAX_DOOR_ATTEMPTS = 3
-- Clear bit 24 (0x01000000) | bit 21 STUCK (0x00200000) | bit 20 (0x00100000) | bit 10 BARRED (0x00000400) | bit 0 LOCKED (0x00000001)
local DOOR_CLEAR_MASK = 0x01300401
-- Candidate name hashes for story000 general_optimization_clb_party ScriptArea
local OPT_AREA_HASHES: { number } = {
    0xBF1B10C6, -- joaat("general_optimization_clb_party")
    0x0DCD932C, -- item _0xACEC22BE
    0x8CDE3BD8, -- outer _0xACEC22BE
    0x0D6DF41E, -- joaat("americasstory000/general_optimization_clb_party/all")
}

local VYB_AABB = {
    min_x = 1938.0,
    max_x = 2040.0,
    min_y = 1122.0,
    max_y = 1202.0,
    min_z = -1.0,
    max_z = 18.0,
}

type InteriorDef = {
    name: string,
    x: number,
    y: number,
    z: number,
    activate: { { hash: number, label: string } },
    deactivate: { { hash: number, label: string } },
}

local INTERIORS: { InteriorDef } = {
    {
        name = "GFA_MainHall",
        x = 2009.82,
        y = 1167.94,
        z = 2.50,
        activate = {
            { hash = 0x967FDDAB, label = "party_bar_props_232" },
            { hash = 0xF203D909, label = "dj_booth_pro_8" },
            { hash = 0x75B52FBC, label = "vip_champagne_table_11" },
            { hash = 0x683502BD, label = "vip_bottle_service_74" },
            { hash = 0xECE2D21A, label = "upstairs_vip_lounge_16" },
            { hash = 0x3390B5CE, label = "party_stanchions_2" },
        },
        deactivate = {
            { hash = 0x2FAC059E, label = "cleaning_wetfloor_13" },
            { hash = 0x4A8455CF, label = "dancefloor_stepladder_1" },
            { hash = 0xD9446287, label = "blocking_rope_barrier_1" },
        },
    },
    {
        name = "GFB_Foyer",
        x = 1956.73,
        y = 1152.35,
        z = 5.00,
        activate = {
            { hash = 0xB3FEA5D2, label = "foyer_lounge_5" },
            { hash = 0xA458ACFB, label = "entrance_event_easel_1" },
        },
        deactivate = {},
    },
}

local SCENARIO_GROUPS: { string } = {
    "sb_01_nightclub_base",
    "sb_01_luv_club_hiphop",
    "sb_01_vyb_lightshow",
    "sb_01_hotel_lobby",
    "vyb_launch_party_nies",
}


local VYB_DOORS: { { x: number, y: number, z: number, label: string } } = {
    -- Main front entrance (gfb)
    { x = 1941.93, y = 1152.40, z = 4.17, label = "front_1" },
    { x = 1941.93, y = 1154.40, z = 4.17, label = "front_2" },
    { x = 1941.93, y = 1154.61, z = 4.17, label = "front_3" },
    { x = 1941.93, y = 1156.61, z = 4.17, label = "front_4" },
    -- Hotel-side entrance (gfb)
    { x = 1969.43, y = 1125.30, z = 6.05, label = "hotel_1" },
    { x = 1971.43, y = 1125.30, z = 6.05, label = "hotel_2" },
    -- North exit (gfb)
    { x = 1956.88, y = 1193.15, z = 7.05, label = "north_1" },
    { x = 1958.88, y = 1193.15, z = 7.05, label = "north_2" },
    -- Foyer -> MainHall double doors (gfb/gfa)
    { x = 1975.46, y = 1161.63, z = 4.71, label = "foyer_hall_1" },
    { x = 1975.46, y = 1163.63, z = 4.71, label = "foyer_hall_2" },
    -- Main hall doors (gfa)
    { x = 1979.15, y = 1189.49, z = 4.12, label = "hall_1" },
    { x = 2013.51, y = 1198.19, z = 4.72, label = "hall_2" },
    { x = 2015.51, y = 1198.19, z = 4.72, label = "hall_3" },
}

local TELEPORTS: { [string]: { x: number, y: number, z: number, heading: number, label: string } } = {
    tp_entrance = { x = 1938.50, y = 1155.50, z = 4.25, heading = 270.0, label = "VYB Entrance" },
    tp_floor = { x = 2014.00, y = 1168.50, z = 1.25, heading = 270.0, label = "VYB Dancefloor" },
    tp_bar = { x = 1999.50, y = 1157.50, z = 4.75, heading = 180.0, label = "VYB Upper Bar" },
}

-- Verified Club VYB DJ Stevie J audio segments (48 kHz stereo Opus, each <1 MiB for VISE's 4 MiB cap)
local MUSIC_SPEAKER = { x = 2018.0, y = 1169.5, z = 3.2 }
local MUSIC_SIDE_AMOUNT = 0.2 -- 0 = always centred, 1 = true direction
local MUSIC_NEAR = 12.0
local MUSIC_FAR = 65.0
local MUSIC_VOLUMES: { number } = { 0.20, 0.40, 0.65, 0.95, 1.30 }
local MUSIC_TRACKS: { { file: string, label: string, set_idx: number } } = {}
-- DJ Stevie J's complete sets from the game: file name, menu name, parts of about 60 s
for set_idx, s in ipairs({
    { "set03", "Set 03", 5 },
    { "p3", "Warmup P3", 2 },
    { "party", "Party Mix", 13 },
    { "main", "Main Club Set", 20 },
} :: { { any } }) do
    for i = 1, s[3] do
        table.insert(MUSIC_TRACKS, {
            file = string.format("vyb_%s_%02d.opus", s[1], i),
            label = string.format("%s (%d/%d)", s[2], i, s[3]),
            set_idx = set_idx,
        })
    end
end

-- Real Club VYB LED display emitter planes from am_lights_emitters.rpf
-- (sb01_clb1b_dancefloor_screen_* / hotellobby_led_screens_* are static bezels!)
type ScreenEmitter = { model_name: string, hash64: string }
local SCREEN_EMITTERS: { ScreenEmitter } = {
    { model_name = "light_spo", hash64 = "0xFE298E86D51474D6" },                  -- verified Headliners RT=0x0C98E4B0
    { model_name = "light_spo_int", hash64 = "0xDE6FE2469541CEA1" },              -- verified rendertargetpresets.zmt RT=0x0C98E4B0
    { model_name = "le_z_sb01_screen_01", hash64 = "0x2EFD9635E671F0E3" },        -- 14x5m rear high East screen
    { model_name = "le_z_sb01_screen_curved_01", hash64 = "0xA59D1E85BD054D8C" }, -- 8.5x2.3m west curved screen
    { model_name = "le_z_sb01_screen_curved_02", hash64 = "0xF9A1222D8627555E" }, -- 4.4x1.7m DJ booth screen
    { model_name = "le_z_sb01_screen_lobby_01", hash64 = "0xDA731A602AAA6AE8" },  -- 12.1x4.0m lobby screen
    { model_name = "le_z_sb01_screen_lobby_02", hash64 = "0x5E7712BD7911D791" },  -- 7.7x3.0m lobby screen
    { model_name = "le_z_sb01_screen_vip_01", hash64 = "0xE00D5C8E5F712A36" },    -- in buildingmoviepresets.zmt
}

-- Verified Bink movies from moviehashstrings.zmt, story000.rpf & movies.rpf
type ScreenVisualPreset = { label: string, duration: number, candidates: { string } }
local SCREEN_VISUALS: { ScreenVisualPreset } = {
    {
        label = "Real Dimez",
        duration = 13.33, -- 400 frames @ 30 fps
        candidates = {
            "design_content_exclusive/SB01_CLB_1_DMZ_MAIN", -- canonical 0x436A8221
            "sb01_clb_1_dmz_main",                          -- bare 0x5F9405B0
        },
    },
    {
        label = "Club VYB B&W",
        duration = 10.00, -- 300 frames @ 30 fps
        candidates = {
            "design_content_exclusive/SB01_CLB_1_GEN_MAIN_BW", -- canonical 0x253F3A34
            "sb01_clb_1_gen_main_bw",                          -- bare 0x1617665A
        },
    },
    {
        label = "Club Main (DN03B)",
        duration = 15.00,
        candidates = {
            "set_dressing/dn03b_clb_1_main", -- verified movies.rpf 0xA3295D99
        },
    },
    {
        label = "Club DJ (DN03B)",
        duration = 15.00,
        candidates = {
            "set_dressing/dn03b_clb_1_dj", -- verified movies.rpf 0x9CD47057
        },
    },
}

-- Dynamic lights inside the 3 concentric stepped rings of prop_am_club_ceiling_01a (GFA[1088])
-- Center (2010.47, 1169.64), size 15.69 x 12.92 x 5.09 m, Z=7.26..12.35 m
-- (Its 8 EO emitter states 0xBB573268..0xE21D0971 are not exposed via lightgridcontrollers.zmt)
local CEILING_RING_LIGHTS: { { x: number, y: number, z: number, range: number, base: number, punch: number } } = {
    { x = 2006.60, y = 1169.64, z = 7.65, range = 8.5, base = 75.0, punch = 55.0 }, -- inner/lower tier (West)
    { x = 2014.40, y = 1169.64, z = 7.65, range = 8.5, base = 75.0, punch = 55.0 }, -- inner/lower tier (East)
    { x = 2004.50, y = 1169.64, z = 9.30, range = 9.5, base = 85.0, punch = 62.0 }, -- middle tier (West)
    { x = 2016.50, y = 1169.64, z = 9.30, range = 9.5, base = 85.0, punch = 62.0 }, -- middle tier (East)
    { x = 2002.90, y = 1169.64, z = 11.15, range = 10.5, base = 95.0, punch = 70.0 }, -- outer/upper tier (West)
    { x = 2018.10, y = 1169.64, z = 11.15, range = 10.5, base = 95.0, punch = 70.0 }, -- outer/upper tier (East)
}

-- Dynamic screen-face bounce washes (subtle edge spill matching dark mission contrast)
local SCREEN_BOUNCE_LIGHTS: { { x: number, y: number, z: number, range: number, base: number } } = {
    { x = 2030.20, y = 1169.62, z = 8.55, range = 10.5, base = 80.0 }, -- giant 14x5m rear high East screen (le_z_sb01_screen_01)
    { x = 2000.60, y = 1169.62, z = 3.16, range = 8.5, base = 55.0 },  -- west curved screen (le_z_sb01_screen_curved_01)
    { x = 2022.50, y = 1169.61, z = 4.78, range = 9.0, base = 65.0 },  -- DJ booth curved screen (le_z_sb01_screen_curved_02)
}

-- ---------------------------------------------------------------------------
-- Verified Club VYB Lightshow Data (lightgridcontrollers.zmt + sb01_clb_1.ztyp)
-- ---------------------------------------------------------------------------

-- Built-in GTA VI lightgrid controllers (data.rpf/data/maps/lightgridcontrollers.zmt)
-- [125]: sb01_clb_1_general (17 groups — 0xB4D01E77 keeps 6/17 moody club groups ON; night_early 14/17 is too bright)
local LGC_GEN_CTRL_NAME = 0xF9F146BA -- joaat("sb01_clb_1_general")
local LGC_GEN_CTRL_ID = 0xA30718DD
local LGC_GEN_NIGHT = { id = 0xB4D01E77, name = 0x81788E35 } -- dark club state (6/17 groups ON)
local LGC_GEN_DAY = { id = 0x82CC2B78, name = 0x765DBA8C } -- Day

-- [127]: sb01_clb_1_mainroom (40 groups — Default keeps all 31 club/stage/truss groups ON)
local LGC_MAIN_CTRL_NAME = 0x53584393 -- joaat("sb01_clb_1_mainroom")
local LGC_MAIN_CTRL_ID = 0x08CF3FCC
local LGC_MAIN_DEFAULT = { id = 0x89924217, name = 0xE4DF46D5 } -- Default

-- [126]: sb01_clb_1_lightshow (10 groups — step strictly through the 5 dual-group combos for max rig coverage)
local LGC_CTRL_NAME = 0x50E58DA0 -- joaat("sb01_clb_1_lightshow")
local LGC_CTRL_ID = 0x30E75084
local LGC_STATE_OFF = { id = 0xA1C626F2, name = 0x077E9145 } -- joaat("OfF")

type LgcState = { id: number, name: number }

local LGC_SEQUENCE: { LgcState } = {
    { id = 0xC665EE39, name = 0x3EB8DD3B }, -- dual: groups 0+3
    { id = 0x530C9903, name = 0x458C68A2 }, -- dual: groups 1+4
    { id = 0xD73D0D7D, name = 0x0C5C046E }, -- dual: groups 2+5
    { id = 0x62DB0812, name = 0xC41F0BF7 }, -- dual: groups 6+8
    { id = 0x731A1749, name = 0xD4DF08E5 }, -- dual: groups 7+9
}

type RgbColor = { number }
type LightPreset = {
    label: string,
    colors: { RgbColor },
    strobe_rgb: RgbColor,
    speed: number,
    strobe_mode: string, -- "bar" | "pulse" | "rave" | "off"
    lgc_beats_per_step: number,
    dark: {
        tc: number,
        lights: { { number } }, -- x, y, z, r, g, b, range, intensity, beat share, sweep x, sweep y, phase
        smoke: { any },
        led: { strip: { number }, frame: { number }, panel: { number }, strip_gain: number, panel_gain: number }, -- 0..255, percent
    }?,
}

-- Verified Club VYB EO fixture world coordinates (sb01_clb_1.ztyp + MLO origin 2009.82, 1167.94, 1.053473)
type FixtureCoord = { x: number, y: number, z: number, label: string? }
type PinnedFixture = {
    pin_id: number,
    ent: any?,
    model64: string,
    kind: string,
    label: string,
    pinned_ready: boolean,
    eo_applied: boolean,
    bink_bound_handle: number?,
}

local MODEL_PILLAR = "0x15BEDFC0EF611420"      -- prop_am_club_pillar_01a (6x, default 0xC140012B OFF)
local MODEL_CEILING = "0x07662AEE43C2AC6D"     -- prop_am_club_ceiling_01a (1x, default 0x91782A20 OFF)
local MODEL_STAGE_ARRAY = "0x4AC1A9DBC6A5AA14" -- prop_am_stage_light_array_01a (16x, default 0x2976B356 OFF)
local MODEL_LIGHT_SPO = "0xFE298E86D51474D6"   -- light_spo (14x: 3 giant screens + 11 VU stairs, rt=0x0C98E4B0)
local LIGHT_SPO_RT_HASH = 0x0C98E4B0
local MAX_PIN_RETRIES = 3
local TC_SB01_CLB_1_MAIN = joaat("SB01_CLB_1_MAIN")
local TC_MAIN_STRENGTH = 0.85

local CLUB_PILLAR_COORDS: { FixtureCoord } = {
    { x = 2003.456, y = 1162.153, z = 1.113, label = "pillar_sw" },
    { x = 2003.456, y = 1177.121, z = 1.113, label = "pillar_nw" },
    { x = 2010.456, y = 1162.153, z = 1.113, label = "pillar_sc" },
    { x = 2010.446, y = 1177.146, z = 1.113, label = "pillar_nc" },
    { x = 2017.456, y = 1162.153, z = 1.113, label = "pillar_se" },
    { x = 2017.456, y = 1177.121, z = 1.113, label = "pillar_ne" },
}

local CLUB_CEILING_COORDS: { FixtureCoord } = {
    { x = 2010.471, y = 1169.637, z = 11.608, label = "ceiling_3tier" },
}

local CLUB_STAGE_ARRAY_COORDS: { FixtureCoord } = {
    { x = 2024.540, y = 1164.477, z = 10.052, label = "arr_01" },
    { x = 2023.223, y = 1163.159, z = 10.052, label = "arr_02" },
    { x = 2021.906, y = 1161.843, z = 10.052, label = "arr_03" },
    { x = 1998.776, y = 1161.901, z = 10.052, label = "arr_04" },
    { x = 1996.141, y = 1164.534, z = 10.052, label = "arr_05" },
    { x = 1997.458, y = 1163.219, z = 10.052, label = "arr_06" },
    { x = 1996.193, y = 1174.649, z = 10.052, label = "arr_07" },
    { x = 1998.827, y = 1177.283, z = 10.052, label = "arr_08" },
    { x = 1997.511, y = 1175.967, z = 10.052, label = "arr_09" },
    { x = 2023.233, y = 1175.933, z = 10.052, label = "arr_10" },
    { x = 2024.550, y = 1174.617, z = 10.052, label = "arr_11" },
    { x = 2021.916, y = 1177.251, z = 10.052, label = "arr_12" },
    { x = 2006.856, y = 1180.275, z = 10.052, label = "arr_13" },
    { x = 2006.856, y = 1158.969, z = 10.052, label = "arr_14" },
    { x = 2014.069, y = 1158.993, z = 10.052, label = "arr_15" },
    { x = 2014.070, y = 1180.252, z = 10.052, label = "arr_16" },
}

local CLUB_LIGHT_SPO_COORDS: { FixtureCoord } = {
    -- 3 Giant screens
    { x = 2032.161, y = 1169.615, z = 8.547, label = "screen_01" },
    { x = 2024.000, y = 1169.605, z = 4.779, label = "screen_curved_02" },
    { x = 1999.055, y = 1169.615, z = 3.163, label = "screen_curved_01" },
    -- 11 Glowing VU-meter staircases
    { x = 2003.726, y = 1160.303, z = 1.111, label = "stairs_01_l" },
    { x = 2003.718, y = 1178.939, z = 1.111, label = "stairs_01_r" },
    { x = 2023.828, y = 1174.337, z = 1.111, label = "stairs_02_l" },
    { x = 2023.836, y = 1164.873, z = 1.111, label = "stairs_02_r" },
    { x = 1998.424, y = 1175.738, z = 1.111, label = "stairs_03_l" },
    { x = 1998.425, y = 1164.118, z = 1.111, label = "stairs_03_r" },
    { x = 2003.261, y = 1165.608, z = 1.111, label = "stairs_04_l" },
    { x = 2003.254, y = 1173.635, z = 1.111, label = "stairs_04_r" },
    { x = 2013.944, y = 1180.951, z = 4.176, label = "stairs_05_n" },
    { x = 2013.919, y = 1158.283, z = 4.176, label = "stairs_05_s" },
    { x = 2025.656, y = 1169.667, z = 1.108, label = "stairs_06" },
}

type EoShowPreset = {
    label: string,
    pillars: { number },
    ceiling: { number },
    arrays: { number },
}

local EO_SHOW_PRESETS: { EoShowPreset } = {
    {
        label = "Real Dimez (Mission)",
        pillars = { 0x59B06786, 0xFD016EB8 }, -- le_z_sb01_pillar_*_dimez_01 / _02
        ceiling = { 0xCFA737D7, 0xE21D0971 }, -- le_z_sb01_overhead_*_dimez_01 / _02
        arrays = { 0xBF25A76D, 0x2D26839A },  -- 20000 / 7x20000
    },
    {
        label = "Club VYB B&W (135L)",
        pillars = { 0x8BE17CA4, 0x8BC04185 }, -- bw_fb_01 / _02
        ceiling = { 0x4701C2FF, 0xBB573268 }, -- 135 lights / 79 lights
        arrays = { 0x9F05C742, 0x677F8850 },  -- 12000 / 3x20000
    },
    {
        label = "Real Dimez Static",
        pillars = { 0x59B06786 },
        ceiling = { 0xCFA737D7 },
        arrays = { 0xBF25A76D },
    },
}

local LIGHT_PRESETS: { LightPreset } = {
    {
        label = "Real Dimez Red",
        colors = {
            { 255, 36, 16 }, -- Crimson Red #FF2410
            { 255, 78, 20 }, -- Tangerine #FF4E14
            { 215, 18, 32 }, -- Deep Scarlet #D71220
        },
        strobe_rgb = { 255, 170, 120 },
        speed = 1.0,
        strobe_mode = "bar",
        lgc_beats_per_step = 2,
    },
    {
        label = "Vice Neon",
        colors = {
            { 255, 20, 147 }, -- Magenta #FF1493
            { 0, 229, 255 },  -- Electric Cyan #00E5FF
            { 138, 43, 226 }, -- Deep Violet #8A2BE2
        },
        strobe_rgb = { 220, 245, 255 },
        speed = 1.0,
        strobe_mode = "bar",
        lgc_beats_per_step = 2,
    },
    {
        label = "Miami Sunset",
        colors = {
            { 255, 42, 109 }, -- Hot Pink #FF2A6D
            { 255, 180, 0 },  -- Amber Gold #FFB400
            { 255, 94, 58 },  -- Coral #FF5E3A
        },
        strobe_rgb = { 255, 215, 140 },
        speed = 0.85,
        strobe_mode = "pulse",
        lgc_beats_per_step = 2,
    },
    {
        label = "Cyber Rave",
        colors = {
            { 123, 0, 255 },  -- UV Purple #7B00FF
            { 0, 255, 213 },  -- Acid Cyan #00FFD5
            { 255, 255, 255 },-- Strobe White #FFFFFF
        },
        strobe_rgb = { 255, 255, 255 },
        speed = 2.0,
        strobe_mode = "rave",
        lgc_beats_per_step = 1,
    },
    {
        label = "Deep Lounge",
        colors = {
            { 0, 68, 255 },   -- Sapphire #0044FF
            { 200, 50, 255 }, -- Orchid #C832FF
            { 255, 68, 136 }, -- Warm Rose #FF4488
        },
        strobe_rgb = { 0, 0, 0 },
        speed = 0.45,
        strobe_mode = "off",
        lgc_beats_per_step = 4,
    },
    {
        -- The look of the mission: no fill light on the crowd, blue behind it, purple haze around it.
        label = "Headliners Dark",
        colors = {
            { 20, 90, 255 },  -- Stage blue
            { 140, 20, 200 }, -- Purple
        },
        strobe_rgb = { 0, 0, 0 },
        speed = 0.5,
        strobe_mode = "off",
        lgc_beats_per_step = 4,
        dark = {
            led = { strip = { 255, 0, 120 }, frame = { 110, 0, 52 }, panel = { 210, 0, 255 }, strip_gain = 25, panel_gain = 100 },
            tc = TC_SB01_CLB_1_MAIN, -- the grade of the hall itself: the mission sets no other
            lights = {
                -- All from the stage side, so the crowd is lit from behind.
                { 2020.5, 1169.6, 6.5, 15, 90, 255, 13.0, 300.0, 0.30, slot = "stairs" },
                -- Pink neon along the DJ booth
                { 2019.6, 1166.6, 2.6, 255, 0, 120, 15.0, 1000.0, 0.45, slot = "led" },
                { 2019.6, 1169.7, 2.6, 255, 0, 120, 16.0, 1300.0, 0.45, slot = "led" },
                { 2019.6, 1172.8, 2.6, 255, 0, 120, 15.0, 1000.0, 0.45, slot = "led" },
                -- Pink from the sides (the key lights of the mission)
                { 2013.0, 1178.0, 4.4, 255, 0, 90, 12.0, 700.0, 0.20, slot = "bar" },
                { 2009.0, 1161.2, 4.4, 255, 0, 110, 12.0, 700.0, 0.20, slot = "bar" },
                -- Pools of light wandering over the crowd
                { 2005.0, 1164.8, 4.4, 10, 255, 40, 5.5, 900.0, 0.30, 4.0, 2.5, 0.0, slot = "bar" },
                { 2005.0, 1174.5, 4.4, 10, 255, 40, 5.5, 900.0, 0.30, 4.0, 2.5, 2.6, slot = "bar" },
                { 2013.0, 1166.5, 4.6, 10, 255, 40, 5.5, 900.0, 0.30, 4.0, 3.0, 1.3, slot = "bar" },
                { 2013.0, 1173.0, 4.6, 10, 255, 40, 5.5, 900.0, 0.30, 4.0, 3.0, 3.9, slot = "bar" },
                { 2020.0, 1179.0, 6.8, 150, 20, 200, 14.0, 110.0, 0.0, slot = "pillar" },
                { 2020.0, 1160.0, 6.8, 150, 20, 200, 14.0, 110.0, 0.0, slot = "pillar" },
            },
            smoke = {
                { x = 2021.60, y = 1165.99, z = 1.25, rx = 0.0, ry = 0.0, rz = 90.0, scale = 3.0, alpha = 1.0, rgb = { 1.0, 0.05, 0.50 }, slot = "lamp" },
                { x = 2021.60, y = 1173.23, z = 1.25, rx = 0.0, ry = 0.0, rz = 90.0, scale = 3.0, alpha = 1.0, rgb = { 1.0, 0.05, 0.50 }, slot = "lamp" },
                { x = 2006.00, y = 1163.00, z = 1.30, rx = 0.0, ry = 0.0, rz = 0.0, scale = 5.0, alpha = 1.0, rgb = { 0.45, 0.10, 0.75 }, slot = "pillar" },
                { x = 2006.00, y = 1174.00, z = 1.30, rx = 0.0, ry = 0.0, rz = 180.0, scale = 5.0, alpha = 1.0, rgb = { 0.45, 0.10, 0.75 }, slot = "pillar" },
                { x = 2013.00, y = 1161.00, z = 1.30, rx = 0.0, ry = 0.0, rz = 0.0, scale = 5.0, alpha = 1.0, rgb = { 0.45, 0.10, 0.75 }, slot = "pillar" },
                { x = 2013.00, y = 1176.00, z = 1.30, rx = 0.0, ry = 0.0, rz = 180.0, scale = 5.0, alpha = 1.0, rgb = { 0.45, 0.10, 0.75 }, slot = "pillar" },
                { x = 2000.00, y = 1169.60, z = 1.30, rx = 0.0, ry = 0.0, rz = 270.0, scale = 5.0, alpha = 1.0, rgb = { 0.45, 0.10, 0.75 }, slot = "pillar" },
                { x = 2018.50, y = 1162.80, z = 1.30, rx = 0.0, ry = 0.0, rz = 90.0, scale = 4.0, alpha = 1.0, rgb = { 0.05, 1.0, 0.20 }, slot = "stairs" },
                { x = 2018.50, y = 1176.60, z = 1.30, rx = 0.0, ry = 0.0, rz = 90.0, scale = 4.0, alpha = 1.0, rgb = { 0.05, 1.0, 0.20 }, slot = "stairs" },
            },
        },
    },
}

local LIGHT_BRIGHTNESS_PRESETS: { { label: string, mult: number } } = {
    { label = "Built-in Only (0.0x)", mult = 0.0 },
    { label = "Mission Dark (0.30x)", mult = 0.30 },
    { label = "Balanced (0.60x)", mult = 0.60 },
    { label = "Bright (1.00x)", mult = 1.00 },
}

-- Verified physical lighting fixture positions in GFA_MainHall & GFB_Foyer (sb01_clb_1.ztyp)
local CORNER_RIG_LIGHTS: { { x: number, y: number, z: number } } = {
    { x = 1998.69, y = 1176.12, z = 9.50 }, -- NW corner rig
    { x = 2023.35, y = 1176.06, z = 9.50 }, -- NE corner rig
    { x = 2023.36, y = 1163.05, z = 9.50 }, -- SE corner rig
    { x = 1998.65, y = 1163.08, z = 9.50 }, -- SW corner rig
}

local CENTER_TRUSS_LIGHTS: { { x: number, y: number, z: number } } = {
    { x = 2010.43, y = 1174.50, z = 10.60 }, -- Center-N overhead truss
    { x = 2010.43, y = 1164.80, z = 10.60 }, -- Center-S overhead truss
}

local DANCEFLOOR_WASH_LIGHTS: { { x: number, y: number, z: number } } = {
    { x = 2010.50, y = 1173.00, z = 5.20 }, -- Center-N wash
    { x = 2010.50, y = 1166.20, z = 5.20 }, -- Center-S wash
}

local DJ_RIM_POS = { x = 2020.40, y = 1169.60, z = 3.60 }
local DJ_BACKDROP_LIGHTS: { { x: number, y: number, z: number } } = {
    { x = 2022.60, y = 1166.80, z = 5.40 }, -- Stage backdrop-S uplight
    { x = 2022.60, y = 1172.40, z = 5.40 }, -- Stage backdrop-N uplight
}
local DJ_STROBE_POS = { x = 2018.50, y = 1169.60, z = 5.80 }

local VIP_WING_LIGHTS: { { x: number, y: number, z: number } } = {
    { x = 2008.00, y = 1177.80, z = 2.80 }, -- North VIP booths
    { x = 2008.00, y = 1161.40, z = 2.80 }, -- South VIP booths
}

local UPPER_BALCONY_LIGHTS: { { x: number, y: number, z: number } } = {
    { x = 2011.00, y = 1182.50, z = 6.60 }, -- North upper balcony
    { x = 2011.00, y = 1156.80, z = 6.60 }, -- South upper balcony
}

local BAR_ACCENT_LIGHTS: { { x: number, y: number, z: number } } = {
    { x = 2000.74, y = 1155.50, z = 6.20 }, -- Upper West Bar
    { x = 2017.09, y = 1185.00, z = 6.20 }, -- Upper North Bar
    { x = 2014.46, y = 1155.00, z = 2.50 }, -- Lower South Bar
}

local FOYER_WASH_POS = { x = 1956.73, y = 1152.35, z = 6.40 }

-- Verified physical smoke machines (mint_smoke_machine_sb01_clb1b_01a) + base data.rpf PTFX
local PTFX_FOG_ASSET_HASH = joaat("anm_fog")
local PTFX_FOG_FX_HASH = joaat("anm_fog_machine_dir")
local SMOKE_ALPHA = 0.35
local SMOKE_SCALE = 0.90
local SMOKE_MACHINES: { { x: number, y: number, z: number, rx: number, ry: number, rz: number } } = {
    { x = 2021.60, y = 1165.99, z = 1.25, rx = 0.0, ry = 0.0, rz = 90.0 }, -- South smoke machine
    { x = 2021.60, y = 1173.23, z = 1.25, rx = 0.0, ry = 0.0, rz = 90.0 }, -- North smoke machine
}

-- Verified animation dicts from anim.rpf (clip_prop.rpf, clip_stand.rpf, clip_lean.rpf)
local DICT_DJ = "ambient@scenarios@prop@djbooth@hiphop@male_a@average@base"
local DICT_GUARD = "ambient@scenarios@stand@guard@unarmed@male_a@average@base"
local DICT_BARTENDER_F = "ambient@scenarios@lean@bar@front@dance@rock@med@female_a@average@base"
local DICT_BARTENDER_M = "ambient@scenarios@lean@bar@front@dance@rock@med@male_a@average@base"

local DICT_F_HH_HIGH = "ambient@scenarios@stand@dance@hiphop@high@female_a@average@base"
local DICT_F_HH_MED = "ambient@scenarios@stand@dance@hiphop@med@female_a@average@base"
local DICT_F_HH_SEXY_HIGH = "ambient@scenarios@stand@dance@hiphop@sexy@high@female_a@average@base"
local DICT_F_HH_SEXY_MAX = "ambient@scenarios@stand@dance@hiphop@sexy@max@female_a@average@base"
local DICT_F_HH_SEXY_MED = "ambient@scenarios@stand@dance@hiphop@sexy@med@female_a@average@base"
local DICT_F_LATIN_HIGH = "ambient@scenarios@stand@dance@latin@high@female_a@average@base"
local DICT_F_LATIN_HANDS = "ambient@scenarios@stand@dance@latin@sexy@handsinair@high@female_a@average@base"
local DICT_F_TECHNO_HANDS = "ambient@scenarios@stand@dance@techno@handsinair@high@female_a@average@base"
local DICT_F_TECHNO_MAX = "ambient@scenarios@stand@dance@techno@max@female_a@average@base"
local DICT_F_TWERK = "ambient@scenarios@stand@dance@twerk@female_a@average@base"
local DICT_F_CHEER = "ambient@scenarios@stand@cheer@female_a@average@base"
local DICT_F_RAIL_HH = "ambient@scenarios@lean@railing@front@dance@hiphop@med@female_a@average@base"
local DICT_F_RAIL_SEXY = "ambient@scenarios@lean@railing@front@dance@sexy@female_a@average@base"
local DICT_F_RAIL_TECH = "ambient@scenarios@lean@railing@front@dance@techno@med@female_a@average@base"
local DICT_F_BAR_LEAN = "ambient@scenarios@lean@bar@front@female_a@average@base"
local DICT_F_WAIT = "ambient@scenarios@stand@wait@female_a@average@base"
local DICT_F_HH_LOW = "ambient@scenarios@stand@dance@hiphop@low@female_a@average@base"
local DICT_F_LATIN_LOW = "ambient@scenarios@stand@dance@latin@low@female_a@average@base"
local DICT_F_LATIN_MED = "ambient@scenarios@stand@dance@latin@med@female_a@average@base"
local DICT_F_LATIN_SEXY_H = "ambient@scenarios@stand@dance@latin@sexy@high@female_a@average@base"
local DICT_F_TECHNO_HIGH = "ambient@scenarios@stand@dance@techno@high@female_a@average@base"
local DICT_F_TECHNO_MED = "ambient@scenarios@stand@dance@techno@med@female_a@average@base"
local DICT_F_TECHNO_HMAX = "ambient@scenarios@stand@dance@techno@handsinair@max@female_a@average@base"
local DICT_F_TECHNO_SEXY_H = "ambient@scenarios@stand@dance@techno@sexy@high@female_a@average@base"
local DICT_F_TECHNO_SEXY_M = "ambient@scenarios@stand@dance@techno@sexy@max@female_a@average@base"
local DICT_F_CHEER_B = "ambient@scenarios@stand@cheer@female_b@average@base"
local DICT_F_WAIT_B = "ambient@scenarios@stand@wait@female_b@average@base"
local DICT_F_ARMS = "ambient@scenarios@stand@armscrossed@female_a@average@base"
local DICT_F_RAIL_LEAN = "ambient@scenarios@lean@railing@front@female_a@average@base"
local DICT_F_BAR_BACK = "ambient@scenarios@lean@bar@onback@female_a@average@base"

local DICT_M_HH_HIGH = "ambient@scenarios@stand@dance@hiphop@high@male_a@average@base"
local DICT_M_HH_MED = "ambient@scenarios@stand@dance@hiphop@med@male_a@average@base"
local DICT_M_HH_LOW = "ambient@scenarios@stand@dance@hiphop@low@male_a@average@base"
local DICT_M_HH_SEXY_LOW = "ambient@scenarios@stand@dance@hiphop@sexy@low@male_a@average@base"
local DICT_M_LATIN_MED = "ambient@scenarios@stand@dance@latin@med@male_a@average@base"
local DICT_M_TECHNO_HANDS = "ambient@scenarios@stand@dance@techno@handsinair@high@male_a@average@base"
local DICT_M_CHEER = "ambient@scenarios@stand@cheer@male_a@average@base"
local DICT_M_RAIL_HH = "ambient@scenarios@lean@railing@front@dance@hiphop@med@male_a@average@base"
local DICT_M_RAIL_TECH = "ambient@scenarios@lean@railing@front@dance@techno@med@male_a@average@base"
local DICT_M_BAR_LEAN = "ambient@scenarios@lean@bar@front@male_a@average@base"
local DICT_M_WAIT = "ambient@scenarios@stand@wait@male_a@average@base"
local DICT_M_LATIN_LOW = "ambient@scenarios@stand@dance@latin@low@male_a@average@base"
local DICT_M_LATIN_SEXY_H = "ambient@scenarios@stand@dance@latin@sexy@high@male_a@average@base"
local DICT_M_ROCK_HIGH = "ambient@scenarios@stand@dance@rock@high@male_a@average@base"
local DICT_M_TECHNO_HIGH = "ambient@scenarios@stand@dance@techno@high@male_a@average@base"
local DICT_M_TECHNO_MED = "ambient@scenarios@stand@dance@techno@med@male_a@average@base"
local DICT_M_TECHNO_HMAX = "ambient@scenarios@stand@dance@techno@handsinair@max@male_a@average@base"
local DICT_M_CHEER_B = "ambient@scenarios@stand@cheer@male_b@average@base"
local DICT_M_WAIT_B = "ambient@scenarios@stand@wait@male_b@average@base"
local DICT_M_ARMS = "ambient@scenarios@stand@armscrossed@male_a@average@base"
local DICT_M_RAIL_LEAN = "ambient@scenarios@lean@railing@front@male_a@average@base"
local DICT_M_BAR_BACK = "ambient@scenarios@lean@bar@onback@male_a@average@base"

local CROWD_DENSITIES: { { label: string, max_tier: number, headliners: boolean?, packed: boolean?, native: boolean? } } = {
    { label = "Native Club Crowd (359 points)", max_tier = 0, native = true },
    { label = "Headliners Packed (132)", max_tier = 0, packed = true },
    { label = "Headliners Full (125)", max_tier = 2, headliners = true },
    { label = "Headliners (52)", max_tier = 1, headliners = true },
    { label = "Mission Crowd (120)", max_tier = 3 },
    { label = "Packed (60)", max_tier = 2 },
    { label = "Medium (34)", max_tier = 1 },
}

type CastMember = {
    model: string,
    x: number,
    y: number,
    z: number,
    heading: number,
    tag: string,
    tier: number, -- 1 = Medium (34), 2 = Packed (60), 3 = Mission Crowd (120)
    dict: string,
    clip: string,
    rate: number?, -- playback speed, varied so neighbours do not dance in sync
}

-- 120 3D-verified non-clipping NPCs across DJ booth, dancefloor, VIP wings, overlook, 3 bars, balconies, foyer & queue
local CLUB_CAST: { CastMember } = {
    -- DJ Booth (1)
    { model = "cs_tal_dj_sj", x = 2022.10, y = 1169.40, z = 2.75, heading = 90.0, tag = "dj", tier = 1, dict = DICT_DJ, clip = "base" },

    -- Lower Dancefloor: Front-of-DJ & Center (24) — open wooden floor, zero VIP couch clipping
    { model = "a_f_y_aa_nightlife_sexy_mixed_mid_00", x = 2018.80, y = 1169.60, z = 1.15, heading = 270.0, tag = "dancer", tier = 1, dict = DICT_F_TECHNO_HANDS, clip = "base" },
    { model = "a_f_y_aa_localnightlife_sexy_mixed_mid_00", x = 2018.70, y = 1168.10, z = 1.15, heading = 280.0, tag = "dancer", tier = 1, dict = DICT_F_LATIN_HANDS, clip = "base" },
    { model = "a_f_y_aa_raver_nightlife_mixed_mid_00", x = 2018.70, y = 1171.10, z = 1.15, heading = 255.0, tag = "dancer", tier = 1, dict = DICT_F_TECHNO_MAX, clip = "base" },
    { model = "a_m_y_aa_nightlife_sexy_mixed_mid_00", x = 2018.50, y = 1166.60, z = 1.15, heading = 295.0, tag = "dancer", tier = 1, dict = DICT_M_TECHNO_HANDS, clip = "base" },
    { model = "a_m_y_aa_raver_nightlife_mixed_mid_00", x = 2018.50, y = 1172.60, z = 1.15, heading = 240.0, tag = "dancer", tier = 2, dict = DICT_M_HH_HIGH, clip = "base" },
    { model = "a_f_y_aa_touristglamtwerk_sexy_mixed_mid_00", x = 2018.30, y = 1165.10, z = 1.15, heading = 305.0, tag = "dancer", tier = 2, dict = DICT_F_TWERK, clip = "base" },
    { model = "a_f_y_aa_eccentricraver_nightlife_mixed_mid_00", x = 2018.40, y = 1174.10, z = 1.15, heading = 225.0, tag = "dancer", tier = 2, dict = DICT_F_CHEER, clip = "base" },
    { model = "a_f_x_aa_promotergirl_nightlife_mixed_mid_00", x = 2017.00, y = 1169.00, z = 1.15, heading = 275.0, tag = "dancer", tier = 1, dict = DICT_F_HH_SEXY_MAX, clip = "base" },
    { model = "a_m_y_aa_localnightlife_sexy_mixed_mid_00", x = 2017.00, y = 1170.50, z = 1.15, heading = 260.0, tag = "dancer", tier = 1, dict = DICT_M_HH_HIGH, clip = "base" },
    { model = "a_f_y_aa_sugarbaby_nightlife_mixed_mid_00", x = 2016.20, y = 1168.00, z = 1.15, heading = 285.0, tag = "dancer", tier = 1, dict = DICT_F_HH_SEXY_HIGH, clip = "base" },
    { model = "a_m_x_aa_hiphop_nightlife_mixed_mid_00", x = 2015.80, y = 1171.20, z = 1.15, heading = 250.0, tag = "dancer", tier = 1, dict = DICT_M_HH_MED, clip = "base" },
    { model = "s_f_y_aa_dancernine1nine_00", x = 2015.20, y = 1169.60, z = 1.15, heading = 270.0, tag = "dancer", tier = 2, dict = DICT_F_LATIN_HIGH, clip = "base" },
    { model = "a_f_x_aa_hiphop_nightlife_mixed_mid_00", x = 2014.10, y = 1168.40, z = 1.15, heading = 275.0, tag = "dancer", tier = 1, dict = DICT_F_HH_HIGH, clip = "base" },
    { model = "a_m_y_aa_nightlife_casual_mixed_mid_00", x = 2014.00, y = 1170.80, z = 1.15, heading = 255.0, tag = "dancer", tier = 1, dict = DICT_M_LATIN_MED, clip = "base" },
    { model = "a_f_y_aa_touristglam_sexy_mixed_mid_00", x = 2013.00, y = 1169.60, z = 1.15, heading = 265.0, tag = "dancer", tier = 2, dict = DICT_F_HH_SEXY_HIGH, clip = "base" },
    { model = "a_m_x_aa_altfashion_nightlife_mixed_high_00", x = 2012.60, y = 1168.10, z = 1.15, heading = 310.0, tag = "dancer", tier = 2, dict = DICT_M_TECHNO_HANDS, clip = "base" },
    { model = "a_f_y_aa_localnightlife_casual_mixed_mid_00", x = 2012.30, y = 1171.10, z = 1.15, heading = 235.0, tag = "dancer", tier = 1, dict = DICT_F_LATIN_HANDS, clip = "base" },
    { model = "a_m_y_aa_eccentricraver_nightlife_mixed_mid_00", x = 2011.20, y = 1169.50, z = 1.15, heading = 270.0, tag = "dancer", tier = 2, dict = DICT_M_CHEER, clip = "base" },
    { model = "a_f_y_aa_nightlife_casual_mixed_mid_00", x = 2009.80, y = 1168.30, z = 1.15, heading = 275.0, tag = "dancer", tier = 1, dict = DICT_F_HH_MED, clip = "base" },
    { model = "a_m_y_aa_localnightlife_casual_mixed_mid_00", x = 2009.60, y = 1170.80, z = 1.15, heading = 255.0, tag = "dancer", tier = 2, dict = DICT_M_HH_MED, clip = "base" },
    { model = "s_f_y_aa_dancernine1ninecuban_00", x = 2008.30, y = 1169.50, z = 1.15, heading = 270.0, tag = "dancer", tier = 1, dict = DICT_F_LATIN_HIGH, clip = "base" },
    { model = "a_m_y_aa_touristeuro_nightlife_mixed_mid_00", x = 2007.20, y = 1168.20, z = 1.15, heading = 285.0, tag = "dancer", tier = 2, dict = DICT_M_HH_HIGH, clip = "base" },
    { model = "a_f_x_aa_localrefined_nightlife_mixed_high_00", x = 2007.20, y = 1170.90, z = 1.15, heading = 255.0, tag = "dancer", tier = 2, dict = DICT_F_HH_SEXY_MED, clip = "base" },
    { model = "a_m_y_aa_nightclubpromoter_mixed_mixed_mid_00", x = 2006.80, y = 1169.50, z = 1.15, heading = 270.0, tag = "dancer", tier = 1, dict = DICT_M_HH_SEXY_LOW, clip = "base" },

    -- Lower VIP Wings (6) & West Raised Overlook Platform Z=2.05 (2)
    { model = "a_f_y_aa_sugarbaby_casual_mixed_mid_00", x = 2015.40, y = 1175.10, z = 1.15, heading = 210.0, tag = "vip_n", tier = 1, dict = DICT_F_HH_SEXY_MED, clip = "base" },
    { model = "a_m_m_aa_bigshot_nightlife_mixed_high_00", x = 2013.60, y = 1175.10, z = 1.15, heading = 225.0, tag = "vip_n", tier = 1, dict = DICT_M_HH_LOW, clip = "base" },
    { model = "a_f_y_aa_touriststreetglamrefined_mixed_mixed_mid_00", x = 2007.50, y = 1175.10, z = 1.15, heading = 240.0, tag = "vip_n", tier = 2, dict = DICT_F_HH_MED, clip = "base" },
    { model = "a_m_x_aa_internationalbros_nightlife_mixed_mid_00", x = 2015.40, y = 1164.10, z = 1.15, heading = 325.0, tag = "vip_s", tier = 1, dict = DICT_M_HH_MED, clip = "base" },
    { model = "a_f_x_aa_tourist_nightlife_mixed_mid_00", x = 2013.40, y = 1164.10, z = 1.15, heading = 315.0, tag = "vip_s", tier = 2, dict = DICT_F_HH_SEXY_MED, clip = "base" },
    { model = "a_m_y_aa_touristglam_casual_mixed_mid_00", x = 2007.50, y = 1164.10, z = 1.15, heading = 300.0, tag = "vip_s", tier = 2, dict = DICT_M_HH_LOW, clip = "base" },
    { model = "a_f_y_aa_nightlife_sexy_mixed_mid_00", x = 2002.50, y = 1167.80, z = 2.05, heading = 275.0, tag = "overlook", tier = 1, dict = DICT_F_RAIL_SEXY, clip = "base" },
    { model = "a_m_y_aa_touristglamrefined_mixed_mixed_mid_00", x = 2002.50, y = 1171.40, z = 2.05, heading = 265.0, tag = "overlook", tier = 2, dict = DICT_M_RAIL_HH, clip = "base" },

    -- Lower South Bar: Bartender behind counter + 2 Patrons (3)
    { model = "s_f_y_aa_bartendernine1nine_00", x = 2014.40, y = 1154.10, z = 1.15, heading = 0.0, tag = "bartender", tier = 1, dict = DICT_BARTENDER_F, clip = "base" },
    { model = "a_m_y_aa_localnightlife_casual_mixed_mid_00", x = 2013.60, y = 1157.00, z = 1.15, heading = 180.0, tag = "bar_s", tier = 2, dict = DICT_M_BAR_LEAN, clip = "base" },
    { model = "a_f_y_aa_nightlife_casual_mixed_mid_00", x = 2015.40, y = 1157.00, z = 1.15, heading = 180.0, tag = "bar_s", tier = 2, dict = DICT_F_BAR_LEAN, clip = "base" },

    -- Upper Mezzanine: Upper West Bar, Upper North Bar & 3 Overlook Balconies (12)
    { model = "s_f_x_aa_bartendergeneralsexy_00", x = 2000.80, y = 1154.80, z = 4.75, heading = 340.0, tag = "bartender", tier = 1, dict = DICT_BARTENDER_F, clip = "base" },
    { model = "a_m_m_aa_bigshot_nightlife_mixed_high_00", x = 1998.80, y = 1158.30, z = 4.75, heading = 160.0, tag = "upper_bar", tier = 1, dict = DICT_M_BAR_LEAN, clip = "base" },
    { model = "s_m_x_aa_bartenderdive_00", x = 2016.40, y = 1186.10, z = 4.75, heading = 165.0, tag = "bartender", tier = 1, dict = DICT_BARTENDER_M, clip = "base" },
    { model = "a_f_x_aa_localrefined_nightlife_mixed_high_00", x = 2015.50, y = 1183.10, z = 4.75, heading = 345.0, tag = "upper_bar", tier = 2, dict = DICT_F_BAR_LEAN, clip = "base" },
    { model = "a_f_y_aa_localnightlife_sexy_mixed_mid_00", x = 2013.20, y = 1178.10, z = 4.21, heading = 195.0, tag = "balcony_n", tier = 1, dict = DICT_F_RAIL_HH, clip = "base" },
    { model = "a_m_x_aa_hiphop_nightlife_mixed_mid_00", x = 2014.30, y = 1178.30, z = 4.21, heading = 185.0, tag = "balcony_n", tier = 1, dict = DICT_M_RAIL_TECH, clip = "base" },
    { model = "a_f_y_aa_raver_nightlife_mixed_mid_00", x = 2015.40, y = 1179.00, z = 4.21, heading = 210.0, tag = "balcony_n", tier = 2, dict = DICT_F_CHEER, clip = "base" },
    { model = "a_f_y_aa_touristglam_sexy_mixed_mid_00", x = 2013.20, y = 1161.10, z = 4.21, heading = 345.0, tag = "balcony_s", tier = 1, dict = DICT_F_RAIL_SEXY, clip = "base" },
    { model = "a_m_x_aa_altfashion_nightlife_mixed_high_00", x = 2014.30, y = 1160.90, z = 4.21, heading = 355.0, tag = "balcony_s", tier = 1, dict = DICT_M_RAIL_HH, clip = "base" },
    { model = "a_m_y_aa_nightlife_sexy_mixed_mid_00", x = 2015.40, y = 1160.20, z = 4.21, heading = 330.0, tag = "balcony_s", tier = 2, dict = DICT_M_CHEER, clip = "base" },
    { model = "a_f_x_aa_promotergirl_nightlife_mixed_mid_00", x = 1998.60, y = 1166.80, z = 4.75, heading = 270.0, tag = "balcony_w", tier = 2, dict = DICT_F_RAIL_TECH, clip = "base" },
    { model = "a_m_y_aa_touristeuro_nightlife_mixed_mid_00", x = 1998.60, y = 1172.20, z = 4.75, heading = 270.0, tag = "balcony_w", tier = 2, dict = DICT_M_RAIL_TECH, clip = "base" },

    -- GFB Foyer: Indoor Bouncer + 4 Lounge / Entry Guests (5)
    { model = "s_m_x_aa_bouncerlow_00", x = 1967.80, y = 1162.80, z = 4.75, heading = 110.0, tag = "bouncer", tier = 1, dict = DICT_GUARD, clip = "base" },
    { model = "a_f_y_aa_nightlife_casual_mixed_mid_00", x = 1948.50, y = 1154.00, z = 4.21, heading = 265.0, tag = "foyer", tier = 1, dict = DICT_F_WAIT, clip = "base" },
    { model = "a_m_y_aa_nightlife_casual_mixed_mid_00", x = 1949.60, y = 1155.80, z = 4.21, heading = 250.0, tag = "foyer", tier = 2, dict = DICT_M_WAIT, clip = "base" },
    { model = "a_f_x_aa_tourist_nightlife_mixed_mid_00", x = 1958.20, y = 1157.50, z = 4.75, heading = 240.0, tag = "foyer", tier = 2, dict = DICT_F_HH_MED, clip = "base" },
    { model = "a_m_x_aa_tourist_nightlife_mixed_mid_00", x = 1960.00, y = 1156.80, z = 4.75, heading = 45.0, tag = "foyer", tier = 2, dict = DICT_M_WAIT, clip = "base" },

    -- Street Entrance: 2 Front Bouncers + 5 Queue Guests (7)
    { model = "s_m_m_aa_bouncerhigh_00", x = 1939.60, y = 1151.80, z = 4.18, heading = 90.0, tag = "bouncer", tier = 1, dict = DICT_GUARD, clip = "base" },
    { model = "s_m_m_aa_bouncerhigh_00", x = 1939.60, y = 1157.80, z = 4.18, heading = 90.0, tag = "bouncer", tier = 1, dict = DICT_GUARD, clip = "base" },
    { model = "a_f_y_aa_localnightlife_casual_mixed_mid_00", x = 1936.80, y = 1153.20, z = 4.18, heading = 270.0, tag = "queue", tier = 1, dict = DICT_F_WAIT, clip = "base" },
    { model = "a_m_y_aa_localnightlife_sexy_mixed_mid_00", x = 1936.80, y = 1154.80, z = 4.18, heading = 275.0, tag = "queue", tier = 1, dict = DICT_M_HH_LOW, clip = "base" },
    { model = "a_f_x_aa_hiphop_nightlife_mixed_mid_00", x = 1936.90, y = 1156.50, z = 4.18, heading = 265.0, tag = "queue", tier = 1, dict = DICT_F_HH_MED, clip = "base" },
    { model = "a_m_y_aa_eccentricraver_nightlife_mixed_mid_00", x = 1935.20, y = 1154.00, z = 4.18, heading = 270.0, tag = "queue", tier = 2, dict = DICT_M_WAIT, clip = "base" },
    { model = "a_f_y_aa_sugarbaby_nightlife_mixed_mid_00", x = 1935.20, y = 1155.80, z = 4.18, heading = 260.0, tag = "queue", tier = 2, dict = DICT_F_WAIT, clip = "base" },

    -- Tier 3: dancer (+30 -> 54 total)
    { model = "a_f_y_aa_nightlife_sexy_mixed_mid_00", x = 2006.25, y = 1171.96, z = 1.15, heading = 282.2, tag = "dancer", tier = 3, dict = DICT_F_TECHNO_HANDS, clip = "base" },
    { model = "a_m_y_aa_nightlife_sexy_mixed_mid_00", x = 2011.15, y = 1167.88, z = 1.15, heading = 299.4, tag = "dancer", tier = 3, dict = DICT_M_TECHNO_HANDS, clip = "base" },
    { model = "a_f_y_aa_localnightlife_sexy_mixed_mid_00", x = 2005.90, y = 1168.56, z = 1.15, heading = 294.3, tag = "dancer", tier = 3, dict = DICT_F_TECHNO_HMAX, clip = "base" },
    { model = "a_m_y_aa_localnightlife_sexy_mixed_mid_00", x = 2010.80, y = 1171.28, z = 1.15, heading = 268.0, tag = "dancer", tier = 3, dict = DICT_M_TECHNO_HMAX, clip = "base" },
    { model = "a_f_y_aa_raver_nightlife_mixed_mid_00", x = 2008.00, y = 1167.20, z = 1.15, heading = 272.3, tag = "dancer", tier = 3, dict = DICT_F_TECHNO_HIGH, clip = "base" },
    { model = "a_f_x_aa_promotergirl_nightlife_mixed_mid_00", x = 2014.30, y = 1167.20, z = 1.15, heading = 265.4, tag = "dancer", tier = 3, dict = DICT_F_TECHNO_MED, clip = "base" },
    { model = "a_m_y_aa_raver_nightlife_mixed_mid_00", x = 2017.45, y = 1167.88, z = 1.15, heading = 296.2, tag = "dancer", tier = 3, dict = DICT_M_TECHNO_HIGH, clip = "base" },
    { model = "a_f_y_aa_sugarbaby_nightlife_mixed_mid_00", x = 2006.60, y = 1167.20, z = 1.15, heading = 292.4, tag = "dancer", tier = 3, dict = DICT_F_TECHNO_SEXY_H, clip = "base" },
    { model = "a_m_x_aa_hiphop_nightlife_mixed_mid_00", x = 2019.30, y = 1164.50, z = 1.15, heading = 337.8, tag = "dancer", tier = 3, dict = DICT_M_TECHNO_MED, clip = "base" },
    { model = "a_f_x_aa_hiphop_nightlife_mixed_mid_00", x = 2007.65, y = 1171.96, z = 1.15, heading = 260.3, tag = "dancer", tier = 3, dict = DICT_F_TECHNO_SEXY_M, clip = "base" },
    { model = "a_f_y_aa_localnightlife_casual_mixed_mid_00", x = 2010.10, y = 1167.20, z = 1.15, heading = 273.9, tag = "dancer", tier = 3, dict = DICT_F_TECHNO_MAX, clip = "base" },
    { model = "a_m_y_aa_nightlife_casual_mixed_mid_00", x = 2008.35, y = 1170.60, z = 1.15, heading = 265.4, tag = "dancer", tier = 3, dict = DICT_M_LATIN_SEXY_H, clip = "base" },
    { model = "a_f_y_aa_nightlife_casual_mixed_mid_00", x = 2019.30, y = 1165.94, z = 1.15, heading = 300.8, tag = "dancer", tier = 3, dict = DICT_F_LATIN_HANDS, clip = "base" },
    { model = "a_m_y_aa_localnightlife_casual_mixed_mid_00", x = 2008.70, y = 1168.56, z = 1.15, heading = 253.0, tag = "dancer", tier = 3, dict = DICT_M_LATIN_MED, clip = "base" },
    { model = "a_f_y_aa_eccentricraver_nightlife_mixed_mid_00", x = 2010.10, y = 1169.92, z = 1.15, heading = 247.0, tag = "dancer", tier = 3, dict = DICT_F_LATIN_HIGH, clip = "base" },
    { model = "a_f_x_aa_localrefined_nightlife_mixed_high_00", x = 2017.90, y = 1171.70, z = 1.15, heading = 235.4, tag = "dancer", tier = 3, dict = DICT_F_LATIN_SEXY_H, clip = "base" },
    { model = "a_m_x_aa_altfashion_nightlife_mixed_high_00", x = 2006.25, y = 1170.60, z = 1.15, heading = 266.0, tag = "dancer", tier = 3, dict = DICT_M_LATIN_LOW, clip = "base" },
    { model = "a_f_y_aa_touristglam_sexy_mixed_mid_00", x = 2017.80, y = 1169.92, z = 1.15, heading = 257.4, tag = "dancer", tier = 3, dict = DICT_F_LATIN_MED, clip = "base" },
    { model = "a_m_y_aa_eccentricraver_nightlife_mixed_mid_00", x = 2019.30, y = 1173.14, z = 1.15, heading = 210.6, tag = "dancer", tier = 3, dict = DICT_M_HH_HIGH, clip = "base" },
    { model = "a_f_y_aa_touristglamtwerk_sexy_mixed_mid_00", x = 2019.30, y = 1167.38, z = 1.15, heading = 314.1, tag = "dancer", tier = 3, dict = DICT_F_LATIN_LOW, clip = "base" },
    { model = "a_f_y_aa_sugarbaby_casual_mixed_mid_00", x = 2014.30, y = 1169.92, z = 1.15, heading = 280.9, tag = "dancer", tier = 3, dict = DICT_F_HH_HIGH, clip = "base" },
    { model = "a_m_y_aa_touristeuro_nightlife_mixed_mid_00", x = 2019.30, y = 1168.82, z = 1.15, heading = 262.7, tag = "dancer", tier = 3, dict = DICT_M_HH_MED, clip = "base" },
    { model = "a_f_x_aa_tourist_nightlife_mixed_mid_00", x = 2016.05, y = 1169.24, z = 1.15, heading = 265.5, tag = "dancer", tier = 3, dict = DICT_F_HH_MED, clip = "base" },
    { model = "a_m_y_aa_nightclubpromoter_mixed_mixed_mid_00", x = 2017.90, y = 1168.82, z = 1.15, heading = 272.2, tag = "dancer", tier = 3, dict = DICT_M_HH_LOW, clip = "base" },
    { model = "a_f_y_aa_hiphopbeachparty_mixed_mixed_mid_00", x = 2015.00, y = 1168.56, z = 1.15, heading = 291.5, tag = "dancer", tier = 3, dict = DICT_F_HH_LOW, clip = "base" },
    { model = "s_f_y_aa_dancernine1nine_00", x = 2017.90, y = 1165.94, z = 1.15, heading = 310.3, tag = "dancer", tier = 3, dict = DICT_F_HH_SEXY_HIGH, clip = "base" },
    { model = "a_m_m_aa_bigshot_nightlife_mixed_high_00", x = 2012.20, y = 1169.92, z = 1.15, heading = 288.6, tag = "dancer", tier = 3, dict = DICT_M_HH_SEXY_LOW, clip = "base" },
    { model = "s_f_y_aa_dancernine1ninecuban_00", x = 2019.30, y = 1171.70, z = 1.15, heading = 252.8, tag = "dancer", tier = 3, dict = DICT_F_HH_SEXY_MAX, clip = "base" },
    { model = "a_m_x_aa_internationalbros_nightlife_mixed_mid_00", x = 2019.30, y = 1170.26, z = 1.15, heading = 254.8, tag = "dancer", tier = 3, dict = DICT_M_ROCK_HIGH, clip = "base" },
    { model = "s_f_x_aa_djtechno_nightlife_mixed_mid_00", x = 2017.90, y = 1173.14, z = 1.15, heading = 243.1, tag = "dancer", tier = 3, dict = DICT_F_HH_SEXY_MED, clip = "base" },
    -- Tier 3: vip_n (+4)
    { model = "a_f_y_aa_nightlife_sexy_mixed_mid_00", x = 2010.39, y = 1175.05, z = 1.15, heading = 251.6, tag = "vip_n", tier = 3, dict = DICT_F_LATIN_MED, clip = "base" },
    { model = "a_m_y_aa_touristglam_casual_mixed_mid_00", x = 2005.20, y = 1174.60, z = 1.15, heading = 260.2, tag = "vip_n", tier = 3, dict = DICT_M_HH_LOW, clip = "base" },
    { model = "a_f_y_aa_localnightlife_sexy_mixed_mid_00", x = 2017.10, y = 1175.50, z = 1.15, heading = 226.8, tag = "vip_n", tier = 3, dict = DICT_F_TECHNO_MED, clip = "base" },
    { model = "a_m_y_aa_touristglamrefined_mixed_mixed_mid_00", x = 2019.20, y = 1175.50, z = 1.15, heading = 205.8, tag = "vip_n", tier = 3, dict = DICT_M_HH_MED, clip = "base" },
    -- Tier 3: vip_s (+4)
    { model = "a_f_y_aa_raver_nightlife_mixed_mid_00", x = 2010.39, y = 1163.65, z = 1.15, heading = 289.5, tag = "vip_s", tier = 3, dict = DICT_F_CHEER_B, clip = "base" },
    { model = "a_f_x_aa_promotergirl_nightlife_mixed_mid_00", x = 2005.20, y = 1163.20, z = 1.15, heading = 276.4, tag = "vip_s", tier = 3, dict = DICT_F_HH_SEXY_MED, clip = "base" },
    { model = "a_m_x_aa_tourist_nightlife_mixed_mid_00", x = 2017.39, y = 1163.65, z = 1.15, heading = 314.2, tag = "vip_s", tier = 3, dict = DICT_M_LATIN_LOW, clip = "base" },
    { model = "a_f_y_aa_sugarbaby_nightlife_mixed_mid_00", x = 2008.70, y = 1163.20, z = 1.15, heading = 309.2, tag = "vip_s", tier = 3, dict = DICT_F_HH_MED, clip = "base" },
    -- Tier 3: overlook (+2 at Z=2.05)
    { model = "a_m_y_aa_hiphopbeachparty_mixed_mixed_mid_00", x = 2001.80, y = 1165.80, z = 2.05, heading = 280.3, tag = "overlook", tier = 3, dict = DICT_M_CHEER_B, clip = "base" },
    { model = "a_f_x_aa_hiphop_nightlife_mixed_mid_00", x = 2003.30, y = 1169.40, z = 2.05, heading = 291.3, tag = "overlook", tier = 3, dict = DICT_F_RAIL_LEAN, clip = "base" },
    -- Tier 3: bar_s (+2)
    { model = "a_f_y_aa_localnightlife_casual_mixed_mid_00", x = 2017.79, y = 1158.40, z = 1.15, heading = 132.4, tag = "bar_s", tier = 3, dict = DICT_F_BAR_LEAN, clip = "base" },
    { model = "a_m_y_aa_clubgay_nightlife_mixed_mid_00", x = 2011.49, y = 1158.40, z = 1.15, heading = 223.2, tag = "bar_s", tier = 3, dict = DICT_M_BAR_BACK, clip = "base" },
    -- Tier 3: upper_bar (+4: 2 West, 2 North)
    { model = "a_f_y_aa_nightlife_casual_mixed_mid_00", x = 2003.70, y = 1157.80, z = 4.75, heading = 115.8, tag = "upper_bar", tier = 3, dict = DICT_F_BAR_BACK, clip = "base" },
    { model = "a_m_y_aa_clubgaycasual_nightlife_mixed_mid_00", x = 1996.50, y = 1159.00, z = 4.75, heading = 238.8, tag = "upper_bar", tier = 3, dict = DICT_M_WAIT_B, clip = "base" },
    { model = "a_f_y_aa_eccentricraver_nightlife_mixed_mid_00", x = 2019.24, y = 1182.70, z = 4.75, heading = 57.6, tag = "upper_bar", tier = 3, dict = DICT_F_WAIT_B, clip = "base" },
    { model = "a_f_x_aa_localrefined_nightlife_mixed_high_00", x = 2012.50, y = 1183.20, z = 4.75, heading = 288.4, tag = "upper_bar", tier = 3, dict = DICT_F_BAR_LEAN, clip = "base" },
    -- Tier 3: balcony_n (+2 at Z=4.21)
    { model = "s_m_x_aa_djtechno_nightlife_mixed_mid_00", x = 2013.50, y = 1180.20, z = 4.21, heading = 182.7, tag = "balcony_n", tier = 3, dict = DICT_M_RAIL_LEAN, clip = "base" },
    { model = "a_f_y_aa_touristglam_sexy_mixed_mid_00", x = 2015.00, y = 1177.20, z = 4.21, heading = 172.6, tag = "balcony_n", tier = 3, dict = DICT_F_RAIL_LEAN, clip = "base" },
    -- Tier 3: balcony_s (+2 at Z=4.21)
    { model = "a_m_y_aa_nightlife_sexy_mixed_mid_00", x = 2013.50, y = 1158.80, z = 4.21, heading = 357.3, tag = "balcony_s", tier = 3, dict = DICT_M_CHEER_B, clip = "base" },
    { model = "a_f_y_aa_touristglamtwerk_sexy_mixed_mid_00", x = 2015.00, y = 1161.80, z = 4.21, heading = 7.4, tag = "balcony_s", tier = 3, dict = DICT_F_CHEER_B, clip = "base" },
    -- Tier 3: balcony_w (+3 at Z=4.75)
    { model = "a_f_y_aa_sugarbaby_casual_mixed_mid_00", x = 1997.40, y = 1163.00, z = 4.75, heading = 291.4, tag = "balcony_w", tier = 3, dict = DICT_F_RAIL_HH, clip = "base" },
    { model = "a_m_y_aa_localnightlife_sexy_mixed_mid_00", x = 1997.40, y = 1175.60, z = 4.75, heading = 249.8, tag = "balcony_w", tier = 3, dict = DICT_M_RAIL_HH, clip = "base" },
    { model = "a_f_x_aa_tourist_nightlife_mixed_mid_00", x = 1997.61, y = 1169.30, z = 4.75, heading = 270.7, tag = "balcony_w", tier = 3, dict = DICT_F_RAIL_SEXY, clip = "base" },
    -- Tier 3: foyer (+4 from real sb_01_hotel_lobby.zmt & verified lobby floor)
    { model = "a_m_y_aa_raver_nightlife_mixed_mid_00", x = 1950.50, y = 1153.20, z = 4.21, heading = 295.5, tag = "foyer", tier = 3, dict = DICT_M_WAIT_B, clip = "base" },
    { model = "a_f_y_aa_hiphopbeachparty_mixed_mixed_mid_00", x = 1947.47, y = 1155.29, z = 4.21, heading = 287.7, tag = "foyer", tier = 3, dict = DICT_F_WAIT, clip = "base" },
    { model = "s_f_y_aa_dancernine1nine_00", x = 1963.24, y = 1152.31, z = 4.82, heading = 326.4, tag = "foyer", tier = 3, dict = DICT_F_WAIT_B, clip = "base" },
    { model = "a_m_x_aa_hiphop_nightlife_mixed_mid_00", x = 1957.12, y = 1152.49, z = 4.75, heading = 307.9, tag = "foyer", tier = 3, dict = DICT_M_ARMS, clip = "base" },
    -- Tier 3: queue (+3)
    { model = "s_f_y_aa_dancernine1ninecuban_00", x = 1932.40, y = 1154.40, z = 4.18, heading = 270.0, tag = "queue", tier = 3, dict = DICT_F_ARMS, clip = "base" },
    { model = "a_m_y_aa_nightlife_casual_mixed_mid_00", x = 1933.90, y = 1156.90, z = 4.18, heading = 270.0, tag = "queue", tier = 3, dict = DICT_M_HH_LOW, clip = "base" },
    { model = "s_f_x_aa_djtechno_nightlife_mixed_mid_00", x = 1932.50, y = 1156.00, z = 4.18, heading = 270.0, tag = "queue", tier = 3, dict = DICT_F_HH_LOW, clip = "base" },
}

-- Headliners party guests, generated from the mission script layout (clublaunchparty.zmt, 26 stages).
-- tier 1 = its busiest stage (52), tier 2 = every other distinct guest position of the mission (125 total).
-- Positions and headings are the mission's; story characters are left out and clips are picked by zone.
-- The mission's m_clb_party_* models always spawn in one default outfit here, so each appears once and the
-- other slots use nightlife models, which pick random outfits from the same set the mission uses.
local HEADLINERS_CAST: { CastMember } = {
    { model = "cs_tal_dj_sj", x = 2022.26, y = 1169.62, z = 1.87, heading = 90.0, tag = "dj", tier = 1, dict = DICT_DJ, clip = "base", rate = 0.93 },
    { model = "a_m_y_aa_nightlife_sexy_mixed_mid_00", x = 2007.75, y = 1168.65, z = 1.15, heading = 281.7, tag = "dancer", tier = 1, dict = DICT_M_TECHNO_HANDS, clip = "base", rate = 1.00 },
    { model = "m_clb_party_f_00", x = 2007.24, y = 1162.78, z = 1.15, heading = 300.0, tag = "dancer", tier = 1, dict = DICT_F_TECHNO_HANDS, clip = "base", rate = 1.07 },
    { model = "a_f_y_aa_nightlife_sexy_mixed_mid_00", x = 2024.64, y = 1170.82, z = 4.75, heading = 65.5, tag = "dancer", tier = 1, dict = DICT_F_HH_HIGH, clip = "base", rate = 0.99 },
    { model = "a_f_y_aa_localnightlife_sexy_mixed_mid_00", x = 2024.61, y = 1169.41, z = 4.75, heading = 91.9, tag = "dancer", tier = 1, dict = DICT_F_LATIN_HANDS, clip = "base", rate = 1.06 },
    { model = "a_m_y_aa_clubgay_nightlife_mixed_mid_00", x = 2015.76, y = 1178.85, z = 4.21, heading = 327.0, tag = "dancer", tier = 1, dict = DICT_M_HH_HIGH, clip = "base", rate = 0.98 },
    { model = "a_m_y_aa_nightlife_sexy_mixed_mid_00", x = 2012.11, y = 1171.15, z = 1.15, heading = 281.7, tag = "dancer", tier = 1, dict = DICT_M_CHEER, clip = "base", rate = 1.05 },
    { model = "a_f_y_aa_nightlife_casual_mixed_mid_00", x = 2013.17, y = 1162.76, z = 1.15, heading = 63.9, tag = "dancer", tier = 1, dict = DICT_F_HH_SEXY_HIGH, clip = "base", rate = 0.97 },
    { model = "a_f_y_aa_sugarbaby_nightlife_mixed_mid_00", x = 2024.49, y = 1169.92, z = 4.75, heading = 51.8, tag = "dancer", tier = 1, dict = DICT_F_TECHNO_MAX, clip = "base", rate = 1.04 },
    { model = "a_m_y_aa_clubgay_nightlife_mixed_mid_00", x = 2012.17, y = 1180.11, z = 4.67, heading = 232.7, tag = "dancer", tier = 1, dict = DICT_M_HH_MED, clip = "base", rate = 0.96 },
    { model = "a_f_y_aa_localnightlife_sexy_mixed_mid_00", x = 2018.56, y = 1166.49, z = 1.15, heading = 0.0, tag = "dancer", tier = 1, dict = DICT_F_HH_MED, clip = "base", rate = 1.03 },
    { model = "a_m_y_aa_nightlife_sexy_mixed_mid_00", x = 2012.15, y = 1168.27, z = 1.15, heading = 281.7, tag = "dancer", tier = 1, dict = DICT_M_TECHNO_HIGH, clip = "base", rate = 0.95 },
    { model = "m_clb_party_m_00", x = 2022.08, y = 1171.61, z = 1.87, heading = 103.4, tag = "stage", tier = 1, dict = DICT_M_CHEER, clip = "base", rate = 1.02 },
    { model = "a_m_y_aa_localnightlife_sexy_mixed_mid_00", x = 2018.38, y = 1167.26, z = 1.15, heading = 0.0, tag = "dancer", tier = 1, dict = DICT_M_LATIN_MED, clip = "base", rate = 0.94 },
    { model = "a_f_y_aa_localnightlife_casual_mixed_mid_00", x = 2024.98, y = 1170.06, z = 4.75, heading = 104.6, tag = "dancer", tier = 1, dict = DICT_F_LATIN_HIGH, clip = "base", rate = 1.01 },
    { model = "a_m_y_aa_nightlife_casual_mixed_mid_00", x = 2018.64, y = 1172.01, z = 1.15, heading = 89.0, tag = "dancer", tier = 1, dict = DICT_M_HH_LOW, clip = "base", rate = 0.93 },
    { model = "a_f_y_aa_raver_nightlife_mixed_mid_00", x = 2015.09, y = 1163.01, z = 1.15, heading = 63.9, tag = "dancer", tier = 1, dict = DICT_F_HH_SEXY_MED, clip = "base", rate = 1.00 },
    { model = "a_m_y_aa_nightlife_sexy_mixed_mid_00", x = 2012.52, y = 1170.51, z = 1.15, heading = 281.7, tag = "dancer", tier = 1, dict = DICT_M_TECHNO_HMAX, clip = "base", rate = 1.07 },
    { model = "a_m_y_aa_localnightlife_sexy_mixed_mid_00", x = 2019.21, y = 1171.57, z = 1.15, heading = 89.0, tag = "dancer", tier = 1, dict = DICT_M_ROCK_HIGH, clip = "base", rate = 0.99 },
    { model = "a_f_y_aa_nightlife_sexy_mixed_mid_00", x = 2011.98, y = 1170.18, z = 1.15, heading = 281.7, tag = "dancer", tier = 1, dict = DICT_F_TECHNO_HIGH, clip = "base", rate = 1.06 },
    { model = "a_m_y_aa_nightlife_sexy_mixed_mid_00", x = 2008.83, y = 1167.94, z = 1.15, heading = 312.6, tag = "dancer", tier = 1, dict = DICT_M_CHEER_B, clip = "base", rate = 0.98 },
    { model = "a_m_y_aa_nightlife_casual_mixed_mid_00", x = 2018.89, y = 1168.03, z = 1.15, heading = 315.6, tag = "dancer", tier = 1, dict = DICT_M_HH_SEXY_LOW, clip = "base", rate = 1.05 },
    { model = "a_m_y_aa_nightlife_sexy_mixed_mid_00", x = 2012.49, y = 1169.47, z = 1.15, heading = 281.7, tag = "dancer", tier = 1, dict = DICT_M_TECHNO_MED, clip = "base", rate = 0.97 },
    { model = "a_m_y_aa_localnightlife_sexy_mixed_mid_00", x = 2019.05, y = 1172.98, z = 1.15, heading = 184.1, tag = "dancer", tier = 1, dict = DICT_M_LATIN_SEXY_H, clip = "base", rate = 1.04 },
    { model = "a_f_y_aa_touristglam_sexy_mixed_mid_00", x = 2019.22, y = 1172.04, z = 1.15, heading = 89.0, tag = "dancer", tier = 1, dict = DICT_F_CHEER, clip = "base", rate = 0.96 },
    { model = "a_f_x_aa_hiphop_nightlife_mixed_mid_00", x = 2013.90, y = 1162.93, z = 1.15, heading = 63.9, tag = "dancer", tier = 1, dict = DICT_F_LATIN_SEXY_H, clip = "base", rate = 1.03 },
    { model = "a_f_x_aa_localrefined_nightlife_mixed_high_00", x = 2014.58, y = 1162.93, z = 1.15, heading = 63.9, tag = "dancer", tier = 1, dict = DICT_F_TECHNO_SEXY_H, clip = "base", rate = 0.95 },
    { model = "s_m_x_aa_bartenderdive_00", x = 2015.71, y = 1185.99, z = 4.75, heading = 162.6, tag = "bar", tier = 1, dict = DICT_BARTENDER_M, clip = "base", rate = 1.02 },
    { model = "a_f_y_aa_localnightlife_sexy_mixed_mid_00", x = 2018.40, y = 1173.37, z = 1.15, heading = 184.1, tag = "dancer", tier = 1, dict = DICT_F_HH_SEXY_MAX, clip = "base", rate = 0.94 },
    { model = "a_m_y_aa_localnightlife_sexy_mixed_mid_00", x = 2019.35, y = 1166.99, z = 1.15, heading = 0.0, tag = "dancer", tier = 1, dict = DICT_M_TECHNO_HANDS, clip = "base", rate = 1.01 },
    { model = "a_m_y_aa_touristeuro_nightlife_mixed_mid_00", x = 2008.11, y = 1167.66, z = 1.15, heading = 281.7, tag = "dancer", tier = 1, dict = DICT_M_HH_HIGH, clip = "base", rate = 0.93 },
    { model = "a_m_y_aa_clubgay_nightlife_mixed_mid_00", x = 2011.82, y = 1179.55, z = 4.67, heading = 229.9, tag = "dancer", tier = 1, dict = DICT_M_CHEER, clip = "base", rate = 1.00 },
    { model = "a_m_y_aa_localnightlife_sexy_mixed_mid_00", x = 2019.30, y = 1166.40, z = 1.15, heading = 0.0, tag = "dancer", tier = 1, dict = DICT_M_HH_MED, clip = "base", rate = 1.07 },
    { model = "a_m_y_aa_clubgay_nightlife_mixed_mid_00", x = 2016.32, y = 1179.29, z = 4.67, heading = 119.7, tag = "dancer", tier = 1, dict = DICT_M_TECHNO_HIGH, clip = "base", rate = 0.99 },
    { model = "a_f_y_aa_nightlife_sexy_mixed_mid_00", x = 2017.89, y = 1168.34, z = 1.15, heading = 251.8, tag = "dancer", tier = 1, dict = DICT_F_LATIN_MED, clip = "base", rate = 1.06 },
    { model = "a_m_y_aa_localnightlife_casual_mixed_mid_00", x = 2018.97, y = 1169.67, z = 1.15, heading = 276.9, tag = "dancer", tier = 1, dict = DICT_M_LATIN_MED, clip = "base", rate = 0.98 },
    { model = "a_f_y_aa_nightlife_sexy_mixed_mid_00", x = 2008.36, y = 1168.86, z = 1.15, heading = 268.3, tag = "dancer", tier = 1, dict = DICT_F_TECHNO_MED, clip = "base", rate = 1.05 },
    { model = "a_f_x_aa_promotergirl_nightlife_mixed_mid_00", x = 2007.97, y = 1167.07, z = 1.15, heading = 330.5, tag = "dancer", tier = 1, dict = DICT_F_TWERK, clip = "base", rate = 0.97 },
    { model = "m_clb_party_m_01", x = 1985.22, y = 1162.15, z = 8.35, heading = 189.2, tag = "security", tier = 1, dict = DICT_GUARD, clip = "base", rate = 1.04 },
    { model = "s_m_m_aa_bouncerhigh_00", x = 1993.68, y = 1159.13, z = 4.75, heading = 274.6, tag = "security", tier = 1, dict = DICT_GUARD, clip = "base", rate = 0.96 },
    { model = "s_f_x_aa_bartendergeneralsexy_00", x = 2000.09, y = 1155.70, z = 4.75, heading = 0.0, tag = "bar", tier = 1, dict = DICT_BARTENDER_F, clip = "base", rate = 1.03 },
    { model = "a_f_y_aa_localnightlife_sexy_mixed_mid_00", x = 2019.46, y = 1173.66, z = 1.15, heading = 184.1, tag = "dancer", tier = 1, dict = DICT_F_TECHNO_HANDS, clip = "base", rate = 0.95 },
    { model = "s_m_x_aa_bartenderdive_00", x = 2005.27, y = 1153.97, z = 4.75, heading = 335.8, tag = "bar", tier = 1, dict = DICT_BARTENDER_M, clip = "base", rate = 1.02 },
    { model = "s_m_x_aa_bartenderdive_00", x = 2019.40, y = 1184.61, z = 4.75, heading = 153.9, tag = "bar", tier = 1, dict = DICT_BARTENDER_M, clip = "base", rate = 0.94 },
    { model = "a_m_y_aa_localnightlife_sexy_mixed_mid_00", x = 2017.93, y = 1172.85, z = 1.15, heading = 153.2, tag = "dancer", tier = 1, dict = DICT_M_HH_LOW, clip = "base", rate = 1.01 },
    { model = "a_m_y_aa_clubgay_nightlife_mixed_mid_00", x = 2014.82, y = 1179.60, z = 4.21, heading = 283.9, tag = "dancer", tier = 1, dict = DICT_M_TECHNO_HMAX, clip = "base", rate = 0.93 },
    { model = "a_f_y_aa_localnightlife_sexy_mixed_mid_00", x = 2008.02, y = 1162.34, z = 1.15, heading = 300.0, tag = "dancer", tier = 1, dict = DICT_F_HH_HIGH, clip = "base", rate = 1.00 },
    { model = "a_m_y_aa_raver_nightlife_mixed_mid_00", x = 2017.86, y = 1169.29, z = 1.15, heading = 198.6, tag = "dancer", tier = 1, dict = DICT_M_ROCK_HIGH, clip = "base", rate = 1.07 },
    { model = "s_f_x_aa_bartendergeneralsexy_00", x = 2015.49, y = 1154.08, z = 1.15, heading = 8.7, tag = "bar", tier = 1, dict = DICT_BARTENDER_F, clip = "base", rate = 0.99 },
    { model = "a_m_y_aa_clubgay_nightlife_mixed_mid_00", x = 2015.63, y = 1180.18, z = 4.67, heading = 145.4, tag = "dancer", tier = 1, dict = DICT_M_CHEER_B, clip = "base", rate = 1.06 },
    { model = "a_f_y_aa_sugarbaby_nightlife_mixed_mid_00", x = 2007.40, y = 1162.11, z = 1.15, heading = 300.0, tag = "dancer", tier = 1, dict = DICT_F_LATIN_HANDS, clip = "base", rate = 0.98 },
    { model = "a_m_y_aa_nightlife_sexy_mixed_mid_00", x = 2011.91, y = 1169.00, z = 1.15, heading = 281.7, tag = "dancer", tier = 1, dict = DICT_M_HH_SEXY_LOW, clip = "base", rate = 1.05 },
    { model = "a_f_y_aa_localnightlife_casual_mixed_mid_00", x = 2003.32, y = 1168.66, z = 2.05, heading = 268.3, tag = "dancer", tier = 2, dict = DICT_F_HH_SEXY_HIGH, clip = "base", rate = 0.97 },
    { model = "a_f_x_aa_hiphop_nightlife_mixed_mid_00", x = 2005.20, y = 1170.82, z = 1.15, heading = 255.9, tag = "dancer", tier = 2, dict = DICT_F_TECHNO_MAX, clip = "base", rate = 1.04 },
    { model = "s_m_m_aa_bouncerhigh_00", x = 2004.06, y = 1174.51, z = 1.15, heading = 302.6, tag = "security", tier = 2, dict = DICT_GUARD, clip = "base", rate = 0.96 },
    { model = "a_m_y_aa_nightlife_sexy_mixed_mid_00", x = 1992.98, y = 1170.91, z = 1.15, heading = 95.5, tag = "dancer", tier = 2, dict = DICT_M_TECHNO_MED, clip = "base", rate = 1.03 },
    { model = "a_f_y_aa_raver_nightlife_mixed_mid_00", x = 1997.08, y = 1179.62, z = 1.15, heading = 0.0, tag = "dancer", tier = 2, dict = DICT_F_HH_MED, clip = "base", rate = 0.95 },
    { model = "a_f_x_aa_hiphop_nightlife_mixed_mid_00", x = 2002.37, y = 1166.55, z = 2.05, heading = 286.5, tag = "dancer", tier = 2, dict = DICT_F_LATIN_HIGH, clip = "base", rate = 1.02 },
    { model = "a_m_x_aa_hiphop_nightlife_mixed_mid_00", x = 2006.47, y = 1169.84, z = 1.15, heading = 57.9, tag = "dancer", tier = 2, dict = DICT_M_LATIN_SEXY_H, clip = "base", rate = 0.94 },
    { model = "a_f_x_aa_hiphop_nightlife_mixed_mid_00", x = 2005.51, y = 1168.49, z = 1.15, heading = 312.3, tag = "dancer", tier = 2, dict = DICT_F_HH_SEXY_MED, clip = "base", rate = 1.01 },
    { model = "a_f_y_aa_touristglam_sexy_mixed_mid_00", x = 1996.98, y = 1177.55, z = 1.15, heading = 0.0, tag = "dancer", tier = 2, dict = DICT_F_TECHNO_HIGH, clip = "base", rate = 0.93 },
    { model = "s_m_m_aa_bouncerhigh_00", x = 1974.80, y = 1160.77, z = 4.75, heading = 100.7, tag = "security", tier = 2, dict = DICT_GUARD, clip = "base", rate = 1.00 },
    { model = "a_m_m_aa_bigshot_nightlife_mixed_high_00", x = 1992.59, y = 1169.83, z = 1.15, heading = 10.0, tag = "dancer", tier = 2, dict = DICT_M_TECHNO_HANDS, clip = "base", rate = 1.07 },
    { model = "a_m_x_aa_hiphop_nightlife_mixed_mid_00", x = 2006.37, y = 1168.73, z = 1.15, heading = 80.0, tag = "dancer", tier = 2, dict = DICT_M_HH_HIGH, clip = "base", rate = 0.99 },
    { model = "a_m_y_aa_localnightlife_sexy_mixed_mid_00", x = 2012.47, y = 1160.78, z = 1.15, heading = 118.6, tag = "dancer", tier = 2, dict = DICT_M_CHEER, clip = "base", rate = 1.06 },
    { model = "a_m_x_aa_hiphop_nightlife_mixed_mid_00", x = 2002.96, y = 1167.37, z = 2.05, heading = 150.9, tag = "dancer", tier = 2, dict = DICT_M_HH_MED, clip = "base", rate = 0.98 },
    { model = "a_m_x_aa_hiphop_nightlife_mixed_mid_00", x = 2006.18, y = 1170.75, z = 1.15, heading = 135.0, tag = "dancer", tier = 2, dict = DICT_M_TECHNO_HIGH, clip = "base", rate = 1.05 },
    { model = "a_m_x_aa_hiphop_nightlife_mixed_mid_00", x = 2001.72, y = 1166.15, z = 2.05, heading = 282.0, tag = "dancer", tier = 2, dict = DICT_M_LATIN_MED, clip = "base", rate = 0.97 },
    { model = "a_m_x_aa_hiphop_nightlife_mixed_mid_00", x = 2004.62, y = 1164.07, z = 1.15, heading = 34.3, tag = "dancer", tier = 2, dict = DICT_M_HH_LOW, clip = "base", rate = 1.04 },
    { model = "a_m_x_aa_hiphop_nightlife_mixed_mid_00", x = 2005.73, y = 1169.35, z = 1.15, heading = 192.0, tag = "dancer", tier = 2, dict = DICT_M_TECHNO_HMAX, clip = "base", rate = 0.96 },
    { model = "a_m_x_aa_hiphop_nightlife_mixed_mid_00", x = 2003.40, y = 1165.38, z = 1.51, heading = 51.0, tag = "dancer", tier = 2, dict = DICT_M_ROCK_HIGH, clip = "base", rate = 1.03 },
    { model = "a_f_x_aa_hiphop_nightlife_mixed_mid_00", x = 2003.67, y = 1164.31, z = 1.15, heading = 276.1, tag = "dancer", tier = 2, dict = DICT_F_CHEER, clip = "base", rate = 0.95 },
    { model = "a_m_y_aa_nightlife_casual_mixed_mid_00", x = 1991.79, y = 1170.75, z = 1.15, heading = 281.1, tag = "dancer", tier = 2, dict = DICT_M_CHEER_B, clip = "base", rate = 1.02 },
    { model = "s_m_m_aa_bouncerhigh_00", x = 2000.08, y = 1174.20, z = 2.05, heading = 238.5, tag = "security", tier = 2, dict = DICT_GUARD, clip = "base", rate = 0.94 },
    { model = "a_f_x_aa_hiphop_nightlife_mixed_mid_00", x = 2004.45, y = 1164.96, z = 1.15, heading = 201.5, tag = "dancer", tier = 2, dict = DICT_F_LATIN_SEXY_H, clip = "base", rate = 1.01 },
    { model = "a_m_y_aa_localnightlife_sexy_mixed_mid_00", x = 1952.54, y = 1160.21, z = 4.21, heading = 0.0, tag = "foyer", tier = 2, dict = DICT_M_WAIT_B, clip = "base", rate = 0.93 },
    { model = "a_m_x_aa_hiphop_nightlife_mixed_mid_00", x = 1992.21, y = 1171.59, z = 1.15, heading = 202.8, tag = "dancer", tier = 2, dict = DICT_M_HH_SEXY_LOW, clip = "base", rate = 1.00 },
    { model = "a_f_x_aa_hiphop_nightlife_mixed_mid_00", x = 2003.16, y = 1170.43, z = 2.05, heading = 251.6, tag = "dancer", tier = 2, dict = DICT_F_TECHNO_SEXY_H, clip = "base", rate = 1.07 },
    { model = "a_m_y_aa_touristeuro_nightlife_mixed_mid_00", x = 1964.74, y = 1158.48, z = 4.75, heading = 342.9, tag = "foyer", tier = 2, dict = DICT_M_ARMS, clip = "base", rate = 0.99 },
    { model = "s_m_m_aa_bouncerhigh_00", x = 1974.88, y = 1162.64, z = 4.75, heading = 73.7, tag = "security", tier = 2, dict = DICT_GUARD, clip = "base", rate = 1.06 },
    { model = "a_m_y_aa_localnightlife_casual_mixed_mid_00", x = 1964.71, y = 1159.41, z = 4.75, heading = 190.7, tag = "foyer", tier = 2, dict = DICT_M_WAIT, clip = "base", rate = 0.98 },
    { model = "a_f_x_aa_localrefined_nightlife_mixed_high_00", x = 1942.90, y = 1129.20, z = 4.06, heading = 0.0, tag = "foyer", tier = 2, dict = DICT_F_WAIT_B, clip = "base", rate = 1.05 },
    { model = "a_f_x_aa_promotergirl_nightlife_mixed_mid_00", x = 1985.40, y = 1167.73, z = 1.15, heading = 57.6, tag = "dancer", tier = 2, dict = DICT_F_HH_SEXY_MAX, clip = "base", rate = 0.97 },
    { model = "a_f_x_aa_hiphop_nightlife_mixed_mid_00", x = 2010.04, y = 1175.19, z = 1.15, heading = 102.4, tag = "dancer", tier = 2, dict = DICT_F_LATIN_MED, clip = "base", rate = 1.04 },
    { model = "a_m_y_aa_raver_nightlife_mixed_mid_00", x = 1986.01, y = 1166.23, z = 1.15, heading = 188.1, tag = "dancer", tier = 2, dict = DICT_M_TECHNO_MED, clip = "base", rate = 0.96 },
    { model = "a_f_x_aa_hiphop_nightlife_mixed_mid_00", x = 2009.25, y = 1174.71, z = 1.15, heading = 315.0, tag = "dancer", tier = 2, dict = DICT_F_TECHNO_MED, clip = "base", rate = 1.03 },
    { model = "a_m_x_aa_altfashion_nightlife_mixed_high_00", x = 1986.26, y = 1164.92, z = 1.15, heading = 89.0, tag = "dancer", tier = 2, dict = DICT_M_LATIN_SEXY_H, clip = "base", rate = 0.95 },
    { model = "a_m_x_aa_hiphop_nightlife_mixed_mid_00", x = 2009.06, y = 1175.74, z = 1.15, heading = 210.0, tag = "dancer", tier = 2, dict = DICT_M_TECHNO_HANDS, clip = "base", rate = 1.02 },
    { model = "a_m_y_aa_nightlife_sexy_mixed_mid_00", x = 2005.48, y = 1166.62, z = 1.15, heading = 335.6, tag = "dancer", tier = 2, dict = DICT_M_HH_HIGH, clip = "base", rate = 0.94 },
    { model = "a_m_m_aa_bigshot_nightlife_mixed_high_00", x = 2004.71, y = 1167.88, z = 1.15, heading = 247.2, tag = "dancer", tier = 2, dict = DICT_M_CHEER, clip = "base", rate = 1.01 },
    { model = "a_f_y_aa_nightlife_sexy_mixed_mid_00", x = 2024.23, y = 1170.63, z = 1.87, heading = 114.6, tag = "stage", tier = 2, dict = DICT_F_CHEER, clip = "base", rate = 0.93 },
    { model = "a_m_y_aa_nightlife_casual_mixed_mid_00", x = 2004.88, y = 1167.12, z = 1.15, heading = 305.4, tag = "dancer", tier = 2, dict = DICT_M_HH_MED, clip = "base", rate = 1.00 },
    { model = "a_m_y_aa_nightlife_sexy_mixed_mid_00", x = 2015.20, y = 1171.50, z = 1.15, heading = 281.7, tag = "dancer", tier = 2, dict = DICT_M_TECHNO_HIGH, clip = "base", rate = 1.07 },
    { model = "a_m_y_aa_nightlife_sexy_mixed_mid_00", x = 2014.33, y = 1167.64, z = 1.15, heading = 281.7, tag = "dancer", tier = 2, dict = DICT_M_LATIN_MED, clip = "base", rate = 0.99 },
    { model = "a_m_y_aa_nightlife_casual_mixed_mid_00", x = 2013.08, y = 1167.57, z = 1.15, heading = 281.7, tag = "dancer", tier = 2, dict = DICT_M_HH_LOW, clip = "base", rate = 1.06 },
    { model = "a_m_y_aa_localnightlife_sexy_mixed_mid_00", x = 2015.22, y = 1169.83, z = 1.15, heading = 281.7, tag = "dancer", tier = 2, dict = DICT_M_TECHNO_HMAX, clip = "base", rate = 0.98 },
    { model = "a_f_y_aa_nightlife_sexy_mixed_mid_00", x = 2015.99, y = 1170.37, z = 1.15, heading = 281.7, tag = "dancer", tier = 2, dict = DICT_F_TWERK, clip = "base", rate = 1.05 },
    { model = "a_m_y_aa_nightlife_sexy_mixed_mid_00", x = 2013.71, y = 1168.38, z = 1.15, heading = 281.7, tag = "dancer", tier = 2, dict = DICT_M_ROCK_HIGH, clip = "base", rate = 0.97 },
    { model = "a_m_y_aa_nightlife_sexy_mixed_mid_00", x = 2013.02, y = 1171.50, z = 1.15, heading = 281.7, tag = "dancer", tier = 2, dict = DICT_M_CHEER_B, clip = "base", rate = 1.04 },
    { model = "a_m_y_aa_nightlife_sexy_mixed_mid_00", x = 2010.09, y = 1169.81, z = 1.15, heading = 270.9, tag = "dancer", tier = 2, dict = DICT_M_HH_SEXY_LOW, clip = "base", rate = 0.96 },
    { model = "a_m_y_aa_nightlife_sexy_mixed_mid_00", x = 2010.66, y = 1167.40, z = 1.15, heading = 336.8, tag = "dancer", tier = 2, dict = DICT_M_TECHNO_MED, clip = "base", rate = 1.03 },
    { model = "a_m_x_aa_hiphop_nightlife_mixed_mid_00", x = 2013.45, y = 1174.05, z = 2.08, heading = 172.1, tag = "dancer", tier = 2, dict = DICT_M_LATIN_SEXY_H, clip = "base", rate = 0.95 },
    { model = "a_m_y_aa_nightlife_sexy_mixed_mid_00", x = 2010.06, y = 1170.83, z = 1.15, heading = 260.3, tag = "dancer", tier = 2, dict = DICT_M_TECHNO_HANDS, clip = "base", rate = 1.02 },
    { model = "a_f_y_aa_nightlife_sexy_mixed_mid_00", x = 2010.17, y = 1168.66, z = 1.15, heading = 293.9, tag = "dancer", tier = 2, dict = DICT_F_TECHNO_HANDS, clip = "base", rate = 0.94 },
    { model = "a_m_y_aa_nightlife_sexy_mixed_mid_00", x = 2010.04, y = 1171.64, z = 1.15, heading = 240.3, tag = "dancer", tier = 2, dict = DICT_M_HH_HIGH, clip = "base", rate = 1.01 },
    { model = "a_f_y_aa_nightlife_sexy_mixed_mid_00", x = 2012.93, y = 1161.43, z = 1.15, heading = 60.7, tag = "dancer", tier = 2, dict = DICT_F_HH_HIGH, clip = "base", rate = 0.93 },
    { model = "a_f_y_aa_localnightlife_sexy_mixed_mid_00", x = 2026.68, y = 1169.11, z = 1.15, heading = 6.8, tag = "dancer", tier = 2, dict = DICT_F_LATIN_HANDS, clip = "base", rate = 1.00 },
    { model = "s_m_m_aa_bouncerhigh_00", x = 1986.38, y = 1161.97, z = 8.35, heading = 150.1, tag = "security", tier = 2, dict = DICT_GUARD, clip = "base", rate = 1.07 },
    { model = "a_m_y_aa_touristeuro_nightlife_mixed_mid_00", x = 2026.88, y = 1170.05, z = 1.15, heading = 182.4, tag = "dancer", tier = 2, dict = DICT_M_CHEER, clip = "base", rate = 0.99 },
    { model = "a_m_y_aa_localnightlife_casual_mixed_mid_00", x = 2012.08, y = 1162.31, z = 1.15, heading = 174.1, tag = "dancer", tier = 2, dict = DICT_M_HH_MED, clip = "base", rate = 1.06 },
    { model = "a_f_y_aa_nightlife_casual_mixed_mid_00", x = 2023.84, y = 1171.78, z = 1.87, heading = 135.8, tag = "stage", tier = 2, dict = DICT_F_CHEER_B, clip = "base", rate = 0.98 },
    { model = "a_f_y_aa_sugarbaby_nightlife_mixed_mid_00", x = 2023.64, y = 1167.15, z = 1.87, heading = 41.9, tag = "stage", tier = 2, dict = DICT_F_CHEER, clip = "base", rate = 1.05 },
    { model = "a_m_y_aa_raver_nightlife_mixed_mid_00", x = 2023.65, y = 1169.71, z = 1.87, heading = 89.9, tag = "stage", tier = 2, dict = DICT_M_CHEER, clip = "base", rate = 0.97 },
    { model = "a_f_y_aa_localnightlife_casual_mixed_mid_00", x = 2022.51, y = 1170.66, z = 1.87, heading = 89.3, tag = "stage", tier = 2, dict = DICT_F_CHEER_B, clip = "base", rate = 1.04 },
    { model = "a_f_y_aa_raver_nightlife_mixed_mid_00", x = 1964.89, y = 1176.14, z = 4.75, heading = 0.0, tag = "foyer", tier = 2, dict = DICT_F_ARMS, clip = "base", rate = 0.96 },
    { model = "a_m_x_aa_altfashion_nightlife_mixed_high_00", x = 1964.67, y = 1174.57, z = 4.75, heading = 315.6, tag = "foyer", tier = 2, dict = DICT_M_WAIT, clip = "base", rate = 1.03 },
    { model = "a_f_y_aa_touristglam_sexy_mixed_mid_00", x = 1964.79, y = 1173.72, z = 4.75, heading = 265.1, tag = "foyer", tier = 2, dict = DICT_F_WAIT_B, clip = "base", rate = 0.95 },
    { model = "a_m_y_aa_nightlife_sexy_mixed_mid_00", x = 1964.30, y = 1165.96, z = 4.77, heading = 211.7, tag = "foyer", tier = 2, dict = DICT_M_ARMS, clip = "base", rate = 1.02 },
    { model = "a_f_x_aa_hiphop_nightlife_mixed_mid_00", x = 1964.67, y = 1175.38, z = 4.75, heading = 89.0, tag = "foyer", tier = 2, dict = DICT_F_WAIT, clip = "base", rate = 0.94 },
    { model = "a_m_m_aa_bigshot_nightlife_mixed_high_00", x = 1964.95, y = 1166.92, z = 4.77, heading = 198.7, tag = "foyer", tier = 2, dict = DICT_M_WAIT_B, clip = "base", rate = 1.01 },
    { model = "a_m_y_aa_nightlife_casual_mixed_mid_00", x = 2024.98, y = 1170.04, z = 1.87, heading = 93.4, tag = "stage", tier = 2, dict = DICT_M_CHEER, clip = "base", rate = 0.93 },
    { model = "a_f_x_aa_localrefined_nightlife_mixed_high_00", x = 2018.24, y = 1170.04, z = 1.15, heading = 0.0, tag = "dancer", tier = 2, dict = DICT_F_HH_SEXY_HIGH, clip = "base", rate = 1.00 },
    { model = "a_m_y_aa_localnightlife_sexy_mixed_mid_00", x = 2017.51, y = 1170.24, z = 1.15, heading = 89.0, tag = "dancer", tier = 2, dict = DICT_M_TECHNO_HIGH, clip = "base", rate = 1.07 },
    { model = "a_f_x_aa_promotergirl_nightlife_mixed_mid_00", x = 2018.02, y = 1170.94, z = 1.15, heading = 89.0, tag = "dancer", tier = 2, dict = DICT_F_TECHNO_MAX, clip = "base", rate = 0.99 },
    { model = "s_m_x_aa_bartenderdive_00", x = 2018.61, y = 1185.96, z = 4.75, heading = 320.5, tag = "bar", tier = 2, dict = DICT_BARTENDER_M, clip = "base", rate = 1.06 },
}

-- What the mission shows on screen: its busiest stage, its ambient scenario points (people dancing on the
-- booths) and extra dancers between them. The engine stops creating peds at 156 in total, so everyone is
-- inside the hall and the list is in priority order.
-- Native Club Crowd. One table, because this file is close to Luau's limit of 200 top-level locals.
-- points: { type hash, x, y, z, heading in degrees }. Seats keep the mission's exact height; standing
-- points sit 0.04 above the measured floor: the engine finds no floor for a point that is under it, and
-- leaves the guest floating at one that is higher.
local Native = {
    NULL = string.rep("\0", 16),
    FILL_RANGE = 60.0,
    phase = "idle", -- idle | create | fill | live | leaving
    want = false,
    mission = true, -- also the guests of the Headliners party; own points marked "near" stand on one of them
    mission_on = false,
    start_t = 0.0,
    pins_ok = false, -- in a fresh game the pillars cannot be pinned once the party state is on
    pending_mission = false,
    -- Map states the mission itself sets for the party: name, value, priority
    party_states = {
        { 0x103CB752, 0x36CE4642, 2147483000 }, -- a lower priority loses against the free-roam state
        { 0xE5DD4428, 0x1E63D969, 3000000 },
        { 0x31876B1A, 0x3EA03EE2, 3000000 },
        { 0x3A0FE429, 0x88F29488, 3000000 },
        { 0xBE7E1BEE, 0xDDFB47D1, 3000000 },
        { 0x91EF71F8, 0xD978B73F, 3000000 },
        { 0x84C6D7A7, 0x88F29488, 3000000 },
        { 0x9F2A8C6E, 0xD978B73F, 3000000 },
    },
    -- Guest places behind the DJ desk left empty: type, x, y. The mission has the DJ and four people there.
    booth_off = {
        { 0x1704788A, 2023.89, 1169.31 }, { 0x84B11560, 2023.11, 1170.15 }, { 0x1704788A, 2023.14, 1170.92 },
        { 0xBC467459, 2022.64, 1169.03 }, { 0x707F6DA9, 2022.31, 1168.30 }, { 0x68AA60CB, 2023.32, 1166.91 },
        { 0x8DCC66AD, 2023.16, 1168.12 }, { 0x68AA60CB, 2023.40, 1168.71 }, { 0x240964F6, 2022.65, 1167.70 },
        { 0x2380A8BF, 2022.13, 1168.45 }, { 0xAF92DD46, 2024.14, 1169.39 },
        -- people standing in the lounge behind the DJ; those on the bench stay
        { 0x1704788A, 2029.59, 1171.72, 1.11 },
        { 0xF65E45FB, 2029.18, 1170.75, 1.11 },
        { 0x68AA60CB, 2028.16, 1168.75, 1.11 },
        { 0xF65E45FB, 2029.86, 1167.44, 1.11 },
        { 0xA98783F1, 2028.23, 1169.55, 1.11 },
        { 0x68AA60CB, 2027.90, 1170.65, 1.11 },
        { 0xE7ECB39A, 2028.67, 1171.76, 1.11 },
        { 0xF65E45FB, 2029.57, 1169.96, 1.11 },
        { 0x7CCD8C4E, 2028.09, 1171.31, 1.11 },
        { 0x2C43D2FF, 2029.63, 1168.97, 1.11 },
        { 0x8DCC66AD, 2023.23, 1171.83, 1.83 },
        -- backstage rooms: own points of older versions stay in a running game
        { 0xA98783F1, 2026.15, 1180.95, 1.15 },
        { 0xBE8F8536, 2029.35, 1179.18, 1.54 },
        { 0x7801796B, 2028.67, 1165.88, 1.15 },
        { 0xAF92DD46, 2028.73, 1167.58, 1.15 },
        { 0x739EC644, 2029.81, 1176.07, 1.15 },
        { 0x2D4B22B4, 2028.46, 1164.45, 1.15 },
        { 0xA9227024, 2028.14, 1165.25, 1.16 },
        { 0x08F52994, 2030.78, 1179.63, 1.15 },
        { 0x7785B0CE, 2028.48, 1175.48, 1.15 },
        { 0x2D4B22B4, 2029.55, 1175.44, 1.15 },
        { 0xB99AA242, 2029.87, 1179.74, 1.15 },
        { 0xA98783F1, 2031.66, 1176.98, 1.15 },
        { 0x7785B0CE, 2029.17, 1176.36, 1.15 },
        { 0x240964F6, 2030.30, 1176.69, 1.16 },
        { 0x68AA60CB, 2030.63, 1176.13, 1.15 },
        { 0xA98783F1, 2030.89, 1176.95, 1.16 },
        { 0xA98783F1, 2027.17, 1177.40, 1.16 },
        { 0x68AA60CB, 2027.42, 1178.45, 1.16 },
        { 0xC5F4E955, 2026.38, 1177.99, 1.16 },
        { 0x739EC644, 2026.20, 1185.69, 1.16 },
        { 0x219B88D6, 2026.49, 1184.38, 1.15 },
        { 0xC5F4E955, 2025.50, 1184.37, 1.15 },
        { 0x219B88D6, 2026.08, 1183.38, 1.15 },
    },
    booth_t = 0.0,
    t = 0.0,
    idx = 1,
    tries = 0,
    refreshed = false,
    zone = nil :: string?,
    handles = {} :: { string },
    in_hall = {} :: { boolean },
    points = {
        { 0x77B9DB1C, 2010.00, 1172.40, 1.15, 305.3, near = true },
        { 0x2D4B22B4, 2012.83, 1160.60, 4.21, 286.6, near = true },
        { 0xB8C21A33, 2011.35, 1160.47, 4.63, 327.4, near = true },
        { 0xCC094284, 2016.21, 1165.06, 2.04, 354.5, near = true },
        { 0x431C74E2, 2013.42, 1171.87, 1.15, 216.7, near = true },
        { 0x7CFBB958, 2016.88, 1165.52, 2.04, 50.6, near = true },
        { 0xCC094284, 2017.21, 1173.85, 2.04, 135.5, near = true },
        { 0xCC094284, 2009.56, 1165.10, 2.04, 351.5, near = true },
        { 0xFA6446E1, 2013.33, 1165.34, 2.04, 316.7, near = true },
        { 0x2149B141, 2012.00, 1159.48, 4.68, 315.1, near = true },
        { 0x051AB0CF, 2013.32, 1173.96, 2.08, 221.1, near = true },
        { 0xAD5C9085, 1969.82, 1167.21, 4.74, 152.3 }, -- stand_guard_unarmed
        { 0x9C97D974, 2016.51, 1160.31, 4.62, 62.0, near = true },
        { 0x68AA60CB, 2013.45, 1161.68, 4.21, 95.3, near = true },
        { 0x07A03705, 2024.61, 1170.75, 4.75, 52.6, near = true },
        { 0xEF21B7ED, 2012.59, 1158.94, 4.63, 331.5, near = true },
        { 0x8DCC66AD, 2015.44, 1161.81, 4.21, 336.4, near = true },
        { 0xBE8F8536, 2014.05, 1173.44, 1.58, 197.1, near = true },
        { 0x2D4B22B4, 2014.31, 1159.58, 4.21, 252.7, near = true },
        { 0xA27F81B8, 2012.39, 1161.50, 4.21, 318.4, near = true },
        { 0x24B4D1A8, 2024.30, 1169.91, 4.76, 69.3, near = true },
        { 0x07A03705, 2024.64, 1169.34, 4.76, 58.1, near = true },
        { 0x68AA60CB, 2014.39, 1162.03, 4.21, 304.6, near = true },
        { 0xBE8F8536, 2008.95, 1165.65, 2.04, 323.2, near = true },
        { 0x2D4B22B4, 2025.04, 1170.16, 4.76, 60.1, near = true },
        { 0x27CE4DE8, 2009.04, 1173.57, 2.04, 229.6, near = true },
        { 0x431C74E2, 2022.16, 1171.64, 1.87, 89.8, near = true },
        { 0x7CFBB958, 2012.50, 1165.35, 2.04, 32.7, near = true },
        { 0x9E348C3B, 2008.51, 1172.28, 2.04, 93.8, near = true },
        { 0x328D429D, 2015.34, 1158.88, 4.62, 26.1, near = true },
        { 0x77B9DB1C, 2015.80, 1166.94, 1.15, 57.0, near = true },
        { 0xAD5C9085, 2003.33, 1174.99, 1.16, 229.8, near = true },
        { 0x328D429D, 2015.97, 1159.32, 4.62, 43.2, near = true },
        { 0xAD5C9085, 2004.01, 1174.50, 1.15, 314.1, near = true },
        { 0xAD5C9085, 2003.94, 1164.89, 1.16, 232.4 }, -- stand_guard_unarmed
        { 0x68AA60CB, 2017.22, 1171.94, 2.06, 180.8, near = true },
        { 0x68AA60CB, 2017.24, 1167.31, 2.08, 3.5, near = true },
        { 0x289A69E5, 2009.96, 1160.72, 1.15, 184.4 }, -- lean_wall_back_cellphone
        { 0x2D4B22B4, 2003.40, 1170.53, 2.05, 272.3, near = true },
        { 0xAD5C9085, 2003.47, 1164.08, 1.15, 320.6 }, -- stand_guard_unarmed
        { 0x68AA60CB, 1985.40, 1152.42, 5.11, 272.0 }, -- stand_drink
        { 0x24B4D1A8, 2004.19, 1169.70, 2.06, 272.3, near = true },
        { 0x240964F6, 1999.62, 1173.04, 2.05, 240.6, near = true },
        { 0x2D4B22B4, 2003.46, 1168.79, 2.06, 272.3, near = true },
        { 0xD80F2705, 2008.98, 1167.77, 1.16, 0.0, near = true },
        { 0x219B88D6, 2009.18, 1169.38, 1.15, 203.6, near = true },
        { 0x219B88D6, 2011.68, 1168.01, 1.15, 146.4, near = true },
        { 0xD80F2705, 2012.39, 1167.52, 1.15, 25.7, near = true },
        { 0x68AA60CB, 1992.88, 1169.64, 7.63, 273.0, near = true },
        { 0x68AA60CB, 2016.98, 1170.79, 1.15, 146.4, near = true },
        { 0x68AA60CB, 2016.99, 1168.56, 1.16, 69.9, near = true },
        { 0x289A69E5, 2011.61, 1160.24, 1.16, 330.4, near = true },
        { 0x289A69E5, 1946.88, 1164.48, 4.21, 268.7 }, -- lean_wall_back_cellphone
        { 0xBE8F8536, 2015.69, 1180.13, 4.69, 146.8, near = true },
        { 0x219B88D6, 2014.48, 1176.92, 4.21, 105.3, near = true },
        { 0xFA6446E1, 2012.16, 1180.02, 4.68, 219.5, near = true },
        { 0x7E3A8C0F, 2016.30, 1179.35, 4.53, 120.0, near = true },
        { 0x431C74E2, 2014.93, 1179.25, 4.21, 266.9, near = true },
        { 0x77B9DB1C, 2015.44, 1178.68, 4.21, 326.1, near = true },
        { 0x328D429D, 2011.49, 1179.10, 4.67, 243.3, near = true },
        { 0xE947F606, 2013.57, 1176.91, 4.21, 175.2, near = true },
        { 0xAD5C9085, 1993.68, 1159.13, 4.76, 274.6, near = true },
        { 0x7785B0CE, 2010.04, 1175.19, 1.15, 102.4, near = true },
        { 0xF65E45FB, 1964.74, 1158.48, 4.79, 342.9 }, -- stand_drink_cellphone
        { 0xB99AA242, 2009.25, 1174.71, 1.15, 315.0, near = true },
        { 0xA9227024, 2015.90, 1160.70, 1.15, 0.0, near = true },
        { 0x68AA60CB, 2006.47, 1169.84, 1.15, 57.9, near = true },
        { 0xAF92DD46, 2005.51, 1168.49, 1.16, 312.3, near = true },
        { 0x332BA4D4, 2006.37, 1168.73, 1.15, 80.0, near = true },
        { 0x7801796B, 2002.96, 1167.37, 2.05, 150.9, near = true },
        { 0x8DCC66AD, 2009.06, 1175.74, 1.16, 210.0, near = true },
        { 0xAF92DD46, 2006.18, 1170.75, 1.16, 135.0, near = true },
        { 0x7785B0CE, 2001.72, 1166.15, 2.05, 282.0, near = true },
        { 0x70A9ECD3, 2015.71, 1185.99, 4.76, 162.6, near = true },
        { 0x2D4B22B4, 2005.48, 1166.62, 1.16, 335.6, near = true },
        { 0xB99AA242, 2004.62, 1164.07, 1.15, 34.3, near = true },
        { 0x562CB17D, 2005.73, 1169.35, 1.15, 192.0, near = true },
        { 0x7801796B, 2003.40, 1165.38, 1.51, 51.0 }, -- stand_dance_rock_high
        { 0x739EC644, 2024.03, 1171.07, 1.87, 271.8, near = true },
        { 0xA98783F1, 1985.22, 1162.15, 8.35, 189.2, near = true },
        { 0x68AA60CB, 2004.71, 1167.88, 1.15, 247.2, near = true },
        { 0xAF92DD46, 2004.45, 1164.96, 1.15, 201.5, near = true },
        { 0x739EC644, 2027.98, 1169.23, 1.15, 263.8, near = true },
        { 0xF65E45FB, 1964.71, 1159.41, 4.79, 190.7 }, -- stand_drink_cellphone
        { 0x70A9ECD3, 2005.27, 1153.97, 4.75, 335.8, near = true },
        { 0x70A9ECD3, 2019.40, 1184.61, 4.75, 153.9, near = true },
        { 0x332BA4D4, 2004.88, 1167.12, 1.15, 305.4, near = true },
        { 0xC3ED327F, 2007.24, 1162.78, 1.16, 0.0, near = true },
        { 0x7785B0CE, 2005.31, 1172.40, 1.15, 220.6, near = true },
        { 0x24B4D1A8, 2018.64, 1172.01, 1.15, 89.0, near = true },
        { 0x332BA4D4, 2015.09, 1163.01, 1.16, 63.9, near = true },
        { 0x7801796B, 2019.21, 1171.57, 1.15, 89.0, near = true },
        { 0x739EC644, 2023.64, 1167.15, 1.87, 41.9, near = true },
        { 0x1A2F6C3C, 2013.90, 1162.93, 1.15, 63.9, near = true },
        { 0xB99AA242, 2026.88, 1170.05, 1.15, 182.4, near = true },
        { 0xA9227024, 2023.65, 1169.71, 1.87, 89.9, near = true },
        { 0x68AA60CB, 2014.66, 1164.45, 1.15, 349.9, near = true },
        { 0xAF92DD46, 2013.02, 1171.50, 1.16, 281.7, near = true },
        { 0x332BA4D4, 2019.19, 1170.90, 1.15, 107.7, near = true },
        { 0x7801796B, 2010.09, 1169.81, 1.15, 270.9, near = true },
        { 0x2D4B22B4, 2018.56, 1166.49, 1.15, 0.0, near = true },
        { 0x8DCC66AD, 2010.66, 1167.40, 1.16, 336.8, near = true },
        { 0x7785B0CE, 2017.94, 1166.91, 1.15, 0.0, near = true },
        { 0xC3ED327F, 2010.06, 1170.83, 1.16, 260.3, near = true },
        { 0x562CB17D, 2010.17, 1168.66, 1.16, 293.9, near = true },
        { 0xA9227024, 2013.59, 1167.49, 1.16, 312.6, near = true },
        { 0x68AA60CB, 2010.04, 1171.64, 1.15, 240.3, near = true },
        { 0x1A2F6C3C, 2019.05, 1172.98, 1.16, 184.1, near = true },
        { 0x1A94DC17, 2018.40, 1173.37, 1.15, 184.1, near = true },
        { 0xC3ED327F, 2019.35, 1166.99, 1.16, 0.0, near = true },
        { 0x7785B0CE, 2012.74, 1169.83, 1.15, 281.7, near = true },
        { 0x2D4B22B4, 2019.30, 1166.40, 1.16, 0.0, near = true },
        { 0x739EC644, 2013.15, 1170.37, 1.15, 281.7, near = true },
        { 0x332BA4D4, 2009.78, 1169.19, 1.15, 281.7, near = true },
        { 0x7801796B, 2013.15, 1168.15, 1.15, 312.6, near = true },
        { 0xC3ED327F, 2019.46, 1173.66, 1.16, 184.1, near = true },
        { 0x24B4D1A8, 2017.93, 1172.85, 1.16, 153.2, near = true },
        { 0xA9227024, 2008.02, 1162.34, 1.16, 0.0, near = true },
        { 0x7785B0CE, 2014.42, 1169.67, 1.15, 267.2, near = true },
        { 0x2D4B22B4, 2013.32, 1171.04, 1.15, 281.7, near = true },
        { 0xB99AA242, 2010.52, 1168.15, 1.15, 279.5, near = true },
        { 0x562CB17D, 2008.75, 1162.52, 1.15, 0.0, near = true },
        { 0x739EC644, 1992.98, 1170.91, 1.15, 95.5, near = true },
        { 0x2D4B22B4, 1996.98, 1177.55, 1.15, 0.0 }, -- stand_dance_hiphop_med
        { 0x562CB17D, 1992.59, 1169.83, 1.16, 10.0, near = true },
        { 0x7785B0CE, 1991.79, 1170.75, 1.16, 281.1, near = true },
        { 0x2D4B22B4, 2000.08, 1174.20, 2.06, 238.5, near = true },
        { 0x562CB17D, 1992.21, 1171.59, 1.15, 202.8, near = true },
        { 0x68AA60CB, 2024.98, 1170.04, 1.87, 93.4, near = true },
        { 0x8DCC66AD, 2012.75, 1162.17, 1.15, 127.5, near = true },
        { 0x2D4B22B4, 2012.93, 1161.43, 1.15, 60.7 }, -- stand_dance_hiphop_med
        { 0x07A03705, 2011.92, 1169.29, 1.15, 268.7, near = true },
        { 0x219B88D6, 1984.81, 1167.91, 8.35, 104.3 }, -- stand_generic
        { 0x68AA60CB, 1986.38, 1161.97, 8.35, 150.1, near = true },
        { 0xAF92DD46, 2028.33, 1168.78, 1.16, 54.6, near = true },
        { 0x739EC644, 2012.08, 1162.31, 1.16, 174.1, near = true },
        { 0xAF92DD46, 2012.51, 1168.54, 1.16, 268.7, near = true },
        { 0x332BA4D4, 2023.84, 1171.78, 1.88, 135.8, near = true },
        { 0xF65E45FB, 1984.76, 1168.94, 8.35, 128.8, near = true },
        { 0x5C7082E0, 1964.89, 1176.14, 4.80, 0.0 }, -- stand_generic_gangvibe
        { 0x08F52994, 1964.67, 1174.57, 4.79, 315.6 }, -- stand_flirty
        { 0x219B88D6, 1964.79, 1173.72, 4.80, 265.1 }, -- stand_generic
        { 0x240964F6, 1964.30, 1165.96, 4.81, 211.7, near = true },
        { 0x68AA60CB, 1965.09, 1174.99, 4.79, 89.0 }, -- stand_drink
        { 0xF65E45FB, 1963.65, 1165.68, 4.81, 231.9 }, -- stand_drink_cellphone
        { 0x5C7082E0, 1965.28, 1174.17, 4.79, 89.0 }, -- stand_generic_gangvibe
        { 0xC5F4E955, 1965.44, 1176.17, 4.80, 301.9 }, -- stand_drink_gangvibe
        { 0x219B88D6, 1964.67, 1175.38, 4.80, 89.0 }, -- stand_generic
        { 0x240964F6, 1967.34, 1167.43, 4.81, 209.7 }, -- stand_armscrossed
        { 0x68AA60CB, 1964.95, 1166.92, 4.81, 198.7, near = true },
        { 0xF65E45FB, 1965.90, 1165.53, 4.81, 208.4, near = true },
        { 0x70A9ECD3, 2018.61, 1185.96, 4.75, 320.5, near = true },
        { 0xB99AA242, 2011.76, 1166.81, 1.16, 103.8, near = true },
        { 0x562CB17D, 2011.25, 1166.35, 1.15, 0.0, near = true },
        { 0xA9227024, 2010.48, 1166.29, 1.15, 2.6, near = true },
        { 0xC3ED327F, 2007.75, 1168.65, 1.15, 281.7, near = true },
        { 0xEB184842, 2014.44, 1170.68, 1.15, 270.4, near = true },
        { 0x739EC644, 2012.11, 1171.15, 1.16, 281.7, near = true },
        { 0x562CB17D, 2018.38, 1167.26, 1.15, 0.0, near = true },
        { 0x456735B1, 2012.52, 1170.51, 1.16, 281.7, near = true },
        { 0xAF92DD46, 2011.98, 1170.18, 1.15, 281.7, near = true },
        { 0x07A03705, 2018.89, 1168.03, 1.15, 315.6, near = true },
        { 0xA9227024, 2008.11, 1167.66, 1.15, 281.7, near = true },
        { 0x739EC644, 2011.82, 1179.55, 4.67, 229.9, near = true },
        { 0x562CB17D, 2017.89, 1168.34, 1.16, 251.8, near = true },
        { 0x562CB17D, 2018.97, 1169.67, 1.16, 276.9, near = true },
        { 0x7785B0CE, 2008.36, 1168.86, 1.15, 268.3, near = true },
        { 0xAF92DD46, 2013.83, 1168.52, 1.15, 251.4, near = true },
        { 0x7801796B, 2017.86, 1169.29, 1.15, 198.6, near = true },
        { 0x8DCC66AD, 2023.17, 1171.90, 1.87, 172.9, near = true },
        { 0x562CB17D, 2023.50, 1171.31, 1.88, 54.6, near = true },
        { 0xAF92DD46, 2015.20, 1171.50, 1.15, 281.7, near = true },
        { 0x7801796B, 2014.33, 1167.64, 1.16, 281.7, near = true },
        { 0x7785B0CE, 2014.66, 1171.88, 1.16, 3.7, near = true },
        { 0x562CB17D, 2013.08, 1167.57, 1.15, 281.7, near = true },
        { 0xA9227024, 2015.22, 1169.83, 1.16, 281.7, near = true },
        { 0x68AA60CB, 2015.99, 1170.37, 1.15, 281.7, near = true },
        { 0xAF92DD46, 2012.97, 1169.04, 1.15, 281.7, near = true },
        { 0x24B4D1A8, 2014.77, 1168.15, 1.15, 312.6, near = true },
        { 0xF65E45FB, 2002.12, 1160.87, 4.21, 236.9 }, -- stand_drink_cellphone
        { 0xAF92DD46, 2003.40, 1160.54, 3.31, 269.5 }, -- stand_dance_techno_high
        { 0x7785B0CE, 2002.75, 1159.46, 3.50, 249.0 }, -- stand_dance_techno_med
        { 0x219B88D6, 2001.58, 1160.02, 4.21, 253.0 }, -- stand_generic
        { 0x68AA60CB, 2018.24, 1170.04, 1.15, 0.0, near = true },
        { 0xAF92DD46, 2018.63, 1169.08, 1.16, 315.6, near = true },
        { 0x739EC644, 2017.51, 1170.24, 1.15, 89.0, near = true },
        { 0x8DCC66AD, 2018.02, 1170.94, 1.16, 89.0, near = true },
        -- Not from the mission: guests for the upper floor and the sides of the hall, on measured free floor.
        -- The game holds about 386 of these points in total.
        { 0x2D4B22B4, 2010.25, 1159.40, 4.75, 22.5, near = true },
        { 0x8DCC66AD, 2001.00, 1173.15, 4.78, 0.0, near = true },
        { 0x2D4B22B4, 1999.86, 1174.06, 4.75, 247.5, near = true },
        { 0xE947F606, 2020.90, 1157.23, 4.75, 202.5 }, -- lean_railing_front
        { 0x8DCC66AD, 2001.18, 1177.82, 4.75, 225.0 }, -- stand_cellphone_camera_overhead
        { 0xE947F606, 2025.45, 1173.00, 4.39, 270.0 }, -- lean_railing_front
        { 0xE947F606, 2000.23, 1179.90, 4.75, 247.5, near = true },
        { 0x68AA60CB, 1999.45, 1160.00, 4.75, 270.0 }, -- stand_drink
        { 0x562CB17D, 2027.60, 1165.75, 4.75, 67.5, near = true },
        { 0x68AA60CB, 2018.13, 1159.32, 4.75, 337.5, near = true },
        { 0xE947F606, 2009.25, 1180.25, 4.75, 135.0, near = true },
        { 0x739EC644, 2025.58, 1167.17, 4.76, 247.5, near = true },
        { 0x7785B0CE, 1998.85, 1171.00, 4.75, 270.0, near = true },
        { 0xE947F606, 2022.79, 1160.51, 4.75, 22.5, near = true },
        { 0x8DCC66AD, 2000.83, 1158.58, 4.79, 337.5, near = true },
        { 0x68AA60CB, 2027.40, 1173.75, 4.75, 112.5, near = true },
        { 0x739EC644, 2000.53, 1170.47, 4.78, 45.0 }, -- stand_cheer
        { 0xE947F606, 2000.39, 1167.61, 4.78, 45.0, near = true },
        { 0x8DCC66AD, 2001.11, 1162.11, 4.75, 315.0 }, -- stand_cellphone_camera_overhead
        { 0xE947F606, 1999.75, 1166.00, 4.75, 270.0, near = true },
        { 0xE947F606, 2024.96, 1176.96, 4.75, 135.0, near = true },
        { 0xE947F606, 2007.00, 1157.95, 4.75, 0.0, near = true },
        { 0xE947F606, 2018.10, 1179.77, 4.75, 202.5, near = true },
        { 0x7785B0CE, 2026.18, 1171.18, 4.75, 315.0, near = true },
        { 0xE947F606, 2027.86, 1167.06, 4.75, 67.5, near = true },
        { 0x562CB17D, 2021.75, 1159.60, 4.75, 22.5, near = true },
        { 0x7785B0CE, 2005.00, 1181.00, 4.75, 203.6 }, -- stand_dance_techno_med
        { 0x739EC644, 2001.00, 1181.00, 4.75, 218.1, near = true },
        { 0x7785B0CE, 2005.00, 1158.00, 4.75, 312.6, near = true },
        { 0x739EC644, 2021.00, 1180.00, 4.75, 155.1, near = true },
        { 0x240964F6, 2007.00, 1181.00, 4.75, 208.1, near = true },
        { 0x68AA60CB, 2024.00, 1178.00, 4.75, 135.5, near = true },
        { 0x562CB17D, 2018.09, 1157.61, 4.75, 171.8, near = true },
        { 0x84B11560, 2017.40, 1156.85, 4.75, 284.2, near = true },
        { 0x739EC644, 2018.43, 1156.55, 4.75, 44.1, near = true },
        { 0x240964F6, 2009.02, 1157.62, 4.75, 178.5, near = true },
        { 0x68AA60CB, 2008.42, 1156.77, 4.75, 291.9, near = true },
        { 0x68AA60CB, 2009.53, 1156.67, 4.75, 58.0 }, -- stand_drink
        { 0x7785B0CE, 2007.56, 1176.56, 1.15, 315.4, near = true },
        { 0x739EC644, 2008.61, 1176.88, 1.15, 78.5, near = true },
        { 0x562CB17D, 1996.51, 1164.61, 4.75, 308.4 }, -- stand_dance_latin_med
        { 0x739EC644, 1997.50, 1165.36, 4.75, 125.7 }, -- stand_cheer
        { 0x2D4B22B4, 1996.66, 1165.52, 4.75, 213.0 }, -- stand_dance_hiphop_med
        { 0x7785B0CE, 1996.34, 1179.52, 4.75, 146.4 }, -- stand_dance_techno_med
        { 0x562CB17D, 1995.38, 1179.05, 4.75, 265.6 }, -- stand_dance_latin_med
        { 0x240964F6, 2012.38, 1176.98, 1.15, 272.0, near = true },
        { 0x219B88D6, 2012.97, 1176.38, 1.15, 356.9, near = true },
        { 0x68AA60CB, 2013.62, 1177.03, 1.15, 92.4, near = true },
        { 0x08F52994, 2012.97, 1177.62, 1.15, 183.1, near = true },
        { 0x68AA60CB, 2000.47, 1163.68, 4.75, 301.0, near = true },
        { 0xC5F4E955, 2001.50, 1163.63, 4.75, 53.2, near = true },
        { 0xC5F4E955, 2001.08, 1164.61, 4.75, 172.2, near = true },
        { 0x68AA60CB, 1990.59, 1169.82, 4.75, 72.7 }, -- stand_drink
        { 0x08F52994, 1989.74, 1170.56, 4.75, 205.1 }, -- stand_flirty
        { 0xA98783F1, 1989.52, 1169.60, 4.75, 309.9 }, -- stand_cellphone
        { 0xAF92DD46, 2014.30, 1179.60, 1.15, 36.2, near = true },
        { 0x739EC644, 2013.71, 1180.41, 1.15, 215.4, near = true },
        { 0x2D4B22B4, 1998.56, 1174.26, 4.75, 114.4, near = true },
        { 0x562CB17D, 1997.76, 1174.57, 4.75, 203.1 }, -- stand_dance_latin_med
        { 0x332BA4D4, 1997.42, 1173.77, 4.75, 291.6, near = true },
        { 0x7785B0CE, 1998.26, 1173.44, 4.75, 24.5, near = true },
        { 0x332BA4D4, 2019.79, 1179.58, 1.15, 200.1, near = true },
        { 0x332BA4D4, 2019.44, 1178.74, 1.15, 294.5 }, -- stand_dance_hiphop_sexy_med
        { 0x2D4B22B4, 2020.23, 1178.43, 1.15, 22.1 }, -- stand_dance_hiphop_med
        { 0x7785B0CE, 2020.52, 1179.34, 1.15, 123.7 }, -- stand_dance_techno_med
        { 0x739EC644, 1997.79, 1168.42, 4.75, 340.1, near = true },
        { 0x84B11560, 1998.59, 1168.82, 4.75, 73.3, near = true },
        { 0xAF92DD46, 1998.06, 1169.62, 4.75, 174.4, near = true },
        { 0x332BA4D4, 1997.41, 1169.19, 4.75, 251.9, near = true },
        { 0x7785B0CE, 2021.41, 1158.71, 1.15, 54.9, near = true },
        { 0x562CB17D, 2020.56, 1159.23, 1.15, 242.4, near = true },
        { 0xC5F4E955, 2020.29, 1159.45, 4.75, 28.4, near = true },
        { 0x68AA60CB, 2019.39, 1160.12, 4.75, 258.5, near = true },
        { 0x562CB17D, 2025.44, 1174.73, 4.75, 295.5, near = true },
        { 0x2D4B22B4, 2026.19, 1174.41, 4.75, 17.7, near = true },
        { 0x562CB17D, 2026.60, 1175.14, 4.75, 103.2, near = true },
        { 0x562CB17D, 2025.78, 1175.58, 4.75, 200.3, near = true },
        { 0x7785B0CE, 2026.34, 1169.52, 4.75, 146.3, near = true },
        { 0x84B11560, 2025.41, 1169.18, 4.75, 253.4, near = true },
        { 0xA98783F1, 1991.71, 1166.59, 1.15, 324.4, near = true },
        { 0x08F52994, 1992.34, 1167.36, 1.15, 136.7 }, -- stand_flirty
        { 0x562CB17D, 2001.00, 1176.50, 4.75, 180.4, near = true },
        { 0x2D4B22B4, 2001.10, 1175.51, 4.75, 11.3, near = true },
        { 0x739EC644, 1994.65, 1161.36, 1.15, 224.6 }, -- stand_cheer
        { 0x562CB17D, 1995.41, 1160.71, 1.15, 54.3 }, -- stand_dance_latin_med
        { 0x562CB17D, 1990.62, 1178.97, 4.75, 87.4 }, -- stand_dance_latin_med
        { 0x739EC644, 1989.55, 1178.57, 4.75, 313.6 }, -- stand_cheer
        { 0x2D4B22B4, 1992.17, 1178.60, 1.15, 163.9 }, -- stand_dance_hiphop_med
        { 0x2D4B22B4, 1991.38, 1177.97, 1.15, 273.0 }, -- stand_dance_hiphop_med
        { 0x2D4B22B4, 1992.32, 1177.47, 1.15, 30.6 }, -- stand_dance_hiphop_med
        { 0x7785B0CE, 2026.78, 1163.42, 4.75, 338.8, near = true },
        { 0xAF92DD46, 2027.57, 1164.24, 4.75, 112.7, near = true },
        { 0x562CB17D, 2026.55, 1164.43, 4.75, 226.0, near = true },
        { 0x240964F6, 1998.13, 1159.61, 1.15, 167.7 }, -- stand_armscrossed
        { 0x08F52994, 1997.39, 1158.90, 1.15, 278.8 }, -- stand_flirty
        { 0x68AA60CB, 1998.39, 1158.52, 1.15, 39.0 }, -- stand_drink
        { 0x08F52994, 2013.34, 1158.48, 1.15, 32.9, near = true },
        { 0x240964F6, 2013.54, 1159.31, 1.15, 119.8, near = true },
        { 0x219B88D6, 2012.64, 1159.51, 1.15, 215.0, near = true },
        { 0x219B88D6, 2012.44, 1158.73, 1.15, 295.6, near = true },
        { 0xA98783F1, 2012.45, 1184.43, 4.75, 133.6 }, -- stand_cellphone
        { 0x68AA60CB, 2011.53, 1183.60, 4.75, 310.0 }, -- stand_drink
        { 0xA98783F1, 2012.44, 1183.57, 4.75, 45.7 }, -- stand_cellphone
        { 0x68AA60CB, 2002.64, 1158.35, 4.75, 226.2, near = true },
        { 0x68AA60CB, 2003.26, 1157.57, 4.75, 31.6, near = true },
        { 0x68AA60CB, 1996.22, 1156.42, 4.75, 20.7, near = true },
        { 0xA98783F1, 1996.31, 1157.54, 4.75, 150.1, near = true },
        { 0x68AA60CB, 1995.38, 1157.02, 4.75, 268.1 }, -- stand_drink
        { 0xA98783F1, 2000.43, 1168.55, 2.05, 44.0, near = true },
        { 0x240964F6, 2000.25, 1169.57, 2.05, 155.9, near = true },
        { 0x68AA60CB, 1999.40, 1168.84, 2.05, 284.7, near = true },
        { 0x7785B0CE, 1996.59, 1160.81, 4.75, 72.6, near = true },
        { 0x7785B0CE, 1995.63, 1160.50, 4.75, 323.5 }, -- stand_dance_techno_med
        { 0x68AA60CB, 2016.44, 1157.25, 1.15, 119.5, near = true },
        { 0x68AA60CB, 2015.62, 1156.68, 1.15, 310.5, near = true },
        { 0x240964F6, 2022.38, 1178.99, 4.75, 271.3, near = true },
        { 0xC5F4E955, 2023.01, 1178.38, 4.75, 1.2, near = true },
        { 0x68AA60CB, 2023.62, 1179.00, 4.75, 90.3, near = true },
        { 0xA98783F1, 2022.92, 1179.61, 4.75, 187.5, near = true },
        { 0x84B11560, 2009.43, 1183.45, 4.75, 136.2, near = true },
        { 0x739EC644, 2008.41, 1183.20, 4.75, 251.2, near = true },
        { 0xAF92DD46, 2009.05, 1182.38, 4.75, 4.9, near = true },
        { 0xAF92DD46, 2025.05, 1160.38, 4.75, 4.2 }, -- stand_dance_techno_high
        { 0x332BA4D4, 2025.62, 1160.96, 4.75, 86.7 }, -- stand_dance_hiphop_sexy_med
        { 0x84B11560, 2025.00, 1161.62, 4.75, 180.3 }, -- stand_dance_techno_sexy_med
        { 0x332BA4D4, 2024.38, 1161.01, 4.75, 269.1 }, -- stand_dance_hiphop_sexy_med
        { 0x562CB17D, 1995.04, 1169.50, 4.75, 5.1 }, -- stand_dance_latin_med
        { 0x739EC644, 1994.89, 1170.49, 4.75, 193.2 }, -- stand_cheer
        { 0x2D4B22B4, 2027.62, 1171.51, 4.75, 321.9, near = true },
        { 0x332BA4D4, 2028.48, 1171.61, 4.75, 51.2, near = true },
        { 0xAF92DD46, 2028.37, 1172.50, 4.75, 143.5, near = true },
        { 0x2D4B22B4, 2027.52, 1172.40, 4.75, 230.4, near = true },
        { 0x68AA60CB, 2020.62, 1180.96, 4.75, 86.4 }, -- stand_drink
        { 0x68AA60CB, 2020.20, 1181.59, 4.75, 161.1 }, -- stand_drink
        { 0x68AA60CB, 2019.41, 1181.20, 4.75, 250.9 }, -- stand_drink
        { 0x68AA60CB, 2019.90, 1180.39, 4.75, 351.0, near = true },
        { 0x68AA60CB, 1988.51, 1179.62, 1.15, 308.1 }, -- stand_drink
        { 0xA98783F1, 1989.59, 1179.81, 1.15, 71.8 }, -- stand_cellphone
        { 0x7785B0CE, 1992.86, 1155.48, 4.75, 196.0 }, -- stand_dance_techno_med
        { 0x84B11560, 1993.05, 1154.50, 4.75, 5.9, near = true },
        { 0xA98783F1, 1993.56, 1163.57, 1.15, 314.5 }, -- stand_cellphone
        { 0xC5F4E955, 1994.59, 1163.81, 1.15, 72.0 }, -- stand_drink_gangvibe
        { 0xA98783F1, 2003.19, 1181.59, 4.75, 161.7, near = true },
        { 0x219B88D6, 2002.42, 1181.22, 4.75, 249.0, near = true },
        { 0x08F52994, 2002.81, 1180.41, 4.75, 341.9, near = true },
        { 0x562CB17D, 2019.38, 1162.00, 1.15, 269.5 }, -- stand_dance_latin_med
        { 0x2D4B22B4, 2020.33, 1161.47, 1.15, 32.1, near = true },
    } :: { { number } },
}

local HEADLINERS_PACKED: { CastMember } = {
    { model = "cs_tal_dj_sj", x = 2022.26, y = 1169.62, z = 1.87, heading = 90.0, tag = "dj", tier = 0, dict = DICT_DJ, clip = "base", rate = 0.93 },
    { model = "a_m_y_aa_nightlife_sexy_mixed_mid_00", x = 2007.75, y = 1168.65, z = 1.15, heading = 281.7, tag = "dancer", tier = 0, dict = DICT_M_TECHNO_HANDS, clip = "base", rate = 1.00 },
    { model = "m_clb_party_f_00", x = 2007.24, y = 1162.78, z = 1.15, heading = 300.0, tag = "dancer", tier = 0, dict = DICT_F_TECHNO_HANDS, clip = "base", rate = 1.07 },
    { model = "a_f_y_aa_nightlife_sexy_mixed_mid_00", x = 2024.64, y = 1170.82, z = 4.75, heading = 65.5, tag = "dancer", tier = 0, dict = DICT_F_HH_HIGH, clip = "base", rate = 0.99 },
    { model = "a_f_y_aa_localnightlife_sexy_mixed_mid_00", x = 2024.61, y = 1169.41, z = 4.75, heading = 91.9, tag = "dancer", tier = 0, dict = DICT_F_LATIN_HANDS, clip = "base", rate = 1.06 },
    { model = "a_m_y_aa_clubgay_nightlife_mixed_mid_00", x = 2015.76, y = 1178.85, z = 4.21, heading = 327.0, tag = "dancer", tier = 0, dict = DICT_M_HH_HIGH, clip = "base", rate = 0.98 },
    { model = "a_m_y_aa_nightlife_sexy_mixed_mid_00", x = 2012.11, y = 1171.15, z = 1.15, heading = 281.7, tag = "dancer", tier = 0, dict = DICT_M_CHEER, clip = "base", rate = 1.05 },
    { model = "a_f_y_aa_nightlife_casual_mixed_mid_00", x = 2013.17, y = 1162.76, z = 1.15, heading = 63.9, tag = "dancer", tier = 0, dict = DICT_F_HH_SEXY_HIGH, clip = "base", rate = 0.97 },
    { model = "a_f_y_aa_sugarbaby_nightlife_mixed_mid_00", x = 2024.49, y = 1169.92, z = 4.75, heading = 51.8, tag = "dancer", tier = 0, dict = DICT_F_TECHNO_MAX, clip = "base", rate = 1.04 },
    { model = "a_m_y_aa_clubgay_nightlife_mixed_mid_00", x = 2012.17, y = 1180.11, z = 4.67, heading = 232.7, tag = "dancer", tier = 0, dict = DICT_M_HH_MED, clip = "base", rate = 0.96 },
    { model = "a_f_y_aa_localnightlife_sexy_mixed_mid_00", x = 2018.56, y = 1166.49, z = 1.15, heading = 0.0, tag = "dancer", tier = 0, dict = DICT_F_HH_MED, clip = "base", rate = 1.03 },
    { model = "a_m_y_aa_nightlife_sexy_mixed_mid_00", x = 2012.15, y = 1168.27, z = 1.15, heading = 281.7, tag = "dancer", tier = 0, dict = DICT_M_TECHNO_HIGH, clip = "base", rate = 0.95 },
    { model = "m_clb_party_m_00", x = 2022.08, y = 1171.61, z = 1.87, heading = 103.4, tag = "stage", tier = 0, dict = DICT_M_CHEER, clip = "base", rate = 1.02 },
    { model = "a_m_y_aa_localnightlife_sexy_mixed_mid_00", x = 2018.38, y = 1167.26, z = 1.15, heading = 0.0, tag = "dancer", tier = 0, dict = DICT_M_LATIN_MED, clip = "base", rate = 0.94 },
    { model = "a_f_y_aa_localnightlife_casual_mixed_mid_00", x = 2024.98, y = 1170.06, z = 4.75, heading = 104.6, tag = "dancer", tier = 0, dict = DICT_F_LATIN_HIGH, clip = "base", rate = 1.01 },
    { model = "a_m_y_aa_nightlife_casual_mixed_mid_00", x = 2018.64, y = 1172.01, z = 1.15, heading = 89.0, tag = "dancer", tier = 0, dict = DICT_M_HH_LOW, clip = "base", rate = 0.93 },
    { model = "a_f_y_aa_raver_nightlife_mixed_mid_00", x = 2015.09, y = 1163.01, z = 1.15, heading = 63.9, tag = "dancer", tier = 0, dict = DICT_F_HH_SEXY_MED, clip = "base", rate = 1.00 },
    { model = "a_m_y_aa_nightlife_sexy_mixed_mid_00", x = 2012.52, y = 1170.51, z = 1.15, heading = 281.7, tag = "dancer", tier = 0, dict = DICT_M_TECHNO_HMAX, clip = "base", rate = 1.07 },
    { model = "a_m_y_aa_localnightlife_sexy_mixed_mid_00", x = 2019.21, y = 1171.57, z = 1.15, heading = 89.0, tag = "dancer", tier = 0, dict = DICT_M_ROCK_HIGH, clip = "base", rate = 0.99 },
    { model = "a_f_y_aa_nightlife_sexy_mixed_mid_00", x = 2011.98, y = 1170.18, z = 1.15, heading = 281.7, tag = "dancer", tier = 0, dict = DICT_F_TECHNO_HIGH, clip = "base", rate = 1.06 },
    { model = "a_m_y_aa_nightlife_sexy_mixed_mid_00", x = 2008.83, y = 1167.94, z = 1.15, heading = 312.6, tag = "dancer", tier = 0, dict = DICT_M_CHEER_B, clip = "base", rate = 0.98 },
    { model = "a_m_y_aa_nightlife_casual_mixed_mid_00", x = 2018.89, y = 1168.03, z = 1.15, heading = 315.6, tag = "dancer", tier = 0, dict = DICT_M_HH_SEXY_LOW, clip = "base", rate = 1.05 },
    { model = "a_m_y_aa_nightlife_sexy_mixed_mid_00", x = 2012.49, y = 1169.47, z = 1.15, heading = 281.7, tag = "dancer", tier = 0, dict = DICT_M_TECHNO_MED, clip = "base", rate = 0.97 },
    { model = "a_m_y_aa_localnightlife_sexy_mixed_mid_00", x = 2019.05, y = 1172.98, z = 1.15, heading = 184.1, tag = "dancer", tier = 0, dict = DICT_M_LATIN_SEXY_H, clip = "base", rate = 1.04 },
    { model = "a_f_y_aa_touristglam_sexy_mixed_mid_00", x = 2019.22, y = 1172.04, z = 1.15, heading = 89.0, tag = "dancer", tier = 0, dict = DICT_F_CHEER, clip = "base", rate = 0.96 },
    { model = "a_f_x_aa_hiphop_nightlife_mixed_mid_00", x = 2013.90, y = 1162.93, z = 1.15, heading = 63.9, tag = "dancer", tier = 0, dict = DICT_F_LATIN_SEXY_H, clip = "base", rate = 1.03 },
    { model = "a_f_x_aa_localrefined_nightlife_mixed_high_00", x = 2014.58, y = 1162.93, z = 1.15, heading = 63.9, tag = "dancer", tier = 0, dict = DICT_F_TECHNO_SEXY_H, clip = "base", rate = 0.95 },
    { model = "s_m_x_aa_bartenderdive_00", x = 2015.71, y = 1185.99, z = 4.75, heading = 162.6, tag = "bar", tier = 0, dict = DICT_BARTENDER_M, clip = "base", rate = 1.02 },
    { model = "a_f_y_aa_localnightlife_sexy_mixed_mid_00", x = 2018.40, y = 1173.37, z = 1.15, heading = 184.1, tag = "dancer", tier = 0, dict = DICT_F_HH_SEXY_MAX, clip = "base", rate = 0.94 },
    { model = "a_m_y_aa_localnightlife_sexy_mixed_mid_00", x = 2019.35, y = 1166.99, z = 1.15, heading = 0.0, tag = "dancer", tier = 0, dict = DICT_M_TECHNO_HANDS, clip = "base", rate = 1.01 },
    { model = "a_m_y_aa_touristeuro_nightlife_mixed_mid_00", x = 2008.11, y = 1167.66, z = 1.15, heading = 281.7, tag = "dancer", tier = 0, dict = DICT_M_HH_HIGH, clip = "base", rate = 0.93 },
    { model = "a_m_y_aa_clubgay_nightlife_mixed_mid_00", x = 2011.82, y = 1179.55, z = 4.67, heading = 229.9, tag = "dancer", tier = 0, dict = DICT_M_CHEER, clip = "base", rate = 1.00 },
    { model = "a_m_y_aa_localnightlife_sexy_mixed_mid_00", x = 2019.30, y = 1166.40, z = 1.15, heading = 0.0, tag = "dancer", tier = 0, dict = DICT_M_HH_MED, clip = "base", rate = 1.07 },
    { model = "a_m_y_aa_clubgay_nightlife_mixed_mid_00", x = 2016.32, y = 1179.29, z = 4.67, heading = 119.7, tag = "dancer", tier = 0, dict = DICT_M_TECHNO_HIGH, clip = "base", rate = 0.99 },
    { model = "a_f_y_aa_nightlife_sexy_mixed_mid_00", x = 2017.89, y = 1168.34, z = 1.15, heading = 251.8, tag = "dancer", tier = 0, dict = DICT_F_LATIN_MED, clip = "base", rate = 1.06 },
    { model = "a_m_y_aa_localnightlife_casual_mixed_mid_00", x = 2018.97, y = 1169.67, z = 1.15, heading = 276.9, tag = "dancer", tier = 0, dict = DICT_M_LATIN_MED, clip = "base", rate = 0.98 },
    { model = "a_f_y_aa_nightlife_sexy_mixed_mid_00", x = 2008.36, y = 1168.86, z = 1.15, heading = 268.3, tag = "dancer", tier = 0, dict = DICT_F_TECHNO_MED, clip = "base", rate = 1.05 },
    { model = "a_f_x_aa_promotergirl_nightlife_mixed_mid_00", x = 2007.97, y = 1167.07, z = 1.15, heading = 330.5, tag = "dancer", tier = 0, dict = DICT_F_TWERK, clip = "base", rate = 0.97 },
    { model = "s_m_m_aa_bouncerhigh_00", x = 1993.68, y = 1159.13, z = 4.75, heading = 274.6, tag = "security", tier = 0, dict = DICT_GUARD, clip = "base", rate = 0.96 },
    { model = "s_f_x_aa_bartendergeneralsexy_00", x = 2000.09, y = 1155.70, z = 4.75, heading = 0.0, tag = "bar", tier = 0, dict = DICT_BARTENDER_F, clip = "base", rate = 1.03 },
    { model = "a_f_y_aa_localnightlife_sexy_mixed_mid_00", x = 2019.46, y = 1173.66, z = 1.15, heading = 184.1, tag = "dancer", tier = 0, dict = DICT_F_TECHNO_HANDS, clip = "base", rate = 0.95 },
    { model = "s_m_x_aa_bartenderdive_00", x = 2005.27, y = 1153.97, z = 4.75, heading = 335.8, tag = "bar", tier = 0, dict = DICT_BARTENDER_M, clip = "base", rate = 1.02 },
    { model = "s_m_x_aa_bartenderdive_00", x = 2019.40, y = 1184.61, z = 4.75, heading = 153.9, tag = "bar", tier = 0, dict = DICT_BARTENDER_M, clip = "base", rate = 0.94 },
    { model = "a_m_y_aa_localnightlife_sexy_mixed_mid_00", x = 2017.93, y = 1172.85, z = 1.15, heading = 153.2, tag = "dancer", tier = 0, dict = DICT_M_HH_LOW, clip = "base", rate = 1.01 },
    { model = "a_m_y_aa_clubgay_nightlife_mixed_mid_00", x = 2014.82, y = 1179.60, z = 4.21, heading = 283.9, tag = "dancer", tier = 0, dict = DICT_M_TECHNO_HMAX, clip = "base", rate = 0.93 },
    { model = "a_f_y_aa_localnightlife_sexy_mixed_mid_00", x = 2008.02, y = 1162.34, z = 1.15, heading = 300.0, tag = "dancer", tier = 0, dict = DICT_F_HH_HIGH, clip = "base", rate = 1.00 },
    { model = "a_m_y_aa_raver_nightlife_mixed_mid_00", x = 2017.86, y = 1169.29, z = 1.15, heading = 198.6, tag = "dancer", tier = 0, dict = DICT_M_ROCK_HIGH, clip = "base", rate = 1.07 },
    { model = "s_f_x_aa_bartendergeneralsexy_00", x = 2015.49, y = 1154.08, z = 1.15, heading = 8.7, tag = "bar", tier = 0, dict = DICT_BARTENDER_F, clip = "base", rate = 0.99 },
    { model = "a_m_y_aa_clubgay_nightlife_mixed_mid_00", x = 2015.63, y = 1180.18, z = 4.67, heading = 145.4, tag = "dancer", tier = 0, dict = DICT_M_CHEER_B, clip = "base", rate = 1.06 },
    { model = "a_f_y_aa_sugarbaby_nightlife_mixed_mid_00", x = 2007.40, y = 1162.11, z = 1.15, heading = 300.0, tag = "dancer", tier = 0, dict = DICT_F_LATIN_HANDS, clip = "base", rate = 0.98 },
    { model = "a_m_y_aa_nightlife_sexy_mixed_mid_00", x = 2011.91, y = 1169.00, z = 1.15, heading = 281.7, tag = "dancer", tier = 0, dict = DICT_M_HH_SEXY_LOW, clip = "base", rate = 1.05 },
    { model = "a_m_y_aa_nightlife_casual_mixed_mid_00", x = 2010.00, y = 1172.40, z = 1.15, heading = 305.3, tag = "scenario", tier = 0, dict = DICT_M_HH_HIGH, clip = "base", rate = 1.01 },
    { model = "a_f_y_aa_localnightlife_sexy_mixed_mid_00", x = 2012.83, y = 1160.60, z = 4.21, heading = 286.6, tag = "scenario", tier = 0, dict = DICT_F_LATIN_HANDS, clip = "base", rate = 1.05 },
    { model = "a_m_y_aa_localnightlife_sexy_mixed_mid_00", x = 2011.35, y = 1160.47, z = 4.67, heading = 327.4, tag = "scenario", tier = 0, dict = DICT_M_HH_MED, clip = "base", rate = 1.04 },
    { model = "a_f_y_aa_nightlife_casual_mixed_mid_00", x = 2016.21, y = 1165.06, z = 2.08, heading = 354.5, tag = "scenario", tier = 0, dict = DICT_F_TWERK, clip = "base", rate = 1.03 },
    { model = "a_m_x_aa_hiphop_nightlife_mixed_mid_00", x = 2016.88, y = 1165.52, z = 2.08, heading = 50.6, tag = "scenario", tier = 0, dict = DICT_M_TECHNO_MED, clip = "base", rate = 0.92 },
    { model = "a_f_y_aa_sugarbaby_nightlife_mixed_mid_00", x = 2009.83, y = 1174.20, z = 2.08, heading = 186.2, tag = "scenario", tier = 0, dict = DICT_F_TECHNO_SEXY_H, clip = "base", rate = 0.92 },
    { model = "a_m_y_aa_touristeuro_nightlife_mixed_mid_00", x = 2017.21, y = 1173.85, z = 2.08, heading = 135.5, tag = "scenario", tier = 0, dict = DICT_M_TECHNO_MED, clip = "base", rate = 0.99 },
    { model = "a_f_y_aa_localnightlife_casual_mixed_mid_00", x = 2009.56, y = 1165.10, z = 2.08, heading = 351.5, tag = "scenario", tier = 0, dict = DICT_F_LATIN_SEXY_H, clip = "base", rate = 1.05 },
    { model = "a_m_y_aa_localnightlife_casual_mixed_mid_00", x = 2013.33, y = 1165.34, z = 2.08, heading = 316.7, tag = "scenario", tier = 0, dict = DICT_M_LATIN_MED, clip = "base", rate = 0.94 },
    { model = "a_f_y_aa_raver_nightlife_mixed_mid_00", x = 2012.00, y = 1159.48, z = 4.67, heading = 315.1, tag = "scenario", tier = 0, dict = DICT_F_HH_HIGH, clip = "base", rate = 1.06 },
    { model = "a_m_y_aa_raver_nightlife_mixed_mid_00", x = 2014.88, y = 1160.24, z = 4.21, heading = 56.0, tag = "scenario", tier = 0, dict = DICT_M_HH_LOW, clip = "base", rate = 0.98 },
    { model = "a_f_y_aa_touristglam_sexy_mixed_mid_00", x = 2016.51, y = 1160.31, z = 4.67, heading = 62.0, tag = "scenario", tier = 0, dict = DICT_F_HH_MED, clip = "base", rate = 0.99 },
    { model = "a_m_x_aa_altfashion_nightlife_mixed_high_00", x = 2013.45, y = 1161.68, z = 4.21, heading = 95.3, tag = "scenario", tier = 0, dict = DICT_M_HH_MED, clip = "base", rate = 0.96 },
    { model = "a_f_x_aa_hiphop_nightlife_mixed_mid_00", x = 2022.13, y = 1168.45, z = 1.87, heading = 89.8, tag = "scenario", tier = 0, dict = DICT_F_TECHNO_HIGH, clip = "base", rate = 0.93 },
    { model = "a_m_y_aa_nightlife_sexy_mixed_mid_00", x = 2012.59, y = 1158.94, z = 4.67, heading = 331.5, tag = "scenario", tier = 0, dict = DICT_M_ROCK_HIGH, clip = "base", rate = 0.97 },
    { model = "a_f_x_aa_localrefined_nightlife_mixed_high_00", x = 2015.44, y = 1161.81, z = 4.21, heading = 336.4, tag = "scenario", tier = 0, dict = DICT_F_TECHNO_HANDS, clip = "base", rate = 1.05 },
    { model = "a_m_m_aa_bigshot_nightlife_mixed_high_00", x = 2014.05, y = 1173.44, z = 1.62, heading = 197.1, tag = "scenario", tier = 0, dict = DICT_M_LATIN_MED, clip = "base", rate = 0.94 },
    { model = "a_f_x_aa_promotergirl_nightlife_mixed_mid_00", x = 2014.31, y = 1159.58, z = 4.21, heading = 252.7, tag = "scenario", tier = 0, dict = DICT_F_HH_HIGH, clip = "base", rate = 1.06 },
    { model = "a_m_y_aa_nightlife_casual_mixed_mid_00", x = 2012.39, y = 1161.50, z = 4.21, heading = 318.4, tag = "scenario", tier = 0, dict = DICT_M_TECHNO_HANDS, clip = "base", rate = 0.96 },
    { model = "a_f_y_aa_nightlife_sexy_mixed_mid_00", x = 2014.39, y = 1162.03, z = 4.21, heading = 304.6, tag = "scenario", tier = 0, dict = DICT_F_TWERK, clip = "base", rate = 1.03 },
    { model = "a_m_y_aa_localnightlife_sexy_mixed_mid_00", x = 2008.95, y = 1165.65, z = 2.08, heading = 323.2, tag = "scenario", tier = 0, dict = DICT_M_TECHNO_HIGH, clip = "base", rate = 1.05 },
    { model = "a_f_y_aa_localnightlife_sexy_mixed_mid_00", x = 2009.04, y = 1173.57, z = 2.08, heading = 229.6, tag = "scenario", tier = 0, dict = DICT_F_TECHNO_HANDS, clip = "base", rate = 1.02 },
    { model = "a_m_x_aa_hiphop_nightlife_mixed_mid_00", x = 2012.50, y = 1165.35, z = 2.08, heading = 32.7, tag = "scenario", tier = 0, dict = DICT_M_TECHNO_MED, clip = "base", rate = 1.02 },
    { model = "a_f_y_aa_nightlife_casual_mixed_mid_00", x = 2008.51, y = 1172.28, z = 2.08, heading = 93.8, tag = "scenario", tier = 0, dict = DICT_F_LATIN_HIGH, clip = "base", rate = 0.93 },
    { model = "a_m_y_aa_touristeuro_nightlife_mixed_mid_00", x = 2015.34, y = 1158.88, z = 4.67, heading = 26.1, tag = "scenario", tier = 0, dict = DICT_M_ROCK_HIGH, clip = "base", rate = 1.03 },
    { model = "a_f_y_aa_sugarbaby_nightlife_mixed_mid_00", x = 2015.80, y = 1166.94, z = 1.15, heading = 57.0, tag = "scenario", tier = 0, dict = DICT_F_TWERK, clip = "base", rate = 1.06 },
    { model = "a_m_y_aa_localnightlife_casual_mixed_mid_00", x = 2003.33, y = 1174.99, z = 1.15, heading = 229.8, tag = "scenario", tier = 0, dict = DICT_M_ROCK_HIGH, clip = "base", rate = 0.98 },
    { model = "a_f_y_aa_localnightlife_casual_mixed_mid_00", x = 2015.97, y = 1159.32, z = 4.67, heading = 43.2, tag = "scenario", tier = 0, dict = DICT_F_HH_MED, clip = "base", rate = 1.05 },
    { model = "a_m_y_aa_raver_nightlife_mixed_mid_00", x = 2017.22, y = 1171.94, z = 2.08, heading = 180.8, tag = "scenario", tier = 0, dict = DICT_M_HH_LOW, clip = "base", rate = 0.92 },
    { model = "a_f_y_aa_raver_nightlife_mixed_mid_00", x = 2017.24, y = 1167.31, z = 2.08, heading = 3.5, tag = "scenario", tier = 0, dict = DICT_F_TECHNO_HANDS, clip = "base", rate = 1.08 },
    { model = "a_m_x_aa_altfashion_nightlife_mixed_high_00", x = 2009.96, y = 1160.72, z = 1.15, heading = 184.4, tag = "scenario", tier = 0, dict = DICT_M_LATIN_MED, clip = "base", rate = 1.01 },
    { model = "a_m_y_aa_nightlife_sexy_mixed_mid_00", x = 2026.15, y = 1180.95, z = 1.15, heading = 107.9, tag = "scenario", tier = 0, dict = DICT_M_CHEER, clip = "base", rate = 0.91 },
    { model = "a_f_x_aa_hiphop_nightlife_mixed_mid_00", x = 2004.19, y = 1169.70, z = 2.05, heading = 272.3, tag = "scenario", tier = 0, dict = DICT_F_HH_HIGH, clip = "base", rate = 0.97 },
    { model = "a_m_m_aa_bigshot_nightlife_mixed_high_00", x = 1999.62, y = 1173.04, z = 2.05, heading = 240.6, tag = "scenario", tier = 0, dict = DICT_M_LATIN_MED, clip = "base", rate = 0.99 },
    { model = "a_f_x_aa_localrefined_nightlife_mixed_high_00", x = 2009.18, y = 1169.38, z = 1.15, heading = 203.6, tag = "scenario", tier = 0, dict = DICT_F_HH_HIGH, clip = "base", rate = 1.00 },
    { model = "a_m_y_aa_nightlife_casual_mixed_mid_00", x = 2012.39, y = 1167.52, z = 1.15, heading = 25.7, tag = "scenario", tier = 0, dict = DICT_M_HH_LOW, clip = "base", rate = 0.97 },
    { model = "a_f_x_aa_promotergirl_nightlife_mixed_mid_00", x = 1992.88, y = 1169.64, z = 7.63, heading = 273.0, tag = "scenario", tier = 0, dict = DICT_F_TECHNO_HANDS, clip = "base", rate = 1.00 },
    { model = "a_m_y_aa_localnightlife_sexy_mixed_mid_00", x = 2016.98, y = 1170.79, z = 1.15, heading = 146.4, tag = "scenario", tier = 0, dict = DICT_M_LATIN_MED, clip = "base", rate = 1.00 },
    { model = "a_f_y_aa_nightlife_sexy_mixed_mid_00", x = 2016.99, y = 1168.56, z = 1.15, heading = 69.9, tag = "scenario", tier = 0, dict = DICT_F_TECHNO_SEXY_H, clip = "base", rate = 1.03 },
    { model = "a_m_x_aa_hiphop_nightlife_mixed_mid_00", x = 2011.61, y = 1160.24, z = 1.15, heading = 330.4, tag = "scenario", tier = 0, dict = DICT_M_TECHNO_MED, clip = "base", rate = 1.04 },
    { model = "a_f_y_aa_localnightlife_sexy_mixed_mid_00", x = 2014.48, y = 1176.92, z = 4.21, heading = 105.3, tag = "scenario", tier = 0, dict = DICT_F_TWERK, clip = "base", rate = 0.94 },
    { model = "a_m_y_aa_touristeuro_nightlife_mixed_mid_00", x = 2011.49, y = 1179.10, z = 4.67, heading = 243.3, tag = "scenario", tier = 0, dict = DICT_M_TECHNO_HIGH, clip = "base", rate = 0.91 },
    { model = "a_f_y_aa_nightlife_casual_mixed_mid_00", x = 2013.57, y = 1176.91, z = 4.21, heading = 175.2, tag = "scenario", tier = 0, dict = DICT_F_TWERK, clip = "base", rate = 0.96 },
    { model = "a_f_x_aa_promotergirl_nightlife_mixed_mid_00", x = 1998.60, y = 1166.80, z = 4.75, heading = 270.0, tag = "balcony_w", tier = 0, dict = DICT_F_RAIL_TECH, clip = "base" },
    { model = "a_m_y_aa_localnightlife_sexy_mixed_mid_00", x = 1997.40, y = 1175.60, z = 4.75, heading = 249.8, tag = "balcony_w", tier = 0, dict = DICT_M_RAIL_HH, clip = "base" },
    { model = "a_f_y_aa_sugarbaby_casual_mixed_mid_00", x = 1997.40, y = 1163.00, z = 4.75, heading = 291.4, tag = "balcony_w", tier = 0, dict = DICT_F_RAIL_HH, clip = "base" },
    { model = "a_m_y_aa_touristeuro_nightlife_mixed_mid_00", x = 1998.60, y = 1172.20, z = 4.75, heading = 270.0, tag = "balcony_w", tier = 0, dict = DICT_M_RAIL_TECH, clip = "base" },
    { model = "a_f_x_aa_tourist_nightlife_mixed_mid_00", x = 1997.61, y = 1169.30, z = 4.75, heading = 270.7, tag = "balcony_w", tier = 0, dict = DICT_F_RAIL_SEXY, clip = "base" },
    { model = "s_m_x_aa_bartenderdive_00", x = 2018.61, y = 1185.96, z = 4.75, heading = 320.5, tag = "bar", tier = 0, dict = DICT_BARTENDER_M, clip = "base", rate = 1.06 },
    { model = "s_m_x_aa_djtechno_nightlife_mixed_mid_00", x = 2013.50, y = 1180.20, z = 4.21, heading = 182.7, tag = "balcony_n", tier = 0, dict = DICT_M_RAIL_LEAN, clip = "base" },
    { model = "a_m_x_aa_hiphop_nightlife_mixed_mid_00", x = 2014.30, y = 1178.30, z = 4.21, heading = 185.0, tag = "balcony_n", tier = 0, dict = DICT_M_RAIL_TECH, clip = "base" },
    { model = "a_f_y_aa_localnightlife_sexy_mixed_mid_00", x = 2013.20, y = 1178.10, z = 4.21, heading = 195.0, tag = "balcony_n", tier = 0, dict = DICT_F_RAIL_HH, clip = "base" },
    { model = "a_m_y_aa_nightlife_sexy_mixed_mid_00", x = 2013.50, y = 1158.80, z = 4.21, heading = 357.3, tag = "balcony_s", tier = 0, dict = DICT_M_CHEER_B, clip = "base" },
    { model = "a_m_x_aa_altfashion_nightlife_mixed_high_00", x = 2014.30, y = 1160.90, z = 4.21, heading = 355.0, tag = "balcony_s", tier = 0, dict = DICT_M_RAIL_HH, clip = "base" },
    { model = "a_m_x_aa_hiphop_nightlife_mixed_mid_00", x = 2003.40, y = 1165.38, z = 1.51, heading = 51.0, tag = "dancer", tier = 0, dict = DICT_M_ROCK_HIGH, clip = "base", rate = 1.03 },
    { model = "a_f_y_aa_localnightlife_sexy_mixed_mid_00", x = 2026.68, y = 1169.11, z = 1.15, heading = 6.8, tag = "dancer", tier = 0, dict = DICT_F_LATIN_HANDS, clip = "base", rate = 1.00 },
    { model = "a_m_y_aa_nightlife_sexy_mixed_mid_00", x = 2019.64, y = 1163.44, z = 1.15, heading = 99.1, tag = "dancer", tier = 0, dict = DICT_M_ROCK_HIGH, clip = "base", rate = 0.94 },
    { model = "a_f_y_aa_touristglam_sexy_mixed_mid_00", x = 2005.90, y = 1173.01, z = 1.15, heading = 293.5, tag = "dancer", tier = 0, dict = DICT_F_HH_HIGH, clip = "base", rate = 0.93 },
    { model = "a_f_x_aa_promotergirl_nightlife_mixed_mid_00", x = 2008.81, y = 1176.50, z = 1.15, heading = 253.4, tag = "dancer", tier = 0, dict = DICT_F_HH_SEXY_MED, clip = "base", rate = 0.97 },
    { model = "a_f_y_aa_raver_nightlife_mixed_mid_00", x = 2005.88, y = 1165.28, z = 1.15, heading = 252.5, tag = "dancer", tier = 0, dict = DICT_F_HH_SEXY_HIGH, clip = "base", rate = 1.01 },
    { model = "a_f_x_aa_localrefined_nightlife_mixed_high_00", x = 2012.33, y = 1174.90, z = 1.15, heading = 288.2, tag = "dancer", tier = 0, dict = DICT_F_CHEER, clip = "base", rate = 1.10 },
    { model = "a_m_x_aa_hiphop_nightlife_mixed_mid_00", x = 2006.18, y = 1170.75, z = 1.15, heading = 135.0, tag = "dancer", tier = 0, dict = DICT_M_TECHNO_HIGH, clip = "base", rate = 1.05 },
    { model = "a_f_y_aa_nightlife_sexy_mixed_mid_00", x = 2024.23, y = 1170.63, z = 1.87, heading = 114.6, tag = "stage", tier = 0, dict = DICT_F_CHEER, clip = "base", rate = 0.93 },
    { model = "a_f_y_aa_sugarbaby_casual_mixed_mid_00", x = 2015.40, y = 1175.10, z = 1.15, heading = 210.0, tag = "vip_n", tier = 0, dict = DICT_F_HH_SEXY_MED, clip = "base" },
    { model = "a_f_y_aa_sugarbaby_nightlife_mixed_mid_00", x = 2014.81, y = 1170.57, z = 1.15, heading = 280.0, tag = "dancer", tier = 0, dict = DICT_F_TECHNO_SEXY_H, clip = "base", rate = 1.04 },
    { model = "a_m_m_aa_bigshot_nightlife_mixed_high_00", x = 2005.85, y = 1167.54, z = 1.15, heading = 246.2, tag = "dancer", tier = 0, dict = DICT_M_HH_LOW, clip = "base", rate = 0.94 },
    { model = "a_f_x_aa_promotergirl_nightlife_mixed_mid_00", x = 2005.20, y = 1163.20, z = 1.15, heading = 276.4, tag = "vip_s", tier = 0, dict = DICT_F_HH_SEXY_MED, clip = "base" },
    { model = "a_m_x_aa_tourist_nightlife_mixed_mid_00", x = 2017.39, y = 1163.65, z = 1.15, heading = 314.2, tag = "vip_s", tier = 0, dict = DICT_M_LATIN_LOW, clip = "base" },
    { model = "a_m_m_aa_bigshot_nightlife_mixed_high_00", x = 2013.64, y = 1160.29, z = 1.15, heading = 4.1, tag = "dancer", tier = 0, dict = DICT_M_HH_LOW, clip = "base", rate = 1.04 },
    { model = "a_f_y_aa_sugarbaby_nightlife_mixed_mid_00", x = 2023.64, y = 1167.15, z = 1.87, heading = 41.9, tag = "stage", tier = 0, dict = DICT_F_CHEER, clip = "base", rate = 1.05 },
    { model = "a_m_y_aa_nightlife_sexy_mixed_mid_00", x = 2010.68, y = 1166.42, z = 1.15, heading = 128.4, tag = "dancer", tier = 0, dict = DICT_M_HH_HIGH, clip = "base", rate = 0.91 },
    { model = "a_f_x_aa_localrefined_nightlife_mixed_high_00", x = 2018.28, y = 1175.30, z = 1.15, heading = 224.8, tag = "dancer", tier = 0, dict = DICT_F_LATIN_HIGH, clip = "base", rate = 0.93 },
    { model = "a_f_y_aa_touriststreetglamrefined_mixed_mixed_mid_00", x = 2007.50, y = 1175.10, z = 1.15, heading = 240.0, tag = "vip_n", tier = 0, dict = DICT_F_HH_MED, clip = "base" },
    { model = "a_f_y_aa_raver_nightlife_mixed_mid_00", x = 2010.39, y = 1163.65, z = 1.15, heading = 289.5, tag = "vip_s", tier = 0, dict = DICT_F_CHEER_B, clip = "base" },
    { model = "a_m_y_aa_touristeuro_nightlife_mixed_mid_00", x = 2015.49, y = 1172.42, z = 1.15, heading = 206.6, tag = "dancer", tier = 0, dict = DICT_M_HH_MED, clip = "base", rate = 1.04 },
    { model = "a_f_y_aa_hiphopbeachparty_mixed_mixed_mid_00", x = 2015.00, y = 1168.56, z = 1.15, heading = 291.5, tag = "dancer", tier = 0, dict = DICT_F_HH_LOW, clip = "base" },
    { model = "a_m_y_aa_touristglam_casual_mixed_mid_00", x = 2005.20, y = 1174.60, z = 1.15, heading = 260.2, tag = "vip_n", tier = 0, dict = DICT_M_HH_LOW, clip = "base" },
    { model = "a_m_y_aa_localnightlife_casual_mixed_mid_00", x = 2020.80, y = 1164.60, z = 1.15, heading = 80.1, tag = "dancer", tier = 0, dict = DICT_M_TECHNO_MED, clip = "base", rate = 1.04 },
    { model = "a_f_y_aa_localnightlife_casual_mixed_mid_00", x = 2014.20, y = 1166.35, z = 1.15, heading = 320.9, tag = "dancer", tier = 0, dict = DICT_F_TECHNO_SEXY_H, clip = "base", rate = 1.06 },
    { model = "a_m_y_aa_nightlife_sexy_mixed_mid_00", x = 2010.06, y = 1170.83, z = 1.15, heading = 260.3, tag = "dancer", tier = 0, dict = DICT_M_TECHNO_HANDS, clip = "base", rate = 1.02 },
    { model = "a_m_y_aa_nightlife_casual_mixed_mid_00", x = 2008.35, y = 1170.60, z = 1.15, heading = 265.4, tag = "dancer", tier = 0, dict = DICT_M_LATIN_SEXY_H, clip = "base" },
}

-- ---------------------------------------------------------------------------
-- Runtime state
-- ---------------------------------------------------------------------------

type PedAnimRec = { dict: string, clip: string, rate: number? }
type ScreenTarget = { model_name: string, model_hash64: string, rt_hash: number }

local state = {
    unlock_doors = true,
    props_enabled = true,
    crowd_enabled = true,
    opt_enabled = true,
    music_enabled = true,
    screen_enabled = true,
    lights_enabled = true,
    smoke_enabled = true,

    timer = 0.0,
    anim_timer = 0.0,
    anim_watchdog_cursor = 1,
    scenarios_checked = false,
    pinned_interiors = {} :: { [string]: number },
    unlocked_doors = {} :: { [string]: boolean },
    door_attempts = {} :: { [string]: number },
    props_applied_for = {} :: { [string]: boolean },

    opt_area_probed = false,
    opt_area_id = 0,
    opt_area_active = false,
    opt_pop_suppressed = false,

    crowd_spawned = false,
    crowd_clear_reason = nil :: string?,
    crowd_density_idx = 1, -- Native Club Crowd
    crowd_queue = {} :: { CastMember },
    crowd_retried = {} :: { [CastMember]: boolean },
    crowd_queue_idx = 1,
    ped_anims = {} :: { [string]: PedAnimRec },

    music_track_idx = 1,
    music_vol_idx = 2, -- 0.40
    music_handle = nil :: number?,
    music_active_path = nil :: string?,
    music_retry_cd = 0.0,
    music_fails = 0,

    screen_visual_idx = 2, -- Club VYB B&W
    screen_rts_scanned = false,
    screen_rts = {} :: { ScreenTarget },
    bink_handle = nil :: number?,
    bink_movie_name = nil :: string?,
    bink_elapsed = 0.0,
    bink_retry_cd = 0.0,
    bink_fail_count = 0,

    light_preset_idx = #LIGHT_PRESETS, -- Headliners Dark
    light_brightness_idx = 2, -- Mission Dark (0.30x)
    light_clock = 0.0,
    tint_last_beat = -1,
    held_pillar_pins = {} :: { [string]: number },
    -- Pins of an earlier run of this script in the same game; checked by model before use
    pillar_hints = { pillar_sw = 976, pillar_nw = 977, pillar_sc = 978, pillar_nc = 979, pillar_se = 980, pillar_ne = 981 } :: { [string]: number },
    eo_show_idx = 2, -- Club VYB B&W
    eo_last_step = -1,
    fixtures_pinned = false,
    fixtures_pin_retries = 0,
    fixtures_retry_cd = 0.0,
    fixtures_poll_cd = 0.0,
    fixtures_last_resolved = -1,
    bink_update_cd = 0.0,
    pinned_fixtures = {} :: { PinnedFixture },
    pinned_light_spo = {} :: { PinnedFixture },
    fixture_lights_logged = {} :: { [string]: boolean },
    timecycle_enabled = true,
    timecycle_applied = false,
    lgc_mode = "id", -- verified via Headliners capture: _SET_LIGHTS_GROUP_STATE takes <ID> hashes
    lgc_active = false,
    lgc_last_step = -1,
    smoke_asset_requested = false,
    smoke_handles = {} :: { number },
    smoke_tint_timer = 0.0,
    smoke_retry_cd = 0.0,
    smoke_set = nil :: any,
    timecycle_hash = 0,

    pending_tp = nil :: string?,
    pending_force_open = false,
    pending_diag = false,
    pending_props_refresh = false,
    pending_next_track = false,
    pending_cycle_vol = false,
    pending_switch_visual = false,
    pending_cycle_lights = false,
    pending_cycle_brightness = false,
    pending_cycle_density = false,
    pending_cycle_eo = false,
    pending_repin_show = false,
}

local cast: any = nil
if NpcDirector and NpcDirector.Director and type(NpcDirector.Director.new) == "function" then
    local ok_d, d = pcall(NpcDirector.Director.new, {
        auto_cleanup_on_unload = false,
        default_cleanup_mode = "delete",
        prune_dead_on_tick = true,
    })
    if ok_d then
        cast = d
    end
end

-- ---------------------------------------------------------------------------
-- Player & Interior helpers (strictly inside vise.on_tick / vise.on_unload)
-- ---------------------------------------------------------------------------

local function get_player(): (string?, number?, number?, number?, number?)
    if not has_native("PLAYER::PLAYER_PED_ID") or not has_native("ENTITY::GET_ENTITY_COORDS") then
        return nil, nil, nil, nil, nil
    end
    local ok_p, ped = pcall(vise.native.call, "PLAYER::PLAYER_PED_ID", "->h")
    if not ok_p or not ped then
        return nil, nil, nil, nil, nil
    end
    if vise.native.handle_valid and not vise.native.handle_valid(ped) then
        return nil, nil, nil, nil, nil
    end
    local ok_c, px, py, pz = pcall(vise.native.call, "ENTITY::GET_ENTITY_COORDS", "h,b->v3", ped, true)
    if not ok_c or type(px) ~= "number" or type(py) ~= "number" or type(pz) ~= "number" then
        return ped, nil, nil, nil, nil
    end
    local hdg: number? = 0.0
    if has_native("ENTITY::GET_ENTITY_HEADING") then
        local ok_h, h = pcall(vise.native.call, "ENTITY::GET_ENTITY_HEADING", "h->f32", ped)
        if ok_h and type(h) == "number" then
            hdg = h
        end
    end
    return ped, px, py, pz, hdg
end

local function in_vyb_aabb(x: number, y: number, z: number): boolean
    return x >= VYB_AABB.min_x and x <= VYB_AABB.max_x
        and y >= VYB_AABB.min_y and y <= VYB_AABB.max_y
        and z >= VYB_AABB.min_z and z <= VYB_AABB.max_z
end

local function get_interior_id(def: InteriorDef): number?
    if not has_native("INTERIOR::GET_INTERIOR_AT_COORDS") or not has_native("INTERIOR::IS_VALID_INTERIOR") then
        return nil
    end
    local ok_id, id = pcall(vise.native.call, "INTERIOR::GET_INTERIOR_AT_COORDS", "v3->i32", def.x, def.y, def.z)
    if not ok_id or type(id) ~= "number" or id <= 0 then
        return nil
    end
    local ok_v, valid = pcall(vise.native.call, "INTERIOR::IS_VALID_INTERIOR", "i32->b", id)
    if not ok_v or not valid then
        return nil
    end
    return id
end

local function apply_scenarios()
    if state.scenarios_checked then
        return
    end
    if not has_native("TASK::_DOES_SCENARIO_GROUP_EXIST_HASH") or not has_native("TASK::_SET_SCENARIO_GROUP_ENABLED_HASH") then
        state.scenarios_checked = true
        return
    end
    state.scenarios_checked = true
    for _, name in ipairs(SCENARIO_GROUPS) do
        local h = joaat(name)
        local ok_e, exists = pcall(vise.native.call, "TASK::_DOES_SCENARIO_GROUP_EXIST_HASH", "u32->b", h)
        if ok_e and exists then
            local ok_s = pcall(vise.native.call, "TASK::_SET_SCENARIO_GROUP_ENABLED_HASH", "u32,b->", h, true)
            log_msg(string.format("Scenario group '%s' (0x%08X) -> enabled=%s", name, h, tostring(ok_s)))
        end
    end
end

local function apply_interiors(force_refresh: boolean)
    for _, def in ipairs(INTERIORS) do
        local id = get_interior_id(def)
        if id ~= nil then
            if state.pinned_interiors[def.name] ~= id then
                pcall(vise.native.call, "INTERIOR::PIN_INTERIOR_IN_MEMORY", "i32->", id)
                pcall(vise.native.call, "INTERIOR::SET_INTERIOR_ACTIVE", "i32,b->", id, true)
                pcall(vise.native.call, "INTERIOR::DISABLE_INTERIOR", "i32,b->", id, false)
                state.pinned_interiors[def.name] = id
                state.props_applied_for[def.name] = nil
                log_msg(string.format("Pinned interior %s id=%d", def.name, id))
            end

            local ready = true
            if has_native("INTERIOR::IS_INTERIOR_READY") then
                local ok_r, r = pcall(vise.native.call, "INTERIOR::IS_INTERIOR_READY", "i32->b", id)
                ready = ok_r and r == true
            end

            local desired = state.props_enabled
            if ready and (force_refresh or state.props_applied_for[def.name] ~= desired) then
                for _, entry in ipairs(def.activate) do
                    local ok_v, valid = pcall(vise.native.call, "INTERIOR::_IS_INTERIOR_ENTITY_SET_VALID", "i32,u32->b", id, entry.hash)
                    if not ok_v or valid then
                        if desired then
                            pcall(vise.native.call, "INTERIOR::ACTIVATE_INTERIOR_ENTITY_SET", "i32,u32,i32,b->", id, entry.hash, 0, true)
                        else
                            pcall(vise.native.call, "INTERIOR::DEACTIVATE_INTERIOR_ENTITY_SET", "i32,u32,b->", id, entry.hash, false)
                        end
                    end
                end
                if desired then
                    for _, entry in ipairs(def.deactivate) do
                        local ok_v, valid = pcall(vise.native.call, "INTERIOR::_IS_INTERIOR_ENTITY_SET_VALID", "i32,u32->b", id, entry.hash)
                        if not ok_v or valid then
                            pcall(vise.native.call, "INTERIOR::DEACTIVATE_INTERIOR_ENTITY_SET", "i32,u32,b->", id, entry.hash, false)
                        end
                    end
                end
                state.props_applied_for[def.name] = desired
                log_msg(string.format("Interior %s (id=%d) entity sets -> %s", def.name, id, if desired then "PARTY ON" else "PARTY OFF"))
            end
        end
    end
end

-- ---------------------------------------------------------------------------
-- Door unlock (capped retries per stubborn utility door -> zero log spam)
-- ---------------------------------------------------------------------------

local function collect_vyb_door_ids(): { string }
    local seen: { [string]: boolean } = {}
    local ids: { string } = {}
    local function add(id: any)
        if type(id) == "string" and #id > 0 and id ~= "0x0000000000000000" and not seen[id] then
            seen[id] = true
            table.insert(ids, id)
        end
    end

    if Door and type(Door.available) == "function" and Door.available() then
        if type(Door.find_nearest) == "function" then
            for _, d in ipairs(VYB_DOORS) do
                local ok_f, id = pcall(Door.find_nearest, d.x, d.y, d.z, 3.0)
                if ok_f then
                    add(id)
                end
            end
        end
        if type(Door.list) == "function" and type(Door.get_pos) == "function" then
            local ok_l, list = pcall(Door.list, 512)
            if ok_l and type(list) == "table" then
                for _, id in ipairs(list) do
                    local ok_p, pos = pcall(Door.get_pos, id)
                    if ok_p and type(pos) == "table"
                        and type(pos.x) == "number" and type(pos.y) == "number" and type(pos.z) == "number"
                        and in_vyb_aabb(pos.x, pos.y, pos.z)
                    then
                        add(id)
                    end
                end
            end
        end
    end
    return ids
end

local function unlock_single_door(door_id: string, force_open: boolean): boolean
    local attempts = state.door_attempts[door_id] or 0
    if not force_open and attempts >= MAX_DOOR_ATTEMPTS then
        return false
    end

    local was_blocked = false
    if Door and type(Door.get_info) == "function" then
        local ok_i, res = pcall(Door.get_info, door_id)
        if ok_i and type(res) == "table" then
            local flags = if type(res.flags) == "number" then res.flags else 0
            was_blocked = res.locked == true
                or res.permanently_locked == true
                or bit32.band(flags, DOOR_CLEAR_MASK) ~= 0
        end
    end

    local need_unlock = was_blocked or not state.unlocked_doors[door_id] or force_open
    if not need_unlock then
        return false
    end

    state.door_attempts[door_id] = attempts + 1

    -- Bypass Door.unlock()'s 0x01000001 guard and clear bit24 + STUCK + bit20 + BARRED + LOCKED directly
    if has_native("OBJECT::_REQUEST_SET_DOOR_FLAGS") then
        pcall(vise.native.call, "OBJECT::_REQUEST_SET_DOOR_FLAGS", "u64,b,i32,i32,i32->", door_id, true, DOOR_CLEAR_MASK, 0, 0)
    end
    if has_native("OBJECT::_SET_DOOR_ACCESS_TYPE") then
        pcall(vise.native.call, "OBJECT::_SET_DOOR_ACCESS_TYPE", "u64,i32->", door_id, 0)
    end
    if has_native("OBJECT::_SET_DOOR_ACCESS_GROUP") then
        pcall(vise.native.call, "OBJECT::_SET_DOOR_ACCESS_GROUP", "u64,i32,i32->", door_id, 0, 0)
    end
    if has_native("OBJECT::_SET_DOOR_LOCK_STATE") then
        pcall(vise.native.call, "OBJECT::_SET_DOOR_LOCK_STATE", "u64,i32->", door_id, 0)
    end
    if has_native("OBJECT::_SET_DOOR_AUTOMATIC_DISTANCE") then
        pcall(vise.native.call, "OBJECT::_SET_DOOR_AUTOMATIC_DISTANCE", "u64,f32->", door_id, 3.0)
    end

    if force_open and has_native("OBJECT::_SET_DOOR_OPEN_RATIO") then
        -- force=false, mode=2 drives DoorSwingTrigger + DoorMotor cleanly
        pcall(vise.native.call, "OBJECT::_SET_DOOR_OPEN_RATIO", "u64,f32,b,i32->", door_id, 0.95, false, 2)
    end

    state.unlocked_doors[door_id] = true
    return true
end

local function process_doors(force_open: boolean)
    if force_open then
        state.door_attempts = {}
        state.unlocked_doors = {}
    end
    local ids = collect_vyb_door_ids()
    local touched = 0
    for _, id in ipairs(ids) do
        if unlock_single_door(id, force_open) then
            touched += 1
        end
    end
    if force_open then
        log_msg(string.format("Force-opened %d VYB door(s) (found %d)", touched, #ids))
    elseif touched > 0 then
        log_msg(string.format("Unlocked %d VYB door(s) (tracked %d)", touched, #ids))
    end
end

-- ---------------------------------------------------------------------------
-- Club Optimization (Mission Mode): ScriptArea + exterior density suppression
-- ---------------------------------------------------------------------------

local function get_free_ped_pool_slots(): number?
    if not has_native("PED::_GET_NUM_FREE_SLOTS_IN_PED_POOL") then
        return nil
    end
    local ok, slots = pcall(vise.native.call, "PED::_GET_NUM_FREE_SLOTS_IN_PED_POOL", "->i32")
    if ok and type(slots) == "number" then
        return slots
    end
    return nil
end

local function probe_opt_script_area()
    if state.opt_area_probed then
        return
    end
    state.opt_area_probed = true
    if not has_native("MISC::_GET_SCRIPT_AREA_FROM_NAME_HASH") then
        log_msg("Optimization ScriptArea lookup unavailable (using per-frame density suppression only)")
        return
    end
    for _, h in ipairs(OPT_AREA_HASHES) do
        local ok, area_id = pcall(vise.native.call, "MISC::_GET_SCRIPT_AREA_FROM_NAME_HASH", "u32->u32", h)
        if ok and type(area_id) == "number" and area_id ~= 0 then
            state.opt_area_id = area_id
            log_msg(string.format("Found optimization ScriptArea general_optimization_clb_party (hash=0x%08X -> id=%d)", h, area_id))
            return
        end
    end
    log_msg("Optimization ScriptArea general_optimization_clb_party not mounted in Free Roam (using per-frame density suppression)")
end

local function enable_opt_script_area()
    if state.opt_area_active or state.opt_area_id == 0 then
        return
    end
    if has_native("MISC::_REENABLE_SCRIPT_AREA") then
        pcall(vise.native.call, "MISC::_REENABLE_SCRIPT_AREA", "u32->", state.opt_area_id)
    end
    if has_native("MISC::_ACTIVATE_SCRIPT_AREA") then
        pcall(vise.native.call, "MISC::_ACTIVATE_SCRIPT_AREA", "u32->", state.opt_area_id)
    end
    if has_native("POPULATION::_CLEAR_GENERATED_POPULATION_IN_SCRIPT_AREA") then
        pcall(vise.native.call, "POPULATION::_CLEAR_GENERATED_POPULATION_IN_SCRIPT_AREA", "u32,b->", state.opt_area_id, false)
    end
    state.opt_area_active = true
    log_msg(string.format("Activated optimization ScriptArea id=%d", state.opt_area_id))
end

local function disable_opt_script_area(reason: string?)
    if not state.opt_area_active or state.opt_area_id == 0 then
        state.opt_area_active = false
        return
    end
    if has_native("POPULATION::_REMOVE_GENERATED_POPULATION_CLEAR_SCRIPT_AREA") then
        pcall(vise.native.call, "POPULATION::_REMOVE_GENERATED_POPULATION_CLEAR_SCRIPT_AREA", "u32->", state.opt_area_id)
    end
    if has_native("MISC::_DISABLE_SCRIPT_AREA") then
        pcall(vise.native.call, "MISC::_DISABLE_SCRIPT_AREA", "u32->", state.opt_area_id)
    end
    state.opt_area_active = false
    if reason then
        log_msg(string.format("Disabled optimization ScriptArea id=%d (%s)", state.opt_area_id, reason))
    end
end

local function update_club_optimization(dist: number, px: number, py: number, pz: number)
    local inside = in_vyb_aabb(px, py, pz)
    if not state.opt_enabled then
        if state.opt_area_active then
            disable_opt_script_area("disabled by toggle")
        end
        state.opt_pop_suppressed = false
        return
    end

    if not inside and dist > OPT_STOP_RANGE then
        if state.opt_area_active then
            disable_opt_script_area("player left club")
        end
        state.opt_pop_suppressed = false
        return
    end

    if inside or dist <= OPT_ACTIVE_RANGE then
        state.opt_pop_suppressed = true
    end

    if not state.opt_pop_suppressed then
        return
    end

    if not state.opt_area_probed then
        probe_opt_script_area()
    end
    if state.opt_area_id ~= 0 and not state.opt_area_active then
        enable_opt_script_area()
    end

    -- 5 auto-resetting *_THIS_FRAME density natives (automatically return to 1.0f next frame when stopped)
    -- The native crowd is ambient population: at zero density the game would not create it.
    local native_crowd = Native.want
    if not native_crowd and has_native("PED::SET_PED_DENSITY_MULTIPLIER_THIS_FRAME") then
        pcall(vise.native.call, "PED::SET_PED_DENSITY_MULTIPLIER_THIS_FRAME", "f32->", 0.0)
    end
    if has_native("PED::_SET_WANDERING_PED_DENSITY_MULTIPLIER_THIS_FRAME") then
        pcall(vise.native.call, "PED::_SET_WANDERING_PED_DENSITY_MULTIPLIER_THIS_FRAME", "f32->", 0.0)
    end
    if not native_crowd and has_native("PED::SET_SCENARIO_PED_DENSITY_MULTIPLIER_THIS_FRAME") then
        pcall(vise.native.call, "PED::SET_SCENARIO_PED_DENSITY_MULTIPLIER_THIS_FRAME", "f32->", 0.0)
    end
    if has_native("VEHICLE::SET_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME") then
        pcall(vise.native.call, "VEHICLE::SET_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME", "f32->", 0.0)
    end
    if has_native("VEHICLE::_SET_VEHICLE_DENSITY_MULTIPLIER_ON_ROADS_THIS_FRAME") then
        pcall(vise.native.call, "VEHICLE::_SET_VEHICLE_DENSITY_MULTIPLIER_ON_ROADS_THIS_FRAME", "f32->", 0.0)
    end
end

-- ---------------------------------------------------------------------------
-- NPC Staff & Dancers with REAL GTA VI Animations (vise.anim) + Watchdog
-- ---------------------------------------------------------------------------

local function play_ped_anim(ped: string, dict: string, clip: string, rate: number?): boolean
    if not vise or not vise.anim or type(vise.anim.play) ~= "function" then
        return false
    end
    local ok, res = pcall(vise.anim.play, ped, dict, clip, {
        loop = true,
        blend_in = 0.30,
        blend_out = 0.30,
        rate = rate or 1.0,
    })
    if not ok then
        log_msg(string.format("vise.anim.play error (%s / %s): %s", dict, clip, tostring(res)))
        return false
    end
    return true
end

local function stop_ped_anim(ped: string, rec: PedAnimRec)
    if not vise or not vise.anim or type(vise.anim.stop) ~= "function" then
        return
    end
    pcall(vise.anim.stop, ped, rec.dict, rec.clip, 2.0)
end

local function count_ped_anims(): number
    local n = 0
    for _ in pairs(state.ped_anims) do
        n += 1
    end
    return n
end

function Native.find(p: { number }): string?
    local ok, h = pcall(vise.native.call, "TASK::FIND_SCENARIO_OF_TYPE_HASH", "v3,u32,f32,b,b->h", p[2], p[3], p[4], p[1], 0.3, false, false)
    return if ok and type(h) == "string" and h ~= Native.NULL then h else nil
end

-- Guests at the points, and the points, of one zone (nil: both). The game empties and does not fill the
-- zone the player cannot see, so the hall and the foyer are counted and filled separately.
function Native.guests(zone: string?): (number, number)
    local n, total = 0, 0
    for i, h in ipairs(Native.handles) do
        if zone ~= nil and Native.in_hall[i] ~= (zone == "hall") then
            continue
        end
        total += 1
        local ok, ped = pcall(vise.native.call, "TASK::_GET_PED_USING_SCENARIO_POINT", "h->h", h)
        if ok and type(ped) == "string" and ped ~= Native.NULL then
            n += 1
        end
    end
    return n, total
end

function Native.zone_at(x: number, y: number, z: number): string?
    if not in_vyb_aabb(x, y, z) then
        return nil
    end
    return if x > 1988.0 then "hall" else "foyer"
end

function Native.refresh(fill: boolean)
    pcall(vise.native.call, "POPULATION::_FORCE_POPULATION_REFRESH_AT_COORDS", "v3,u32->", 2012.0, 1168.0, 2.1, 3)
    if fill then
        pcall(vise.native.call, "PED::INSTANTLY_FILL_PED_POPULATION", "->")
    end
end

function Native.set_phase(phase: string)
    Native.phase = phase
    Native.t = 0.0
    Native.refreshed = false
end

-- The requests must never outlive the crowd: they beat the priority the mission itself uses.
function Native.set_mission(on: boolean)
    if on == Native.mission_on then
        return
    end
    Native.mission_on = on
    local n = 0
    for _, p in ipairs(Native.party_states) do
        local ok
        if on then
            ok = pcall(vise.native.call, "MISC::_ADD_MAP_STATE_REQUEST", "u32,u32,u32,i32,i32,i32,i32,i32->", 1532948478, p[1], p[2], p[3], 1, 0, 0, 0)
        else
            ok = pcall(vise.native.call, "MISC::_REMOVE_MAP_STATE_REQUEST", "u32,u32,i32->", 1532948478, p[1], 1)
        end
        n += if ok then 1 else 0
    end
    pcall(vise.native.call, "MISC::_FORCE_MAP_STATE_CHANGES_THIS_FRAME", "->")
    log_msg(string.format("Mission guests %s: %d of %d map states", if on then "on" else "off", n, #Native.party_states))
end

function Native.start()
    Native.want = true
    Native.start_t = 0.0
    Native.idx = 1
    Native.tries = 0
    Native.zone = nil
    Native.set_phase("create")
end

-- Guests are never deleted here: DELETE_PED on one of them stops the game with an engine assert. The points
-- only stop making new guests; the game removes the present ones once the player cannot see the room.
function Native.stop(reason: string)
    Native.set_mission(false)
    if not Native.want then
        return
    end
    Native.want = false
    for _, h in ipairs(Native.handles) do
        pcall(vise.native.call, "TASK::_SET_SCENARIO_POINT_PED_SPAWNING", "h,b->", h, false)
    end
    log_msg(string.format("Native crowd stopped (%s): %d points", reason, #Native.handles))
    Native.set_phase("leaving")
end

function Native.delete_points()
    local left = 0
    for _, h in ipairs(Native.handles) do
        -- Takes a pointer to the handle: passing the handle itself faults and blocks the native.
        pcall(vise.native.call, "TASK::_DELETE_SCENARIO_POINT", "buf->", buffer.fromstring(h))
        local ok, exists = pcall(vise.native.call, "TASK::DOES_SCENARIO_POINT_EXIST", "h->b", h)
        if ok and exists then
            left += 1
        end
    end
    log_msg(string.format("Native crowd gone: %d points removed, %d not deleted", #Native.handles, left))
    Native.handles = {}
    Native.in_hall = {}
end

-- The places come with the map states, some seconds after the request, and again when the room streams in.
function Native.clear_booth(dt: number)
    Native.booth_t -= dt
    if Native.booth_t > 0 or not Native.mission_on then
        return
    end
    Native.booth_t = if Native.phase == "live" then 0.5 else 0.0
    for _, p in ipairs(Native.booth_off) do
        local h = Native.find({ p[1], p[2], p[3], p[4] or 1.83 })
        if h then
            pcall(vise.native.call, "TASK::_SET_SCENARIO_POINT_PED_SPAWNING", "h,b->", h, false)
            pcall(vise.native.call, "TASK::_SET_SCENARIO_POINT_ACTIVE", "h,b->", h, false)
        end
    end
end

-- leaving: the crowd is off, its points go when the last guests have
-- create: a few points per tick; fill: a refresh at normal density makes the game populate them
function Native.update(dt: number, dist: number, px: number, py: number, pz: number)
    if Native.phase == "idle" then
        return
    end
    Native.t += dt
    if dist < Native.FILL_RANGE then
        Native.clear_booth(dt)
    end
    if Native.phase == "leaving" then
        if Native.t >= 2.0 then
            Native.t = 0.0
            if (Native.guests()) == 0 then
                Native.delete_points()
                Native.set_phase("idle")
            end
        end
    elseif Native.phase == "create" then
        -- The engine creates no script peds above ~156 in total, so the DJ goes first.
        local dj_done = not cast or (state.crowd_queue_idx > #state.crowd_queue and cast:pending_count() == 0)
        if dist > Native.FILL_RANGE or (not dj_done and Native.t < 10.0) then
            return
        end
        Native.start_t += dt
        if not Native.pins_ok and Native.start_t < 25.0 then
            return
        end
        if Native.idx == 1 then
            Native.set_mission(Native.mission)
            -- Points left by an earlier run are found again below, together with the guests at them.
            Native.handles = {}
            Native.in_hall = {}
        end
        local last = math.min(Native.idx + 14, #Native.points)
        for i = Native.idx, last do
            local p = Native.points[i]
            local skip = p.near and Native.mission
            local h = Native.find(p)
            if skip and h then
                pcall(vise.native.call, "TASK::_SET_SCENARIO_POINT_PED_SPAWNING", "h,b->", h, false)
                h = nil
            end
            if not h and not skip then
                local ok, made = pcall(vise.native.call, "TASK::CREATE_SCENARIO_POINT_HASH", "h,u32,v3,f32,i32,f32,b->h",
                    Native.NULL, p[1], p[2], p[3], p[4], math.rad(p[5]), 0, 0.0, true)
                h = if ok and type(made) == "string" and made ~= Native.NULL then made else nil
            end
            if h then
                pcall(vise.native.call, "TASK::_SET_SCENARIO_POINT_ACTIVE", "h,b->", h, true)
                pcall(vise.native.call, "TASK::_SET_SCENARIO_POINT_PED_SPAWNING", "h,b->", h, true)
                table.insert(Native.handles, h)
                table.insert(Native.in_hall, p[2] > 1988.0)
            end
        end
        Native.idx = last + 1
        if Native.idx > #Native.points then
            log_msg(string.format("Native crowd: %d of %d scenario points ready", #Native.handles, #Native.points))
            Native.set_phase("live")
        end
    elseif Native.phase == "fill" then
        if not Native.refreshed then
            Native.refresh(true)
            Native.refreshed = true
        elseif Native.t >= 5.0 then
            Native.tries += 1
            local n, total = Native.guests(Native.zone)
            log_msg(string.format("Native crowd (%s): %d of %d points occupied (refresh %d)", tostring(Native.zone), n, total, Native.tries))
            Native.set_phase("live")
            Native.t = 10.0 -- the first refresh of a big crowd fills only a part: check again at once
        end
    else -- live: fill a zone when the player enters it, and again if it ever empties around them
        local zone = Native.zone_at(px, py, pz)
        local entered = zone ~= Native.zone
        if entered then
            Native.zone = zone
            Native.tries = 0
        elseif Native.t < 10.0 then
            return
        end
        Native.t = 0.0
        if zone ~= nil and Native.tries < 4 then
            local n, total = Native.guests(zone)
            if n < total * 0.85 then
                Native.set_phase("fill")
            end
        end
    end
end

local function clear_crowd(reason: string, force: boolean?)
    Native.stop(reason)
    if not force and cast and cast:pending_count() > 0 then
        -- cast:cleanup() forgets peds the engine is still creating, which would leave them in the club
        -- for good. Stop launching new ones and clear once the last one has arrived or timed out.
        state.crowd_queue = {}
        state.crowd_queue_idx = 1
        state.crowd_clear_reason = reason
        return
    end
    state.crowd_clear_reason = nil
    if vise and vise.anim and type(vise.anim.stop) == "function" then
        for ped, rec in pairs(state.ped_anims) do
            stop_ped_anim(ped, rec)
        end
    end
    state.ped_anims = {}
    state.crowd_queue = {}
    state.crowd_queue_idx = 1
    state.anim_watchdog_cursor = 1

    if not cast then
        state.crowd_spawned = false
        return
    end
    if state.crowd_spawned or cast:count() > 0 or cast:pending_count() > 0 then
        local ok_c, n = pcall(function()
            return cast:cleanup("delete")
        end)
        log_msg(string.format("Cleared VYB crowd (%s, removed=%s)", reason, tostring(ok_c and n or 0)))
    end
    state.crowd_spawned = false
end

local function spawn_crowd()
    if not cast or state.crowd_spawned then
        return
    end
    local density = CROWD_DENSITIES[state.crowd_density_idx] or CROWD_DENSITIES[1]
    if not density.native and Native.phase == "leaving" then
        return -- the scripted guests would stand inside the native ones that are still here
    end
    state.crowd_spawned = true
    state.ped_anims = {}
    state.crowd_queue = {}
    state.crowd_retried = {}
    state.crowd_queue_idx = 1
    state.anim_watchdog_cursor = 1
    if density.native then
        Native.start()
        table.insert(state.crowd_queue, HEADLINERS_PACKED[1]) -- the DJ
        log_msg("Starting " .. density.label)
        return
    end
    for _, member in ipairs(if density.packed then HEADLINERS_PACKED elseif density.headliners then HEADLINERS_CAST else CLUB_CAST) do
        if member.tier <= density.max_tier then
            table.insert(state.crowd_queue, member)
        end
    end
    log_msg(string.format("Queued %d VYB animated NPCs (%s, staggered max %d in-flight)",
        #state.crowd_queue, density.label, MAX_INFLIGHT_SPAWNS))
end

local function pump_crowd_queue()
    if not cast or not state.crowd_spawned then
        return
    end
    local qlen = #state.crowd_queue
    if state.crowd_queue_idx > qlen then
        return
    end
    local free_slots = get_free_ped_pool_slots()
    if free_slots ~= nil and free_slots - cast:pending_count() - SPAWNS_PER_TICK < MIN_FREE_PED_SLOTS_FOR_SPAWN then
        return
    end
    local launched = 0
    while state.crowd_queue_idx <= qlen
        and launched < SPAWNS_PER_TICK
        and cast:pending_count() < MAX_INFLIGHT_SPAWNS
    do
        local member = state.crowd_queue[state.crowd_queue_idx]
        state.crowd_queue_idx += 1
        launched += 1
        local queue = state.crowd_queue
        pcall(function()
            cast:spawn_async({
                model = member.model,
                x = member.x,
                y = member.y,
                z = member.z,
                heading = member.heading,
                snap_ground = false,
                invincible = false,
                block_non_temp_events = false,
                mission_entity = false,
                visible = true,
                tag = member.tag,
                behavior = "none",
                timeout_ms = 8000,
            }, function(ped: string?, err: string?)
                if ped then
                    state.ped_anims[ped] = { dict = member.dict, clip = member.clip, rate = member.rate }
                    play_ped_anim(ped, member.dict, member.clip, member.rate)
                elseif err and queue == state.crowd_queue and not state.crowd_retried[member] then
                    state.crowd_retried[member] = true
                    table.insert(queue, member)
                elseif err then
                    log_msg(string.format("Cast spawn failed (%s / %s): %s", member.tag, member.model, err))
                end
            end)
        end)
    end
end

local function watchdog_ped_anims()
    if not state.crowd_spawned or not vise or not vise.anim then
        return
    end
    local keys: { string } = {}
    for ped in pairs(state.ped_anims) do
        table.insert(keys, ped)
    end
    local total = #keys
    if total == 0 then
        state.anim_watchdog_cursor = 1
        return
    end
    if state.anim_watchdog_cursor > total then
        state.anim_watchdog_cursor = 1
    end
    local checked = 0
    local to_remove: { string } = {}
    local idx = state.anim_watchdog_cursor
    local can_exist = has_native("ENTITY::DOES_ENTITY_EXIST")
    local can_dead = has_native("ENTITY::IS_ENTITY_DEAD")
    local can_playing = type(vise.anim.is_playing) == "function"
    while checked < ANIM_WATCHDOG_BATCH and checked < total do
        local ped = keys[idx]
        local rec = state.ped_anims[ped]
        if rec then
            local alive = true
            if can_exist then
                local ok_e, ex = pcall(vise.native.call, "ENTITY::DOES_ENTITY_EXIST", "h->b", ped)
                if ok_e and ex == false then
                    alive = false
                end
            end
            if alive and can_dead then
                local ok_d, dead = pcall(vise.native.call, "ENTITY::IS_ENTITY_DEAD", "h->b", ped)
                if ok_d and dead == true then
                    alive = false
                end
            end
            if not alive then
                table.insert(to_remove, ped)
            else
                local playing = true
                if can_playing then
                    local ok_pl, pl = pcall(vise.anim.is_playing, ped, rec.dict, rec.clip)
                    if ok_pl and pl == false then
                        playing = false
                    end
                end
                if not playing then
                    play_ped_anim(ped, rec.dict, rec.clip, rec.rate)
                end
            end
        end
        idx = (idx % total) + 1
        checked += 1
    end
    state.anim_watchdog_cursor = idx
    for _, ped in ipairs(to_remove) do
        state.ped_anims[ped] = nil
    end
end

-- ---------------------------------------------------------------------------
-- Real Club VYB DJ Stevie J Spatial 3D Music (vise.audio.play_at)
-- ---------------------------------------------------------------------------

local function stop_music(reason: string?)
    if state.music_handle ~= nil then
        if vise and vise.audio and type(vise.audio.stop) == "function" then
            pcall(vise.audio.stop, state.music_handle)
        end
        if reason then
            log_msg(string.format("Stopped club music (%s)", reason))
        end
        state.music_handle = nil
        state.music_active_path = nil
    end
end

local function next_set_start_idx(current_idx: number): number
    local cur_track = MUSIC_TRACKS[current_idx]
    local cur_set = if cur_track then cur_track.set_idx else 1
    local target_set = (cur_set % 4) + 1
    for i, tr in ipairs(MUSIC_TRACKS) do
        if tr.set_idx == target_set then
            return i
        end
    end
    return 1
end

local function start_music_track(idx: number): boolean
    if not vise or not vise.audio or type(vise.audio.play_at) ~= "function" then
        state.music_retry_cd = 5.0
        log_msg("vise.audio.play_at unavailable")
        return false
    end
    stop_music(nil)
    local wrapped = ((idx - 1) % #MUSIC_TRACKS) + 1
    state.music_track_idx = wrapped
    local track = MUSIC_TRACKS[wrapped]
    local vol = MUSIC_VOLUMES[state.music_vol_idx] or 0.40
    local opts = { volume = vol, near = MUSIC_NEAR, far = MUSIC_FAR }
    local rel_path = "club_vyb_audio/" .. track.file
    local ok, res = pcall(vise.audio.play_at, rel_path, MUSIC_SPEAKER.x, MUSIC_SPEAKER.y, MUSIC_SPEAKER.z, opts)
    if ok and res ~= nil then
        state.music_handle = res :: number
        state.music_active_path = rel_path
        state.music_retry_cd = 0.0
        state.music_fails = 0
        log_msg(string.format("Playing '%s' (%s, vol=%.2f, handle=%s)", track.label, rel_path, vol, tostring(res)))
        return true
    end
    -- The music is not part of the mod: without the files try ever less often and say so once.
    state.music_fails += 1
    state.music_retry_cd = math.min(2.5 * 2 ^ state.music_fails, 60.0)
    if state.music_fails == 3 then
        log_msg(string.format("No club music: cannot play %s (%s). Run tools/extract-music.sh to get it from your game files", rel_path, tostring(res)))
    end
    return false
end

local function update_music(dt: number, dist: number, px: number, py: number, pz: number, hdg: number)
    if not state.music_enabled then
        if state.music_handle ~= nil then
            stop_music("disabled by toggle")
        end
        return
    end
    if dist > MUSIC_STOP_RANGE then
        if state.music_handle ~= nil then
            stop_music("player left club")
        end
        return
    end

    if vise and vise.audio and type(vise.audio.listener) == "function" then
        pcall(vise.audio.listener, px, py, pz, hdg) -- GET_ENTITY_HEADING is already in radians
    end
    -- One point source pans hard to a single ear when the player stands sideways to it. Keep its distance
    -- (volume) but only part of its sideways offset, so the music stays in both ears.
    if state.music_handle ~= nil and vise and vise.audio and type(vise.audio.move) == "function" then
        local dx, dy = MUSIC_SPEAKER.x - px, MUSIC_SPEAKER.y - py
        local rx, ry = math.cos(hdg), math.sin(hdg)
        local side = (dx * rx + dy * ry) * MUSIC_SIDE_AMOUNT
        local ahead = math.sqrt(math.max(0.0, dx * dx + dy * dy - side * side))
        pcall(vise.audio.move, state.music_handle,
            px + rx * side - ry * ahead, py + ry * side + rx * ahead, MUSIC_SPEAKER.z)
    end

    if state.music_retry_cd > 0 then
        state.music_retry_cd = math.max(0.0, state.music_retry_cd - dt)
    end

    if dist <= MUSIC_START_RANGE then
        if state.music_handle == nil then
            if state.music_retry_cd <= 0 then
                start_music_track(state.music_track_idx)
            end
        elseif vise and vise.audio and type(vise.audio.playing) == "function" then
            local ok_pl, playing = pcall(vise.audio.playing, state.music_handle)
            if ok_pl and playing == false then
                log_msg("Track finished; advancing to next DJ Stevie J set")
                start_music_track(state.music_track_idx + 1)
            end
        end
    end
end

-- ---------------------------------------------------------------------------
-- Giant DJ Stage & Lobby LED Screen Bink Visuals (am_lights_emitters.rpf planes)
-- ---------------------------------------------------------------------------

local function scan_screen_render_targets()
    if state.screen_rts_scanned then
        return
    end
    if not has_native("GRAPHICS::_GET_RENDERTARGET_NUM_OF_MODEL") or not has_native("GRAPHICS::_GET_RENDERTARGET_HASH_OF_MODEL") then
        state.screen_rts_scanned = true
        return
    end
    state.screen_rts_scanned = true
    state.screen_rts = {}
    for _, em in ipairs(SCREEN_EMITTERS) do
        local h64 = em.hash64
        if ViseHelpers and type(ViseHelpers.model_hash64) == "function" then
            local ok_m, computed = pcall(ViseHelpers.model_hash64, em.model_name)
            if ok_m and type(computed) == "string" and #computed > 0 then
                h64 = computed
            end
        end
        local ok_n, count = pcall(vise.native.call, "GRAPHICS::_GET_RENDERTARGET_NUM_OF_MODEL", "u64->i32", h64)
        if ok_n and type(count) == "number" and count > 0 then
            for idx = 0, count - 1 do
                local ok_h, rt_hash = pcall(vise.native.call, "GRAPHICS::_GET_RENDERTARGET_HASH_OF_MODEL", "u64,i32->u32", h64, idx)
                if ok_h and type(rt_hash) == "number" and rt_hash ~= 0 then
                    table.insert(state.screen_rts, {
                        model_name = em.model_name,
                        model_hash64 = h64,
                        rt_hash = rt_hash,
                    })
                    log_msg(string.format("Discovered emitter RT: %s[%d] (%s) -> 0x%08X", em.model_name, idx, h64, rt_hash))
                end
            end
        end
    end
    if #state.screen_rts == 0 then
        log_msg("Bink screen RTs unavailable: le_z_sb01_screen_* absent from rendertargetpresets.zmt (skipping invisible Bink decode; using 3-tier ceiling & screen bounce lights)")
    end
end

-- ---------------------------------------------------------------------------
-- Club VYB Fixture Pinning, EO Visual States, Per-Entity Bink & Timecycle
-- ---------------------------------------------------------------------------

local function in_main_hall_box(px: number, py: number, pz: number): boolean
    return px >= 1988.0 and px <= 2036.0 and py >= 1152.0 and py <= 1188.0 and pz >= 0.0 and pz <= 14.0
end

local function in_main_hall_exit_box(px: number, py: number, pz: number): boolean
    return px >= 1984.0 and px <= 2040.0 and py >= 1148.0 and py <= 1192.0 and pz >= -1.0 and pz <= 16.0
end

local function is_valid_entity(ent: any): boolean
    if ent == nil then
        return false
    end
    if not has_native("ENTITY::DOES_ENTITY_EXIST") then
        return false
    end
    local ok_ex, exists = pcall(vise.native.call, "ENTITY::DOES_ENTITY_EXIST", "h->b", ent)
    return ok_ex and exists == true
end

local function is_pin_ready(pin_id: number): boolean
    if pin_id <= 0 then
        return false
    end
    if has_native("ENTITY::IS_MAP_ENTITY_PINNED") then
        local ok_p, pinned = pcall(vise.native.call, "ENTITY::IS_MAP_ENTITY_PINNED", "i32->b", pin_id)
        return ok_p and pinned == true
    end
    return true
end

local function resolve_pinned_entity(pin_id: number): any?
    if not is_pin_ready(pin_id) then
        return nil
    end
    if has_native("ENTITY::_GET_PINNED_MAP_ENTITY") then
        local ok, ent = pcall(vise.native.call, "ENTITY::_GET_PINNED_MAP_ENTITY", "i32->h", pin_id)
        if ok and is_valid_entity(ent) then
            return ent
        end
    end
    if has_native("ENTITY::_GET_PHYSICAL_ENTITY_OF_PINNED_MAP_ENTITY") then
        local ok, ent = pcall(vise.native.call, "ENTITY::_GET_PHYSICAL_ENTITY_OF_PINNED_MAP_ENTITY", "i32->h", pin_id)
        if ok and is_valid_entity(ent) then
            return ent
        end
    end
    return nil
end

local function pin_single_fixture(model64: string, c: FixtureCoord, kind: string): PinnedFixture?
    if not has_native("ENTITY::PIN_CLOSEST_MAP_ENTITY") then
        return nil
    end
    local pin_id = 0
    local held = if kind == "pillar" then state.held_pillar_pins[c.label or kind] else nil
    if held ~= nil then
        state.held_pillar_pins[c.label or kind] = nil
        if is_pin_ready(held) then
            pin_id = held
        end
    end
    local hint = if kind == "pillar" then state.pillar_hints[c.label or kind] else nil
    if pin_id == 0 and hint ~= nil then
        state.pillar_hints[c.label or kind] = nil
        local e = resolve_pinned_entity(hint)
        if e ~= nil then
            local ok_m, m = pcall(vise.native.call, "ENTITY::GET_ENTITY_MODEL", "h->u64", e)
            if ok_m and tostring(m) == MODEL_PILLAR then
                pin_id = hint
            end
        end
    end
    for _, flags in ipairs({ 0xF, 0xB }) do
        if pin_id > 0 then
            break
        end
        local ok, res = pcall(vise.native.call, "ENTITY::PIN_CLOSEST_MAP_ENTITY", "u64,v3,i32->i32", model64, c.x, c.y, c.z, flags)
        if ok and type(res) == "number" and res > 0 then
            pin_id = res
            break
        end
    end
    if pin_id <= 0 then
        return nil
    end
    local ent = resolve_pinned_entity(pin_id)
    local ready = ent ~= nil or is_pin_ready(pin_id)
    return {
        pin_id = pin_id,
        ent = ent,
        model64 = model64,
        kind = kind,
        label = c.label or kind,
        pinned_ready = ready,
        eo_applied = false,
        bink_bound_handle = nil,
    }
end

local function unpin_vyb_fixtures(reason: string?)
    local total = #state.pinned_fixtures + #state.pinned_light_spo
    if total == 0 then
        state.fixtures_pinned = false
        return
    end
    local can_unpin = has_native("ENTITY::_UNPIN_MAP_ENTITY")
    local can_set_int = has_native("GRAPHICS::_SET_LIGHTS_INTENSITY_FOR_ENTITY")
    local unpinned = 0
    for _, fx in ipairs(state.pinned_fixtures) do
        if can_set_int and fx.ent ~= nil and is_valid_entity(fx.ent) then
            pcall(vise.native.call, "GRAPHICS::_SET_LIGHTS_INTENSITY_FOR_ENTITY", "h,f32->", fx.ent, 0.0)
        end
        if fx.kind == "pillar" and is_pin_ready(fx.pin_id) then
            -- Once a pillar is unpinned the engine refuses to pin it again until the game restarts.
            state.held_pillar_pins[fx.label] = fx.pin_id
        elseif can_unpin and fx.pin_id > 0 then
            pcall(vise.native.call, "ENTITY::_UNPIN_MAP_ENTITY", "i32->", fx.pin_id)
            unpinned += 1
        end
    end
    for _, fx in ipairs(state.pinned_light_spo) do
        if can_unpin and fx.pin_id > 0 then
            pcall(vise.native.call, "ENTITY::_UNPIN_MAP_ENTITY", "i32->", fx.pin_id)
            unpinned += 1
        end
    end
    state.pinned_fixtures = {}
    state.pinned_light_spo = {}
    state.fixture_lights_logged = {}
    state.fixtures_pinned = false
    state.fixtures_poll_cd = 0.0
    state.fixtures_last_resolved = -1
    state.eo_last_step = -1
    if reason then
        log_msg(string.format("Unpinned %d/%d Club VYB fixture(s) (%s)", unpinned, total, reason))
    end
end

local function apply_eo_state_to_entity(ent: any, state_hash: number)
    if not is_valid_entity(ent) then
        return
    end
    if has_native("ENTITY::SET_ENTITY_LIGHTS") then
        pcall(vise.native.call, "ENTITY::SET_ENTITY_LIGHTS", "h,b->", ent, false)
    end
    if has_native("OBJECT::_FORCE_PROP_STATE") then
        pcall(vise.native.call, "OBJECT::_FORCE_PROP_STATE", "h,u32->", ent, state_hash)
    end
    if has_native("ENTITY::_REQUEST_ENTITY_PROP_STATE_UPDATE") then
        pcall(vise.native.call, "ENTITY::_REQUEST_ENTITY_PROP_STATE_UPDATE", "h,b,b,b->", ent, true, true, true)
    end
    if has_native("ENTITY::_UPDATE_VISUAL_STATE_ON_ENTITY") then
        pcall(vise.native.call, "ENTITY::_UPDATE_VISUAL_STATE_ON_ENTITY", "h,u32,b->", ent, state_hash, true)
    end
end

local function get_eo_state_for_fixture(fx: PinnedFixture, step_idx: number): number
    local preset = EO_SHOW_PRESETS[state.eo_show_idx] or EO_SHOW_PRESETS[1]
    if state.eo_show_idx == 1 and (LIGHT_PRESETS[state.light_preset_idx] or LIGHT_PRESETS[1]).dark then
        preset = EO_SHOW_PRESETS[3] -- the second state of the pillars and ceiling floods the crowd with light
    elseif state.eo_show_idx == 2 and (LIGHT_PRESETS[state.light_preset_idx] or LIGHT_PRESETS[1]).dark then
        -- One fixed state: after every switch the new lights flash at full white until they are tinted.
        preset = { label = preset.label, pillars = { state.scene and state.scene_pillar or 0x8BE17CA4 }, ceiling = { 0x4701C2FF }, arrays = { 0x9F05C742 } }
    end
    if fx.kind == "pillar" then
        return preset.pillars[(step_idx % #preset.pillars) + 1]
    elseif fx.kind == "ceiling" then
        return preset.ceiling[(step_idx % #preset.ceiling) + 1]
    else
        return preset.arrays[(step_idx % #preset.arrays) + 1]
    end
end

local function apply_entity_lights(ent: any, kind: string, intensity: number, r: number, g: number, b: number)
    if not is_valid_entity(ent) then
        return
    end
    if has_native("ENTITY::SET_ENTITY_LIGHTS") then
        pcall(vise.native.call, "ENTITY::SET_ENTITY_LIGHTS", "h,b->", ent, false)
    end
    if has_native("GRAPHICS::_SET_LIGHTS_INTENSITY_FOR_ENTITY") then
        pcall(vise.native.call, "GRAPHICS::_SET_LIGHTS_INTENSITY_FOR_ENTITY", "h,f32->", ent, intensity)
    end
    if has_native("GRAPHICS::_SET_LIGHTS_COLOR_FOR_ENTITY") then
        pcall(vise.native.call, "GRAPHICS::_SET_LIGHTS_COLOR_FOR_ENTITY", "h,i32,i32,i32->", ent, r, g, b)
    end
    if intensity > 0 and not state.fixture_lights_logged[kind] then
        state.fixture_lights_logged[kind] = true
        local any_on = "?"
        if has_native("ENTITY::_GET_ARE_ANY_ENTITY_LIGHTS_ON") then
            local ok_on, res_on = pcall(vise.native.call, "ENTITY::_GET_ARE_ANY_ENTITY_LIGHTS_ON", "h->b", ent)
            if ok_on then
                any_on = tostring(res_on)
            end
        end
        log_msg(string.format(
            "Fixture lights override active: kind=%s intensity=%.0f rgb=(%d,%d,%d) any_on=%s",
            kind, intensity, r, g, b, any_on
        ))
    end
end

local function get_fixture_light_params(fx: PinnedFixture, idx: number, step_idx: number): (number, number, number, number)
    local preset = LIGHT_PRESETS[state.light_preset_idx] or LIGHT_PRESETS[1]
    local colors = preset.colors
    if fx.kind == "pillar" then
        local c = colors[((step_idx + (idx % 2)) % #colors) + 1]
        local intensity = if ((step_idx + idx) % 2 == 0) then 2200.0 else 1600.0
        return intensity, c[1], c[2], c[3]
    elseif fx.kind == "ceiling" then
        local c = colors[((step_idx + 1) % #colors) + 1]
        local intensity = if (step_idx % 2 == 0) then 2200.0 else 1700.0
        return intensity, c[1], c[2], c[3]
    else
        local c = colors[((step_idx + idx) % #colors) + 1]
        local intensity = if ((step_idx + idx) % 2 == 0) then 20000.0 else 10000.0
        return intensity, c[1], c[2], c[3]
    end
end

local function apply_vyb_eo_states(step_idx: number)
    if #state.pinned_fixtures == 0 then
        return
    end
    for i, fx in ipairs(state.pinned_fixtures) do
        if fx.ent == nil then
            fx.ent = resolve_pinned_entity(fx.pin_id)
            if fx.ent ~= nil then
                fx.pinned_ready = true
            end
        end
        if fx.ent ~= nil then
            apply_eo_state_to_entity(fx.ent, get_eo_state_for_fixture(fx, step_idx))
            local intensity, r, g, b = get_fixture_light_params(fx, i, step_idx)
            if state.eo_show_idx == 2 and (LIGHT_PRESETS[state.light_preset_idx] or LIGHT_PRESETS[1]).dark then
                r, g, b = 16, 18, 24
            end
            apply_entity_lights(fx.ent, fx.kind, intensity, r, g, b)
            fx.eo_applied = true
        end
    end
end

-- Lights of a new EO state only exist a few frames after the switch, so the preset colour is sent again
-- on every beat. Colour only: intensity stays authored. "Real Dimez Red" keeps the mission's own colours.
local function tint_fixture_lights(step_idx: number)
    if not has_native("GRAPHICS::_SET_LIGHTS_COLOR_FOR_ENTITY") then
        return
    end
    for i, fx in ipairs(state.pinned_fixtures) do
        if fx.ent ~= nil and is_valid_entity(fx.ent) then
            local r, g, b = 255, 255, 255
            if state.light_preset_idx ~= 1 then
                local _, cr, cg, cb = get_fixture_light_params(fx, i, step_idx)
                r, g, b = cr, cg, cb
                if state.eo_show_idx == 2 and (LIGHT_PRESETS[state.light_preset_idx] or LIGHT_PRESETS[1]).dark then
                    r, g, b = 16, 18, 24 -- faint beams: at full colour they flood the crowd
                    if state.scene then
                        local c = state.scene.lamp
                        r, g, b = math.floor(c[1] * 0.1) + 1, math.floor(c[2] * 0.1) + 1, math.floor(c[3] * 0.1) + 1
                    end
                end
            end
            pcall(vise.native.call, "GRAPHICS::_SET_LIGHTS_COLOR_FOR_ENTITY", "h,i32,i32,i32->", fx.ent, r, g, b)
        end
    end
end

local function bind_single_light_spo(fx: PinnedFixture, handle: number, _force_attach: boolean)
    if not fx.pinned_ready then
        return
    end
    if fx.ent == nil then
        fx.ent = resolve_pinned_entity(fx.pin_id)
    end
    -- Headliners never calls _UPDATE_BINK_MOVIE_ON_ENTITY / _ATTACH_BINK_MOVIE_TO_ENTITY*
    -- directly on `light_spo` (that passes arg5=0 / skip=0 and skips RT slot allocation).
    -- Delegate solely to _UPDATE_BINK_MOVIE_ON_MAP_ENTITY so club-vyb-screens v0.3.6 runs the
    -- exact AllocRtSlot -> SetEntityRtSlotIndex -> SetSlotBinkTexId -> PropagateLightRt pipeline.
    if fx.pin_id > 0 and has_native("GRAPHICS::_UPDATE_BINK_MOVIE_ON_MAP_ENTITY") then
        pcall(vise.native.call, "GRAPHICS::_UPDATE_BINK_MOVIE_ON_MAP_ENTITY", "i32,u32,i32->b", fx.pin_id, LIGHT_SPO_RT_HASH, handle)
    end
    fx.bink_bound_handle = handle
end

local function bind_bink_to_pinned_light_spo(handle: number, force_attach: boolean)
    if #state.pinned_light_spo == 0 then
        return
    end
    for _, fx in ipairs(state.pinned_light_spo) do
        if fx.pinned_ready then
            bind_single_light_spo(fx, handle, force_attach)
        end
    end
end

local function count_resolved_fixtures(): (number, number, number)
    local res_fx, res_spo, ready_pins = 0, 0, 0
    for _, fx in ipairs(state.pinned_fixtures) do
        if fx.pinned_ready then ready_pins += 1 end
        if fx.ent ~= nil then res_fx += 1 end
    end
    for _, fx in ipairs(state.pinned_light_spo) do
        if fx.pinned_ready then ready_pins += 1 end
        if fx.ent ~= nil then res_spo += 1 end
    end
    return res_fx, res_spo, ready_pins
end

local function poll_pinned_vyb_fixtures(dt: number)
    if #state.pinned_fixtures == 0 and #state.pinned_light_spo == 0 then
        return
    end
    local need_poll = false
    for _, fx in ipairs(state.pinned_fixtures) do
        if fx.ent == nil or not fx.pinned_ready then
            need_poll = true
            break
        end
    end
    if not need_poll then
        for _, fx in ipairs(state.pinned_light_spo) do
            if fx.ent == nil or not fx.pinned_ready then
                need_poll = true
                break
            end
        end
    end
    if not need_poll then
        return
    end

    state.fixtures_poll_cd -= dt
    if state.fixtures_poll_cd > 0 then
        return
    end
    state.fixtures_poll_cd = 0.25

    local cur_step = if state.eo_last_step >= 0 then state.eo_last_step else 0
    for i, fx in ipairs(state.pinned_fixtures) do
        if fx.ent == nil then
            if is_pin_ready(fx.pin_id) then
                fx.pinned_ready = true
            end
            local ent = resolve_pinned_entity(fx.pin_id)
            if ent ~= nil then
                fx.ent = ent
                fx.pinned_ready = true
                apply_eo_state_to_entity(ent, get_eo_state_for_fixture(fx, cur_step))
                local intensity, r, g, b = get_fixture_light_params(fx, i, cur_step)
                apply_entity_lights(ent, fx.kind, intensity, r, g, b)
                fx.eo_applied = true
            end
        end
    end

    for _, fx in ipairs(state.pinned_light_spo) do
        if not fx.pinned_ready and is_pin_ready(fx.pin_id) then
            fx.pinned_ready = true
        end
        if fx.pinned_ready and fx.ent == nil then
            local ent = resolve_pinned_entity(fx.pin_id)
            if ent ~= nil then
                fx.ent = ent
            end
        end
        if fx.pinned_ready and state.bink_handle ~= nil and fx.bink_bound_handle ~= state.bink_handle then
            bind_single_light_spo(fx, state.bink_handle, true)
        end
    end

    local res_fx, res_spo, ready_pins = count_resolved_fixtures()
    local total_res = res_fx + res_spo
    local total_key = total_res * 100 + ready_pins
    if total_key ~= state.fixtures_last_resolved then
        state.fixtures_last_resolved = total_key
        log_msg(string.format(
            "Resolved Club VYB pinned entities: fixtures=%d/%d light_spo=%d/%d (ready_pins=%d/%d)",
            res_fx, #state.pinned_fixtures, res_spo, #state.pinned_light_spo,
            ready_pins, #state.pinned_fixtures + #state.pinned_light_spo
        ))
    end
end

local function pin_vyb_fixtures(force_repin: boolean)
    if force_repin then
        unpin_vyb_fixtures("manual re-pin")
        state.fixtures_pin_retries = 0
        state.fixtures_retry_cd = 0.0
    end
    if state.fixtures_pinned and #state.pinned_fixtures > 0 and #state.pinned_light_spo > 0 then
        return
    end
    local main_id = state.pinned_interiors["GFA_MainHall"]
    if not main_id then
        return
    end
    if has_native("INTERIOR::IS_INTERIOR_READY") then
        local ok_r, ready = pcall(vise.native.call, "INTERIOR::IS_INTERIOR_READY", "i32->b", main_id)
        if not (ok_r and ready == true) then
            return
        end
    end
    if not has_native("ENTITY::PIN_CLOSEST_MAP_ENTITY") then
        return
    end

    if #state.pinned_fixtures > 0 or #state.pinned_light_spo > 0 then
        unpin_vyb_fixtures(nil)
    end

    local ok_pil, ok_ceil, ok_arr, ok_spo, resolved_ent = 0, 0, 0, 0, 0
    for _, c in ipairs(CLUB_PILLAR_COORDS) do
        local fx = pin_single_fixture(MODEL_PILLAR, c, "pillar")
        if fx then
            table.insert(state.pinned_fixtures, fx)
            ok_pil += 1
            if fx.ent ~= nil then resolved_ent += 1 end
        end
    end
    for _, c in ipairs(CLUB_CEILING_COORDS) do
        local fx = pin_single_fixture(MODEL_CEILING, c, "ceiling")
        if fx then
            table.insert(state.pinned_fixtures, fx)
            ok_ceil += 1
            if fx.ent ~= nil then resolved_ent += 1 end
        end
    end
    for _, c in ipairs(CLUB_STAGE_ARRAY_COORDS) do
        local fx = pin_single_fixture(MODEL_STAGE_ARRAY, c, "array")
        if fx then
            table.insert(state.pinned_fixtures, fx)
            ok_arr += 1
            if fx.ent ~= nil then resolved_ent += 1 end
        end
    end
    for _, c in ipairs(CLUB_LIGHT_SPO_COORDS) do
        local fx = pin_single_fixture(MODEL_LIGHT_SPO, c, "light_spo")
        if fx then
            table.insert(state.pinned_light_spo, fx)
            ok_spo += 1
            if fx.ent ~= nil then resolved_ent += 1 end
        end
    end

    local expected = #CLUB_PILLAR_COORDS + #CLUB_CEILING_COORDS + #CLUB_STAGE_ARRAY_COORDS + #CLUB_LIGHT_SPO_COORDS
    local got = ok_pil + ok_ceil + ok_arr + ok_spo
    log_msg(string.format(
        "Pinned Club VYB fixtures: %d/%d (pillars=%d/%d ceiling=%d/%d arrays=%d/%d light_spo=%d/%d ent_handles=%d, try=%d)",
        got, expected, ok_pil, #CLUB_PILLAR_COORDS, ok_ceil, #CLUB_CEILING_COORDS,
        ok_arr, #CLUB_STAGE_ARRAY_COORDS, ok_spo, #CLUB_LIGHT_SPO_COORDS, resolved_ent, state.fixtures_pin_retries + 1
    ))

    if got >= expected or state.fixtures_pin_retries >= MAX_PIN_RETRIES then
        state.fixtures_pinned = true
    else
        state.fixtures_pin_retries += 1
        state.fixtures_retry_cd = 2.5
    end
    state.eo_last_step = -1
    state.fixtures_poll_cd = 0.0
    state.fixtures_last_resolved = -1
    apply_vyb_eo_states(0)
    if state.bink_handle ~= nil then
        bind_bink_to_pinned_light_spo(state.bink_handle, true)
    end
end

local function clear_club_timecycle(reason: string?)
    if not state.timecycle_applied then
        return
    end
    if has_native("GRAPHICS::CLEAR_TIMECYCLE_MODIFIER") then
        pcall(vise.native.call, "GRAPHICS::CLEAR_TIMECYCLE_MODIFIER", "->")
    end
    state.timecycle_applied = false
    if reason then
        log_msg("Cleared club timecycle (" .. reason .. ")")
    end
end

local function update_club_timecycle(px: number, py: number, pz: number)
    local inside_hall = in_main_hall_box(px, py, pz)
    if state.timecycle_enabled and inside_hall then
        local dark = (LIGHT_PRESETS[state.light_preset_idx] or LIGHT_PRESETS[1]).dark
        local tc = if dark then dark.tc else TC_SB01_CLB_1_MAIN
        local strength = if dark then 1.0 else TC_MAIN_STRENGTH
        if (not state.timecycle_applied or state.timecycle_hash ~= tc) and has_native("GRAPHICS::_SET_TIMECYCLE_MODIFIER_BY_HASH") then
            pcall(vise.native.call, "GRAPHICS::_SET_TIMECYCLE_MODIFIER_BY_HASH", "u32->", tc)
            if has_native("GRAPHICS::SET_TIMECYCLE_MODIFIER_STRENGTH") then
                pcall(vise.native.call, "GRAPHICS::SET_TIMECYCLE_MODIFIER_STRENGTH", "f32->", strength)
            end
            state.timecycle_applied = true
            state.timecycle_hash = tc
            log_msg(string.format("Applied Club VYB timecycle %s (0x%08X, strength=%.2f)", "SB01_CLB_1_MAIN", tc, strength))
        end
    elseif state.timecycle_applied and (not state.timecycle_enabled or not in_main_hall_exit_box(px, py, pz)) then
        clear_club_timecycle(if state.timecycle_enabled then "left MainHall" else "disabled by toggle")
    end
end

local function stop_bink(reason: string?)
    if state.bink_handle ~= nil then
        local handle = state.bink_handle
        if has_native("GRAPHICS::_UPDATE_BINK_MOVIE_ON_MAP_ENTITY") then
            for _, fx in ipairs(state.pinned_light_spo) do
                if fx.pin_id > 0 then
                    pcall(vise.native.call, "GRAPHICS::_UPDATE_BINK_MOVIE_ON_MAP_ENTITY", "i32,u32,i32->b", fx.pin_id, LIGHT_SPO_RT_HASH, -1)
                end
                fx.bink_bound_handle = nil
            end
        end
        if has_native("GRAPHICS::STOP_BINK_MOVIE") then
            pcall(vise.native.call, "GRAPHICS::STOP_BINK_MOVIE", "i32->", handle)
        end
        if has_native("GRAPHICS::RELEASE_BINK_MOVIE") then
            pcall(vise.native.call, "GRAPHICS::RELEASE_BINK_MOVIE", "i32->", handle)
        end
        if reason then
            log_msg(string.format("Stopped Bink visual '%s' (%s)", tostring(state.bink_movie_name), reason))
        end
        state.bink_handle = nil
        state.bink_movie_name = nil
        state.bink_elapsed = 0.0
    end
end

local function start_bink_visual(idx: number): boolean
    if #state.screen_rts == 0 then
        -- Do not decode an invisible 2048x720 movie when zero render targets exist in tblB
        return false
    end
    if not has_native("GRAPHICS::_SET_BINK_MOVIE_FROM_HASH") then
        state.bink_retry_cd = 10.0
        return false
    end
    stop_bink(nil)
    local wrapped = ((idx - 1) % #SCREEN_VISUALS) + 1
    state.screen_visual_idx = wrapped
    local preset = SCREEN_VISUALS[wrapped]
    for _, name in ipairs(preset.candidates) do
        local h = joaat(name)
        -- Valid Bink slots are 0..7; -1 is error (arg2=false avoids flags 0x04000000, matching TVs & Headliners)
        local ok, handle = pcall(vise.native.call, "GRAPHICS::_SET_BINK_MOVIE_FROM_HASH", "u32,b,b,i32,b,f32->i32", h, false, false, 0, false, 0.0)
        if ok and type(handle) == "number" and handle >= 0 then
            if has_native("GRAPHICS::SET_BINK_MOVIE_VOLUME") then
                pcall(vise.native.call, "GRAPHICS::SET_BINK_MOVIE_VOLUME", "i32,f32->", handle, 0.0)
            end
            if has_native("GRAPHICS::PLAY_BINK_MOVIE") then
                pcall(vise.native.call, "GRAPHICS::PLAY_BINK_MOVIE", "i32->", handle)
            end
            state.bink_handle = handle
            state.bink_movie_name = name
            state.bink_elapsed = 0.0
            state.bink_retry_cd = 0.0
            state.bink_fail_count = 0
            log_msg(string.format("Started Bink visual '%s' (%s, hash=0x%08X, handle=%d, rts=%d)",
                preset.label, name, h, handle, #state.screen_rts))
            return true
        end
    end
    state.bink_fail_count += 1
    state.bink_retry_cd = 5.0
    if state.bink_fail_count >= MAX_BINK_RETRIES then
        log_msg(string.format("Bink visual preset '%s' unavailable after %d attempts — pausing retries until preset switch", preset.label, state.bink_fail_count))
    else
        log_msg(string.format("Failed to load Bink visual preset '%s' (attempt %d/%d)", preset.label, state.bink_fail_count, MAX_BINK_RETRIES))
    end
    return false
end

local function update_screens(dt: number, dist: number)
    if not state.screen_enabled then
        if state.bink_handle ~= nil then
            stop_bink("disabled by toggle")
        end
        return
    end
    if dist > SCREEN_STOP_RANGE then
        if state.bink_handle ~= nil then
            stop_bink("player left club")
        end
        state.bink_fail_count = 0
        return
    end

    if state.bink_retry_cd > 0 then
        state.bink_retry_cd = math.max(0.0, state.bink_retry_cd - dt)
    end

    if dist <= SCREEN_START_RANGE then
        if not state.screen_rts_scanned then
            scan_screen_render_targets()
        end
        if #state.screen_rts == 0 then
            return
        end
        if state.bink_handle == nil and state.bink_fail_count < MAX_BINK_RETRIES and state.bink_retry_cd <= 0 then
            start_bink_visual(state.screen_visual_idx)
        end
        if state.bink_handle ~= nil then
            local handle = state.bink_handle
            -- Manual loop fallback (arg2 of _SET_BINK_MOVIE_FROM_HASH does not enable looping in HLE)
            local preset = SCREEN_VISUALS[state.screen_visual_idx] or SCREEN_VISUALS[1]
            state.bink_elapsed += dt
            if state.bink_elapsed >= preset.duration then
                state.bink_elapsed = 0.0
                if has_native("GRAPHICS::SET_BINK_MOVIE_TIME") then
                    pcall(vise.native.call, "GRAPHICS::SET_BINK_MOVIE_TIME", "i32,f32->", handle, 0.0)
                end
                if has_native("GRAPHICS::PLAY_BINK_MOVIE") then
                    pcall(vise.native.call, "GRAPHICS::PLAY_BINK_MOVIE", "i32->", handle)
                end
            end
            state.bink_update_cd -= dt
            local need_bink_refresh = state.bink_update_cd <= 0.0
            if need_bink_refresh then
                state.bink_update_cd = 0.5
                if has_native("GRAPHICS::_GET_BINK_MOVIE_LOAD_STATE") and has_native("GRAPHICS::GET_BINK_MOVIE_TIME") and has_native("GRAPHICS::PLAY_BINK_MOVIE") then
                    local ok_ls, ls = pcall(vise.native.call, "GRAPHICS::_GET_BINK_MOVIE_LOAD_STATE", "i32->i32", handle)
                    local ok_tm, tm = pcall(vise.native.call, "GRAPHICS::GET_BINK_MOVIE_TIME", "i32->f32", handle)
                    if ok_ls and ls == 2 and ok_tm and type(tm) == "number" and tm <= 0.001 then
                        pcall(vise.native.call, "GRAPHICS::PLAY_BINK_MOVIE", "i32->", handle)
                    end
                end
                bind_bink_to_pinned_light_spo(handle, false)
            end
        end
    end
end

-- ---------------------------------------------------------------------------
-- Club VYB Multi-Layer Lightshow (Built-in Lightgrid + Dynamic Lights + Smoke)
-- ---------------------------------------------------------------------------

local function clamp_u8(v: number): number
    local n = math.floor(v + 0.5)
    if n < 0 then
        return 0
    elseif n > 255 then
        return 255
    end
    return n
end

local function sample_palette(colors: { RgbColor }, t: number): (number, number, number)
    local count = #colors
    if count == 0 then
        return 255, 255, 255
    end
    local wrapped = t % count
    local i0 = math.floor(wrapped) + 1
    local i1 = (i0 % count) + 1
    local frac = wrapped - math.floor(wrapped)
    -- Smoothstep blend between adjacent palette stops
    local s = frac * frac * (3.0 - 2.0 * frac)
    local a = colors[i0]
    local b = colors[i1]
    return clamp_u8(a[1] + (b[1] - a[1]) * s),
        clamp_u8(a[2] + (b[2] - a[2]) * s),
        clamp_u8(a[3] + (b[3] - a[3]) * s)
end

local function set_lgc_controller(_ctrl_name: number, ctrl_id: number, st: LgcState)
    if not has_native("GRAPHICS::_SET_LIGHTS_GROUP_STATE") then
        return
    end
    -- Live Headliners capture proved _SET_LIGHTS_GROUP_STATE requires <ID> hashes, not <name> hashes.
    pcall(vise.native.call, "GRAPHICS::_SET_LIGHTS_GROUP_STATE", "u32,u32->", ctrl_id, st.id)
end

local function apply_lightgrid_state(st: LgcState): boolean
    if not has_native("GRAPHICS::_SET_LIGHTS_GROUP_STATE") then
        return false
    end
    if not state.lgc_active then
        log_msg("Built-in Club VYB lightgrids active (mode=id: mainroom=0x08CF3FCC, general=0xA30718DD, lightshow=0x30E75084)")
    end
    set_lgc_controller(LGC_CTRL_NAME, LGC_CTRL_ID, st)
    return true
end

local function activate_club_base_lightgrids()
    -- Enforce sb01_clb_1_general -> night_early (14/17 foyer/lobby/upper groups ON even in daytime)
    -- and sb01_clb_1_mainroom -> Default (all 31 stage/truss/booth groups ON)
    set_lgc_controller(LGC_GEN_CTRL_NAME, LGC_GEN_CTRL_ID, LGC_GEN_NIGHT)
    set_lgc_controller(LGC_MAIN_CTRL_NAME, LGC_MAIN_CTRL_ID, LGC_MAIN_DEFAULT)
end

local function stop_lightgrid(reason: string?)
    if not state.lgc_active then
        return
    end
    if has_native("GRAPHICS::_SET_LIGHTS_INTENSITY_FOR_ENTITY") then
        for _, fx in ipairs(state.pinned_fixtures) do
            if fx.ent ~= nil and is_valid_entity(fx.ent) then
                pcall(vise.native.call, "GRAPHICS::_SET_LIGHTS_INTENSITY_FOR_ENTITY", "h,f32->", fx.ent, 0.0)
            end
        end
    end
    set_lgc_controller(LGC_CTRL_NAME, LGC_CTRL_ID, LGC_STATE_OFF)
    set_lgc_controller(LGC_GEN_CTRL_NAME, LGC_GEN_CTRL_ID, LGC_GEN_DAY)
    state.lgc_active = false
    state.lgc_last_step = -1
    if reason then
        log_msg("Restored built-in Club VYB lightgrids -> lightshow=OfF, general=Day (" .. reason .. ")")
    end
end

local function stop_smoke(reason: string?)
    local stopped = 0
    if #state.smoke_handles > 0 then
        local can_stop = has_native("GRAPHICS::STOP_PARTICLE_FX_LOOPED")
        local can_exist = has_native("GRAPHICS::DOES_PARTICLE_FX_LOOPED_EXIST")
        for _, h in ipairs(state.smoke_handles) do
            if h > 0 and can_stop then
                local exists = true
                if can_exist then
                    local ok_e, ex = pcall(vise.native.call, "GRAPHICS::DOES_PARTICLE_FX_LOOPED_EXIST", "i32->b", h)
                    if ok_e and ex == false then
                        exists = false
                    end
                end
                if exists then
                    pcall(vise.native.call, "GRAPHICS::STOP_PARTICLE_FX_LOOPED", "i32->", h)
                    stopped += 1
                end
            end
        end
        state.smoke_handles = {}
    end
    if state.smoke_asset_requested then
        if has_native("STREAMING::REMOVE_NAMED_PTFX_ASSET") then
            pcall(vise.native.call, "STREAMING::REMOVE_NAMED_PTFX_ASSET", "u32->", PTFX_FOG_ASSET_HASH)
        end
        state.smoke_asset_requested = false
    end
    if reason and stopped > 0 then
        log_msg(string.format("Stopped %d stage smoke emitter(s) (%s)", stopped, reason))
    end
end

local function update_smoke(dt: number, dist: number, tint_r: number, tint_g: number, tint_b: number)
    if not state.smoke_enabled then
        if #state.smoke_handles > 0 or state.smoke_asset_requested then
            stop_smoke("disabled by toggle")
        end
        return
    end
    if dist > LIGHTS_STOP_RANGE then
        if #state.smoke_handles > 0 or state.smoke_asset_requested then
            stop_smoke("player left club")
        end
        return
    end
    if dist > LIGHTS_ACTIVE_RANGE then
        return
    end

    local dark = (LIGHT_PRESETS[state.light_preset_idx] or LIGHT_PRESETS[1]).dark
    local machines: { any } = if dark then dark.smoke else SMOKE_MACHINES
    if state.smoke_set ~= machines then
        stop_smoke(if state.smoke_set then "preset changed" else nil)
        state.smoke_set = machines
    end

    if state.smoke_retry_cd > 0 then
        state.smoke_retry_cd = math.max(0.0, state.smoke_retry_cd - dt)
    end

    if #state.smoke_handles == 0 then
        if state.smoke_retry_cd > 0 then
            return
        end
        if not has_native("STREAMING::REQUEST_NAMED_PTFX_ASSET")
            or not has_native("STREAMING::HAS_NAMED_PTFX_ASSET_LOADED")
            or not has_native("GRAPHICS::USE_PARTICLE_FX_ASSET")
            or not has_native("GRAPHICS::_START_PTFX_LOOPED_AT_COORD")
        then
            state.smoke_retry_cd = 10.0
            return
        end

        if not state.smoke_asset_requested then
            pcall(vise.native.call, "STREAMING::REQUEST_NAMED_PTFX_ASSET", "u32->", PTFX_FOG_ASSET_HASH)
            state.smoke_asset_requested = true
        end

        local ok_l, loaded = pcall(vise.native.call, "STREAMING::HAS_NAMED_PTFX_ASSET_LOADED", "u32->b", PTFX_FOG_ASSET_HASH)
        if not ok_l or not loaded then
            return
        end

        local created: { number } = {}
        for _, sm in ipairs(machines) do
            pcall(vise.native.call, "GRAPHICS::USE_PARTICLE_FX_ASSET", "u32->", PTFX_FOG_ASSET_HASH)
            local ok_s, h = pcall(
                vise.native.call,
                "GRAPHICS::_START_PTFX_LOOPED_AT_COORD",
                "u32,v3,v3,f32,b,b,b,b,i32->i32",
                PTFX_FOG_FX_HASH,
                sm.x, sm.y, sm.z,
                sm.rx, sm.ry, sm.rz,
                sm.scale or SMOKE_SCALE,
                false, false, false, false,
                0
            )
            if ok_s and type(h) == "number" and h > 0 then
                if has_native("GRAPHICS::SET_PARTICLE_FX_LOOPED_ALPHA") then
                    pcall(vise.native.call, "GRAPHICS::SET_PARTICLE_FX_LOOPED_ALPHA", "i32,f32->", h, sm.alpha or SMOKE_ALPHA)
                end
                if has_native("GRAPHICS::SET_PARTICLE_FX_LOOPED_COLOUR") then
                    pcall(vise.native.call, "GRAPHICS::SET_PARTICLE_FX_LOOPED_COLOUR", "i32,f32,f32,f32->", h, tint_r / 255.0, tint_g / 255.0, tint_b / 255.0)
                end
                table.insert(created, h)
            end
        end

        if #created > 0 then
            state.smoke_handles = created
            state.smoke_tint_timer = 0.0
            log_msg(string.format("Started %d stage smoke machine PTFX emitter(s) (anm_fog_machine_dir)", #created))
        else
            state.smoke_retry_cd = 5.0
            log_msg("Failed to start stage smoke machine PTFX (will retry)")
        end
        return
    end

    -- Periodically tint smoke softly to match active club lightshow palette & verify handles
    state.smoke_tint_timer += dt
    if state.smoke_tint_timer >= 0.30 then
        state.smoke_tint_timer = 0.0
        local alive_count = 0
        local can_exist = has_native("GRAPHICS::DOES_PARTICLE_FX_LOOPED_EXIST")
        local can_color = has_native("GRAPHICS::SET_PARTICLE_FX_LOOPED_COLOUR")
        local fr = (tint_r * 0.65 + 90.0) / 255.0
        local fg = (tint_g * 0.65 + 90.0) / 255.0
        local fb = (tint_b * 0.65 + 90.0) / 255.0
        for i, h in ipairs(state.smoke_handles) do
            local rgb = machines[i] and machines[i].rgb
            local sc = state.scene and machines[i] and machines[i].slot and state.scene[machines[i].slot]
            if sc then
                -- Never a pure colour: blue lamps turn green in orange fog
                rgb = { math.max(0.35, sc[1] / 255.0), math.max(0.35, sc[2] / 255.0), math.max(0.35, sc[3] / 255.0) }
            end
            local ok_ex = true
            if can_exist then
                local ok_e, ex = pcall(vise.native.call, "GRAPHICS::DOES_PARTICLE_FX_LOOPED_EXIST", "i32->b", h)
                if ok_e and ex == false then
                    ok_ex = false
                end
            end
            if ok_ex then
                alive_count += 1
                if can_color then
                    pcall(vise.native.call, "GRAPHICS::SET_PARTICLE_FX_LOOPED_COLOUR", "i32,f32,f32,f32->", h, if rgb then rgb[1] else fr, if rgb then rgb[2] else fg, if rgb then rgb[3] else fb)
                end
            end
        end
        if alive_count == 0 then
            state.smoke_handles = {}
            state.smoke_retry_cd = 2.0
        end
    end
end

local function draw_club_light(x: number, y: number, z: number, r: number, g: number, b: number, range: number, intensity: number)
    pcall(vise.native.call, "GRAPHICS::DRAW_LIGHT_WITH_RANGE", "v3,i32,i32,i32,f32,f32->", x, y, z, r, g, b, range, intensity)
end

-- LED strips of the DJ booth and of the six speaker columns. The game stores the strips black; the
-- club-vyb-screens plugin (v0.3.12+) colours them when it gets these commands for a pinned map entity.
local Led = {
    spots = {
        { "0x927282D750CF560C", 2021.68, 1169.72, 2.27 }, -- DJ booth
        { "0x60AC1A2ED30810C8", 2003.46, 1177.12, 1.11 },
        { "0x60AC1A2ED30810C8", 2003.46, 1162.11, 1.11 },
        { "0x60AC1A2ED30810C8", 2010.46, 1177.12, 1.11 },
        { "0x60AC1A2ED30810C8", 2010.46, 1162.11, 1.11 },
        { "0x60AC1A2ED30810C8", 2017.46, 1177.12, 1.11 },
        { "0x60AC1A2ED30810C8", 2017.46, 1162.11, 1.11 },
    } :: { any },
    pins = {} :: { [number]: number }, -- kept until unload: an unpinned map entity may refuse a new pin
    on = false,
    cd = 0.0,
    -- "B&W" visuals in the mission's colours (plugin v0.3.13+): as in the mission, all stairs share
    -- one colour, the big screens another one, and the pillars with the ceiling a third one.
    party = true,
    party_on = false,
    party_screens = false,
    party_panels = false,
    party_cd = 0.0,
    party_fast_cd = 0.0,
    -- Rhythm measured in the mission (stage 23): one colour lasts 3.22 s, with bursts of 0.8 s. Hard cuts.
    step_sec = 3.22,
    scene_steps = 8, -- the 6th and 7th step are bursts
    fade_sec = 1.0, -- drawn lights and fog only
    scene_idx = 1,
    scene_t = 0.0,
    now = nil :: any, -- colour of all screens and LEDs at this moment
    settled = false,
    settle_t = 0.0,
    party_gain = 100, -- percent (stairs, pillars, ceiling); the mission uses full power
    party_screen_gain = 8, -- percent (the three big screens)
    lamp_level = 0, -- moving lamps that free roam leaves dark, 0 = off. Needs plugin v0.3.22
    -- The whole room changes together. Colours measured at the same moments of the mission (stages 21-23).
    slots = { "stairs", "screen", "pillar", "lamp", "bar" }, -- palette index 0-4 in the plugin
    -- led = the two colours that ALL screens and LEDs switch between. light = the same for lamps, lights and fog:
    -- in the mission they follow the LEDs, except in the mint part, where they stay pink (no "light" there).
    scenes = {
        { led = { { 80, 0, 255 }, { 255, 77, 12 } }, light = { { 80, 0, 255 }, { 255, 77, 12 } }, stairs = { 80, 0, 255 }, screen = { 224, 77, 255 }, pillar = { 224, 77, 255 }, lamp = { 80, 0, 255 }, bar = { 80, 0, 255 } },
        { led = { { 255, 56, 7 }, { 0, 159, 255 } }, light = { { 255, 7, 69 }, { 0, 159, 255 } }, stairs = { 255, 56, 7 }, screen = { 255, 7, 69 }, pillar = { 255, 56, 7 }, lamp = { 0, 159, 255 }, bar = { 255, 7, 69 }, pillars = 0x8BC04185 },
        { led = { { 82, 255, 199 }, { 224, 77, 255 } }, stairs = { 82, 255, 199 }, screen = { 224, 77, 255 }, pillar = { 224, 77, 255 }, lamp = { 255, 17, 145 }, bar = { 255, 17, 145 } },
        { led = { { 0, 159, 255 }, { 255, 56, 7 } }, light = { { 0, 159, 255 }, { 255, 7, 69 } }, stairs = { 0, 159, 255 }, screen = { 0, 159, 255 }, pillar = { 0, 159, 255 }, lamp = { 0, 159, 255 }, bar = { 0, 159, 255 }, pillars = 0x8BC04185 },
    } :: { any },
}

function Led.send(pin: number, cmd: number, value: number)
    pcall(vise.native.call, "GRAPHICS::_UPDATE_BINK_MOVIE_ON_MAP_ENTITY", "i32,u32,i32->b", pin, cmd * 0x1000000 + value, -1)
end

function Led.off(reason: string?)
    if not Led.on then
        return
    end
    Led.on = false
    Led.cd = 0.0
    for _, pin in pairs(Led.pins) do
        Led.send(pin, 0xE0, 0)
    end
    if reason then
        log_msg("LED strips back to the game's colours (" .. reason .. ")")
    end
end

-- Pillars that are still being pinned when the colouring starts never finish (seen in the logs since v6.20),
-- so nothing is sent to the plugin until every fixture is ready, or 15 s have passed.
function Led.pins_settled(dt: number): boolean
    if not state.fixtures_pinned or #state.pinned_fixtures == 0 then
        Led.settle_t = 0.0
        Led.settled = false
        return false
    end
    if Led.settled then
        return true
    end
    Led.settle_t += dt
    local pillars = 0
    for _, fx in ipairs(state.pinned_fixtures) do
        if fx.ent == nil then
            if Led.settle_t < 15.0 then
                return false
            end
        elseif fx.kind == "pillar" then
            pillars += 1
        end
    end
    Led.settled = true
    log_msg(string.format("Fixtures settled after %.1f s: %d/%d pillars", Led.settle_t, pillars, #CLUB_PILLAR_COORDS))
    return true
end

-- Sets state.scene to the colours of this moment. Returns true while two scenes blend.
function Led.scene_tick(dt: number): boolean
    Led.scene_t += dt
    if Led.scene_t >= Led.step_sec * Led.scene_steps then
        Led.scene_t = 0.0
        Led.scene_idx = Led.scene_idx % #Led.scenes + 1
        Led.cd = 0.0
        state.eo_last_step = -1 -- the pillars may show another pattern
    end
    local cur = Led.scenes[Led.scene_idx]
    local prev = Led.scenes[(Led.scene_idx - 2) % #Led.scenes + 1]
    local k = math.min(1.0, Led.scene_t / Led.fade_sec)
    local now = {}
    for _, name in ipairs(Led.slots) do
        local a, b = prev[name], cur[name]
        now[name] = {
            math.floor(a[1] + (b[1] - a[1]) * k + 0.5),
            math.floor(a[2] + (b[2] - a[2]) * k + 0.5),
            math.floor(a[3] + (b[3] - a[3]) * k + 0.5),
        }
    end
    state.scene = now
    state.scene.led = Led.now or cur.led[1] -- lights of the DJ booth
    state.scene_pillar = cur.pillars -- nil = first pattern
    local step = math.floor(Led.scene_t / Led.step_sec)
    local which = step % 2
    if step == 5 or step == 6 then
        which = (math.floor((Led.scene_t - 5 * Led.step_sec) / (Led.step_sec / 4)) + 1) % 2
    end
    local led = cur.led[which + 1]
    local changed = led ~= Led.now
    Led.now = led
    now.led = led
    if cur.light then
        for _, name in ipairs(Led.slots) do
            now[name] = cur.light[which + 1]
        end
    end
    if changed then
        state.smoke_tint_timer = 1.0 -- fog and beams at once, not at their next refresh
        state.tint_last_beat = -1
        Led.party_fast_cd = 0.0
        Led.cd = 0.0
    end
    return changed or Led.scene_t < 0.5
end

-- Everything that glows has the same colour; the stage lamps have their own shade of it.
function Led.palette_color(name: string): { number }
    if name == "lamp" then
        return state.scene.lamp
    end
    local c = Led.now
    if name == "stairs" then -- the staircase burns out to white at full colour
        return { math.floor(c[1] * 0.35), math.floor(c[2] * 0.35), math.floor(c[3] * 0.35) }
    end
    return c
end

-- Booth outline, column frames and speakers in the colours of the scene
function Led.scene_cfg(cfg: any): any
    local c = Led.now
    if not state.scene or not c then
        return cfg
    end
    return {
        strip = c,
        frame = { math.floor(c[1] * 0.43), math.floor(c[2] * 0.43), math.floor(c[3] * 0.43) },
        panel = c,
        strip_gain = 10, -- higher burns out to white
        panel_gain = cfg.panel_gain,
    }
end

function Led.party_off(reason: string?)
    state.scene = nil
    if not Led.party_on then
        return
    end
    Led.party_on = false
    Led.party_cd = 0.0
    for _, list in ipairs({ state.pinned_light_spo, state.pinned_fixtures }) do
        for _, fx in ipairs(list) do
            if fx.kind ~= "array" and fx.pin_id > 0 then
                Led.send(fx.pin_id, 0xE0, 0)
            end
        end
    end
    if reason then
        log_msg("B&W visuals back to white (" .. reason .. ")")
    end
end

function Led.party_update(dt: number)
    -- Only the B&W material is tinted: the Real Dimez one has its own colours.
    local screens = state.screen_visual_idx == 2 and state.bink_handle ~= nil
    local panels = state.eo_show_idx == 2
    if not Led.party or not (screens or panels) then
        Led.party_off("switched off")
        return
    end
    if (Led.party_screens and not screens) or (Led.party_panels and not panels) then
        Led.party_off("other visuals selected")
    end
    Led.party_screens, Led.party_panels = screens, panels
    local fading = Led.scene_tick(dt)
    if fading then
        Led.cd = math.min(Led.cd, 0.15)
        Led.party_cd = math.min(Led.party_cd, 0.3)
    end
    Led.party_cd -= dt
    Led.party_fast_cd -= dt
    local full = Led.party_cd <= 0
    if not full and Led.party_fast_cd > 0 then
        return
    end
    Led.party_fast_cd = 0.15
    if full then
        Led.party_cd = 1.0
    end
    if not has_native("GRAPHICS::_UPDATE_BINK_MOVIE_ON_MAP_ENTITY") then
        return
    end
    if (full or fading) and #state.pinned_light_spo + #state.pinned_fixtures > 0 then
        local pin = (state.pinned_light_spo[1] or state.pinned_fixtures[1]).pin_id
        for i, name in ipairs(Led.slots) do
            local c = Led.palette_color(name)
            Led.send(pin, 0xE7 + i, c[3] * 65536 + c[2] * 256 + c[1])
        end
    end
    local sent = 0
    if screens then
        for i, fx in ipairs(state.pinned_light_spo) do
            -- The three big screens (first in the list) take their colour here, so they need more steps
            if fx.pin_id > 0 and fx.pinned_ready and (full or i <= 3) then
                Led.send(fx.pin_id, 0xE5, if i <= 3 then 1 else 0)
                sent += 1
            end
        end
    end
    if full and panels then
        for i, fx in ipairs(state.pinned_fixtures) do
            if fx.pin_id > 0 and fx.pinned_ready and (fx.kind == "pillar" or fx.kind == "ceiling") then
                Led.send(fx.pin_id, 0xE5, 2)
                sent += 1
            end
        end
    end
    if full and sent > 0 then
        local pin = (state.pinned_light_spo[1] or state.pinned_fixtures[1]).pin_id
        -- 0x800000: scene mode. Plugins before v0.3.20 show the first colour everywhere (palette of 1).
        Led.send(pin, 0xE6, 0x800000 + 8000)
        Led.send(pin, 0xE7, Led.party_gain * 256 + 1)
        Led.send(pin, 0xEF, math.floor(Led.lamp_level / 10) * 16384 + Led.party_screen_gain)
        if not Led.party_on then
            Led.party_on = true
            log_msg(string.format("B&W visuals in mission colours: %d objects", sent))
        end
    end
end

function Led.update(dt: number, cfg: any)
    Led.cd -= dt
    if Led.cd > 0 then
        return
    end
    Led.cd = 1.0
    if not has_native("ENTITY::PIN_CLOSEST_MAP_ENTITY") or not has_native("GRAPHICS::_UPDATE_BINK_MOVIE_ON_MAP_ENTITY") then
        return
    end
    local n = 0
    for i, sp in ipairs(Led.spots) do
        if not Led.pins[i] then
            local ok, id = pcall(vise.native.call, "ENTITY::PIN_CLOSEST_MAP_ENTITY", "u64,v3,i32->i32", sp[1], sp[2], sp[3], sp[4], 0xF)
            if ok and type(id) == "number" and id > 0 then
                Led.pins[i] = id
            end
        end
        local pin = Led.pins[i]
        if pin then
            n += 1
            if n == 1 then
                Led.send(pin, 0xE3, cfg.strip_gain)
                Led.send(pin, 0xE4, cfg.panel_gain)
            end
            -- The engine stores colours as 0xAABBGGRR
            -- Column frames are authored 5x stronger than the booth outline, hence the darker colour
            local strip = if i == 1 then cfg.strip else cfg.frame
            Led.send(pin, 0xE1, strip[3] * 65536 + strip[2] * 256 + strip[1])
            Led.send(pin, 0xE2, cfg.panel[3] * 65536 + cfg.panel[2] * 256 + cfg.panel[1])
        end
    end
    if not Led.on then
        Led.on = true
        log_msg(string.format("LED strips: %d/%d objects pinned", n, #Led.spots))
    end
end

local function update_lightshow(dt: number, dist: number)
    local preset = LIGHT_PRESETS[state.light_preset_idx] or LIGHT_PRESETS[1]

    if not state.lights_enabled or not preset.dark or dist > LIGHTS_ACTIVE_RANGE then
        Led.off("not needed")
    end
    if state.lights_enabled and dist <= LIGHTS_ACTIVE_RANGE then
        if Led.pins_settled(dt) then
            Led.party_update(dt)
        end
    else
        Led.party_off("not needed")
    end

    if not state.lights_enabled then
        if state.lgc_active then
            stop_lightgrid("disabled by toggle")
        end
        local c0 = preset.colors[1]
        update_smoke(dt, dist, c0[1], c0[2], c0[3])
        return
    end

    if dist > LIGHTS_STOP_RANGE then
        if state.lgc_active then
            stop_lightgrid("player left club")
        end
        if #state.pinned_fixtures > 0 or #state.pinned_light_spo > 0 then
            unpin_vyb_fixtures("player left club")
        end
        update_smoke(dt, dist, 255, 255, 255)
        return
    end

    if dist > LIGHTS_ACTIVE_RANGE then
        local c0 = preset.colors[1]
        update_smoke(dt, dist, c0[1], c0[2], c0[3])
        return
    end

    -- Pin Club VYB EO fixtures & light_spo screens/stairs once MainHall is ready
    if state.fixtures_retry_cd > 0 then
        state.fixtures_retry_cd = math.max(0.0, state.fixtures_retry_cd - dt)
    end
    if not state.fixtures_pinned and state.fixtures_retry_cd <= 0 then
        pin_vyb_fixtures(false)
    end
    poll_pinned_vyb_fixtures(dt)

    state.light_clock += dt
    local t = state.light_clock
    local beat_f = t / LIGHTSHOW_BEAT_SEC
    local beat_idx = math.floor(beat_f)
    local beat_frac = beat_f - beat_idx
    -- Sharp bass punch envelope on every 124 BPM beat (1.0 -> 0.0)
    local beat_pulse = math.exp(-beat_frac * 5.2)

    -- Layer A0: Switch EO visual states on pinned pillars, ceiling & stage arrays (every 4 beats)
    local eo_step = math.floor(beat_idx / 4)
    if #state.pinned_fixtures > 0 and eo_step ~= state.eo_last_step then
        apply_vyb_eo_states(eo_step)
        state.eo_last_step = eo_step
    end
    if beat_idx ~= state.tint_last_beat then
        state.tint_last_beat = beat_idx
        tint_fixture_lights(eo_step)
    end

    local dark = preset.dark
    if dark then
        -- The stepping lightshow rig throws white light on the crowd: keep only the base states.
        if not state.lgc_active or state.lgc_last_step ~= -2 then
            if apply_lightgrid_state(LGC_STATE_OFF) then
                activate_club_base_lightgrids()
                state.lgc_active = true
                state.lgc_last_step = -2
            end
        end
        local level = (LIGHT_BRIGHTNESS_PRESETS[state.light_brightness_idx] or LIGHT_BRIGHTNESS_PRESETS[2]).mult / 0.30
        if level > 0.001 and has_native("GRAPHICS::DRAW_LIGHT_WITH_RANGE") then
            for _, l in ipairs(dark.lights) do
                local x, y = l[1], l[2]
                if l[10] then
                    x += math.sin(t * 0.55 + l[12]) * l[10]
                    y += math.sin(t * 0.83 + l[12]) * l[11]
                end
                local c = state.scene and l.slot and state.scene[l.slot]
                local lr, lg, lb = l[4], l[5], l[6]
                if c then
                    lr, lg, lb = c[1], c[2], c[3]
                end
                draw_club_light(x, y, l[3], lr, lg, lb, l[7], l[8] * (1.0 - l[9] + l[9] * beat_pulse) * level)
            end
        end
        if level > 0.001 then
            if Led.pins_settled(0.0) then
                Led.update(dt, Led.scene_cfg(dark.led))
            end
        else
            Led.off("brightness 0")
        end
        update_smoke(dt, dist, preset.colors[1][1], preset.colors[1][2], preset.colors[1][3])
        return
    end

    -- Layer A: Built-in GTA VI Club VYB lightgrid controllers (step lightshow only on beat changes)
    local lgc_step = math.floor(beat_idx / preset.lgc_beats_per_step)
    if not state.lgc_active or lgc_step ~= state.lgc_last_step then
        local was_inactive = not state.lgc_active
        local seq_idx = (lgc_step % #LGC_SEQUENCE) + 1
        if apply_lightgrid_state(LGC_SEQUENCE[seq_idx]) then
            if was_inactive then
                activate_club_base_lightgrids()
            end
            state.lgc_active = true
            state.lgc_last_step = lgc_step
        end
    end

    -- Layer B: PBR-calibrated per-frame 124 BPM club lights (22-23 deferred lights across all club zones)
    local palette_t = t * 0.22 * preset.speed
    local sr, sg, sb = sample_palette(preset.colors, palette_t)
    local bright_preset = LIGHT_BRIGHTNESS_PRESETS[state.light_brightness_idx] or LIGHT_BRIGHTNESS_PRESETS[2]
    local mult = bright_preset.mult

    if mult > 0.001 and has_native("GRAPHICS::DRAW_LIGHT_WITH_RANGE") then
        local sweep_phase = t * 1.15 * preset.speed

        -- 1) 4 Sweeping moving-head pools across dancefloor + 2) 4 Corner ceiling rig flares
        for i = 1, 4 do
            local offset = (i - 1) * (math.pi * 0.5)
            local ang = sweep_phase + offset
            local lr, lg, lb = sample_palette(preset.colors, palette_t + (i - 1) * 0.75)

            -- Sweeping pool on dancefloor & crowd (X 2004..2020, Y 1162..1177, Z 2.8..4.6)
            local sx = 2012.0 + math.cos(ang) * 7.8
            local sy = 1169.5 + math.sin(ang * 1.5 + offset * 0.5) * 7.2
            local sz = 3.70 + math.sin(ang * 2.0) * 0.90
            draw_club_light(sx, sy, sz, lr, lg, lb, 13.5, (180.0 + 130.0 * beat_pulse) * mult)

            -- Synchronized corner ceiling rig flare (all 4 corners lit)
            local rig = CORNER_RIG_LIGHTS[i]
            local rig_pulse = 0.5 + 0.5 * math.sin(beat_f * math.pi + offset)
            local rig_intensity = (150.0 + 100.0 * (0.6 * beat_pulse + 0.4 * rig_pulse)) * mult
            draw_club_light(rig.x, rig.y, rig.z, lr, lg, lb, 11.0, rig_intensity)
        end

        -- 3) 2 Center overhead trusses (illuminates center ceiling trusses & stage lights)
        for i, truss in ipairs(CENTER_TRUSS_LIGHTS) do
            local tr, tg, tb = sample_palette(preset.colors, palette_t + 0.55 + (i - 1) * 1.15)
            draw_club_light(truss.x, truss.y, truss.z, tr, tg, tb, 11.5, (140.0 + 95.0 * beat_pulse) * mult)
        end

        -- 4) 2 Center dancefloor color washes breathing out-of-phase in complementary colors
        local wr1, wg1, wb1 = sample_palette(preset.colors, palette_t + 0.35)
        local wr2, wg2, wb2 = sample_palette(preset.colors, palette_t + 1.85)
        local breathe = 0.5 + 0.5 * math.sin(t * 1.4 * preset.speed)
        local wash_n = DANCEFLOOR_WASH_LIGHTS[1]
        local wash_s = DANCEFLOOR_WASH_LIGHTS[2]
        draw_club_light(wash_n.x, wash_n.y, wash_n.z, wr1, wg1, wb1, 11.5, (70.0 + 45.0 * breathe + 30.0 * beat_pulse) * mult)
        draw_club_light(wash_s.x, wash_s.y, wash_s.z, wr2, wg2, wb2, 11.5, (70.0 + 45.0 * (1.0 - breathe) + 30.0 * beat_pulse) * mult)

        -- 5) DJ booth rim key + 2 stage/screen backdrop uplights
        local dr, dg, db = sample_palette(preset.colors, palette_t + 1.10)
        draw_club_light(DJ_RIM_POS.x, DJ_RIM_POS.y, DJ_RIM_POS.z, dr, dg, db, 11.5, (160.0 + 80.0 * beat_pulse) * mult)
        for i, bd in ipairs(DJ_BACKDROP_LIGHTS) do
            local bdr, bdg, bdb = sample_palette(preset.colors, palette_t + 0.25 + (i - 1) * 1.35)
            draw_club_light(bd.x, bd.y, bd.z, bdr, bdg, bdb, 12.5, (180.0 + 80.0 * beat_pulse) * mult)
        end

        -- 6) DJ beat strobe / hype flash (preset-driven, PBR candela scale)
        local strobe_intensity = 0.0
        if preset.strobe_mode == "bar" then
            -- 45ms crisp strobe flash on beat 1 of every 4th bar (every 16 beats)
            if (beat_idx % 16) == 0 and (beat_frac * LIGHTSHOW_BEAT_SEC) < 0.045 then
                strobe_intensity = 750.0
            end
        elseif preset.strobe_mode == "pulse" then
            -- Warm bass bloom on beat 1 of every 2nd bar (every 8 beats)
            if (beat_idx % 8) == 0 and (beat_frac * LIGHTSHOW_BEAT_SEC) < 0.14 then
                strobe_intensity = 420.0 * (1.0 - (beat_frac * LIGHTSHOW_BEAT_SEC) / 0.14)
            end
        elseif preset.strobe_mode == "rave" then
            -- Rapid 16th-note strobe burst during beat 1-2 of every 2nd bar
            if (beat_idx % 8) < 2 then
                local sub = math.floor(beat_frac * 4.0)
                if (sub % 2) == 0 and ((beat_frac * 4.0) - sub) < 0.45 then
                    strobe_intensity = 750.0
                end
            end
        end
        if strobe_intensity > 0.0 then
            draw_club_light(
                DJ_STROBE_POS.x, DJ_STROBE_POS.y, DJ_STROBE_POS.z,
                preset.strobe_rgb[1], preset.strobe_rgb[2], preset.strobe_rgb[3],
                22.0, strobe_intensity * mult
            )
        end

        -- 7) 2 VIP booth wings (North & South lower VIP seating)
        for i, vip in ipairs(VIP_WING_LIGHTS) do
            local vr, vg, vb = sample_palette(preset.colors, palette_t + 0.8 + i * 1.1)
            local wave = 0.5 + 0.5 * math.sin(t * 0.95 * preset.speed + i * 1.7)
            draw_club_light(vip.x, vip.y, vip.z, vr, vg, vb, 8.5, (55.0 + 30.0 * wave) * mult)
        end

        -- 8) 2 Upper mezzanine balconies (North & South overlook railings)
        for i, balc in ipairs(UPPER_BALCONY_LIGHTS) do
            local ur, ug, ub = sample_palette(preset.colors, palette_t + 1.4 + i * 1.2)
            local wave = 0.5 + 0.5 * math.sin(t * 1.05 * preset.speed + i * 2.1)
            draw_club_light(balc.x, balc.y, balc.z, ur, ug, ub, 8.5, (50.0 + 25.0 * wave) * mult)
        end

        -- 9) 3 Bar accent lights (Upper West, Upper North, Lower South)
        for i, bar in ipairs(BAR_ACCENT_LIGHTS) do
            local br, bg, bb = sample_palette(preset.colors, palette_t + i * 0.95)
            local wave = 0.5 + 0.5 * math.sin(t * 0.9 * preset.speed + i)
            draw_club_light(bar.x, bar.y, bar.z, br, bg, bb, 8.5, (55.0 + 25.0 * wave) * mult)
        end

        -- 10) Foyer entrance wash (GFB_Foyer)
        local fr, fg, fb = sample_palette(preset.colors, palette_t + 0.5)
        draw_club_light(FOYER_WASH_POS.x, FOYER_WASH_POS.y, FOYER_WASH_POS.z, fr, fg, fb, 10.0, (55.0 + 25.0 * breathe) * mult)

        -- 11) 6 Concentric 3-tier ceiling ring lights (prop_am_club_ceiling_01a, GFA[1088])
        for i, ring in ipairs(CEILING_RING_LIGHTS) do
            local rr, rg, rb = sample_palette(preset.colors, palette_t + 0.15 + math.floor((i - 1) / 2) * 0.85)
            local tier_phase = 0.5 + 0.5 * math.sin(beat_f * math.pi * 0.5 + math.floor((i - 1) / 2) * 1.1)
            local ring_intensity = (ring.base + ring.punch * (0.65 * beat_pulse + 0.35 * tier_phase)) * mult
            draw_club_light(ring.x, ring.y, ring.z, rr, rg, rb, ring.range, ring_intensity)
        end

        -- 12) 3 Screen-face bounce washes (keeps real hanging/wall LED screens vibrant without metadata RT binding)
        for i, sc in ipairs(SCREEN_BOUNCE_LIGHTS) do
            local scr, scg, scb = sample_palette(preset.colors, palette_t + 0.4 + (i - 1) * 0.9)
            local sc_intensity = (sc.base + 110.0 * beat_pulse) * mult
            draw_club_light(sc.x, sc.y, sc.z, scr, scg, scb, sc.range, sc_intensity)
        end
    end

    -- Layer C: Directional stage smoke machines tinted to active palette
    update_smoke(dt, dist, sr, sg, sb)
end

-- ---------------------------------------------------------------------------
-- Diagnostics
-- ---------------------------------------------------------------------------

local function log_diagnostics(px: number?, py: number?, pz: number?)
    if px and py and pz then
        local d = dist3(px, py, pz, VYB_CENTER.x, VYB_CENTER.y, VYB_CENTER.z)
        log_msg(string.format("Diag: player=(%.2f, %.2f, %.2f) dist=%.1fm doors=%s props=%s crowd=%s music=%s screens=%s lights=%s smoke=%s",
            px, py, pz, d,
            tostring(state.unlock_doors), tostring(state.props_enabled),
            tostring(state.crowd_enabled), tostring(state.music_enabled),
            tostring(state.screen_enabled), tostring(state.lights_enabled),
            tostring(state.smoke_enabled)))
    else
        log_msg("Diag: player position unavailable")
    end

    for _, def in ipairs(INTERIORS) do
        local id = get_interior_id(def)
        if id then
            local ready = false
            if has_native("INTERIOR::IS_INTERIOR_READY") then
                local ok_r, r = pcall(vise.native.call, "INTERIOR::IS_INTERIOR_READY", "i32->b", id)
                ready = ok_r and r == true
            end
            local active_list: { string } = {}
            for _, entry in ipairs(def.activate) do
                local ok_a, a = pcall(vise.native.call, "INTERIOR::IS_INTERIOR_ENTITY_SET_ACTIVE", "i32,u32->b", id, entry.hash)
                table.insert(active_list, string.format("%s=%s", entry.label, tostring(ok_a and a)))
            end
            for _, entry in ipairs(def.deactivate) do
                local ok_a, a = pcall(vise.native.call, "INTERIOR::IS_INTERIOR_ENTITY_SET_ACTIVE", "i32,u32->b", id, entry.hash)
                table.insert(active_list, string.format("%s=%s", entry.label, tostring(ok_a and a)))
            end
            log_msg(string.format("  Interior %s id=%d ready=%s sets=[%s]", def.name, id, tostring(ready), table.concat(active_list, ", ")))
        else
            log_msg(string.format("  Interior %s: not streamed / invalid", def.name))
        end
    end

    local track = MUSIC_TRACKS[state.music_track_idx]
    local m_playing = false
    if state.music_handle ~= nil and vise and vise.audio and type(vise.audio.playing) == "function" then
        local ok_pl, pl = pcall(vise.audio.playing, state.music_handle)
        m_playing = ok_pl and pl == true
    end
    log_msg(string.format("  Music: track='%s' path=%s vol=%.2f handle=%s playing=%s",
        track.label, tostring(state.music_active_path),
        MUSIC_VOLUMES[state.music_vol_idx] or 0.40,
        tostring(state.music_handle), tostring(m_playing)))

    local b_state = -1
    local b_time = -1.0
    if state.bink_handle ~= nil then
        if has_native("GRAPHICS::_GET_BINK_MOVIE_LOAD_STATE") then
            local ok_bs, bs = pcall(vise.native.call, "GRAPHICS::_GET_BINK_MOVIE_LOAD_STATE", "i32->i32", state.bink_handle)
            if ok_bs and type(bs) == "number" then
                b_state = bs
            end
        end
        if has_native("GRAPHICS::GET_BINK_MOVIE_TIME") then
            local ok_bt, bt = pcall(vise.native.call, "GRAPHICS::GET_BINK_MOVIE_TIME", "i32->f32", state.bink_handle)
            if ok_bt and type(bt) == "number" then
                b_time = bt
            end
        end
    end
    log_msg(string.format("  Screens: visual='%s' movie=%s handle=%s load_state=%d bink_time=%.2f elapsed=%.1fs fails=%d rts=%d",
        SCREEN_VISUALS[state.screen_visual_idx].label,
        tostring(state.bink_movie_name), tostring(state.bink_handle), b_state, b_time, state.bink_elapsed,
        state.bink_fail_count, #state.screen_rts))
    for _, t in ipairs(state.screen_rts) do
        log_msg(string.format("    RT %s (%s) -> 0x%08X", t.model_name, t.model_hash64, t.rt_hash))
    end

    local l_preset = LIGHT_PRESETS[state.light_preset_idx] or LIGHT_PRESETS[1]
    local l_bright = LIGHT_BRIGHTNESS_PRESETS[state.light_brightness_idx] or LIGHT_BRIGHTNESS_PRESETS[2]
    local eo_preset = EO_SHOW_PRESETS[state.eo_show_idx] or EO_SHOW_PRESETS[1]
    log_msg(string.format("  Lights: enabled=%s preset='%s' bright='%s' lgc_active=%s lgc_mode=%s lgc_step=%d smoke_enabled=%s smoke_emitters=%d",
        tostring(state.lights_enabled), l_preset.label, l_bright.label,
        tostring(state.lgc_active), state.lgc_mode, state.lgc_last_step,
        tostring(state.smoke_enabled), #state.smoke_handles))
    local res_fx, res_spo, ready_pins = count_resolved_fixtures()
    log_msg(string.format("  EO Show: mode='%s' step=%d pinned=%s resolved_fixtures=%d/%d resolved_spo=%d/%d ready_pins=%d/%d timecycle=%s(applied=%s)",
        eo_preset.label, state.eo_last_step, tostring(state.fixtures_pinned),
        res_fx, #state.pinned_fixtures, res_spo, #state.pinned_light_spo,
        ready_pins, #state.pinned_fixtures + #state.pinned_light_spo,
        tostring(state.timecycle_enabled), tostring(state.timecycle_applied)))

    local free_slots = get_free_ped_pool_slots()
    log_msg(string.format("  Optimization: enabled=%s area_id=%d area_active=%s pop_suppressed=%s free_ped_slots=%s",
        tostring(state.opt_enabled), state.opt_area_id,
        tostring(state.opt_area_active), tostring(state.opt_pop_suppressed),
        tostring(free_slots)))

    log_msg(string.format("  Native crowd: phase=%s points=%d occupied=%d", Native.phase, #Native.handles, Native.guests()))
    if cast then
        local density = CROWD_DENSITIES[state.crowd_density_idx] or CROWD_DENSITIES[1]
        local queued = math.max(0, #state.crowd_queue - state.crowd_queue_idx + 1)
        log_msg(string.format("  Cast peds (%s): active=%d pending=%d queued=%d animated=%d",
            density.label, cast:count(), cast:pending_count(), queued, count_ped_anims()))
    end

    local ids = collect_vyb_door_ids()
    local blocked_count = 0
    local open_count = 0
    if Door and type(Door.get_info) == "function" then
        for _, id in ipairs(ids) do
            local ok_i, info = pcall(Door.get_info, id)
            if ok_i and type(info) == "table" then
                local flags = if type(info.flags) == "number" then info.flags else 0
                if info.locked == true or info.permanently_locked == true or bit32.band(flags, DOOR_CLEAR_MASK) ~= 0 then
                    blocked_count += 1
                end
                if type(info.open_ratio) == "number" and math.abs(info.open_ratio) > 0.05 then
                    open_count += 1
                end
            end
        end
    end
    log_msg(string.format("  Streamed VYB doors: total=%d blocked=%d open=%d (listing %d key entrance/hall doors)",
        #ids, blocked_count, open_count, #VYB_DOORS))
    if Door and type(Door.find_nearest) == "function" then
        for _, d in ipairs(VYB_DOORS) do
            local ok_f, id = pcall(Door.find_nearest, d.x, d.y, d.z, 3.0)
            if ok_f and type(id) == "string" and #id > 0 and id ~= "0x0000000000000000" then
                local info_str = "?"
                if type(Door.get_info) == "function" then
                    local ok_i, info = pcall(Door.get_info, id)
                    if ok_i and type(info) == "table" then
                        info_str = string.format("flags=0x%08X locked=%s ratio=%.2f attempts=%d",
                            info.flags or 0, tostring(info.locked),
                            info.open_ratio or 0, state.door_attempts[id] or 0)
                    end
                end
                log_msg(string.format("    Door %-12s %s %s", d.label, id, info_str))
            end
        end
    end
end

-- ---------------------------------------------------------------------------
-- VISE Menu registration (pure Luau — zero native calls during init)
-- ---------------------------------------------------------------------------

local bridge: any = nil
if MenuBridge and type(MenuBridge.new) == "function" then
    local ok_b, b = pcall(MenuBridge.new)
    if ok_b and b then
        bridge = b
        local ok_m, page = pcall(function()
            return bridge:add_menu(
                "club_vyb_freeroam",
                "Club VYB (Free Roam)",
                "Club VYB doors, party props, Mission Mode opt, 120 animated NPCs, DJ Stevie J music, PBR lightshow & smoke"
            )
        end)
        if ok_m and page then
            page:add_toggle("doors", "Unlock VYB Doors", "Auto-unlock Club VYB doors, clear STUCK/bit24 flags & auto-swing", state.unlock_doors, function(on: boolean)
                state.unlock_doors = on
                if on then
                    state.unlocked_doors = {}
                    state.door_attempts = {}
                end
                log_msg("Unlock VYB Doors -> " .. tostring(on))
            end)
            page:add_toggle("props", "Party Props & DJ Booth", "Enable curated non-overlapping party, DJ & VIP entity sets", state.props_enabled, function(on: boolean)
                state.props_enabled = on
                state.pending_props_refresh = true
                log_msg("Party Props & DJ Booth -> " .. tostring(on))
            end)
            page:add_toggle("opt", "Club Optimization (Mission Mode)", "Activate clb_party ScriptArea & suppress exterior ped/vehicle density inside VYB", state.opt_enabled, function(on: boolean)
                state.opt_enabled = on
                log_msg("Club Optimization (Mission Mode) -> " .. tostring(on))
            end)
            page:add_toggle("crowd", "Club Staff & Crowd", "Spawn 3D-verified animated staff & dancers (Mission 120 / Packed 60 / Medium 34)", state.crowd_enabled, function(on: boolean)
                state.crowd_enabled = on
                log_msg("Club Staff & Crowd -> " .. tostring(on))
            end)
            page:add_action("cycle_density", "Cycle Crowd Density", "Switch crowd: Native Club Crowd / Headliners Packed (132) / Headliners (52) / Headliners Full (125) / Mission Crowd (120) / Packed (60) / Medium (34)", function()
                state.pending_cycle_density = true
            end)
            page:add_toggle("music", "Club Music (DJ Stevie J)", "Spatial 3D DJ Stevie J sets from the DJ booth", state.music_enabled, function(on: boolean)
                state.music_enabled = on
                log_msg("Club Music (DJ Stevie J) -> " .. tostring(on))
            end)
            page:add_toggle("lights", "Club Lightshow", "Built-in GTA VI lightgrids + PBR 124 BPM spotlights, washes & strobes", state.lights_enabled, function(on: boolean)
                state.lights_enabled = on
                log_msg("Club Lightshow -> " .. tostring(on))
            end)
            page:add_toggle("party", "B&W in Mission Colours", "Tint the B&W screens, stairs, pillars and ceiling with the pink / violet / gold / mint palette", Led.party, function(on: boolean)
                Led.party = on
                log_msg("B&W in mission colours -> " .. tostring(on))
            end)
            page:add_toggle("mission_guests", "Headliners Party Guests", "Add the guests of the Headliners mission, in their outfits, to the native crowd. Turn off before playing that mission", Native.mission, function(on: boolean)
                Native.mission = on
                Native.pending_mission = true
                log_msg("Headliners party guests -> " .. tostring(on))
            end)
            page:add_action("cycle_lights", "Cycle Lightshow Preset", "Switch preset: Real Dimez Red / Vice Neon / Miami Sunset / Cyber Rave / Deep Lounge", function()
                state.pending_cycle_lights = true
            end)
            page:add_action("cycle_eo", "EO Fixture Show Mode", "Switch EO states: Real Dimez (Mission) / Club VYB B&W (135L) / Real Dimez Static", function()
                state.pending_cycle_eo = true
            end)
            page:add_toggle("timecycle", "Club Timecycle (SB01_CLB_1_MAIN)", "Apply official Headliners MainHall exposure/tonemapping modifier indoors", state.timecycle_enabled, function(on: boolean)
                state.timecycle_enabled = on
                if not on then
                    clear_club_timecycle("disabled by toggle")
                end
                log_msg("Club Timecycle -> " .. tostring(on))
            end)
            page:add_action("repin_show", "Re-pin & Refresh Show", "Re-pin all 37 pillars/ceiling/arrays/light_spo, re-apply EO states & Bink", function()
                state.pending_repin_show = true
            end)
            page:add_action("cycle_brightness", "Cycle Light Brightness", "Switch brightness: Built-in Only 0.0x / Mission Dark 0.30x / Balanced 0.60x / Bright 1.00x", function()
                state.pending_cycle_brightness = true
            end)
            page:add_toggle("smoke", "Stage Smoke Machines", "Directional stage haze from the 2 DJ booth smoke machines", state.smoke_enabled, function(on: boolean)
                state.smoke_enabled = on
                log_msg("Stage Smoke Machines -> " .. tostring(on))
            end)
            page:add_toggle("screens", "DJ Stage Screen Visuals", "Play Bink visuals on stage & lobby LED screens", state.screen_enabled, function(on: boolean)
                state.screen_enabled = on
                if on then
                    state.bink_fail_count = 0
                end
                log_msg("DJ Stage Screen Visuals -> " .. tostring(on))
            end)
            page:add_action("next_track", "Next DJ Track", "Skip to next DJ Stevie J set (Set 03 / Warmup / Party / Main)", function()
                state.pending_next_track = true
            end)
            page:add_action("cycle_vol", "Cycle Music Volume", "Cycle volume preset: 0.20 / 0.40 / 0.65 / 0.95 / 1.30", function()
                state.pending_cycle_vol = true
            end)
            page:add_action("switch_visual", "Switch Stage Visuals", "Toggle Real Dimez / Club VYB B&W screen visuals", function()
                state.pending_switch_visual = true
            end)
            page:add_action("tp_entrance", "Teleport: VYB Entrance", "Teleport outside Club VYB main entrance", function()
                state.pending_tp = "tp_entrance"
            end)
            page:add_action("tp_floor", "Teleport: VYB Dancefloor", "Teleport onto Club VYB main dancefloor", function()
                state.pending_tp = "tp_floor"
            end)
            page:add_action("tp_bar", "Teleport: VYB Upper Bar", "Teleport to Club VYB bar overlooking dancefloor", function()
                state.pending_tp = "tp_bar"
            end)
            page:add_action("force_open", "Force Open Entrance Doors", "Reset retry cap, unlock & swing open all VYB doors", function()
                state.pending_force_open = true
            end)
            page:add_action("diag", "Log VYB Status", "Write interiors, music, screens, anims & doors to VISE log", function()
                state.pending_diag = true
            end)
            pcall(function()
                bridge:sync(true)
            end)
        end
    end
end

-- ---------------------------------------------------------------------------
-- Tick & Unload lifecycle
-- ---------------------------------------------------------------------------

if vise and type(vise.on_tick) == "function" then
    vise.on_tick(function(dt_raw: number)
        local dt = if type(dt_raw) == "number" and dt_raw > 0 then dt_raw else 0.016

        if bridge then
            pcall(function()
                bridge:poll()
            end)
            if bridge:is_dirty() then
                pcall(function()
                    bridge:sync(false)
                end)
            end
        end

        if cast then
            pcall(function()
                cast:tick(dt)
            end)
            pump_crowd_queue()
            if state.crowd_clear_reason ~= nil and cast and cast:pending_count() == 0 then
                clear_crowd(state.crowd_clear_reason)
            end
        end

        local ped, px, py, pz, hdg = get_player()

        -- Execute pending one-shot menu actions inside tick
        if state.pending_tp ~= nil then
            local key = state.pending_tp
            state.pending_tp = nil
            local tp = TELEPORTS[key]
            if tp and ped and ViseHelpers and type(ViseHelpers.teleport_entity) == "function" then
                local ok_t = pcall(ViseHelpers.teleport_entity, ped, tp.x, tp.y, tp.z, tp.heading)
                log_msg(string.format("Teleport -> %s (ok=%s)", tp.label, tostring(ok_t)))
                state.timer = UPDATE_INTERVAL
            else
                log_msg("Teleport skipped (player ped or ViseHelpers unavailable)")
            end
        end

        if state.pending_force_open then
            state.pending_force_open = false
            apply_interiors(true)
            process_doors(true)
        end

        if state.pending_diag then
            state.pending_diag = false
            log_diagnostics(px, py, pz)
        end

        if state.pending_props_refresh then
            state.pending_props_refresh = false
            apply_interiors(true)
        end

        if state.pending_next_track then
            state.pending_next_track = false
            local next_idx = next_set_start_idx(state.music_track_idx)
            if state.music_enabled then
                start_music_track(next_idx)
            else
                state.music_track_idx = next_idx
                log_msg("Selected track (music off): " .. MUSIC_TRACKS[state.music_track_idx].label)
            end
        end

        if state.pending_cycle_vol then
            state.pending_cycle_vol = false
            state.music_vol_idx = (state.music_vol_idx % #MUSIC_VOLUMES) + 1
            local new_vol = MUSIC_VOLUMES[state.music_vol_idx]
            log_msg(string.format("Music volume -> %.2f", new_vol))
            if state.music_enabled and state.music_handle ~= nil then
                start_music_track(state.music_track_idx)
            end
        end

        if state.pending_switch_visual then
            state.pending_switch_visual = false
            state.screen_visual_idx = (state.screen_visual_idx % #SCREEN_VISUALS) + 1
            state.bink_fail_count = 0
            if #state.screen_rts == 0 then
                state.screen_rts_scanned = false
            end
            log_msg("Stage visual -> " .. SCREEN_VISUALS[state.screen_visual_idx].label)
            if state.screen_enabled and px and py and pz then
                local d_cur = dist3(px, py, pz, VYB_CENTER.x, VYB_CENTER.y, VYB_CENTER.z)
                if d_cur <= SCREEN_START_RANGE then
                    scan_screen_render_targets()
                    start_bink_visual(state.screen_visual_idx)
                end
            end
        end

        if state.pending_cycle_lights then
            state.pending_cycle_lights = false
            state.light_preset_idx = (state.light_preset_idx % #LIGHT_PRESETS) + 1
            state.lgc_last_step = -1
            log_msg("Lightshow preset -> " .. LIGHT_PRESETS[state.light_preset_idx].label)
        end

        if state.pending_cycle_eo then
            state.pending_cycle_eo = false
            state.eo_show_idx = (state.eo_show_idx % #EO_SHOW_PRESETS) + 1
            state.eo_last_step = -1
            local eo = EO_SHOW_PRESETS[state.eo_show_idx]
            log_msg("EO Fixture Show Mode -> " .. eo.label)
            if #state.pinned_fixtures > 0 then
                apply_vyb_eo_states(0)
            end
        end

        if state.pending_repin_show then
            state.pending_repin_show = false
            pin_vyb_fixtures(true)
            state.lgc_last_step = -1
            state.bink_update_cd = 0.0
            if state.screen_enabled and state.bink_handle ~= nil then
                bind_bink_to_pinned_light_spo(state.bink_handle, true)
            end
        end

        if state.pending_cycle_brightness then
            state.pending_cycle_brightness = false
            state.light_brightness_idx = (state.light_brightness_idx % #LIGHT_BRIGHTNESS_PRESETS) + 1
            log_msg("Lightshow brightness -> " .. LIGHT_BRIGHTNESS_PRESETS[state.light_brightness_idx].label)
        end

        if state.pending_cycle_density then
            state.pending_cycle_density = false
            state.crowd_density_idx = (state.crowd_density_idx % #CROWD_DENSITIES) + 1
            local density = CROWD_DENSITIES[state.crowd_density_idx]
            log_msg("Crowd density -> " .. density.label)
            if state.crowd_enabled and state.crowd_spawned then
                clear_crowd("density switched to " .. density.label)
                spawn_crowd()
            end
        end

        if px and py and pz then
            local d = dist3(px, py, pz, VYB_CENTER.x, VYB_CENTER.y, VYB_CENTER.z)
            -- Per-tick updates required for optimization, smooth 3D listener, lightshow & Bink model binding
            update_club_optimization(d, px, py, pz)
            Native.pins_ok = Led.settled and state.fixtures_pinned
            Native.update(dt, d, px, py, pz)
            update_club_timecycle(px, py, pz)
            update_music(dt, d, px, py, pz, hdg or 0.0)
            update_lightshow(dt, d)
            update_screens(dt, d)

            state.anim_timer += dt
            if state.anim_timer >= ANIM_WATCHDOG_INTERVAL then
                state.anim_timer = 0.0
                watchdog_ped_anims()
            end

            state.timer += dt
            if state.timer < UPDATE_INTERVAL then
                return
            end
            state.timer = 0.0

            if d <= UNLOCK_RANGE then
                apply_scenarios()
                apply_interiors(false)
                if state.unlock_doors then
                    process_doors(false)
                end
            end

            if Native.pending_mission then
                Native.pending_mission = false
                if Native.want then
                    clear_crowd("mission guests switched")
                end
            end

            if state.crowd_enabled then
                if d <= CROWD_SPAWN_RANGE and not state.crowd_spawned then
                    spawn_crowd()
                elseif d > CROWD_DESPAWN_RANGE then
                    if state.crowd_spawned then
                        clear_crowd("player left area")
                    end
                end
            else
                if state.crowd_spawned then
                    clear_crowd("disabled by toggle")
                end
            end
        end
    end)
end

if vise and type(vise.on_unload) == "function" then
    vise.on_unload(function(reason: any)
        local r = tostring(reason or "unload")
        if r ~= "shutdown" then
            stop_music("script unload: " .. r)
            stop_lightgrid("script unload: " .. r)
            Led.party_off("script unload: " .. r)
            Led.off("script unload: " .. r)
            stop_smoke("script unload: " .. r)
            stop_bink("script unload: " .. r)
            unpin_vyb_fixtures("script unload: " .. r)
            clear_club_timecycle("script unload: " .. r)
            disable_opt_script_area("script unload: " .. r)
            clear_crowd("script unload: " .. r, true)
            if has_native("INTERIOR::UNPIN_INTERIOR") then
                for name, id in pairs(state.pinned_interiors) do
                    pcall(vise.native.call, "INTERIOR::UNPIN_INTERIOR", "i32->", id)
                    log_msg(string.format("Unpinned interior %s id=%d", name, id))
                end
            end
        else
            Native.set_mission(false)
            stop_music(nil)
            stop_bink(nil)
            state.pinned_fixtures = {}
            state.pinned_light_spo = {}
            state.fixtures_pinned = false
            state.eo_last_step = -1
            state.timecycle_applied = false
            state.opt_area_active = false
            state.opt_pop_suppressed = false
            state.lgc_active = false
            state.lgc_last_step = -1
            state.smoke_handles = {}
            state.smoke_asset_requested = false
        end
        state.opt_pop_suppressed = false
        state.pinned_interiors = {}
        log_msg("Unloaded (" .. r .. ")")
    end)
end

log_msg("Loaded Club VYB (Free Roam) v6.38 — Real Dimez Mission Edition (exact AllocRtSlot + PlayBinkByHash Bink binding via club-vyb-screens v0.3.6, entity light intensity/color overrides, timecycle hysteresis, clean Bink detach, 37 EO/light_spo fixtures, SB01_CLB_1_MAIN timecycle, Real Dimez Red default)")
