//! Club VYB Screens: native PengVIn mod for GTA VI 1.0.2.1, the companion of `club_vyb_freeroam.luau`.
//!
//! - binds the club's videos to its LED screens and stairs, and lights pillars, ceiling, LED strips and lamps
//! - lets the map show the game's own card for the club's icon
//! - some hooks only observe; they feed the optional developer log (`CLUB_VYB_CAPTURE_LOG=<file>`)
//!
//! Screens: `light_spo` is a 1 cm holder `CBuilding` whose visible screen /
//! staircase mesh (`le_z_sb01_screen_*` / `le_z_sb01_stairs_*`) is a child mesh light emitter at
//! `[CLightEntityData + 0x3c/+0x40]`. Inside `before_update_bink_map_ent`, the hook runs the exact
//! engine sequence from `0x141986C90` / `0x14194BA59..0x14194BB77`: `GetBinkTexId` (`0x00DC57F0`)
//! -> `IsBinkPausedByHash` (`0x03A1B6F0`) -> `UnpauseBinkByHash` (`0x03A1B690`) /
//! `PlayBinkByHash` (`0x01743C70`) + `MarkBinkVisible` (`0x054616C0`) ->
//! `AllocRtSlot(light_spo)` (`0x01986C90`) -> `SetEntityRtSlotIndex(light_spo, slot, -1)` (`0x01E12D50`) ->
//! `SetSlotBinkTexId(slot, bink_tex_id)` (`0x02617AB0`) -> `SetLightsDataEnabled` (`0x054F4350`)
//! -> `SetEntityHidden(0)` if hidden (`0x01400930`) -> `GetLightChildEntity` (`0x0553A880`) ->
//! `RegisterRtModel(child->model64)` (`0x02617F00`) ->
//! `UpdateBinkOnEntSub(light_spo, 0, bink_tex_id, 0)` (`0x01A01820`) ->
//! `PropagateLightRt(child_ent, 0)` (`0x012CE920`) + `GetEntityRtState` (`0x054868D0`) sync/diag,
//! plus a one-shot post-frame `[VYB-XRAY]` dump targeting `le_z_sb01_screen_01` (Bink movie state,
//! shader RT ext, mesh emitter bytes, and texture tables).
//!
//! NPC events are filtered strictly to Club VYB AABB (X=1925..2045, Y=1120..1205, Z=-2..20)
//! or tracked VYB ped handles so zero street-ped spam enters the log.
//! All guest memory reads use guarded `host.read`; all callbacks are `catch_unwind`-wrapped.

mod abi;

use abi::{Host, Install, Listeners, RegsEx, Session};
use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::c_char;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

/// Image size and link timestamp of 1.0.2.1: every address below belongs to this build only.
const GAME_BUILD: (u32, u32) = (0x0B06_D000, 0x6AF7_83D4);
const VERSION: &str = env!("CARGO_PKG_VERSION");
const MAX_UNIQUE_EVENTS: usize = 16384;
const MAX_QUEUE_LEN: usize = 16384;
const MAX_VYB_PEDS: usize = 1024;

/// Developer log of everything the hooks see: off unless `CLUB_VYB_CAPTURE_LOG` names a file.
static CAPTURE_LOG: OnceLock<Option<PathBuf>> = OnceLock::new();

fn capture_log() -> Option<&'static Path> {
    CAPTURE_LOG
        .get_or_init(|| std::env::var_os("CLUB_VYB_CAPTURE_LOG").filter(|p| !p.is_empty()).map(PathBuf::from))
        .as_deref()
}

// Verified Club VYB capture bounding box
#[inline]
fn in_vyb_aabb(x: f32, y: f32, z: f32) -> bool {
    (1925.0..=2045.0).contains(&x) && (1120.0..=1205.0).contains(&y) && (-2.0..=20.0).contains(&z)
}

// Verified RVAs & position-independent prologue bytes for GTA VI 1.0.2.1 (base 0x140000000)
const RVA_SET_PIN_RT_CORE: usize = 0x0260e570;
const PRO_SET_PIN_RT_CORE: [u8; 12] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53,
];

const RVA_SET_BINK_HASH: usize = 0x03c284a0;
const PRO_SET_BINK_HASH: [u8; 9] = [0x56, 0x57, 0x48, 0x81, 0xec, 0xb8, 0x00, 0x00, 0x00];

const RVA_UPDATE_BINK_MAP_ENT: usize = 0x03c21ae0;
const PRO_UPDATE_BINK_MAP_ENT: [u8; 10] = [
    0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x20, 0x44, 0x89, 0xc7,
];

const RVA_UPDATE_BINK_MODEL: usize = 0x03c21a90;
const PRO_UPDATE_BINK_MODEL: [u8; 11] = [
    0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x30, 0x41, 0x83, 0xf8, 0xff,
];

const RVA_PIN_CLOSEST: usize = 0x019f44c0;
const PRO_PIN_CLOSEST: [u8; 9] = [0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x68];

const RVA_PIN_BY_GUID: usize = 0x03c2ad00;
const PRO_PIN_BY_GUID: [u8; 8] = [0x56, 0x48, 0x81, 0xec, 0x80, 0x00, 0x00, 0x00];

const RVA_SET_LIGHTS_GRP_STATE: usize = 0x01616c90;
const PRO_SET_LIGHTS_GRP_STATE: [u8; 10] = [
    0x56, 0x57, 0x53, 0x48, 0x81, 0xec, 0xd0, 0x00, 0x00, 0x00,
];

// Phase 1.5 NPC / Anim / Scenario / AnimScene RVAs
const RVA_CREATE_PED_UNIV: usize = 0x0115af50;
const PRO_CREATE_PED_UNIV: [u8; 12] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53,
];

const RVA_TASK_SCEN_AT_POS: usize = 0x044ddb80;
const PRO_TASK_SCEN_AT_POS: [u8; 12] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53,
];

const RVA_TASK_SCEN_IN_PLACE_H: usize = 0x05e528c0;
const PRO_TASK_SCEN_IN_PLACE_H: [u8; 10] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53,
];

const RVA_TASK_SCEN_IN_PLACE: usize = 0x044dd820;
const PRO_TASK_SCEN_IN_PLACE: [u8; 12] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53,
];

const RVA_TASK_USE_SCEN_PT: usize = 0x044dc850;
const PRO_TASK_USE_SCEN_PT: [u8; 12] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53,
];

const RVA_PLAY_SCRIPTED_ANIM: usize = 0x044f2930;
const PRO_PLAY_SCRIPTED_ANIM: [u8; 12] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53,
];

const RVA_CREATE_ANIM_SCENE: usize = 0x04c0d090;
const PRO_CREATE_ANIM_SCENE: [u8; 10] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53,
];

const RVA_TASK_ENTER_ANIM_SCENE: usize = 0x044e98b0;
const PRO_TASK_ENTER_ANIM_SCENE: [u8; 12] = [
    0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x81, 0xec, 0xc8, 0x00, 0x00, 0x00,
];

// v0.2.1 Low-level Bink open/attach pipeline (9 hooks)
const RVA_BINK_OPEN_OPTS_1: usize = 0x0442ea70;
const PRO_BINK_OPEN_OPTS_1: [u8; 16] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x81, 0xec, 0x48, 0x04, 0x00, 0x00,
];

const RVA_BINK_OPEN_OPTS_2: usize = 0x0442efe0;
const PRO_BINK_OPEN_OPTS_2: [u8; 16] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x28,
];

const RVA_BINK_OPEN_LOW1: usize = 0x03a15f00;
const PRO_BINK_OPEN_LOW1: [u8; 17] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xec, 0xa0, 0x00, 0x00,
    0x00,
];

const RVA_BINK_OPEN_LOW2: usize = 0x03a16090;
const PRO_BINK_OPEN_LOW2: [u8; 14] = [
    0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x30, 0x80, 0x79, 0x2a, 0x00, 0x48, 0x89, 0xce,
];

const RVA_ATTACH_BINK_ENT_RT: usize = 0x015a0850;
const PRO_ATTACH_BINK_ENT_RT: [u8; 10] = [
    0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x30, 0x48, 0x89, 0xd7,
];

const RVA_ATTACH_BINK_ENT: usize = 0x01818b00;
const PRO_ATTACH_BINK_ENT: [u8; 15] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x28, 0x89, 0xce,
];

const RVA_UPDATE_BINK_ON_ENT: usize = 0x013eb740;
const PRO_UPDATE_BINK_ON_ENT: [u8; 10] = [
    0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x30, 0x48, 0x85, 0xc9,
];

const RVA_QUEUE_BINK_MEDIA: usize = 0x03c2a560;
const PRO_QUEUE_BINK_MEDIA: [u8; 14] = [
    0x56, 0x48, 0x83, 0xec, 0x70, 0xc5, 0xfa, 0x10, 0x84, 0x24, 0xa0, 0x00, 0x00, 0x00,
];

const RVA_PREPARE_MOVIE_GRP: usize = 0x01b390b0;
const PRO_PREPARE_MOVIE_GRP: [u8; 14] = [
    0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x28, 0x89, 0xd3, 0x8b, 0x51, 0x34,
];

// v0.2.1 Ceiling boxes / Interior entity sets / Visual states / Prop visibility (3 hooks)
const RVA_ACTIVATE_INT_ENT_SET: usize = 0x03eb97b0;
const PRO_ACTIVATE_INT_ENT_SET: [u8; 14] = [
    0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x28, 0x44, 0x89, 0xcb, 0x44, 0x89, 0xc6,
];

const RVA_UPDATE_VISUAL_STATE: usize = 0x016553b0;
const PRO_UPDATE_VISUAL_STATE: [u8; 19] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xec, 0xe8,
    0x00, 0x00, 0x00,
];

const RVA_OVERRIDE_PROP_VIS_GRP: usize = 0x057d93e0;
const PRO_OVERRIDE_PROP_VIS_GRP: [u8; 8] = [0x53, 0x48, 0x83, 0xec, 0x20, 0x83, 0xf9, 0xff];

// v0.3.0 Diagnostic hook #31: OBJECT::_FORCE_PROP_STATE core + pinned handle resolver
const RVA_FORCE_PROP_STATE: usize = 0x00ac0a80;
const PRO_FORCE_PROP_STATE: [u8; 12] = [
    0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x81, 0xec, 0xd8, 0x01, 0x00, 0x00,
];
const RVA_RESOLVE_PINNED_HANDLE: usize = 0x03c21b20;
const RVA_GET_ENTITY_LIGHTS_DATA: usize = 0x05162130;
const RVA_GET_BINK_TEX_ID: usize = 0x00dc57f0;
const RVA_GET_LIGHT_CHILD_ENTITY: usize = 0x0553a880;
const RVA_REGISTER_RT_MODEL: usize = 0x02617f00;
const RVA_UPDATE_BINK_ON_ENT_SUB: usize = 0x01a01820;
const RVA_PROPAGATE_LIGHT_RT: usize = 0x012ce920;
const RVA_ALLOC_RT_SLOT: usize = 0x01986c90;
const RVA_SET_ENT_RT_SLOT_IDX: usize = 0x01e12d50;
const RVA_SET_SLOT_BINK_TEX_ID: usize = 0x02617ab0;
const RVA_GET_ENT_RT_STATE: usize = 0x054868d0;
const RVA_UNPAUSE_BINK_BY_HASH: usize = 0x03a1b690;
const RVA_GET_BINK_MOVIE_BY_HASH: usize = 0x00051b60;
const RVA_PLAY_BINK_BY_HASH: usize = 0x01743c70;
const RVA_IS_BINK_PAUSED_BY_HASH: usize = 0x03a1b6f0;
const RVA_MARK_BINK_VISIBLE: usize = 0x054616c0;
const RVA_GET_MODEL_EXT: usize = 0x04e8f430;
const RVA_RT_EXT_TYPE_ID: usize = 0x0999e8fc;
const RVA_SHADER_BIND: usize = 0x009536b0;
/// `vf2` of the mesh-light draw handler (rcx = handler, rdx = child): builds the GPU instances.
const RVA_BUILD_LIGHT_INSTANCES: usize = 0x05171220;
const PRO_BUILD_LIGHT_INSTANCES: [u8; 16] = [
    0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x28,
];
const PRO_SHADER_BIND: [u8; 10] = [0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x50];
const MODEL64_LIGHT_SPO: u64 = 0xFE298E86D51474D6;
const MODEL64_SCREEN_01: u64 = 0x2EFD9635E671F0E3;
const RVA_SET_LIGHTS_DATA_ENABLED: usize = 0x054f4350;
/// `(entity, hide, propagate)`: `hide = 1` clears visibility module 8 (entity `+0x34` bit 0) on the
/// entity and its children; `hide = 0` restores it.
const RVA_SET_ENTITY_HIDDEN: usize = 0x01400930;
/// `(entity, loadout_hash, immediate)`: `immediate = 0` queues a `lightingLoadout` switch; the engine
/// rebuilds the emitters at its own safe point in the frame. This is what the light props react to,
/// not `ForcePropState`.
const RVA_SET_LIGHTING_LOADOUT: usize = 0x0006cfb0;
/// Model extension type id of the loadout table (`+0x0C` count, `+0x10` 24-byte entries, hash first).
const RVA_LOADOUT_EXT_TYPE_ID: usize = 0x09ab147c;
/// Currently selected loadout hash inside `CLightEntityData`.
const LIGHTS_LOADOUT: usize = 0x4c;
const RVA_HAS_ENTITY_RT: usize = 0x001de5e0;
const RVA_IS_RT_NOT_READY: usize = 0x00953f80;
const RVA_GET_LIGHT_PARENT: usize = 0x00953850;
const RVA_GET_RT_TEXTURE: usize = 0x00953ca0;
const RVA_GET_BINK_TEX0: usize = 0x025d76d0;
const RVA_GET_BINK_TEX1: usize = 0x0260c980;

const RVA_RT_SLOTS_BASE: usize = 0x07662770;
const RVA_BINK_TBL0_CNT: usize = 0x0765f9dc;
const RVA_BINK_TBL0_DATA: usize = 0x0765f9e0;
const RVA_BINK_TBL1_CNT: usize = 0x07660be4;
const RVA_BINK_TBL1_DATA: usize = 0x07660be8;

static IN_REPLAY_PIN_RT: AtomicBool = AtomicBool::new(false);
static DIAG_XRAY_DONE: AtomicBool = AtomicBool::new(false);
static DIAG_FIRST_PIN: AtomicU64 = AtomicU64::new(0);
static DIAG_SCREEN01_PIN: AtomicU64 = AtomicU64::new(0);
static DIAG_SCREEN01_CHILD: AtomicU64 = AtomicU64::new(0);
static DIAG_SCREEN01_TICKS: AtomicU64 = AtomicU64::new(0);

/// Lock-free per-screen `ShaderBind` counters (render thread increments, script thread reports).
const MAX_BIND_TRACK: usize = 32;
static BIND_CHILD: [AtomicU64; MAX_BIND_TRACK] = [const { AtomicU64::new(0) }; MAX_BIND_TRACK];
static BIND_HITS: [AtomicU64; MAX_BIND_TRACK] = [const { AtomicU64::new(0) }; MAX_BIND_TRACK];
static BIND_PASSES: [AtomicU64; MAX_BIND_TRACK] = [const { AtomicU64::new(0) }; MAX_BIND_TRACK];

/// Video meshes whose emitters must be fixed right before the engine builds their instances.
/// The engine resets the emitter colour to the authored black between the script tick and the
/// draw, so a script-side write never reaches the GPU.
struct VideoMesh {
    child: AtomicU64,
    guid: AtomicU64,
    /// Last script-side refresh, ms since plugin start; 0 = inactive.
    seen_ms: AtomicU64,
    fixes: AtomicU64,
    /// 0 = plain video mesh; `0xFFBBGGRR` = colour forced on this mesh; `LED_PALETTE | phase` =
    /// colour taken from the animated palette at draw time.
    led: AtomicU32,
}
/// Screens and stairs (14), pillar and ceiling panels, plus the LED strips of the DJ booth and the six speaker columns.
const MAX_MESH_TRACK: usize = 256;
const VIDEO_MESH_TTL_MS: u64 = 3000;
static VIDEO_MESH: [VideoMesh; MAX_MESH_TRACK] = [const {
    VideoMesh {
        child: AtomicU64::new(0),
        guid: AtomicU64::new(0),
        seen_ms: AtomicU64::new(0),
        fixes: AtomicU64::new(0),
        led: AtomicU32::new(0),
    }
}; MAX_MESH_TRACK];
/// LED commands arrive as `_UPDATE_BINK_MOVIE_ON_MAP_ENTITY(pin, command, -1)`: high byte = command,
/// low 24 bits = raw colour (as stored by the engine) or a brightness in percent.
const LED_CMD_RESTORE: u32 = 0xe0;
/// Strips the game authored black (only the mission lights them).
const LED_CMD_STRIPS: u32 = 0xe1;
/// Strips with an authored colour (the speaker cabinets, blue).
const LED_CMD_PANELS: u32 = 0xe2;
const LED_CMD_STRIP_GAIN: u32 = 0xe3;
const LED_CMD_PANEL_GAIN: u32 = 0xe4;
/// Animated palette on video surfaces: bits 0-7 = phase, bits 8-15 = phase step per mesh.
const LED_CMD_PARTY: u32 = 0xe5;
/// Time per palette colour, ms.
const LED_CMD_PARTY_MS: u32 = 0xe6;
/// Bits 0-7 = number of palette colours (1..=8), bits 8-23 = brightness in percent.
const LED_CMD_PARTY_SETUP: u32 = 0xe7;
/// `0xE8 + i` = palette colour `i`.
const LED_CMD_PALETTE: u32 = 0xe8;
/// Bits 0-13 = brightness of the big screens while tinted, percent; bits 14-23 = `LAMP_LEVEL` / 10.
const LED_CMD_SCREEN_GAIN: u32 = 0xef;
const LED_CMD_LAST: u32 = 0xef;
const LED_PALETTE: u32 = 0x0100_0000;

/// `_UPDATE_BINK_MOVIE_ON_MAP_ENTITY(MAP_PIN, 0xDE << 24 | blip, -1)`: the script's map blip that stands
/// for the VYB nightclub (0 = none). `MAP_PIN` resolves to nothing, so the game's own code is a no-op.
const MAP_CMD_BLIP: u32 = 0xde;
const MAP_PIN: i32 = 0x56_5942;
/// VYB in the game's own list of places. Its icon is switched off there, and the game deletes any blip
/// written into the list, so only the lookup "which place is this blip" is answered for our blip.
const VYB_PLACE: u32 = 0x9864_A5FC;
/// `(u32* out, u32 blip, u32* icon_index, bool)`: `*out` = place of the blip, 0 when it has none.
const RVA_BLIP_PLACE: usize = 0x02f6_a7c0;
const PRO_BLIP_PLACE: [u8; 16] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x48,
];
/// The game's hash table of places: group count (u32, power of two), then the groups (pointer).
/// Group = 16 control bytes + 16 slots of { u32 hash, 4 bytes, place }.
const RVA_PLACES: usize = 0x09e2_5070;
const PLACE_GROUP: usize = 0xd10;
const PLACE_SLOT: usize = 0xd0;

/// Same search as the game's own (RVA 0x2F04FE0), but read only. Do NOT call that function from the
/// blip hook: with that call the club's pillars never got pinned on a fresh start (0 of 4, without it 4 of 4).
fn find_place(host: &Host, hash: u32) -> Option<usize> {
    let groups = host.read_u32(host.base + RVA_PLACES)?;
    let table = host.read_u64(host.base + RVA_PLACES + 8)? as usize;
    if !groups.is_power_of_two() || table == 0 {
        return None;
    }
    let mut group = (hash >> 7) & (groups - 1);
    for _ in 0..groups.min(64) {
        let at = table + group as usize * PLACE_GROUP;
        let mut control = [0u8; 16];
        if !host.read(at, &mut control) {
            return None;
        }
        for (i, c) in control.iter().enumerate() {
            let slot = at + 16 + i * PLACE_SLOT;
            if u32::from(*c) == hash & 0x7f && host.read_u32(slot) == Some(hash) {
                return Some(slot + 8);
            }
        }
        if control.contains(&0x80) {
            return None;
        }
        group = (group + 1) & (groups - 1);
    }
    None
}
static MAP_BLIP: AtomicU32 = AtomicU32::new(0);
thread_local! {
    static BLIP_PLACE_OUT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

unsafe extern "win64" fn before_blip_place(regs_ptr: *mut RegsEx) {
    if regs_ptr.is_null() {
        return;
    }
    let (out, blip) = unsafe { ((*regs_ptr).rcx as usize, (*regs_ptr).rdx as u32) };
    let ours = blip != 0 && blip == MAP_BLIP.load(Ordering::Relaxed);
    BLIP_PLACE_OUT.with(|c| c.set(if ours { out } else { 0 }));
}

unsafe extern "win64" fn after_blip_place(_regs_ptr: *mut RegsEx) {
    let out = BLIP_PLACE_OUT.with(|c| c.replace(0)) as *mut u32;
    if out.is_null() {
        return;
    }
    run_guarded(|st| {
        // Callers use the place without a null check, so answer only while VYB is loaded with its icon records.
        let Some(place) = find_place(&st.host, VYB_PLACE) else { return };
        if st.host.read_u32(place + 0x4c).unwrap_or(0) == 0 || st.host.read_u64(place + 0x50).unwrap_or(0) == 0 {
            return;
        }
        // SAFETY: the game has just written its answer through this pointer.
        unsafe {
            if out.read() == 0 {
                out.write(VYB_PLACE);
            }
        }
    });
}
static PALETTE: [AtomicU32; 8] = [const { AtomicU32::new(0xffff_ffff) }; 8];
static PALETTE_LEN: AtomicU32 = AtomicU32::new(1);
static PALETTE_MS: AtomicU32 = AtomicU32::new(4000);
static PARTY_GAIN: AtomicU32 = AtomicU32::new(100);
/// Extra factor for the big screens from the tuning file (f32 bits, 1.0).
static SCREEN_TUNE: AtomicU32 = AtomicU32::new(0x3f80_0000);
/// Brightness (percent) of the three big light-casting screens while tinted.
static PARTY_SCREEN_GAIN: AtomicU32 = AtomicU32::new(100);
/// Set in the palette value of screens and stairs: `patch_attributes` owns their attribute colour.
const LED_PALETTE_SPO: u32 = 0x100;
/// Light attributes scaled for the palette. The engine keeps resetting emitters from them between
/// our hook and the draw, so a tint on the emitter alone flickers back to full white.
struct PartyAttr {
    attr: AtomicU64,
    color: AtomicU32,
    intensity: AtomicU32,
    last_color: AtomicU32,
    last_intensity: AtomicU32,
    seen: AtomicU64,
}
static PARTY_ATTRS: [PartyAttr; 384] = [const {
    PartyAttr {
        attr: AtomicU64::new(0),
        color: AtomicU32::new(0),
        intensity: AtomicU32::new(0),
        last_color: AtomicU32::new(0),
        last_intensity: AtomicU32::new(0),
        seen: AtomicU64::new(0),
    }
}; 384];
static PARTY_ATTRS_LOCK: Mutex<()> = Mutex::new(());
/// Last time the pillars / ceiling were asked to show the palette (0 = not now).
static PARTY_SEEN_MS: AtomicU64 = AtomicU64::new(0);
/// Phase | step << 8 of the last pillar / ceiling command. One value for all of them: they share attributes.
static PARTY_PHASE: AtomicU32 = AtomicU32::new(0);
/// Scene mode (0xE6 bit 23): a phase is a palette index and the script changes the colours itself.
static PARTY_SCENES: AtomicBool = AtomicBool::new(false);
/// Stage lamps and light bars the mission recolours: model, palette index. Scene mode only.
const PARTY_EXTRA: [(u64, u32); 2] = [(0x75ED3004287CDF7F, 3), (0x123D0CF0E7A3B2AD, 4)];
/// Moving lamp of the club. The mission lights some at 300 / 2000; in free roam their light
/// attribute stays at 0. The model is used all over the map, hence `LAMP_HALL`.
const MOVING_LAMP: u64 = 0x1B23_2424_5F64_9748;
/// Intensity for the dark moving lamps, 0 = leave them alone (0xEF bits 14-23, times 10).
static LAMP_LEVEL: AtomicU32 = AtomicU32::new(0);
/// Where lamps may be lit: x0 x1 y0 y1 z0 z1 (f32 bits). Default: the main hall.
const LAMP_HALL: [f32; 6] = [1988.0, 2036.0, 1150.0, 1190.0, 0.0, 25.0];
/// Also switch the emitter itself on (tuning file).
static LAMP_HITS: AtomicU64 = AtomicU64::new(0);
static PARTY_EXTRA_HITS: AtomicU64 = AtomicU64::new(0);
static PARTY_BY_MODEL: AtomicU64 = AtomicU64::new(0);
/// Video meshes of a pillar (20) and of the ceiling (7). Some pillars never finish pinning, so
/// their meshes are recognised by model when drawn.
const PARTY_MODELS: [u64; 42] = [
    0x07EE745C975281FB,
    0xBCA8F23D1E7DF277,
    0x47CE05485CF77F49,
    0x9052F039DEDD2272,
    0x4E491E0C56584166,
    0xDDECDDC83230683B,
    0x12C904E3905C9582,
    0x3564D8C3E73FC003,
    0x80C1579FEB1D0019,
    0xD5C6915086D6434A,
    0xDE86DD6D39B42506,
    0x90C547D00DDD397E,
    0xAB87CA66F1957526,
    0x0F34A69A28BB6D8A,
    0xD15518CC32EBC985,
    0x6974F56CFB216C85,
    0xE86D408B36FB787D,
    0xCD0ECF0CF6F0BBF1,
    0xC658901EAD8B00C2,
    0x8B201A4E156E0DD2,
    0xF33EB73BA7BDBC10,
    0xFDBA0DE45048EAED,
    0x89620A5482B21752,
    0xBEA75DE944CEC328,
    0xE33F03013BA72B68,
    0x9AD50AC21BD0158E,
    0xE1494D33BA83E4A9,
    // second B&W pattern of the pillars, as recorded in the mission
    0x021FAA64B3A51A4E,
    0x412F343E2BFD545F,
    0x4A27860EF60050C2,
    0x63B7C01FBAD07570,
    0x7082308B225BA77F,
    0xBD4534E8DF7FC25F,
    0xBDAD4978E3B2D601,
    0xD068E781FA9D755B,
    0xD09596AE866BD18E,
    0xD8C3EA2570D5653E,
    0x7556A26F1C5B616D,
    0x030FEDBD40AE145A,
    0x43312DCC44EF0413,
    0xBED8EE3A5FEBE899,
    0xD964361B5DC0ABD7,
];
/// Palette phase of each screen / staircase, by owner guid.
static SPO_TINT: Mutex<Option<HashMap<u32, u32>>> = Mutex::new(None);

/// `(entity bucket, owner, &model64, a4, a5)`: creates one mesh-light child from its model id.
const RVA_CREATE_MESH_CHILD: usize = 0x00c32580;
const PRO_CREATE_MESH_CHILD: [u8; 15] = [
    0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x28, 0x41, 0x89, 0xcf,
];
/// The club staircases are authored with the VU-meter mesh, which plays the video on one half only
/// (its other half has a static material). Same place and size, whole-staircase video mesh instead:
/// `le_z_sb01_stairs_0N_<side>_vu_high` -> `le_z_sb01_stairs_0N_<side>`.
static STAIRS_FULL: [(u64, u64); 8] = [
    (0xD87B1FF3CE31AB8B, 0xFCDB640CED446B73), // 01 left
    (0xCBF3264865764361, 0xF13DC0D00268F43F), // 01 right
    (0xC76F1ACBE6636DFA, 0x973DFB8FCA88F06F), // 02 left
    (0xF80655D7E1E525AE, 0x711999B97562440E), // 02 right
    (0x12369EA52C7AE8CC, 0x6906EF77EDD28409), // 03 left
    (0xA53E40489E17FBD4, 0xDB896E5EEA23386E), // 03 right
    (0xA515688C330CEB25, 0xDD11E158CEE8FE8C), // 04 left
    (0x3606F1339232D093, 0xB02FE5A1A4CEE528), // 04 right
];
static LED_STRIP_GAIN: AtomicU32 = AtomicU32::new(100);
static LED_PANEL_GAIN: AtomicU32 = AtomicU32::new(100);
/// Brightness multiplier (f32 bits).
static VIDEO_GAIN: AtomicU32 = AtomicU32::new(0x3f80_0000);

// Mesh light emitter record (0x50 bytes), as read by the instance builder at RVA 0x002A4600.
const EMITTER_STRIDE: usize = 0x50;
const EM_INTENSITY: usize = 0x0c;
/// Authored intensity in the light attribute (`child+0xE8[i]`).
const ATTR_INTENSITY: usize = 0x2c;
/// Authored RGBA8 colour. The three big screens are light-casting emitters: their light record is
/// built from this value (authored black), not from the emitter.
const ATTR_COLOR: usize = 0x3c;
const ATTR_FLAGS: usize = 0xf0;
/// Set on the stairs: plain emissive surface, no light record.
const ATTRF_EMISSIVE_ONLY: u32 = 0x200;

/// Original and last written `(colour, flags)` of a patched light attribute.
#[derive(Clone, Copy)]
struct AttrPatch {
    orig: (u32, u32),
    last: (u32, u32),
}
static ATTR_PATCH: Mutex<Option<HashMap<u64, AttrPatch>>> = Mutex::new(None);
/// 0 = leave attributes alone, 1 = white colour (default), 2 = also force the emissive-only path.
static ATTR_MODE: AtomicU32 = AtomicU32::new(1);
const EM_COLOR: usize = 0x1c;
const EM_POS: usize = 0x30;
const EM_FLAGS: usize = 0x44;
/// `(flags & 0x18) == 0x08` makes the engine skip the emitter entirely.
const EMF_HIDE_MASK: u8 = 0x18;
const EMF_HIDDEN: u8 = 0x08;
const EMF_ENABLED: u8 = 0x02;

#[derive(Clone, Copy)]
struct EmitterOrig {
    hidden: bool,
    color: u32,
    intensity: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EmitterMode {
    /// Make video emitters drawable (remembers the original values).
    Show,
    /// Put the original values back.
    Restore,
    /// Log only.
    Dump,
}

struct ReplayPinRtGuard;
impl Drop for ReplayPinRtGuard {
    fn drop(&mut self) {
        IN_REPLAY_PIN_RT.store(false, Ordering::Release);
    }
}

// v0.2.1 Mission NPC / Population / Scenario Groups (3 hooks)
const RVA_CREATE_PED_WITH_FLAGS: usize = 0x0115ab20;
const PRO_CREATE_PED_WITH_FLAGS: [u8; 18] = [
    0x56, 0x57, 0x53, 0x48, 0x81, 0xec, 0x80, 0x00, 0x00, 0x00, 0x48, 0x8b, 0x9c, 0x24, 0xe0, 0x00,
    0x00, 0x00,
];

const RVA_SET_SCEN_GRP_EN_HASH: usize = 0x05abe8f0;
const PRO_SET_SCEN_GRP_EN_HASH: [u8; 7] = [0x53, 0x48, 0x83, 0xec, 0x20, 0x89, 0xd3];

const RVA_SET_AMB_SPAWN_GRP_ACT: usize = 0x011207d0;
const PRO_SET_AMB_SPAWN_GRP_ACT: [u8; 8] = [0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x85, 0xc9];

static HOOK_GATE: AtomicU64 = AtomicU64::new(1);
static SHUTDOWN_FLAG: AtomicBool = AtomicBool::new(false);
static DROPPED_EVENTS: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy)]
struct PendingBink {
    movie_hash: u32,
    bypass: u8,
    arg2: u8,
    arg3: i32,
    arg4: u8,
    arg5: f32,
}

#[derive(Clone, Copy)]
struct PendingPinClosest {
    model64: u64,
    x: f32,
    y: f32,
    z: f32,
    flags: i32,
}

#[derive(Clone, Copy)]
struct PendingPinGuid {
    guid16: [u8; 16],
    aux16: [u8; 16],
    flags: i32,
}

#[derive(Clone, Copy)]
struct PendingPed {
    in_vyb: bool,
    ped_type: u32,
    x: f32,
    y: f32,
    z: f32,
    heading: f32,
    with_flags: u8,
    u38: u64,
    u50: u64,
    u58: u32,
}

struct State {
    host: Host,
    win32_tid: Option<extern "C" fn() -> u32>,
    write: Option<unsafe extern "C" fn(usize, *const u8, usize) -> bool>,
    emitter_orig: Mutex<HashMap<(u32, u32, u32), EmitterOrig>>,
    call_win64: Option<unsafe extern "C" fn(usize, *const u64, usize, *mut u64, *mut u32) -> bool>,
    is_readable: Option<extern "C" fn(usize, usize) -> bool>,
    start: Instant,
    dedup: Mutex<HashSet<u64>>,
    queue: Mutex<VecDeque<String>>,
    vyb_peds: Mutex<HashSet<u64>>,
    bink_attached_pins: Mutex<HashMap<i32, i32>>,
    pin_rt_slots: Mutex<HashMap<i32, i32>>,
    pending_bink: Mutex<HashMap<u64, Vec<PendingBink>>>,
    pending_bink_low1: Mutex<HashMap<u64, Vec<(u32, u8, i32, u8)>>>,
    pending_bink_low2: Mutex<HashMap<u64, Vec<(u32, u8)>>>,
    pending_pin_closest: Mutex<HashMap<u64, Vec<PendingPinClosest>>>,
    pending_pin_guid: Mutex<HashMap<u64, Vec<PendingPinGuid>>>,
    pending_ped: Mutex<HashMap<u64, Vec<PendingPed>>>,
    pending_ped_wf: Mutex<HashMap<u64, Vec<PendingPed>>>,
}

static STATE: OnceLock<State> = OnceLock::new();

#[inline]
fn is_vyb_u32(h: u32) -> bool {
    matches!(
        h,
        // Movies
        0x436A8221 | 0x253F3A34 | 0x5F9405B0 | 0x1617665A
        // Lightgrid controllers & verified states
        | 0x50E58DA0 | 0x30E75084 | 0xF9F146BA | 0xA30718DD | 0x53584393 | 0x08CF3FCC
        | 0x29133009 | 0x89924217
        // Verified light_spo RT hash
        | 0x0C98E4B0
        // prop_am_club_ceiling_01a EO groups
        | 0xBB573268 | 0x3C4EB036 | 0x4701C2FF | 0x91782A20
        | 0xC4AD1E0E | 0xC95CFDF5 | 0xCFA737D7 | 0xE21D0971
        // prop_am_club_pillar_01a EO groups
        | 0xC140012B | 0x8BE17CA4 | 0x8BC04185 | 0x59B06786 | 0xFD016EB8
        // prop_am_stage_light_array_01a EO groups
        | 0x2976B356 | 0x9F05C742 | 0xBF25A76D | 0x2D26839A | 0x677F8850
    )
}

#[inline]
fn is_vyb_u64(h: u64) -> bool {
    matches!(
        h,
        0x2EFD9635E671F0E3 // le_z_sb01_screen_01
        | 0xA59D1E85BD054D8C // le_z_sb01_screen_curved_01
        | 0xF9A1222D8627555E // le_z_sb01_screen_curved_02
        | 0xDA731A602AAA6AE8 // le_z_sb01_screen_lobby_01
        | 0x5E7712BD7911D791 // le_z_sb01_screen_lobby_02
        | 0xE00D5C8E5F712A36 // le_z_sb01_screen_vip_01
        | 0x07662AEE43C2AC6D // prop_am_club_ceiling_01a
        | 0x15BEDFC0EF611420 // prop_am_club_pillar_01a
        | 0x4AC1A9DBC6A5AA14 // prop_am_stage_light_array_01a
        | 0xFE298E86D51474D6 // light_spo
        | 0xDE6FE2469541CEA1 // light_spo_int
        | 0x7216A4F9FA686F9B // sb01_clb1b_dancefloor_screen_01
        | 0x765BD2586592BCDA // sb01_clb1b_dancefloor_screen_02
        | 0x170D3A32F4C9D0E3 // sb01_clb1b_dancefloor_screen_03
        | 0x9B817A1CA32E266A // sb01_clb1b_hotellobby_led_screens_01
        | 0x596AD7741994847D // sb01_clb1b_hotellobby_led_screens_02
    )
}

#[inline]
fn is_vyb_str(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    lower.contains("sb01") || lower.contains("clb") || lower.contains("vyb") || lower.contains("dmz")
}

#[inline]
fn read_entity_model64(host: &Host, ent: usize) -> u64 {
    if ent == 0 {
        return 0;
    }
    let model_info = host.read_u64(ent.wrapping_add(0x20)).unwrap_or(0) as usize;
    if model_info != 0 {
        host.read_u64(model_info.wrapping_add(0x60)).unwrap_or(0)
    } else {
        0
    }
}

#[inline]
fn read_u8(host: &Host, addr: usize) -> Option<u8> {
    let mut b = [0u8; 1];
    host.read(addr, &mut b).then_some(b[0])
}

#[inline]
fn read_u16(host: &Host, addr: usize) -> Option<u16> {
    let mut b = [0u8; 2];
    host.read(addr, &mut b).then_some(u16::from_le_bytes(b))
}

#[inline]
fn str_hash64(s: &str) -> u64 {
    s.bytes().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ (b as u64)).wrapping_mul(0x100000001b3)
    })
}

#[inline]
fn current_tid(st: &State) -> u64 {
    if let Some(f) = st.win32_tid {
        let t = f();
        if t != 0 {
            return t as u64;
        }
    }
    let tid = thread::current().id();
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    tid.hash(&mut h);
    h.finish()
}

#[inline]
fn fnv1a_key(tag: u64, a: u64, b: u64, c: u64) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for v in [tag, a, b, c] {
        for byte in v.to_le_bytes() {
            h ^= byte as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
    }
    h
}

fn read_xyz(host: &Host, addr: usize) -> Option<(f32, f32, f32)> {
    let mut b = [0u8; 12];
    if !host.read(addr, &mut b) {
        return None;
    }
    Some((
        f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
        f32::from_le_bytes([b[4], b[5], b[6], b[7]]),
        f32::from_le_bytes([b[8], b[9], b[10], b[11]]),
    ))
}

fn read_cstr_lossy(host: &Host, addr: usize) -> String {
    if addr == 0 {
        return String::new();
    }
    let mut buf = [0u8; 160];
    if !host.read(addr, &mut buf) {
        // Retry smaller reads near page end
        let mut med = [0u8; 32];
        if !host.read(addr, &mut med) {
            let mut small = [0u8; 16];
            if !host.read(addr, &mut small) {
                return String::new();
            }
            let len = small.iter().position(|&c| c == 0).unwrap_or(small.len());
            return String::from_utf8_lossy(&small[..len]).into_owned();
        }
        let len = med.iter().position(|&c| c == 0).unwrap_or(med.len());
        return String::from_utf8_lossy(&med[..len]).into_owned();
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..len]).into_owned()
}

fn track_vyb_ped(st: &State, handle: u64) {
    if handle == 0 {
        return;
    }
    if let Ok(mut set) = st.vyb_peds.try_lock()
        && set.len() < MAX_VYB_PEDS
    {
        set.insert(handle);
    }
}

fn is_tracked_vyb_ped(st: &State, handle: u64) -> bool {
    if handle == 0 {
        return false;
    }
    st.vyb_peds
        .try_lock()
        .ok()
        .is_some_and(|set| set.contains(&handle))
}

fn push_line(st: &State, line: String, mirror_host: bool) {
    if capture_log().is_none() {
        // nobody reads the queue
    } else if let Ok(mut q) = st.queue.try_lock() {
        if q.len() < MAX_QUEUE_LEN {
            q.push_back(line.clone());
        } else {
            DROPPED_EVENTS.fetch_add(1, Ordering::Relaxed);
        }
    } else {
        DROPPED_EVENTS.fetch_add(1, Ordering::Relaxed);
    }
    if mirror_host {
        st.host.log(&line);
    }
}

fn emit_tagged(st: &State, key: u64, prefix: &str, mirror_host: bool, msg: String) {
    let inserted = match st.dedup.try_lock() {
        Ok(mut set) => {
            if set.contains(&key) {
                false
            } else if set.len() < MAX_UNIQUE_EVENTS {
                set.insert(key);
                true
            } else {
                DROPPED_EVENTS.fetch_add(1, Ordering::Relaxed);
                false
            }
        }
        Err(_) => {
            DROPPED_EVENTS.fetch_add(1, Ordering::Relaxed);
            return;
        }
    };
    if !inserted {
        return;
    }
    let elapsed = st.start.elapsed().as_secs_f64();
    let line = format!("[{elapsed:8.3}s] {prefix}{msg}");
    push_line(st, line, mirror_host);
}

#[inline]
fn emit_dedup(st: &State, key: u64, vyb: bool, msg: String) {
    emit_tagged(st, key, if vyb { "[VYB!] " } else { "" }, vyb, msg);
}

#[inline]
fn emit_npc(st: &State, key: u64, msg: String) {
    emit_tagged(st, key, "[VYB-NPC] ", false, msg);
}

fn hex16(b: &[u8; 16]) -> String {
    let mut s = String::with_capacity(32);
    for byte in b {
        use std::fmt::Write;
        let _ = write!(&mut s, "{byte:02x}");
    }
    s
}

#[inline]
fn run_guarded<F: FnOnce(&State)>(f: F) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let Some(st) = STATE.get() {
            f(st);
        }
    }));
}

/// Registers `child` for `ShaderBind` counting; returns its index.
fn bind_track_index(child: u64) -> Option<usize> {
    for (i, slot) in BIND_CHILD.iter().enumerate() {
        let cur = slot.load(Ordering::Relaxed);
        if cur == child
            || (cur == 0
                && slot
                    .compare_exchange(0, child, Ordering::AcqRel, Ordering::Acquire)
                    .is_ok())
        {
            return Some(i);
        }
    }
    None
}

fn now_ms(st: &State) -> u64 {
    st.start.elapsed().as_millis() as u64 + 1
}

/// Turns a `VideoMesh::led` value into the RGBA8 colour for time `now`. Lock-free.
fn led_color(led: u32, now: u64) -> u32 {
    if led & 0xff00_0000 != LED_PALETTE {
        return if led == 0 { 0xffff_ffff } else { led };
    }
    if PARTY_SCENES.load(Ordering::Relaxed) {
        return PALETTE[(led & 7) as usize].load(Ordering::Relaxed);
    }
    let n = PALETTE_LEN.load(Ordering::Relaxed).clamp(1, 8) as u64;
    let ms = PALETTE_MS.load(Ordering::Relaxed).max(200) as u64;
    let cycle = n * ms;
    let pos = (now + (led as u64 & 0xff) * cycle / 256) % cycle;
    let (i, frac) = ((pos / ms) as usize, (pos % ms) as f32 / ms as f32);
    let a = PALETTE[i & 7].load(Ordering::Relaxed);
    let b = PALETTE[((i as u64 + 1) % n) as usize & 7].load(Ordering::Relaxed);
    // Hold each colour, then blend during the last 30 % of its time.
    let t = ((frac - 0.7) / 0.3).clamp(0.0, 1.0);
    let mix = |shift: u32| {
        let (x, y) = ((a >> shift & 0xff) as f32, (b >> shift & 0xff) as f32);
        ((x + (y - x) * t) as u32 & 0xff) << shift
    };
    0xff00_0000 | mix(0) | mix(8) | mix(16)
}

/// Keeps `child` in the draw-time fix-up table, reusing its slot or an expired one.
/// Script thread only. Returns the number of draws fixed so far.
fn video_mesh_refresh(st: &State, child: u64, guid: u32, led: u32) -> u64 {
    let now = now_ms(st);
    let slot = VIDEO_MESH.iter().find(|v| v.child.load(Ordering::Relaxed) == child).or_else(|| {
        VIDEO_MESH
            .iter()
            .find(|v| now.saturating_sub(v.seen_ms.load(Ordering::Relaxed)) > VIDEO_MESH_TTL_MS
                || v.seen_ms.load(Ordering::Relaxed) == 0)
    });
    let Some(v) = slot else { return 0 };
    if v.child.load(Ordering::Relaxed) != child {
        v.seen_ms.store(0, Ordering::Release);
        v.fixes.store(0, Ordering::Relaxed);
        v.child.store(child, Ordering::Release);
    }
    v.led.store(led, Ordering::Release);
    v.guid.store(guid as u64, Ordering::Release);
    v.seen_ms.store(now, Ordering::Release);
    v.fixes.load(Ordering::Relaxed)
}

fn video_mesh_drop(child: u64) {
    for v in VIDEO_MESH.iter().filter(|v| v.child.load(Ordering::Relaxed) == child) {
        v.seen_ms.store(0, Ordering::Release);
    }
}

/// Applies (or with `restore` undoes) the colour/flags patch on every light attribute of `child`.
/// With `party` the big screens only glow: as light sources they burn to white in warm colours.
/// Script thread only. Returns `(attribute, colour, flags)` of the first one after patching.
fn patch_attributes(st: &State, child: usize, restore: bool, tint: u32, party: bool) -> (u64, u32, u32) {
    let mut first = (0, 0, 0);
    let Some(write) = st.write else { return first };
    let n = st.host.read_u32(child + 0xe4).unwrap_or(0).min(256) as usize;
    let list = st.host.read_u64(child + 0xe8).unwrap_or(0) as usize;
    if list == 0 {
        return first;
    }
    let Ok(mut guard) = ATTR_PATCH.lock() else { return first };
    let map = guard.get_or_insert_with(HashMap::new);
    let mode = if restore { 0 } else { ATTR_MODE.load(Ordering::Relaxed) };
    for i in 0..n {
        let attr = st.host.read_u64(list + i * 8).unwrap_or(0);
        let at = attr as usize;
        if at == 0 {
            continue;
        }
        let (Some(color), Some(flags)) =
            (st.host.read_u32(at + ATTR_COLOR), st.host.read_u32(at + ATTR_FLAGS))
        else {
            continue;
        };
        let cur = (color, flags);
        // A value we did not write means the attribute was (re)loaded: take it as the original.
        let orig = match map.get(&attr) {
            Some(p) if p.last == cur => p.orig,
            _ => cur,
        };
        let want = (
            if mode >= 1 && orig.0 & 0x00ff_ffff == 0 { tint } else { orig.0 },
            if mode == 2 || (party && !restore) { orig.1 | ATTRF_EMISSIVE_ONLY } else { orig.1 },
        );
        let (c, f) = (want.0.to_le_bytes(), want.1.to_le_bytes());
        let ok = want == cur
            || unsafe {
                write(at + ATTR_COLOR, c.as_ptr(), 4) && write(at + ATTR_FLAGS, f.as_ptr(), 4)
            };
        if restore {
            map.remove(&attr);
        } else if ok {
            map.insert(attr, AttrPatch { orig, last: want });
        }
        if first.0 == 0 {
            first = (
                attr,
                st.host.read_u32(at + ATTR_COLOR).unwrap_or(0),
                st.host.read_u32(at + ATTR_FLAGS).unwrap_or(0),
            );
        }
    }
    first
}

/// Scales light attribute `at` by `gain` and, if given, colours it. Returns the new intensity.
/// With `level` it instead gives an attribute that is dark (0) that intensity; lit ones are left alone.
/// Runs on render jobs: never blocks.
fn party_attr(st: &State, at: usize, tint: Option<u32>, gain: f32, level: Option<f32>) -> Option<f32> {
    let find = || PARTY_ATTRS.iter().find(|p| p.attr.load(Ordering::Acquire) == at as u64);
    let scaled = |p: &PartyAttr| {
        level.unwrap_or_else(|| f32::from_bits(p.intensity.load(Ordering::Relaxed)) * gain)
    };
    let Ok(_guard) = PARTY_ATTRS_LOCK.try_lock() else {
        // Another job is busy with the table; the attribute keeps last frame's values.
        return find().map(scaled);
    };
    let cur_color = st.host.read_u32(at + ATTR_COLOR)?;
    let cur_int = st.host.read_u32(at + ATTR_INTENSITY)?;
    let slot = match find() {
        Some(p) if p.last_intensity.load(Ordering::Relaxed) == cur_int => p,
        known => {
            // New, or a value we did not write (reloaded): take it as the original.
            let f = f32::from_bits(cur_int);
            let usable = if level.is_some() { f == 0.0 } else { f.is_finite() && f > 0.0 && f <= 100_000.0 };
            if !usable {
                return None;
            }
            // Free slots have `seen` 0; otherwise reuse the one not drawn for the longest time.
            let p = known
                .or_else(|| PARTY_ATTRS.iter().min_by_key(|p| p.seen.load(Ordering::Relaxed)))?;
            p.color.store(cur_color, Ordering::Relaxed);
            p.last_color.store(cur_color, Ordering::Relaxed);
            p.intensity.store(cur_int, Ordering::Relaxed);
            p.attr.store(at as u64, Ordering::Release);
            p
        }
    };
    slot.seen.store(now_ms(st).max(1), Ordering::Relaxed);
    let want = scaled(slot);
    slot.last_intensity.store(want.to_bits(), Ordering::Relaxed);
    // SAFETY: both fields were just read; the attribute belongs to a mesh that is being drawn.
    unsafe {
        ((at + ATTR_INTENSITY) as *mut u32).write_volatile(want.to_bits());
        if let Some(c) = tint {
            slot.last_color.store(c, Ordering::Relaxed);
            ((at + ATTR_COLOR) as *mut u32).write_volatile(c);
        }
    }
    Some(want)
}

/// Undoes `party_attr` everywhere. Entries whose memory no longer holds our value are just dropped.
fn party_attrs_restore(st: &State) {
    let (Some(write), Ok(_guard)) = (st.write, PARTY_ATTRS_LOCK.lock()) else { return };
    for p in &PARTY_ATTRS {
        let at = p.attr.swap(0, Ordering::AcqRel) as usize;
        p.seen.store(0, Ordering::Relaxed);
        if at == 0 || st.host.read_u32(at + ATTR_INTENSITY) != Some(p.last_intensity.load(Ordering::Relaxed)) {
            continue;
        }
        let i = p.intensity.load(Ordering::Relaxed).to_le_bytes();
        unsafe { write(at + ATTR_INTENSITY, i.as_ptr(), 4) };
        let (orig, last) = (p.color.load(Ordering::Relaxed), p.last_color.load(Ordering::Relaxed));
        if orig != last && st.host.read_u32(at + ATTR_COLOR) == Some(last) {
            unsafe { write(at + ATTR_COLOR, orig.to_le_bytes().as_ptr(), 4) };
        }
    }
}

/// Ends the palette on every mesh. Meshes that are still wanted come back with their next command.
fn party_stop(st: &State) {
    PARTY_SEEN_MS.store(0, Ordering::Release);
    for v in VIDEO_MESH.iter().filter(|v| v.led.load(Ordering::Relaxed) & 0xff00_0000 == LED_PALETTE) {
        v.seen_ms.store(0, Ordering::Release);
    }
    party_attrs_restore(st);
}

fn first_mesh_model(st: &State, meshes: usize, count: usize) -> u64 {
    match st.host.read_u64(meshes) {
        Some(child) if count > 0 && child != 0 => read_entity_model64(&st.host, child as usize),
        _ => 0,
    }
}

/// Palette position of pillar / ceiling mesh number `ix`.
fn party_led(ix: usize) -> u32 {
    let p = PARTY_PHASE.load(Ordering::Relaxed);
    LED_PALETTE | ((p & 0xff) + ix as u32 * (p >> 8 & 0xff)) & 0xff
}

/// Colours the light attributes of a lamp; its brightness and on/off state stay the game's.
fn party_extra(st: &State, child: usize, index: u32) {
    if read_u8(&st.host, child + 0x30) != Some(0x0a) {
        return;
    }
    let n_attr = st.host.read_u32(child + 0xe4).unwrap_or(0).min(16) as usize;
    let attrs = st.host.read_u64(child + 0xe8).unwrap_or(0) as usize;
    if attrs == 0 {
        return;
    }
    let color = led_color(LED_PALETTE | index, now_ms(st));
    for i in 0..n_attr {
        let attr = st.host.read_u64(attrs + i * 8).unwrap_or(0) as usize;
        if attr != 0 && party_attr(st, attr, Some(color), 1.0, None).is_some() {
            PARTY_EXTRA_HITS.fetch_add(1, Ordering::Relaxed);
        }
    }
}

fn read_pos(st: &State, em: usize) -> Option<[f32; 3]> {
    let f = |o: usize| st.host.read_u32(em + EM_POS + o).map(f32::from_bits).filter(|v| v.is_finite());
    Some([f(0)?, f(4)?, f(8)?])
}

/// Lights a moving lamp that the free-roam club leaves dark. Render jobs: no blocking locks.
fn lamp_light(st: &State, child: usize) {
    let level = LAMP_LEVEL.load(Ordering::Relaxed);
    if level == 0 || !PARTY_SCENES.load(Ordering::Relaxed) || read_u8(&st.host, child + 0x30) != Some(0x0a) {
        return;
    }
    let n = st.host.read_u32(child + 0xf4).unwrap_or(0) as usize;
    let arr = st.host.read_u64(child + 0xf8).unwrap_or(0) as usize;
    let n_attr = st.host.read_u32(child + 0xe4).unwrap_or(0) as usize;
    let attrs = st.host.read_u64(child + 0xe8).unwrap_or(0) as usize;
    // The club's moving lamps have exactly one light.
    if n != 1 || n_attr != 1 || arr == 0 || arr & 3 != 0 || attrs == 0 {
        return;
    }
    let Some(pos) = read_pos(st, arr) else { return };
    if (0..3).any(|i| pos[i] < LAMP_HALL[2 * i] || pos[i] > LAMP_HALL[2 * i + 1]) {
        return;
    }
    let attr = st.host.read_u64(attrs).unwrap_or(0) as usize;
    let color = led_color(LED_PALETTE | 4, now_ms(st));
    if attr == 0 || party_attr(st, attr, Some(color), 1.0, Some(level as f32)).is_none() {
        return;
    }
    LAMP_HITS.fetch_add(1, Ordering::Relaxed);
}

/// Tints a pillar / ceiling mesh that is not in the fix-up table. Render jobs: no locks.
fn party_by_model(st: &State, child: usize) {
    let seen = PARTY_SEEN_MS.load(Ordering::Acquire);
    if seen == 0 || now_ms(st).saturating_sub(seen) > VIDEO_MESH_TTL_MS {
        return;
    }
    let model = read_entity_model64(&st.host, child);
    if model == MOVING_LAMP {
        lamp_light(st, child);
        return;
    }
    if let Some((_, index)) = PARTY_EXTRA.iter().find(|(m, _)| *m == model) {
        if PARTY_SCENES.load(Ordering::Relaxed) {
            party_extra(st, child, *index);
        }
        return;
    }
    let Some(ix) = PARTY_MODELS.iter().position(|m| *m == model) else { return };
    if read_u8(&st.host, child + 0x30) != Some(0x0a) {
        return;
    }
    let n = st.host.read_u32(child + 0xf4).unwrap_or(0).min(256) as usize;
    let arr = st.host.read_u64(child + 0xf8).unwrap_or(0) as usize;
    let n_attr = st.host.read_u32(child + 0xe4).unwrap_or(0) as usize;
    let attrs = st.host.read_u64(child + 0xe8).unwrap_or(0) as usize;
    if arr == 0 || arr & 3 != 0 || attrs == 0 {
        return;
    }
    let color = led_color(party_led(ix), now_ms(st));
    let gain = f32::from_bits(VIDEO_GAIN.load(Ordering::Relaxed))
        * PARTY_GAIN.load(Ordering::Relaxed) as f32
        / 100.0;
    for ei in 0..n.min(n_attr) {
        let attr = st.host.read_u64(attrs + ei * 8).unwrap_or(0) as usize;
        let em = arr + ei * EMITTER_STRIDE;
        if attr == 0
            || st.host.read_u32(attr + ATTR_FLAGS).is_none_or(|f| f & ATTRF_EMISSIVE_ONLY == 0)
            || st.host.read_u32(em + EM_COLOR).is_none()
        {
            continue;
        }
        let Some(want) = party_attr(st, attr, Some(color), gain, None) else { continue };
        // SAFETY: just read above; the engine rewrites this heap array itself every frame.
        unsafe {
            ((em + EM_COLOR) as *mut u32).write_volatile(color);
            ((em + EM_INTENSITY) as *mut u32).write_volatile(want.to_bits());
        }
    }
    PARTY_BY_MODEL.fetch_add(1, Ordering::Relaxed);
}

/// Colours the LED meshes of `owner` (DJ booth, speaker column). Every refresh lasts
/// `VIDEO_MESH_TTL_MS`. The caller must hold `ReplayPinRtGuard`.
fn led_pass(st: &State, owner: u64, cmd: u32, raw: u32) {
    let (Some(call), Some(write)) = (st.call_win64, st.write) else {
        return;
    };
    let guid = st.host.read_u32((owner as usize).wrapping_add(0x9c)).unwrap_or(0);
    if guid == 0 {
        return;
    }
    let (mut lights, mut exc) = (0u64, 0u32);
    let args = [guid as u64];
    let ok = unsafe {
        call(st.host.base + RVA_GET_ENTITY_LIGHTS_DATA, args.as_ptr(), 1, &mut lights, &mut exc)
    };
    if !ok || exc != 0 || lights == 0 {
        return;
    }
    let lights = lights as usize;
    let mesh_cnt = st.host.read_u32(lights + 0x3c).unwrap_or(0).min(64) as usize;
    let meshes = st.host.read_u64(lights + 0x40).unwrap_or(0) as usize;
    if meshes == 0 {
        return;
    }
    if read_entity_model64(&st.host, owner as usize) == MODEL64_LIGHT_SPO {
        // Screens and stairs are already tracked by the video pass: only give them a tint.
        let led = if cmd == LED_CMD_PARTY { LED_PALETTE | LED_PALETTE_SPO | (raw & 0xff) } else { 0 };
        if let Ok(mut m) = SPO_TINT.lock() {
            let m = m.get_or_insert_with(HashMap::new);
            if led != 0 { m.insert(guid, led) } else { m.remove(&guid) };
        }
        if cmd == LED_CMD_RESTORE {
            // Not only on the pillars' command: their pins may never resolve.
            party_stop(st);
        }
        for mi in 0..mesh_cnt {
            let child = st.host.read_u64(meshes + mi * 8).unwrap_or(0);
            if let Some(v) = VIDEO_MESH.iter().find(|v| child != 0 && v.child.load(Ordering::Relaxed) == child)
                && v.seen_ms.load(Ordering::Relaxed) != 0
                && read_u8(&st.host, child as usize + 0x30) == Some(0x0a)
                && st.host.read_u32(child as usize + 0x9c).map(u64::from) == Some(v.guid.load(Ordering::Relaxed))
            {
                v.led.store(led, Ordering::Release);
                patch_attributes(st, child as usize, false, led_color(led, now_ms(st)), led != 0);
            }
        }
        return;
    }
    if cmd == LED_CMD_PARTY {
        PARTY_PHASE.store(raw & 0xffff, Ordering::Relaxed);
        PARTY_SEEN_MS.store(now_ms(st).max(1), Ordering::Release);
    } else if cmd == LED_CMD_RESTORE && PARTY_MODELS.contains(&first_mesh_model(st, meshes, mesh_cnt)) {
        party_stop(st);
    }
    let Ok(mut guard) = ATTR_PATCH.lock() else { return };
    let map = guard.get_or_insert_with(HashMap::new);
    for mi in 0..mesh_cnt {
        let child = st.host.read_u64(meshes + mi * 8).unwrap_or(0) as usize;
        if child == 0 || read_u8(&st.host, child + 0x30) != Some(0x0a) {
            continue;
        }
        let child_guid = st.host.read_u32(child + 0x9c).unwrap_or(0);
        let n_em = st.host.read_u32(child + 0xf4).unwrap_or(0).min(256) as usize;
        let arr = st.host.read_u64(child + 0xf8).unwrap_or(0) as usize;
        let n_attr = st.host.read_u32(child + 0xe4).unwrap_or(0).min(256) as usize;
        let attrs = st.host.read_u64(child + 0xe8).unwrap_or(0) as usize;
        if child_guid == 0 || n_em == 0 || arr == 0 || arr & 3 != 0 || n_attr == 0 || attrs == 0 {
            continue;
        }
        let color = if cmd == LED_CMD_PARTY {
            // The pillars share their light attributes, so the colour depends on the mesh only.
            let model = read_entity_model64(&st.host, child);
            match PARTY_MODELS.iter().position(|m| *m == model) {
                Some(ix) => party_led(ix),
                None => LED_PALETTE | ((raw & 0xff) + mi as u32 * (raw >> 8 & 0xff)) & 0xff,
            }
        } else {
            0xff00_0000 | raw
        };
        let mut mine = false;
        let mut first = (0u32, 0u32, 0f32);
        for ai in 0..n_attr {
            let attr = st.host.read_u64(attrs + ai * 8).unwrap_or(0);
            let at = attr as usize;
            if at == 0 {
                continue;
            }
            let (Some(cur_color), Some(flags)) =
                (st.host.read_u32(at + ATTR_COLOR), st.host.read_u32(at + ATTR_FLAGS))
            else {
                continue;
            };
            let cur = (cur_color, flags);
            let orig = match map.get(&attr) {
                Some(p) if p.last == cur => p.orig,
                _ => cur,
            };
            if first.1 == 0 {
                let inten = st.host.read_u32(at + ATTR_INTENSITY).unwrap_or(0);
                first = (orig.0, flags, f32::from_bits(inten));
            }
            let black = orig.0 & 0x00ff_ffff == 0;
            if cmd == LED_CMD_PARTY {
                // Video panels are emissive-only: the emitter colour is enough. Leave the beams alone.
                mine |= flags & ATTRF_EMISSIVE_ONLY != 0;
                continue;
            }
            let want = match cmd {
                LED_CMD_RESTORE => orig.0,
                LED_CMD_STRIPS if black => color,
                LED_CMD_PANELS if !black => color,
                _ => continue,
            };
            mine = true;
            let w = want.to_le_bytes();
            let ok = want == cur_color || unsafe { write(at + ATTR_COLOR, w.as_ptr(), 4) };
            if cmd == LED_CMD_RESTORE {
                map.remove(&attr);
            } else if ok {
                map.insert(attr, AttrPatch { orig, last: (want, flags) });
            }
        }
        if !mine {
            continue;
        }
        if cmd == LED_CMD_RESTORE {
            video_mesh_drop(child as u64);
            continue;
        }
        let fixes = video_mesh_refresh(st, child as u64, child_guid, color);
        let em = arr;
        let was = (
            read_u8(&st.host, em + EM_FLAGS).unwrap_or(0),
            st.host.read_u32(em + EM_COLOR).unwrap_or(0),
            f32::from_bits(st.host.read_u32(em + EM_INTENSITY).unwrap_or(0)),
        );
        for ei in 0..if cmd == LED_CMD_PARTY { 0 } else { n_em } {
            let at = arr + ei * EMITTER_STRIDE + EM_FLAGS;
            let Some(f) = read_u8(&st.host, at) else { break };
            let hidden = f & EMF_HIDE_MASK == EMF_HIDDEN;
            let new = (if hidden { f & !EMF_HIDDEN } else { f }) | EMF_ENABLED;
            if new != f {
                unsafe { write(at, &new, 1) };
            }
        }
        let stage = match fixes {
            0 => 0u64,
            1..=600 => 1,
            _ => 2,
        } + match PARTY_BY_MODEL.load(Ordering::Relaxed) {
            0 => 0,
            1..=5000 => 4,
            _ => 8,
        };
        let h = st.host.read_u64(child + 0x28).unwrap_or(0) as usize;
        emit_tagged(
            st,
            fnv1a_key(46, ((guid as u64) << 32) | mi as u64, ((cmd as u64) << 32) | color as u64, stage),
            "[VYB-LED] ",
            true,
            format!(
                "guid=0x{guid:08X} mesh={mi}/{mesh_cnt} m64=0x{:016X} em={n_em} attrs={n_attr} authored=0x{:08X} aflags=0x{:08X} ai={:.1} was(f=0x{:02X},rgb=0x{:08X},i={:.3}) want=0x{color:08X} fixes={fixes} by_model={} extra={} lamps={} frame={}",
                read_entity_model64(&st.host, child),
                first.0,
                first.1,
                first.2,
                was.0,
                was.1,
                was.2,
                PARTY_BY_MODEL.load(Ordering::Relaxed),
                PARTY_EXTRA_HITS.load(Ordering::Relaxed),
                LAMP_HITS.load(Ordering::Relaxed),
                if h != 0 { st.host.read_u32(h + 0x10).unwrap_or(0) } else { 0 },
            ),
        );
    }
}

/// Walks every mesh emitter owned by map entity `owner`. The caller must hold `ReplayPinRtGuard`.
fn mesh_emitter_pass(st: &State, owner: u64, label: &str, tag: u64, mode: EmitterMode) {
    let (Some(call), Some(write)) = (st.call_win64, st.write) else {
        return;
    };
    let base = st.host.base;
    let guid = st.host.read_u32((owner as usize).wrapping_add(0x9c)).unwrap_or(0);
    if owner == 0 || guid == 0 {
        return;
    }
    let call_ret = |rva: usize, args: &[u64]| -> u64 {
        let (mut ret, mut exc) = (0u64, 0u32);
        let ok = unsafe { call(base + rva, args.as_ptr(), args.len(), &mut ret, &mut exc) };
        if ok && exc == 0 { ret } else { 0 }
    };
    let lights = call_ret(RVA_GET_ENTITY_LIGHTS_DATA, &[guid as u64]) as usize;
    if lights == 0 {
        return;
    }
    let mesh_cnt = st.host.read_u32(lights.wrapping_add(0x3c)).unwrap_or(0).min(64);
    let meshes = st.host.read_u64(lights.wrapping_add(0x40)).unwrap_or(0) as usize;
    if meshes == 0 {
        return;
    }
    let spo_led = SPO_TINT
        .lock()
        .ok()
        .and_then(|m| m.as_ref().and_then(|m| m.get(&guid).copied()))
        .unwrap_or(0);
    for mi in 0..mesh_cnt {
        let child = st.host.read_u64(meshes + mi as usize * 8).unwrap_or(0) as usize;
        if child == 0 || read_u8(&st.host, child.wrapping_add(0x30)) != Some(0x0a) {
            continue;
        }
        let n_em = st.host.read_u32(child.wrapping_add(0xf4)).unwrap_or(0).min(256);
        let arr = st.host.read_u64(child.wrapping_add(0xf8)).unwrap_or(0) as usize;
        if n_em == 0 || arr == 0 {
            continue;
        }
        let child_guid = st.host.read_u32(child.wrapping_add(0x9c)).unwrap_or(0);
        let mut fixes = 0u64;
        let mut attr = (0u64, 0u32, 0u32);
        match mode {
            EmitterMode::Show if child_guid != 0 => {
                fixes = video_mesh_refresh(st, child as u64, child_guid, spo_led);
                attr = patch_attributes(st, child, false, led_color(spo_led, now_ms(st)), spo_led != 0);
            }
            EmitterMode::Restore => {
                video_mesh_drop(child as u64);
                patch_attributes(st, child, true, 0xffff_ffff, false);
            }
            _ => {}
        }
        let mut first: Option<(u8, u32, u32)> = None;
        let mut changed = 0u32;
        for ei in 0..n_em {
            let em = arr + ei as usize * EMITTER_STRIDE;
            let (Some(flags), Some(color), Some(intensity)) = (
                read_u8(&st.host, em + EM_FLAGS),
                st.host.read_u32(em + EM_COLOR),
                st.host.read_u32(em + EM_INTENSITY),
            ) else {
                break;
            };
            first.get_or_insert((flags, color, intensity));
            let hidden = (flags & EMF_HIDE_MASK) == EMF_HIDDEN;
            let okey = (guid, mi, ei);
            let (new_flags, new_color, new_intensity) = match mode {
                EmitterMode::Dump => continue,
                EmitterMode::Show => {
                    let inten = f32::from_bits(intensity);
                    (
                        (if hidden { flags & !EMF_HIDDEN } else { flags }) | EMF_ENABLED,
                        if color & 0x00ff_ffff == 0 { 0xffff_ffff } else { color },
                        if inten.is_finite() && inten > 0.0 { intensity } else { 1.0f32.to_bits() },
                    )
                }
                EmitterMode::Restore => {
                    let Some(o) = st.emitter_orig.lock().ok().and_then(|mut m| m.remove(&okey)) else {
                        continue;
                    };
                    (if o.hidden { flags | EMF_HIDDEN } else { flags }, o.color, o.intensity)
                }
            };
            if (new_flags, new_color, new_intensity) == (flags, color, intensity) {
                continue;
            }
            if mode == EmitterMode::Show
                && let Ok(mut m) = st.emitter_orig.lock()
            {
                m.entry(okey).or_insert(EmitterOrig { hidden, color, intensity });
            }
            let c = new_color.to_le_bytes();
            let i = new_intensity.to_le_bytes();
            let ok = unsafe {
                write(em + EM_COLOR, c.as_ptr(), 4)
                    && write(em + EM_INTENSITY, i.as_ptr(), 4)
                    && write(em + EM_FLAGS, &new_flags, 1)
            };
            changed += ok as u32;
        }

        // Diagnostics: first three meshes per owner, at a few points in time or whenever we patched.
        if mi >= 3 {
            continue;
        }
        let (mut hits, mut pass) = (0u64, 0u64);
        if mode == EmitterMode::Show
            && let Some(ix) = bind_track_index(child as u64)
        {
            hits = BIND_HITS[ix].load(Ordering::Relaxed);
            pass = BIND_PASSES[ix].fetch_add(1, Ordering::Relaxed) + 1;
        }
        let report = mode != EmitterMode::Show || (changed > 0 && pass <= 6) || matches!(pass, 1 | 4 | 10 | 30 | 90 | 240);
        if !report {
            continue;
        }
        let (f0, c0, i0) = first.unwrap_or_default();
        let model = read_entity_model64(&st.host, child);
        // Draw handler: +0x10 last drawn frame, +0x123 RT bits (1 = has RT ext, 2 = shader set up),
        // +0x164 instances built on the last draw.
        let h = st.host.read_u64(child.wrapping_add(0x28)).unwrap_or(0) as usize;
        let hs = if h != 0 {
            format!(
                "0x{h:X}(vt=0x{:X},frame={},h123=0x{:02X},inst={},h168=0x{:02X})",
                (st.host.read_u64(h).unwrap_or(0) as usize).wrapping_sub(base),
                st.host.read_u32(h + 0x10).unwrap_or(0),
                read_u8(&st.host, h + 0x123).unwrap_or(0),
                st.host.read_u32(h + 0x164).unwrap_or(0),
                read_u8(&st.host, h + 0x168).unwrap_or(0),
            )
        } else {
            "NULL".to_string()
        };
        let info = st.host.read_u64(child.wrapping_add(0x20)).unwrap_or(0) as usize;
        let tid = st.host.read_u32(base + RVA_RT_EXT_TYPE_ID).unwrap_or(0);
        let ext = if info != 0 {
            call_ret(RVA_GET_MODEL_EXT, &[(info + 0x10) as u64, tid as u64]) as usize
        } else {
            0
        };
        let rdy = if ext != 0 {
            format!("{}", read_u8(&st.host, ext + 0x1a).unwrap_or(0xff))
        } else {
            "noext".to_string()
        };
        let key = fnv1a_key(
            44 ^ (tag << 8),
            ((guid as u64) << 32) | ((mi as u64) << 16) | changed as u64,
            pass,
            (((f0 as u64) << 32) | c0 as u64) ^ model,
        );
        emit_tagged(
            st,
            key,
            "[VYB-EMIT] ",
            true,
            format!(
                "{label} guid=0x{guid:08X} mesh={mi}/{mesh_cnt} ch=0x{child:X} m64=0x{model:016X} em={n_em} was(f44=0x{f0:02X},rgb=0x{c0:08X},i={:.3}) patched={changed} pass={pass} binds={hits} fixes={fixes} attr=0x{:X}/0x{:08X}/0x{:08X} rdy={rdy} e34=0x{:08X} e94=0x{:08X} eB4=0x{:08X} e10c=0x{:08X} h={hs}",
                f32::from_bits(i0),
                attr.0,
                attr.1,
                attr.2,
                st.host.read_u32(child + 0x34).unwrap_or(0),
                st.host.read_u32(child + 0x94).unwrap_or(0),
                st.host.read_u32(child + 0xb4).unwrap_or(0),
                st.host.read_u32(child + 0x10c).unwrap_or(0),
            ),
        );
    }
}

/// Switches a light prop to loadout `hash` the way the engine does it: queue the loadout, then enable
/// the light data. The caller must hold `ReplayPinRtGuard`.
fn set_lighting_loadout(st: &State, ent: u64, guid: u32, lights: usize, hash: u32) {
    let Some(call) = st.call_win64 else {
        return;
    };
    let base = st.host.base;
    let call_ok = |rva: usize, args: &[u64]| -> Option<u64> {
        let (mut ret, mut exc) = (0u64, 0u32);
        let ok = unsafe { call(base + rva, args.as_ptr(), args.len(), &mut ret, &mut exc) };
        (ok && exc == 0).then_some(ret)
    };
    let info = st.host.read_u64((ent as usize).wrapping_add(0x20)).unwrap_or(0) as usize;
    let tid = st.host.read_u32(base + RVA_LOADOUT_EXT_TYPE_ID).unwrap_or(0);
    let ext = if info != 0 && tid != 0 {
        call_ok(RVA_GET_MODEL_EXT, &[(info + 0x10) as u64, tid as u64]).unwrap_or(0) as usize
    } else {
        0
    };
    let (mut count, mut models) = (0u32, None);
    if ext != 0 {
        count = st.host.read_u32(ext + 0x0c).unwrap_or(0).min(256);
        let arr = st.host.read_u64(ext + 0x10).unwrap_or(0) as usize;
        if arr != 0 {
            models = (0..count as usize)
                .map(|i| arr + i * 24)
                .find(|&e| st.host.read_u32(e) == Some(hash))
                .and_then(|e| st.host.read_u32(e + 0x0c));
        }
    }
    let current = st.host.read_u32(lights + LIGHTS_LOADOUT).unwrap_or(0);
    // An unknown hash would make the engine fall back to the prop's default lights, so skip it.
    let queued = models.is_some()
        && current != hash
        && call_ok(RVA_SET_LIGHTING_LOADOUT, &[ent, hash as u64, 0]).is_some();
    let enabled = models.is_some()
        && call_ok(RVA_SET_LIGHTS_DATA_ENABLED, &[lights as u64, 1]).is_some();
    let key = fnv1a_key(45, ((guid as u64) << 32) | hash as u64, current as u64, queued as u64);
    emit_tagged(
        st,
        key,
        "[VYB-LOADOUT] ",
        true,
        format!(
            "guid=0x{guid:08X} cur=0x{current:08X} want=0x{hash:08X} table={count} entry_lights={models:?} queued={queued} enabled={enabled} lights={} meshes={} f59=0x{:02X}",
            st.host.read_u32(lights + 0x2c).unwrap_or(0),
            st.host.read_u32(lights + 0x3c).unwrap_or(0),
            read_u8(&st.host, lights + 0x59).unwrap_or(0),
        ),
    );
}

// ---------------------------------------------------------------------------
// Screen / Bink / Lightshow hooks (7)
// ---------------------------------------------------------------------------

unsafe extern "win64" fn before_set_pin_rt_core(regs_ptr: *mut RegsEx) {
    if regs_ptr.is_null() {
        return;
    }
    let r = unsafe { *regs_ptr };
    run_guarded(|st| {
        let ent = r.rcx as usize;
        let recs_ptr = r.rdx as usize;
        let count = r.r8 as i32;
        let tag_flags = (r.r9 & 0xFFFF) as u16;
        let bool1 = st.host.read_u32((r.rsp as usize).wrapping_add(0x28)).unwrap_or(0) & 0xFF;

        let model64 = read_entity_model64(&st.host, ent);
        let vyb = is_vyb_u64(model64);
        let n = count.clamp(0, 8) as usize;

        if n == 0 {
            let key = fnv1a_key(1, model64, count as u64, tag_flags as u64);
            emit_dedup(
                st,
                key,
                vyb,
                format!("SetPinRT_core model64=0x{model64:016X} count={count} flags=0x{tag_flags:04X} b1={bool1}"),
            );
            return;
        }

        for i in 0..n {
            let rec_addr = recs_ptr.wrapping_add(i * 0x38);
            let mut rec = [0u8; 0x38];
            if !st.host.read(rec_addr, &mut rec) {
                break;
            }
            let rt_hash = u32::from_le_bytes([rec[0x08], rec[0x09], rec[0x0a], rec[0x0b]]);
            let f18 = u32::from_le_bytes([rec[0x18], rec[0x19], rec[0x1a], rec[0x1b]]);
            let f1c = u32::from_le_bytes([rec[0x1c], rec[0x1d], rec[0x1e], rec[0x1f]]);
            let h2 = u32::from_le_bytes([rec[0x20], rec[0x21], rec[0x22], rec[0x23]]);
            let h1 = u32::from_le_bytes([rec[0x24], rec[0x25], rec[0x26], rec[0x27]]);
            let rb1 = rec[0x28];
            let rb2 = rec[0x2b];
            let skip = rec[0x2d];
            let key = fnv1a_key(
                1,
                model64,
                ((rt_hash as u64) << 8) | (skip as u64),
                ((h1 as u64) << 32) | (h2 as u64),
            );
            let hit_vyb = vyb || is_vyb_u32(rt_hash) || is_vyb_u32(h1) || is_vyb_u32(h2);
            emit_dedup(
                st,
                key,
                hit_vyb,
                format!(
                    "SetPinRT_core[{i}/{count}] model64=0x{model64:016X} rt=0x{rt_hash:08X} f18=0x{f18:X} f1c=0x{f1c:X} h1=0x{h1:08X} h2=0x{h2:08X} rb1={rb1} rb2={rb2} skip={skip} flags=0x{tag_flags:04X} b1={bool1}"
                ),
            );
        }
    });
}

unsafe extern "win64" fn before_set_bink_hash(regs_ptr: *mut RegsEx) {
    if regs_ptr.is_null() {
        return;
    }
    let r = unsafe { *regs_ptr };
    run_guarded(|st| {
        let rsp = r.rsp as usize;
        let arg4 = (st.host.read_u32(rsp.wrapping_add(0x28)).unwrap_or(0) & 0xFF) as u8;
        let arg5 = st.host.read_f32(rsp.wrapping_add(0x30)).unwrap_or(0.0);
        let rec = PendingBink {
            movie_hash: r.rcx as u32,
            bypass: (r.rdx & 0xFF) as u8,
            arg2: (r.r8 & 0xFF) as u8,
            arg3: r.r9 as i32,
            arg4,
            arg5,
        };
        let tid = current_tid(st);
        if let Ok(mut map) = st.pending_bink.try_lock() {
            let stack = map.entry(tid).or_default();
            if stack.len() < 4 {
                stack.push(rec);
            }
        }
    });
}

unsafe extern "win64" fn after_set_bink_hash(regs_ptr: *mut RegsEx) {
    if regs_ptr.is_null() {
        return;
    }
    let r = unsafe { *regs_ptr };
    run_guarded(|st| {
        let tid = current_tid(st);
        let pending = st
            .pending_bink
            .try_lock()
            .ok()
            .and_then(|mut map| map.get_mut(&tid).and_then(|v| v.pop()));
        let Some(p) = pending else {
            return;
        };
        let handle = r.rax as i32;
        let key = fnv1a_key(
            2,
            p.movie_hash as u64,
            ((p.bypass as u64) << 16) | ((p.arg2 as u64) << 8) | (p.arg4 as u64),
            handle as u64,
        );
        emit_dedup(
            st,
            key,
            is_vyb_u32(p.movie_hash),
            format!(
                "SetBinkHash movie=0x{:08X} bypass={} arg2={} arg3={} arg4={} arg5={:.3} -> handle={handle}",
                p.movie_hash, p.bypass, p.arg2, p.arg3, p.arg4, p.arg5
            ),
        );
    });
}

unsafe extern "win64" fn before_update_bink_map_ent(regs_ptr: *mut RegsEx) {
    if regs_ptr.is_null() {
        return;
    }
    let r = unsafe { *regs_ptr };
    run_guarded(|st| {
        let map_ent = r.rcx as i32;
        let tex_rt = r.rdx as u32;
        let handle = r.r8 as i32;
        let led_cmd = tex_rt >> 24;
        if handle == -1 && map_ent == MAP_PIN && led_cmd == MAP_CMD_BLIP {
            let blip = tex_rt & 0x00ff_ffff;
            let was = MAP_BLIP.swap(blip, Ordering::Relaxed);
            if was != blip {
                st.host.log(&format!("[VYB-MAP] club icon blip {was} -> {blip}"));
            }
            return;
        }
        if handle == -1 && map_ent > 0 && (LED_CMD_RESTORE..=LED_CMD_LAST).contains(&led_cmd) {
            let value = tex_rt & 0x00ff_ffff;
            match led_cmd {
                LED_CMD_STRIP_GAIN => LED_STRIP_GAIN.store(value.min(10_000), Ordering::Relaxed),
                LED_CMD_PARTY_MS => {
                    PALETTE_MS.store((value & 0x3f_ffff).clamp(200, 600_000), Ordering::Relaxed);
                    let scenes = value & 0x80_0000 != 0;
                    if PARTY_SCENES.swap(scenes, Ordering::Relaxed) && !scenes {
                        party_attrs_restore(st); // the lamps are only coloured in scene mode
                    }
                }
                LED_CMD_PARTY_SETUP => {
                    PALETTE_LEN.store((value & 0xff).clamp(1, 8), Ordering::Relaxed);
                    PARTY_GAIN.store((value >> 8).min(10_000), Ordering::Relaxed);
                }
                LED_CMD_SCREEN_GAIN => {
                    PARTY_SCREEN_GAIN.store((value & 0x3fff).min(10_000), Ordering::Relaxed);
                    let lamps = (value >> 14) * 10;
                    if LAMP_LEVEL.swap(lamps, Ordering::Relaxed) != 0 && lamps == 0 {
                        party_attrs_restore(st);
                    }
                }
                LED_CMD_PALETTE..LED_CMD_SCREEN_GAIN => PALETTE[(led_cmd - LED_CMD_PALETTE) as usize]
                    .store(0xff00_0000 | value, Ordering::Relaxed),
                LED_CMD_PANEL_GAIN => LED_PANEL_GAIN.store(value.min(10_000), Ordering::Relaxed),
                _ => {
                    if let Some(call) = st.call_win64
                        && IN_REPLAY_PIN_RT
                            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                            .is_ok()
                    {
                        let _guard = ReplayPinRtGuard;
                        let args = [map_ent as u32 as u64];
                        let (mut ent, mut exc) = (0u64, 0u32);
                        let ok = unsafe {
                            call(st.host.base + RVA_RESOLVE_PINNED_HANDLE, args.as_ptr(), 1, &mut ent, &mut exc)
                        };
                        let found = ok && exc == 0 && ent != 0;
                        emit_dedup(
                            st,
                            fnv1a_key(47, map_ent as u64, led_cmd as u64, found as u64),
                            true,
                            format!("LED command 0x{led_cmd:02X} pin={map_ent} resolved={found}"),
                        );
                        if found {
                            led_pass(st, ent, led_cmd, value);
                        }
                    }
                }
            }
            return;
        }
        let key = fnv1a_key(3, map_ent as u64, tex_rt as u64, handle as u64);
        emit_dedup(
            st,
            key,
            is_vyb_u32(tex_rt),
            format!("UpdateBinkMapEnt ent={map_ent} tex_rt=0x{tex_rt:08X} handle={handle}"),
        );

        // Phase 2 Exact Engine `light_spo` Bink pipeline (v0.3.8):
        //   GetBinkTexId -> IsBinkPaused/Unpause/PlayBinkByHash + MarkBinkVisible ->
        //   AllocRtSlot(light_spo) -> SetEntityRtSlotIndex -> SetSlotBinkTexId ->
        //   SetLightsDataEnabled -> SetEntityHidden(0) if hidden -> GetLightChildEntity ->
        //   RegisterRtModel(child->model64) -> UpdateBinkOnEntSub(light_spo, 0, bink_tex_id, 0) ->
        //   PropagateLightRt(child_ent, 0) + GetEntityRtState verify/sync (+ one-shot post-frame
        //   [VYB-XRAY] targeting `le_z_sb01_screen_01` on tick 2).
        if tex_rt == 0x0C98E4B0
            && map_ent > 0
            && !IN_REPLAY_PIN_RT.load(Ordering::Acquire)
            && let (Some(call_win64), Some(is_readable)) = (st.call_win64, st.is_readable)
        {
            let last_h = st
                .bink_attached_pins
                .try_lock()
                .ok()
                .and_then(|m| m.get(&map_ent).copied());
            let need_bink = if handle >= 0 {
                last_h != Some(handle)
            } else {
                last_h.is_some()
            };
            if need_bink
                && IN_REPLAY_PIN_RT
                    .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                    .is_ok()
            {
                let _guard = ReplayPinRtGuard;
                let base = st.host.base;
                let mut ent_ptr: u64 = 0;
                let mut exc_res: u32 = 0;
                let resolve_args: [u64; 1] = [map_ent as u32 as u64];
                let resolve_ok = unsafe {
                    call_win64(
                        base + RVA_RESOLVE_PINNED_HANDLE,
                        resolve_args.as_ptr(),
                        resolve_args.len(),
                        &mut ent_ptr,
                        &mut exc_res,
                    )
                };
                if resolve_ok && exc_res == 0 && ent_ptr != 0 {
                    let actual_model64 = read_entity_model64(&st.host, ent_ptr as usize);
                    if actual_model64 == 0xFE298E86D51474D6
                        || actual_model64 == 0xDE6FE2469541CEA1
                    {
                        if handle < 0 {
                            mesh_emitter_pass(st, ent_ptr, "spo-off", 2, EmitterMode::Restore);
                            let cached_slot = st
                                .pin_rt_slots
                                .try_lock()
                                .ok()
                                .and_then(|m| m.get(&map_ent).copied());
                            let (mut ok_clr, mut exc_clr) = (false, 0u32);
                            if let Some(slot_idx) = cached_slot
                                && (0..40).contains(&slot_idx)
                            {
                                let clr_args: [u64; 2] = [slot_idx as u32 as u64, 0];
                                let mut clr_ret: u64 = 0;
                                ok_clr = unsafe {
                                    call_win64(
                                        base + RVA_SET_SLOT_BINK_TEX_ID,
                                        clr_args.as_ptr(),
                                        clr_args.len(),
                                        &mut clr_ret,
                                        &mut exc_clr,
                                    )
                                };
                            }
                            let u_args: [u64; 4] = [ent_ptr, 0, 0, 0];
                            let mut u_ret: u64 = 0;
                            let mut u_exc: u32 = 0;
                            let u_ok = unsafe {
                                call_win64(
                                    base + RVA_UPDATE_BINK_ON_ENT_SUB,
                                    u_args.as_ptr(),
                                    u_args.len(),
                                    &mut u_ret,
                                    &mut u_exc,
                                )
                            };
                            let det_args: [u64; 2] = [(-1i32) as u32 as u64, ent_ptr];
                            let mut det_ret: u64 = 0;
                            let mut det_exc: u32 = 0;
                            let det_ok = unsafe {
                                call_win64(
                                    base + RVA_ATTACH_BINK_ENT,
                                    det_args.as_ptr(),
                                    det_args.len(),
                                    &mut det_ret,
                                    &mut det_exc,
                                )
                            };
                            if let Ok(mut map) = st.bink_attached_pins.try_lock() {
                                map.remove(&map_ent);
                            }
                            let dkey = fnv1a_key(35, map_ent as u64, ent_ptr, det_exc as u64);
                            emit_tagged(
                                st,
                                dkey,
                                "[VYB-AUTO-BINK] ",
                                true,
                                format!(
                                    "detach pin={map_ent} ent=0x{ent_ptr:X} slot={cached_slot:?} clr=({ok_clr},{exc_clr}) upd=({u_ok},{u_exc}) att=({det_ok},{det_exc})"
                                ),
                            );
                        } else {
                            let mut bink_tex_id: u32 = 0;
                            let tex_out_addr = &mut bink_tex_id as *mut u32 as usize;
                            if !is_readable(tex_out_addr, 4) {
                                return;
                            }
                            let t_args: [u64; 2] = [tex_out_addr as u64, handle as u32 as u64];
                            let mut t_ret: u64 = 0;
                            let mut t_exc: u32 = 0;
                            let t_ok = unsafe {
                                call_win64(
                                    base + RVA_GET_BINK_TEX_ID,
                                    t_args.as_ptr(),
                                    t_args.len(),
                                    &mut t_ret,
                                    &mut t_exc,
                                )
                            };
                            if !t_ok || t_exc != 0 || bink_tex_id == 0 {
                                let wkey = fnv1a_key(37, map_ent as u64, handle as u64, bink_tex_id as u64);
                                emit_tagged(
                                    st,
                                    wkey,
                                    "[VYB-AUTO-BINK] ",
                                    true,
                                    format!(
                                        "waiting tex_id pin={map_ent} handle={handle} ok={t_ok} exc={t_exc} tex_id=0x{bink_tex_id:X}"
                                    ),
                                );
                                return;
                            }

                            // Exact Headliners (0x14194bb5d..0x14194bb77) playback kick + visibility mark.
                            let p_args: [u64; 1] = [bink_tex_id as u64];
                            let mut paused_raw: u64 = 0;
                            let mut paused_exc: u32 = 0;
                            let paused_ok = unsafe {
                                call_win64(
                                    base + RVA_IS_BINK_PAUSED_BY_HASH,
                                    p_args.as_ptr(),
                                    p_args.len(),
                                    &mut paused_raw,
                                    &mut paused_exc,
                                )
                            };
                            let mut play_ret: u64 = 0;
                            let mut play_exc: u32 = 0;
                            if paused_ok && paused_exc == 0 && (paused_raw & 0xFF) != 0 {
                                let _ = unsafe {
                                    call_win64(
                                        base + RVA_UNPAUSE_BINK_BY_HASH,
                                        p_args.as_ptr(),
                                        p_args.len(),
                                        &mut play_ret,
                                        &mut play_exc,
                                    )
                                };
                            } else {
                                let _ = unsafe {
                                    call_win64(
                                        base + RVA_PLAY_BINK_BY_HASH,
                                        p_args.as_ptr(),
                                        p_args.len(),
                                        &mut play_ret,
                                        &mut play_exc,
                                    )
                                };
                            }
                            let mut movie_ptr: u64 = 0;
                            let mut mov_exc: u32 = 0;
                            if unsafe {
                                call_win64(
                                    base + RVA_GET_BINK_MOVIE_BY_HASH,
                                    p_args.as_ptr(),
                                    p_args.len(),
                                    &mut movie_ptr,
                                    &mut mov_exc,
                                )
                            } && mov_exc == 0
                                && movie_ptr != 0
                            {
                                let mv_args: [u64; 2] = [movie_ptr, 1];
                                let mut mv_ret: u64 = 0;
                                let mut mv_exc: u32 = 0;
                                let _ = unsafe {
                                    call_win64(
                                        base + RVA_MARK_BINK_VISIBLE,
                                        mv_args.as_ptr(),
                                        mv_args.len(),
                                        &mut mv_ret,
                                        &mut mv_exc,
                                    )
                                };
                            }

                            // Reuse cached 0x147662770 slot per pin_id so the 40-slot pool never leaks.
                            let mut slot_idx: i32 = st
                                .pin_rt_slots
                                .try_lock()
                                .ok()
                                .and_then(|m| m.get(&map_ent).copied())
                                .unwrap_or(-1);
                            let mut ok_alloc = false;
                            let mut e_alloc = 0u32;
                            let mut shared_fallback = false;
                            if !(0..40).contains(&slot_idx) {
                                let al_args: [u64; 1] = [ent_ptr];
                                let mut slot_raw: u64 = 0;
                                ok_alloc = unsafe {
                                    call_win64(
                                        base + RVA_ALLOC_RT_SLOT,
                                        al_args.as_ptr(),
                                        al_args.len(),
                                        &mut slot_raw,
                                        &mut e_alloc,
                                    )
                                };
                                let allocated = (slot_raw as u32) as i32;
                                if ok_alloc && e_alloc == 0 && (0..40).contains(&allocated) {
                                    slot_idx = allocated;
                                    if let Ok(mut smap) = st.pin_rt_slots.try_lock() {
                                        smap.insert(map_ent, slot_idx);
                                    }
                                } else {
                                    slot_idx = allocated;
                                    if slot_idx < 0
                                        && let Ok(smap) = st.pin_rt_slots.try_lock()
                                        && let Some(&existing) = smap.values().next()
                                        && (0..40).contains(&existing)
                                    {
                                        slot_idx = existing;
                                        shared_fallback = true;
                                    }
                                }
                            }

                            let (mut ok_setslot, mut e_setslot) = (false, 0u32);
                            let (mut ok_settex, mut e_settex) = (false, 0u32);
                            if (0..40).contains(&slot_idx) {
                                let ss_args: [u64; 3] = [
                                    ent_ptr,
                                    slot_idx as u32 as u64,
                                    (-1i32) as u32 as u64,
                                ];
                                let mut r_ss: u64 = 0;
                                ok_setslot = unsafe {
                                    call_win64(
                                        base + RVA_SET_ENT_RT_SLOT_IDX,
                                        ss_args.as_ptr(),
                                        ss_args.len(),
                                        &mut r_ss,
                                        &mut e_setslot,
                                    )
                                };

                                let st_args: [u64; 2] =
                                    [slot_idx as u32 as u64, bink_tex_id as u64];
                                let mut r_st: u64 = 0;
                                ok_settex = unsafe {
                                    call_win64(
                                        base + RVA_SET_SLOT_BINK_TEX_ID,
                                        st_args.as_ptr(),
                                        st_args.len(),
                                        &mut r_st,
                                        &mut e_settex,
                                    )
                                };
                            }

                            let guid = st.host.read_u32((ent_ptr as usize).wrapping_add(0x9c)).unwrap_or(0);
                            let mut lights_ptr: u64 = 0;
                            let mut light_cnt: u32 = 0;
                            let mut mesh_cnt: u32 = 0;
                            let mut child_ent: u64 = 0;
                            let mut child_model64: u64 = 0;
                            if guid != 0 {
                                let g_args: [u64; 1] = [guid as u64];
                                let mut exc_l: u32 = 0;
                                let ok_l = unsafe {
                                    call_win64(
                                        base + RVA_GET_ENTITY_LIGHTS_DATA,
                                        g_args.as_ptr(),
                                        g_args.len(),
                                        &mut lights_ptr,
                                        &mut exc_l,
                                    )
                                };
                                if ok_l && exc_l == 0 && lights_ptr != 0 {
                                    let lp = lights_ptr as usize;
                                    light_cnt = st.host.read_u32(lp.wrapping_add(0x2c)).unwrap_or(0);
                                    mesh_cnt = st.host.read_u32(lp.wrapping_add(0x3c)).unwrap_or(0);
                                } else {
                                    lights_ptr = 0;
                                }

                                let c_args: [u64; 2] = [guid as u64, 0];
                                let mut exc_c: u32 = 0;
                                let ok_c = unsafe {
                                    call_win64(
                                        base + RVA_GET_LIGHT_CHILD_ENTITY,
                                        c_args.as_ptr(),
                                        c_args.len(),
                                        &mut child_ent,
                                        &mut exc_c,
                                    )
                                };
                                if ok_c && exc_c == 0 && child_ent != 0 {
                                    child_model64 = read_entity_model64(&st.host, child_ent as usize);
                                } else {
                                    child_ent = 0;
                                }
                            }

                            let read_mesh_f44 = |ent: u64| -> u8 {
                                if ent == 0 {
                                    return 0;
                                }
                                let ep = ent as usize;
                                let n_em = st.host.read_u32(ep.wrapping_add(0xf4)).unwrap_or(0);
                                let arr = st.host.read_u64(ep.wrapping_add(0xf8)).unwrap_or(0) as usize;
                                if n_em > 0 && arr != 0 {
                                    read_u8(&st.host, arr.wrapping_add(0x44)).unwrap_or(0)
                                } else {
                                    0
                                }
                            };
                            let mesh_f44_before = read_mesh_f44(child_ent);

                            let (mut ok_enl, mut e_enl) = (false, 0u32);
                            if lights_ptr != 0 {
                                let el_args: [u64; 2] = [lights_ptr, 1];
                                let mut r_el: u64 = 0;
                                ok_enl = unsafe {
                                    call_win64(
                                        base + RVA_SET_LIGHTS_DATA_ENABLED,
                                        el_args.as_ptr(),
                                        el_args.len(),
                                        &mut r_el,
                                        &mut e_enl,
                                    )
                                };
                            }
                            let mesh_f44_after = read_mesh_f44(child_ent);

                            // v0.3.7 and older passed 1 here, which HID the holder and its screen mesh.
                            let read_e34 =
                                |e: u64| st.host.read_u32((e as usize).wrapping_add(0x34)).unwrap_or(0);
                            let vis_before = read_e34(ent_ptr) & 1;
                            let (mut ok_enr, mut e_enr) = (true, 0u32);
                            if vis_before == 0 || (child_ent != 0 && read_e34(child_ent) & 1 == 0) {
                                let er_args: [u64; 3] = [ent_ptr, 0, 1];
                                let mut r_er: u64 = 0;
                                ok_enr = unsafe {
                                    call_win64(
                                        base + RVA_SET_ENTITY_HIDDEN,
                                        er_args.as_ptr(),
                                        er_args.len(),
                                        &mut r_er,
                                        &mut e_enr,
                                    )
                                };
                            }
                            let vis_after = read_e34(ent_ptr) & 1;
                            let vis_child = if child_ent != 0 { read_e34(child_ent) & 1 } else { 0 };

                            let (mut ok_reg, mut e_reg) = (false, 0u32);
                            if child_ent != 0 && child_model64 != 0 {
                                let reg_args: [u64; 1] = [child_model64];
                                let mut r_reg: u64 = 0;
                                ok_reg = unsafe {
                                    call_win64(
                                        base + RVA_REGISTER_RT_MODEL,
                                        reg_args.as_ptr(),
                                        reg_args.len(),
                                        &mut r_reg,
                                        &mut e_reg,
                                    )
                                };
                            }

                            let u_args: [u64; 4] = [ent_ptr, 0, bink_tex_id as u64, 0];
                            let mut r_upd: u64 = 0;
                            let mut e_upd: u32 = 0;
                            let ok_upd = unsafe {
                                call_win64(
                                    base + RVA_UPDATE_BINK_ON_ENT_SUB,
                                    u_args.as_ptr(),
                                    u_args.len(),
                                    &mut r_upd,
                                    &mut e_upd,
                                )
                            };

                            let (mut ok_prop, mut e_prop) = (false, 0u32);
                            if child_ent != 0 {
                                let p_args: [u64; 2] = [child_ent, 0];
                                let mut r_prop: u64 = 0;
                                ok_prop = unsafe {
                                    call_win64(
                                        base + RVA_PROPAGATE_LIGHT_RT,
                                        p_args.as_ptr(),
                                        p_args.len(),
                                        &mut r_prop,
                                        &mut e_prop,
                                    )
                                };
                            }

                            // Verify live RT state pointers on both `light_spo` and child mesh emitter.
                            let mut rt_spo: u64 = 0;
                            let mut e_rs: u32 = 0;
                            let rs_args: [u64; 2] = [ent_ptr, 0];
                            let ok_rs = unsafe {
                                call_win64(
                                    base + RVA_GET_ENT_RT_STATE,
                                    rs_args.as_ptr(),
                                    rs_args.len(),
                                    &mut rt_spo,
                                    &mut e_rs,
                                )
                            };
                            let (mut spo_slot, mut spo_f6e) = (0xFFFFu16, 0u8);
                            if ok_rs && e_rs == 0 && rt_spo != 0 {
                                let rp = rt_spo as usize;
                                spo_slot = read_u16(&st.host, rp.wrapping_add(0x72)).unwrap_or(0xFFFF);
                                spo_f6e = read_u8(&st.host, rp.wrapping_add(0x6e)).unwrap_or(0);
                            } else {
                                rt_spo = 0;
                            }

                            let mut rt_child: u64 = 0;
                            let (mut child_slot, mut child_f6e) = (0xFFFFu16, 0u8);
                            if child_ent != 0 {
                                let mut e_rc: u32 = 0;
                                let rc_args: [u64; 2] = [child_ent, 0];
                                let ok_rc = unsafe {
                                    call_win64(
                                        base + RVA_GET_ENT_RT_STATE,
                                        rc_args.as_ptr(),
                                        rc_args.len(),
                                        &mut rt_child,
                                        &mut e_rc,
                                    )
                                };
                                if ok_rc && e_rc == 0 && rt_child != 0 {
                                    let cp = rt_child as usize;
                                    child_slot = read_u16(&st.host, cp.wrapping_add(0x72)).unwrap_or(0xFFFF);
                                    if child_slot == 0xFFFF && (0..40).contains(&slot_idx) {
                                        let cs_args: [u64; 3] = [
                                            child_ent,
                                            slot_idx as u32 as u64,
                                            (-1i32) as u32 as u64,
                                        ];
                                        let mut r_cs: u64 = 0;
                                        let mut e_cs: u32 = 0;
                                        let _ = unsafe {
                                            call_win64(
                                                base + RVA_SET_ENT_RT_SLOT_IDX,
                                                cs_args.as_ptr(),
                                                cs_args.len(),
                                                &mut r_cs,
                                                &mut e_cs,
                                            )
                                        };
                                        child_slot = read_u16(&st.host, cp.wrapping_add(0x72)).unwrap_or(0xFFFF);
                                    }
                                    child_f6e = read_u8(&st.host, cp.wrapping_add(0x6e)).unwrap_or(0);
                                } else {
                                    rt_child = 0;
                                }
                            }

                            let (mut ok_att, mut e_att) = (false, 0u32);
                            if light_cnt > 0 {
                                let a_args: [u64; 2] = [handle as u32 as u64, ent_ptr];
                                let mut r_att: u64 = 0;
                                ok_att = unsafe {
                                    call_win64(
                                        base + RVA_ATTACH_BINK_ENT,
                                        a_args.as_ptr(),
                                        a_args.len(),
                                        &mut r_att,
                                        &mut e_att,
                                    )
                                };
                            }

                            if child_ent != 0
                                && ok_upd
                                && e_upd == 0
                                && ok_prop
                                && e_prop == 0
                                && (0..40).contains(&slot_idx)
                                && let Ok(mut map) = st.bink_attached_pins.try_lock()
                            {
                                map.insert(map_ent, handle);
                                let _ = DIAG_FIRST_PIN.compare_exchange(
                                    0,
                                    map_ent as u64,
                                    Ordering::AcqRel,
                                    Ordering::Acquire,
                                );
                                if child_model64 == MODEL64_SCREEN_01 {
                                    DIAG_SCREEN01_PIN.store(map_ent as u64, Ordering::Release);
                                    DIAG_SCREEN01_CHILD.store(child_ent, Ordering::Release);
                                }
                            }

                            let rkey = fnv1a_key(34, map_ent as u64, handle as u64, child_ent);
                            emit_tagged(
                                st,
                                rkey,
                                "[VYB-AUTO-BINK] ",
                                true,
                                format!(
                                    "pin={map_ent} ent=0x{ent_ptr:X} guid=0x{guid:08X} lights={light_cnt} meshes={mesh_cnt} child=0x{child_ent:X} child_m64=0x{child_model64:016X} tex=0x{bink_tex_id:08X} slot={slot_idx}{} rt_spo=0x{rt_spo:X}(s=0x{spo_slot:X},f=0x{spo_f6e:02X}) rt_ch=0x{rt_child:X}(s=0x{child_slot:X},f=0x{child_f6e:02X}) alloc=({ok_alloc},{e_alloc}) setslot=({ok_setslot},{e_setslot}) settex=({ok_settex},{e_settex}) en_l=({ok_enl},{e_enl}) show=({ok_enr},{e_enr}) vis={vis_before}->{vis_after} vis_ch={vis_child} mf44=0x{mesh_f44_before:02X}->0x{mesh_f44_after:02X} reg=({ok_reg},{e_reg}) upd=({ok_upd},{e_upd}) prop=({ok_prop},{e_prop}) att=({ok_att},{e_att})",
                                    if shared_fallback { "(shared)" } else { "" }
                                ),
                            );
                        }
                    } else {
                        let rkey = fnv1a_key(32, actual_model64, map_ent as u64, ent_ptr);
                        emit_tagged(
                            st,
                            rkey,
                            "[VYB-AUTO-RT] ",
                            true,
                            format!(
                                "model mismatch pin={map_ent} ent=0x{ent_ptr:X} got=0x{actual_model64:016X}"
                            ),
                        );
                    }
                } else {
                    let rkey = fnv1a_key(33, map_ent as u64, exc_res as u64, 0);
                    emit_tagged(
                        st,
                        rkey,
                        "[VYB-AUTO-RT] ",
                        true,
                        format!(
                            "pin={map_ent} not ready yet (ok={resolve_ok} exc={exc_res} ent=0x{ent_ptr:X})"
                        ),
                    );
                }
            } else if !need_bink
                && handle >= 0
                && {
                    let s01_pin = DIAG_SCREEN01_PIN.load(Ordering::Acquire);
                    let target_pin = if s01_pin != 0 {
                        s01_pin
                    } else {
                        DIAG_FIRST_PIN.load(Ordering::Acquire)
                    };
                    (map_ent as u64) == target_pin
                }
                && IN_REPLAY_PIN_RT
                    .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                    .is_ok()
            {
                let _guard = ReplayPinRtGuard;
                let base = st.host.base;
                let call1 = |rva: usize, a0: u64| -> (bool, u32, u64) {
                    let args = [a0];
                    let (mut ret, mut exc) = (0u64, 0u32);
                    let ok = unsafe { call_win64(base + rva, args.as_ptr(), args.len(), &mut ret, &mut exc) };
                    (ok, exc, ret)
                };
                let call2 = |rva: usize, a0: u64, a1: u64| -> (bool, u32, u64) {
                    let args = [a0, a1];
                    let (mut ret, mut exc) = (0u64, 0u32);
                    let ok = unsafe { call_win64(base + rva, args.as_ptr(), args.len(), &mut ret, &mut exc) };
                    (ok, exc, ret)
                };

                let mut bink_tex_id: u32 = 0;
                let tex_out_addr = &mut bink_tex_id as *mut u32 as usize;
                if is_readable(tex_out_addr, 4) {
                    let _ = call2(RVA_GET_BINK_TEX_ID, tex_out_addr as u64, handle as u32 as u64);
                }

                // Keep movie visible and kick playback once loaded (`c4 == 6`).
                let movie_ptr = if bink_tex_id != 0 {
                    let (ok_m, exc_m, m) = call1(RVA_GET_BINK_MOVIE_BY_HASH, bink_tex_id as u64);
                    if ok_m && exc_m == 0 { m } else { 0 }
                } else {
                    0
                };
                if movie_ptr != 0 {
                    let mp = movie_ptr as usize;
                    let f4f8 = st.host.read_u32(mp.wrapping_add(0x4f8)).unwrap_or(0);
                    let bink = st.host.read_u64(mp.wrapping_add(0x8)).unwrap_or(0) as usize;
                    let c7 = if bink != 0 {
                        read_u8(&st.host, bink.wrapping_add(0x1c7)).unwrap_or(0)
                    } else {
                        0
                    };
                    let _ = call2(RVA_MARK_BINK_VISIBLE, movie_ptr, 1);
                    if (f4f8 & 2) == 0 || c7 == 0 {
                        if (f4f8 & 1) != 0 {
                            let _ = call1(RVA_UNPAUSE_BINK_BY_HASH, bink_tex_id as u64);
                        } else {
                            let _ = call1(RVA_PLAY_BINK_BY_HASH, bink_tex_id as u64);
                        }
                    }
                }

                let tick = DIAG_SCREEN01_TICKS.fetch_add(1, Ordering::AcqRel) + 1;
                if tick == 2
                    && !DIAG_XRAY_DONE.load(Ordering::Acquire)
                    && DIAG_XRAY_DONE
                        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                        .is_ok()
                {
                    let (_, _, ent_ptr) = call1(RVA_RESOLVE_PINNED_HANDLE, map_ent as u32 as u64);
                    let guid = if ent_ptr != 0 {
                        st.host.read_u32((ent_ptr as usize).wrapping_add(0x9c)).unwrap_or(0)
                    } else {
                        0
                    };
                    let child_ent = if guid != 0 {
                        call2(RVA_GET_LIGHT_CHILD_ENTITY, guid as u64, 0).2
                    } else {
                        0
                    };
                    let slot_idx: i32 = st
                        .pin_rt_slots
                        .try_lock()
                        .ok()
                        .and_then(|m| m.get(&map_ent).copied())
                        .unwrap_or(-1);

                    let has_rt = if child_ent != 0 { call2(RVA_HAS_ENTITY_RT, child_ent, 0).2 & 0xFF } else { 0 };
                    let not_ready = if child_ent != 0 { call1(RVA_IS_RT_NOT_READY, child_ent).2 & 0xFF } else { 0xFF };
                    let parent = if child_ent != 0 { call1(RVA_GET_LIGHT_PARENT, child_ent).2 } else { 0 };
                    let tex_spo = if ent_ptr != 0 { call2(RVA_GET_RT_TEXTURE, ent_ptr, 0).2 } else { 0 };
                    let tex_ch = if child_ent != 0 { call2(RVA_GET_RT_TEXTURE, child_ent, 0).2 } else { 0 };
                    let bt0 = if bink_tex_id != 0 { call1(RVA_GET_BINK_TEX0, bink_tex_id as u64).2 } else { 0 };
                    let bt1 = if bink_tex_id != 0 { call1(RVA_GET_BINK_TEX1, bink_tex_id as u64).2 } else { 0 };

                    let rt_spo = if ent_ptr != 0 { call2(RVA_GET_ENT_RT_STATE, ent_ptr, 0).2 } else { 0 };
                    let rt_ch = if child_ent != 0 { call2(RVA_GET_ENT_RT_STATE, child_ent, 0).2 } else { 0 };

                    let fmt_rt = |p: u64| -> String {
                        if p == 0 {
                            return "NULL".to_string();
                        }
                        let a = p as usize;
                        let f6d = read_u8(&st.host, a.wrapping_add(0x6d)).unwrap_or(0);
                        let f6e = read_u8(&st.host, a.wrapping_add(0x6e)).unwrap_or(0);
                        let t0 = st.host.read_u64(a.wrapping_add(0x40)).unwrap_or(0);
                        let t1 = st.host.read_u64(a.wrapping_add(0x50)).unwrap_or(0);
                        let sl = read_u16(&st.host, a.wrapping_add(0x72)).unwrap_or(0xFFFF);
                        format!("0x{p:X}(f6d=0x{f6d:02X},f6e=0x{f6e:02X},t0=0x{t0:X},t1=0x{t1:X},sl=0x{sl:X})")
                    };
                    let slot_str = if (0..40).contains(&slot_idx) {
                        let sp = base + RVA_RT_SLOTS_BASE + ((slot_idx as usize) << 7) + 8;
                        let f6d = read_u8(&st.host, sp.wrapping_add(0x6d)).unwrap_or(0);
                        let f6e = read_u8(&st.host, sp.wrapping_add(0x6e)).unwrap_or(0);
                        let f6f = read_u8(&st.host, sp.wrapping_add(0x6f)).unwrap_or(0);
                        let t0 = st.host.read_u64(sp.wrapping_add(0x40)).unwrap_or(0);
                        let t1 = st.host.read_u64(sp.wrapping_add(0x50)).unwrap_or(0);
                        let bink = st.host.read_u32(sp.wrapping_add(0x74)).unwrap_or(0);
                        format!("{slot_idx}(f6d=0x{f6d:02X},f6e=0x{f6e:02X},f6f=0x{f6f:02X},t0=0x{t0:X},t1=0x{t1:X},bink=0x{bink:08X})")
                    } else {
                        format!("{slot_idx}(invalid)")
                    };

                    let xkey = fnv1a_key(38, map_ent as u64, child_ent, bink_tex_id as u64);
                    emit_tagged(
                        st,
                        xkey,
                        "[VYB-XRAY] ",
                        true,
                        format!(
                            "pin={map_ent} ent=0x{ent_ptr:X} ch=0x{child_ent:X} parent=0x{parent:X} has_rt={has_rt} not_ready={not_ready} tex_id=0x{bink_tex_id:08X} tex_spo=0x{tex_spo:X} tex_ch=0x{tex_ch:X} bt0=0x{bt0:X} bt1=0x{bt1:X} rt_spo={} rt_ch={} slot={slot_str}",
                            fmt_rt(rt_spo),
                            fmt_rt(rt_ch),
                        ),
                    );

                    // Bink movie + decoder header state
                    let bink_diag = if movie_ptr != 0 {
                        let mp = movie_ptr as usize;
                        let f4f8 = st.host.read_u32(mp.wrapping_add(0x4f8)).unwrap_or(0);
                        let f50c = read_u8(&st.host, mp.wrapping_add(0x50c)).unwrap_or(0);
                        let f572 = read_u8(&st.host, mp.wrapping_add(0x572)).unwrap_or(0);
                        let f573 = read_u8(&st.host, mp.wrapping_add(0x573)).unwrap_or(0);
                        let f5f2 = read_u8(&st.host, mp.wrapping_add(0x5f2)).unwrap_or(0);
                        let bink = st.host.read_u64(mp.wrapping_add(0x8)).unwrap_or(0) as usize;
                        if bink != 0 {
                            let c4 = read_u8(&st.host, bink.wrapping_add(0x1c4)).unwrap_or(0);
                            let c7 = read_u8(&st.host, bink.wrapping_add(0x1c7)).unwrap_or(0);
                            let e4 = read_u8(&st.host, bink.wrapping_add(0x1e4)).unwrap_or(0);
                            let frames = st.host.read_u32(bink.wrapping_add(0x208)).unwrap_or(0);
                            let hdr = st.host.read_u64(bink.wrapping_add(0x50)).unwrap_or(0) as usize;
                            let hdr_s = if hdr != 0 {
                                let bw = st.host.read_u32(hdr).unwrap_or(0);
                                let bh = st.host.read_u32(hdr.wrapping_add(0x4)).unwrap_or(0);
                                let nf = st.host.read_u32(hdr.wrapping_add(0x8)).unwrap_or(0);
                                let cur = st.host.read_u32(hdr.wrapping_add(0xc)).unwrap_or(0);
                                format!("0x{hdr:X}(w={bw},h={bh},nf={nf},cur={cur})")
                            } else {
                                "0x0".to_string()
                            };
                            format!(
                                "movie=0x{movie_ptr:X} f4f8=0x{f4f8:08X} f50c={f50c} f572={f572} f573={f573} f5f2={f5f2} bink=0x{bink:X} c4={c4} c7={c7} e4={e4} frames={frames} bink_hdr={hdr_s}"
                            )
                        } else {
                            format!(
                                "movie=0x{movie_ptr:X} f4f8=0x{f4f8:08X} f50c={f50c} f572={f572} f573={f573} f5f2={f5f2} bink=0x0"
                            )
                        }
                    } else {
                        "movie=0x0".to_string()
                    };
                    emit_tagged(
                        st,
                        fnv1a_key(41, movie_ptr, map_ent as u64, tick),
                        "[VYB-XRAY-BINK] ",
                        true,
                        bink_diag,
                    );

                    // Child mesh RT extension + first 0x50-byte mesh emitter struct
                    let mesh_diag = if child_ent != 0 {
                        let cp = child_ent as usize;
                        let mi = st.host.read_u64(cp.wrapping_add(0x20)).unwrap_or(0) as usize;
                        let ext_tid = st.host.read_u32(base + RVA_RT_EXT_TYPE_ID).unwrap_or(0);
                        let ext_s = if mi != 0 {
                            let (ok_e, exc_e, ext) = call2(
                                RVA_GET_MODEL_EXT,
                                mi.wrapping_add(0x10) as u64,
                                ext_tid as u64,
                            );
                            if ok_e && exc_e == 0 && ext != 0 {
                                let ep = ext as usize;
                                let sh = read_u8(&st.host, ep.wrapping_add(0x18)).unwrap_or(0);
                                let var = read_u8(&st.host, ep.wrapping_add(0x19)).unwrap_or(0);
                                let rdy = read_u8(&st.host, ep.wrapping_add(0x1a)).unwrap_or(0);
                                format!("0x{ext:X}(sh={sh},var={var},rdy={rdy})")
                            } else {
                                format!("0x0(ok={ok_e},exc={exc_e})")
                            }
                        } else {
                            "0x0".to_string()
                        };
                        let n_em = st.host.read_u32(cp.wrapping_add(0xf4)).unwrap_or(0);
                        let arr = st.host.read_u64(cp.wrapping_add(0xf8)).unwrap_or(0) as usize;
                        let em_hex = if n_em > 0 && arr != 0 {
                            let mut buf = [0u8; 0x50];
                            if st.host.read(arr, &mut buf) {
                                let mut s = String::new();
                                for i in 0..20 {
                                    use std::fmt::Write;
                                    let w = u32::from_le_bytes([
                                        buf[i * 4],
                                        buf[i * 4 + 1],
                                        buf[i * 4 + 2],
                                        buf[i * 4 + 3],
                                    ]);
                                    if i > 0 {
                                        s.push(' ');
                                    }
                                    let _ = write!(&mut s, "{w:08X}");
                                }
                                s
                            } else {
                                "unreadable".to_string()
                            }
                        } else {
                            "(none)".to_string()
                        };
                        format!(
                            "ch=0x{child_ent:X} mi=0x{mi:X} ext_tid=0x{ext_tid:X} ext={ext_s} n_em={n_em} arr=0x{arr:X} em0=[{em_hex}]"
                        )
                    } else {
                        "ch=0x0".to_string()
                    };
                    emit_tagged(
                        st,
                        fnv1a_key(42, child_ent, map_ent as u64, tick),
                        "[VYB-XRAY-MESH] ",
                        true,
                        mesh_diag,
                    );

                    let dump_bink_tbl = |tag: &str, key_tag: u64, cnt_rva: usize, data_rva: usize, cap: usize| {
                        let cnt = (st.host.read_u32(base + cnt_rva).unwrap_or(0) as usize).min(cap);
                        let mut items = Vec::new();
                        for i in 0..cnt {
                            let ep = base + data_rva + i * 0x90;
                            let hash = st.host.read_u32(ep).unwrap_or(0);
                            let f8c = read_u8(&st.host, ep.wrapping_add(0x8c)).unwrap_or(0);
                            if hash != 0 || f8c != 0 {
                                let w = st.host.read_u32(ep.wrapping_add(0x38)).unwrap_or(0);
                                let h = st.host.read_u32(ep.wrapping_add(0x3c)).unwrap_or(0);
                                let t0 = st.host.read_u64(ep.wrapping_add(0x48)).unwrap_or(0);
                                let f75 = read_u8(&st.host, ep.wrapping_add(0x75)).unwrap_or(0);
                                let f8d = read_u8(&st.host, ep.wrapping_add(0x8d)).unwrap_or(0);
                                items.push(format!(
                                    "[{i}]:h=0x{hash:08X},w={w},h={h},t0=0x{t0:X},f75=0x{f75:02X},f8c=0x{f8c:02X},f8d=0x{f8d:02X}"
                                ));
                            }
                        }
                        let tkey = fnv1a_key(key_tag, cnt as u64, items.len() as u64, map_ent as u64);
                        emit_tagged(
                            st,
                            tkey,
                            tag,
                            true,
                            format!("cnt={cnt} {}", if items.is_empty() { "(empty)".to_string() } else { items.join(" | ") }),
                        );
                    };

                    dump_bink_tbl("[VYB-XRAY-TBL0] ", 39, RVA_BINK_TBL0_CNT, RVA_BINK_TBL0_DATA, 32);
                    dump_bink_tbl("[VYB-XRAY-TBL1] ", 40, RVA_BINK_TBL1_CNT, RVA_BINK_TBL1_DATA, 10);
                }
            }

            // Every refresh of every screen/stair: keep its mesh emitters drawable.
            if !need_bink
                && handle >= 0
                && IN_REPLAY_PIN_RT
                    .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                    .is_ok()
            {
                let _guard = ReplayPinRtGuard;
                let args: [u64; 1] = [map_ent as u32 as u64];
                let (mut ent, mut exc) = (0u64, 0u32);
                let ok = unsafe {
                    call_win64(
                        st.host.base + RVA_RESOLVE_PINNED_HANDLE,
                        args.as_ptr(),
                        args.len(),
                        &mut ent,
                        &mut exc,
                    )
                };
                if ok && exc == 0 && ent != 0 {
                    mesh_emitter_pass(st, ent, "spo", 1, EmitterMode::Show);
                }
            }
        }
    });
}

unsafe extern "win64" fn before_update_bink_model(regs_ptr: *mut RegsEx) {
    if regs_ptr.is_null() {
        return;
    }
    let r = unsafe { *regs_ptr };
    run_guarded(|st| {
        let model64 = r.rcx;
        let tex_rt = r.rdx as u32;
        let handle = r.r8 as i32;
        let key = fnv1a_key(4, model64, tex_rt as u64, handle as u64);
        let vyb = is_vyb_u64(model64) || is_vyb_u32(tex_rt);
        emit_dedup(
            st,
            key,
            vyb,
            format!("UpdateBinkModel model64=0x{model64:016X} tex_rt=0x{tex_rt:08X} handle={handle}"),
        );
    });
}

unsafe extern "win64" fn before_pin_closest(regs_ptr: *mut RegsEx) {
    if regs_ptr.is_null() {
        return;
    }
    let r = unsafe { *regs_ptr };
    run_guarded(|st| {
        let (x, y, z) = read_xyz(&st.host, r.rdx as usize).unwrap_or((0.0, 0.0, 0.0));
        let rec = PendingPinClosest {
            model64: r.rcx,
            x,
            y,
            z,
            flags: r.r8 as i32,
        };
        let tid = current_tid(st);
        if let Ok(mut map) = st.pending_pin_closest.try_lock() {
            let stack = map.entry(tid).or_default();
            if stack.len() < 4 {
                stack.push(rec);
            }
        }
    });
}

unsafe extern "win64" fn after_pin_closest(regs_ptr: *mut RegsEx) {
    if regs_ptr.is_null() {
        return;
    }
    let r = unsafe { *regs_ptr };
    run_guarded(|st| {
        let tid = current_tid(st);
        let pending = st
            .pending_pin_closest
            .try_lock()
            .ok()
            .and_then(|mut map| map.get_mut(&tid).and_then(|v| v.pop()));
        let Some(p) = pending else {
            return;
        };
        let handle = r.rax as i32;
        let vyb = is_vyb_u64(p.model64) || in_vyb_aabb(p.x, p.y, p.z);
        let key = fnv1a_key(5, p.model64, handle as u64, p.flags as u64);
        emit_dedup(
            st,
            key,
            vyb,
            format!(
                "PinClosest model64=0x{:016X} pos=({:.2},{:.2},{:.2}) flags=0x{:X} -> ent={handle}",
                p.model64, p.x, p.y, p.z, p.flags
            ),
        );
    });
}

unsafe extern "win64" fn before_pin_by_guid(regs_ptr: *mut RegsEx) {
    if regs_ptr.is_null() {
        return;
    }
    let r = unsafe { *regs_ptr };
    run_guarded(|st| {
        let mut guid16 = [0u8; 16];
        let mut aux16 = [0u8; 16];
        let _ = st.host.read(r.rcx as usize, &mut guid16);
        let _ = st.host.read(r.rdx as usize, &mut aux16);
        let rec = PendingPinGuid {
            guid16,
            aux16,
            flags: r.r8 as i32,
        };
        let tid = current_tid(st);
        if let Ok(mut map) = st.pending_pin_guid.try_lock() {
            let stack = map.entry(tid).or_default();
            if stack.len() < 4 {
                stack.push(rec);
            }
        }
    });
}

unsafe extern "win64" fn after_pin_by_guid(regs_ptr: *mut RegsEx) {
    if regs_ptr.is_null() {
        return;
    }
    let r = unsafe { *regs_ptr };
    run_guarded(|st| {
        let tid = current_tid(st);
        let pending = st
            .pending_pin_guid
            .try_lock()
            .ok()
            .and_then(|mut map| map.get_mut(&tid).and_then(|v| v.pop()));
        let Some(p) = pending else {
            return;
        };
        let handle = r.rax as i32;
        let g_lo = u64::from_le_bytes([
            p.guid16[0], p.guid16[1], p.guid16[2], p.guid16[3],
            p.guid16[4], p.guid16[5], p.guid16[6], p.guid16[7],
        ]);
        let key = fnv1a_key(6, g_lo, handle as u64, p.flags as u64);
        emit_dedup(
            st,
            key,
            false,
            format!(
                "PinByGuid guid={} aux={} flags=0x{:X} -> ent={handle}",
                hex16(&p.guid16),
                hex16(&p.aux16),
                p.flags
            ),
        );
    });
}

unsafe extern "win64" fn before_set_lights_grp_state(regs_ptr: *mut RegsEx) {
    if regs_ptr.is_null() {
        return;
    }
    let r = unsafe { *regs_ptr };
    run_guarded(|st| {
        let group_hash = r.rcx as u32;
        let state_hash = r.rdx as u32;
        let key = fnv1a_key(7, group_hash as u64, state_hash as u64, 0);
        let vyb = is_vyb_u32(group_hash) || is_vyb_u32(state_hash);
        emit_dedup(
            st,
            key,
            vyb,
            format!("SetLightsGrpState group=0x{group_hash:08X} state=0x{state_hash:08X}"),
        );
    });
}

// ---------------------------------------------------------------------------
// Phase 1.5 NPC / Anim / Scenario / AnimScene hooks (8)
// ---------------------------------------------------------------------------

unsafe extern "win64" fn before_create_ped(regs_ptr: *mut RegsEx) {
    if regs_ptr.is_null() {
        return;
    }
    let r = unsafe { *regs_ptr };
    run_guarded(|st| {
        let (x, y, z) = read_xyz(&st.host, r.rdx as usize).unwrap_or((0.0, 0.0, 0.0));
        let in_vyb = in_vyb_aabb(x, y, z);
        let rsp = r.rsp as usize;
        let rec = if in_vyb {
            PendingPed {
                in_vyb: true,
                ped_type: r.rcx as u32,
                x,
                y,
                z,
                heading: r.xmm_f32(2),
                with_flags: (r.r9 & 0xFF) as u8,
                u38: st.host.read_u64(rsp.wrapping_add(0x38)).unwrap_or(0),
                u50: st.host.read_u64(rsp.wrapping_add(0x50)).unwrap_or(0),
                u58: st.host.read_u32(rsp.wrapping_add(0x58)).unwrap_or(0),
            }
        } else {
            PendingPed {
                in_vyb: false,
                ped_type: 0,
                x: 0.0,
                y: 0.0,
                z: 0.0,
                heading: 0.0,
                with_flags: 0,
                u38: 0,
                u50: 0,
                u58: 0,
            }
        };
        let tid = current_tid(st);
        if let Ok(mut map) = st.pending_ped.try_lock() {
            let stack = map.entry(tid).or_default();
            if stack.len() < 4 {
                stack.push(rec);
            }
        }
    });
}

unsafe extern "win64" fn after_create_ped(regs_ptr: *mut RegsEx) {
    if regs_ptr.is_null() {
        return;
    }
    let r = unsafe { *regs_ptr };
    run_guarded(|st| {
        let tid = current_tid(st);
        let pending = st
            .pending_ped
            .try_lock()
            .ok()
            .and_then(|mut map| map.get_mut(&tid).and_then(|v| v.pop()));
        let Some(p) = pending else {
            return;
        };
        if !p.in_vyb {
            return;
        }
        let ped_handle = r.rax;
        track_vyb_ped(st, ped_handle);
        let key = fnv1a_key(8, ped_handle, p.u38, ((p.x.to_bits() as u64) << 32) | (p.y.to_bits() as u64));
        emit_npc(
            st,
            key,
            format!(
                "CreatePed ped=0x{ped_handle:016X} type={} wf={} pos=({:.2},{:.2},{:.2}) hdg={:.1} u38=0x{:016X} u50=0x{:016X} u58=0x{:08X}",
                p.ped_type, p.with_flags, p.x, p.y, p.z, p.heading, p.u38, p.u50, p.u58
            ),
        );
    });
}

unsafe extern "win64" fn before_task_scen_at_pos(regs_ptr: *mut RegsEx) {
    if regs_ptr.is_null() {
        return;
    }
    let r = unsafe { *regs_ptr };
    run_guarded(|st| {
        let Some((x, y, z)) = read_xyz(&st.host, r.r8 as usize) else {
            return;
        };
        if !in_vyb_aabb(x, y, z) {
            return;
        }
        let ped_h = st.host.read_u64(r.rcx as usize).unwrap_or(0);
        track_vyb_ped(st, ped_h);
        let scen_hash = r.rdx as u32;
        let heading = r.xmm_f32(3);
        let key = fnv1a_key(9, ped_h, scen_hash as u64, ((x.to_bits() as u64) << 32) | (y.to_bits() as u64));
        emit_npc(
            st,
            key,
            format!("TaskScenAtPos ped=0x{ped_h:016X} scen=0x{scen_hash:08X} pos=({x:.2},{y:.2},{z:.2}) hdg={heading:.1}"),
        );
    });
}

unsafe extern "win64" fn before_task_scen_in_place_h(regs_ptr: *mut RegsEx) {
    if regs_ptr.is_null() {
        return;
    }
    let r = unsafe { *regs_ptr };
    run_guarded(|st| {
        let ped_h = st.host.read_u64(r.rcx as usize).unwrap_or(0);
        if !is_tracked_vyb_ped(st, ped_h) {
            return;
        }
        let scen_hash = r.rdx as u32;
        let key = fnv1a_key(10, ped_h, scen_hash as u64, 0);
        emit_npc(
            st,
            key,
            format!("TaskScenInPlaceH ped=0x{ped_h:016X} scen=0x{scen_hash:08X}"),
        );
    });
}

unsafe extern "win64" fn before_task_scen_in_place(regs_ptr: *mut RegsEx) {
    if regs_ptr.is_null() {
        return;
    }
    let r = unsafe { *regs_ptr };
    run_guarded(|st| {
        let ped_h = st.host.read_u64(r.rcx as usize).unwrap_or(0);
        if !is_tracked_vyb_ped(st, ped_h) {
            return;
        }
        let scen_name = read_cstr_lossy(&st.host, r.rdx as usize);
        let key = fnv1a_key(11, ped_h, scen_name.len() as u64, scen_name.bytes().fold(0u64, |a, b| a.wrapping_mul(31).wrapping_add(b as u64)));
        emit_npc(
            st,
            key,
            format!("TaskScenInPlace ped=0x{ped_h:016X} name='{scen_name}'"),
        );
    });
}

unsafe extern "win64" fn before_task_use_scen_pt(regs_ptr: *mut RegsEx) {
    if regs_ptr.is_null() {
        return;
    }
    let r = unsafe { *regs_ptr };
    run_guarded(|st| {
        let ped_h = st.host.read_u64(r.rcx as usize).unwrap_or(0);
        if !is_tracked_vyb_ped(st, ped_h) {
            return;
        }
        let pt = r.rdx;
        let key = fnv1a_key(12, ped_h, pt, 0);
        emit_npc(
            st,
            key,
            format!("TaskUseScenPt ped=0x{ped_h:016X} pt=0x{pt:016X}"),
        );
    });
}

unsafe extern "win64" fn before_play_scripted_anim(regs_ptr: *mut RegsEx) {
    if regs_ptr.is_null() {
        return;
    }
    let r = unsafe { *regs_ptr };
    run_guarded(|st| {
        let ent_h = st.host.read_u64(r.rcx as usize).unwrap_or(0);
        if !is_tracked_vyb_ped(st, ent_h) {
            return;
        }
        let mut p = [0u8; 0x30];
        let (w0, w1, w2, w3, w4, w5) = if st.host.read(r.rdx as usize, &mut p) {
            (
                u64::from_le_bytes([p[0x00], p[0x01], p[0x02], p[0x03], p[0x04], p[0x05], p[0x06], p[0x07]]),
                u64::from_le_bytes([p[0x08], p[0x09], p[0x0a], p[0x0b], p[0x0c], p[0x0d], p[0x0e], p[0x0f]]),
                u64::from_le_bytes([p[0x10], p[0x11], p[0x12], p[0x13], p[0x14], p[0x15], p[0x16], p[0x17]]),
                u64::from_le_bytes([p[0x18], p[0x19], p[0x1a], p[0x1b], p[0x1c], p[0x1d], p[0x1e], p[0x1f]]),
                u64::from_le_bytes([p[0x20], p[0x21], p[0x22], p[0x23], p[0x24], p[0x25], p[0x26], p[0x27]]),
                u64::from_le_bytes([p[0x28], p[0x29], p[0x2a], p[0x2b], p[0x2c], p[0x2d], p[0x2e], p[0x2f]]),
            )
        } else {
            (0, 0, 0, 0, 0, 0)
        };
        let key = fnv1a_key(13, ent_h, w1, w2);
        emit_npc(
            st,
            key,
            format!(
                "PlayScriptedAnim ped=0x{ent_h:016X} p=[0x{w0:016X},0x{w1:016X},0x{w2:016X},0x{w3:016X},0x{w4:016X},0x{w5:016X}]"
            ),
        );
    });
}

unsafe extern "win64" fn before_create_anim_scene(regs_ptr: *mut RegsEx) {
    if regs_ptr.is_null() {
        return;
    }
    let r = unsafe { *regs_ptr };
    run_guarded(|st| {
        let scene_hash = r.rdx as u32;
        let flags = r.r9 as u32;
        let key = fnv1a_key(14, scene_hash as u64, flags as u64, 0);
        emit_tagged(
            st,
            key,
            "[ANIMSCENE] ",
            false,
            format!("CreateAnimScene scene=0x{scene_hash:08X} r8=0x{:016X} flags=0x{flags:08X}", r.r8),
        );
    });
}

unsafe extern "win64" fn before_task_enter_anim_scene(regs_ptr: *mut RegsEx) {
    if regs_ptr.is_null() {
        return;
    }
    let r = unsafe { *regs_ptr };
    run_guarded(|st| {
        let ped_h = st.host.read_u64(r.rcx as usize).unwrap_or(0);
        if !is_tracked_vyb_ped(st, ped_h) {
            return;
        }
        let scene_h = st.host.read_u64((r.rdx as usize).wrapping_add(0x08)).unwrap_or(0);
        let key = fnv1a_key(15, ped_h, scene_h, 0);
        emit_npc(
            st,
            key,
            format!("TaskEnterAnimScene ped=0x{ped_h:016X} scene_h=0x{scene_h:016X}"),
        );
    });
}

// ---------------------------------------------------------------------------
// v0.2.1 Low-level Bink open/attach pipeline (9 hooks)
// ---------------------------------------------------------------------------

unsafe extern "win64" fn before_bink_open_opts_1(regs_ptr: *mut RegsEx) {
    if regs_ptr.is_null() {
        return;
    }
    let r = unsafe { *regs_ptr };
    run_guarded(|st| {
        let rdx = r.rdx as usize;
        if rdx == 0 {
            return;
        }
        let s0 = read_cstr_lossy(&st.host, rdx);
        let s100 = read_cstr_lossy(&st.host, rdx.wrapping_add(0x100));
        let p298 = st.host.read_u64(rdx.wrapping_add(0x298)).unwrap_or(0);
        let s298 = if p298 != 0 {
            read_cstr_lossy(&st.host, p298 as usize)
        } else {
            String::new()
        };
        let vyb = is_vyb_str(&s0) || is_vyb_str(&s100) || is_vyb_str(&s298);
        let key = fnv1a_key(16, str_hash64(&s0), str_hash64(&s100), str_hash64(&s298));
        emit_tagged(
            st,
            key,
            if vyb { "[VYB!] [BINK-OPEN1] " } else { "[BINK-OPEN1] " },
            vyb,
            format!("s0='{s0}' s100='{s100}' s298='{s298}'"),
        );
    });
}

unsafe extern "win64" fn before_bink_open_opts_2(regs_ptr: *mut RegsEx) {
    if regs_ptr.is_null() {
        return;
    }
    let r = unsafe { *regs_ptr };
    run_guarded(|st| {
        let name = read_cstr_lossy(&st.host, r.r8 as usize);
        let flags = st.host.read_u32((r.rsp as usize).wrapping_add(0x28)).unwrap_or(0);
        let vyb = is_vyb_str(&name);
        let key = fnv1a_key(17, str_hash64(&name), flags as u64, 0);
        emit_tagged(
            st,
            key,
            if vyb { "[VYB!] [BINK-OPEN2] " } else { "[BINK-OPEN2] " },
            vyb,
            format!("name='{name}' flags=0x{flags:X}"),
        );
    });
}

unsafe extern "win64" fn before_bink_open_low1(regs_ptr: *mut RegsEx) {
    if regs_ptr.is_null() {
        return;
    }
    let r = unsafe { *regs_ptr };
    run_guarded(|st| {
        let rec = (
            r.rcx as u32,
            (r.rdx & 0xFF) as u8,
            r.r8 as i32,
            (r.r9 & 0xFF) as u8,
        );
        let tid = current_tid(st);
        if let Ok(mut map) = st.pending_bink_low1.try_lock() {
            let stack = map.entry(tid).or_default();
            if stack.len() < 4 {
                stack.push(rec);
            }
        }
    });
}

unsafe extern "win64" fn after_bink_open_low1(regs_ptr: *mut RegsEx) {
    if regs_ptr.is_null() {
        return;
    }
    let r = unsafe { *regs_ptr };
    run_guarded(|st| {
        let tid = current_tid(st);
        let pending = st
            .pending_bink_low1
            .try_lock()
            .ok()
            .and_then(|mut map| map.get_mut(&tid).and_then(|v| v.pop()));
        let Some((movie, a1, a2, a3)) = pending else {
            return;
        };
        let handle = r.rax as i32;
        let key = fnv1a_key(
            18,
            movie as u64,
            ((a1 as u64) << 16) | ((a3 as u64) << 8) | ((a2 as u32) as u64 & 0xFF),
            handle as u64,
        );
        emit_dedup(
            st,
            key,
            is_vyb_u32(movie),
            format!("BinkOpen_low1 movie=0x{movie:08X} a1={a1} a2={a2} a3={a3} -> handle={handle}"),
        );
    });
}

unsafe extern "win64" fn before_bink_open_low2(regs_ptr: *mut RegsEx) {
    if regs_ptr.is_null() {
        return;
    }
    let r = unsafe { *regs_ptr };
    run_guarded(|st| {
        let rcx = r.rcx as usize;
        let movie = st.host.read_u32(rcx).unwrap_or(0);
        let bypass = read_u8(&st.host, rcx.wrapping_add(0x2a)).unwrap_or(0);
        let tid = current_tid(st);
        if let Ok(mut map) = st.pending_bink_low2.try_lock() {
            let stack = map.entry(tid).or_default();
            if stack.len() < 4 {
                stack.push((movie, bypass));
            }
        }
    });
}

unsafe extern "win64" fn after_bink_open_low2(regs_ptr: *mut RegsEx) {
    if regs_ptr.is_null() {
        return;
    }
    let r = unsafe { *regs_ptr };
    run_guarded(|st| {
        let tid = current_tid(st);
        let pending = st
            .pending_bink_low2
            .try_lock()
            .ok()
            .and_then(|mut map| map.get_mut(&tid).and_then(|v| v.pop()));
        let Some((movie, bypass)) = pending else {
            return;
        };
        let handle = r.rax as i32;
        let key = fnv1a_key(19, movie as u64, bypass as u64, handle as u64);
        emit_dedup(
            st,
            key,
            is_vyb_u32(movie),
            format!("BinkOpen_low2 movie=0x{movie:08X} bypass={bypass} -> handle={handle}"),
        );
    });
}

unsafe extern "win64" fn before_attach_bink_ent_rt(regs_ptr: *mut RegsEx) {
    if regs_ptr.is_null() || IN_REPLAY_PIN_RT.load(Ordering::Acquire) {
        return;
    }
    let r = unsafe { *regs_ptr };
    run_guarded(|st| {
        let handle = r.rcx as i32;
        let model64 = read_entity_model64(&st.host, r.rdx as usize);
        let rt_hash = r.r8 as u32;
        let vyb = is_vyb_u64(model64) || is_vyb_u32(rt_hash);
        let key = fnv1a_key(20, model64, rt_hash as u64, handle as u64);
        emit_dedup(
            st,
            key,
            vyb,
            format!("AttachBinkEntRT handle={handle} model64=0x{model64:016X} rt=0x{rt_hash:08X}"),
        );
    });
}

unsafe extern "win64" fn before_attach_bink_ent(regs_ptr: *mut RegsEx) {
    if regs_ptr.is_null() || IN_REPLAY_PIN_RT.load(Ordering::Acquire) {
        return;
    }
    let r = unsafe { *regs_ptr };
    run_guarded(|st| {
        let handle = r.rcx as i32;
        let model64 = read_entity_model64(&st.host, r.rdx as usize);
        let vyb = is_vyb_u64(model64);
        let key = fnv1a_key(21, model64, handle as u64, 0);
        emit_dedup(
            st,
            key,
            vyb,
            format!("AttachBinkEnt handle={handle} model64=0x{model64:016X}"),
        );
    });
}

unsafe extern "win64" fn before_update_bink_on_ent(regs_ptr: *mut RegsEx) {
    if regs_ptr.is_null() || IN_REPLAY_PIN_RT.load(Ordering::Acquire) {
        return;
    }
    let r = unsafe { *regs_ptr };
    run_guarded(|st| {
        let model64 = read_entity_model64(&st.host, r.rcx as usize);
        let tex_rt = r.rdx as u32;
        let handle = r.r8 as i32;
        let vyb = is_vyb_u64(model64) || is_vyb_u32(tex_rt);
        let key = fnv1a_key(22, model64, tex_rt as u64, handle as u64);
        emit_dedup(
            st,
            key,
            vyb,
            format!("UpdateBinkOnEnt model64=0x{model64:016X} tex_rt=0x{tex_rt:08X} handle={handle}"),
        );
    });
}

unsafe extern "win64" fn before_queue_bink_media(regs_ptr: *mut RegsEx) {
    if regs_ptr.is_null() {
        return;
    }
    let r = unsafe { *regs_ptr };
    run_guarded(|st| {
        let a0 = r.rcx as u32;
        let a1 = r.rdx as u32;
        let a2 = r.r8 as u32;
        let vyb = is_vyb_u32(a0) || is_vyb_u32(a1) || is_vyb_u32(a2);
        let key = fnv1a_key(23, a0 as u64, a1 as u64, a2 as u64);
        emit_dedup(
            st,
            key,
            vyb,
            format!("QueueBinkMedia a0=0x{a0:08X} a1=0x{a1:08X} a2=0x{a2:08X}"),
        );
    });
}

unsafe extern "win64" fn before_prepare_movie_grp(regs_ptr: *mut RegsEx) {
    if regs_ptr.is_null() {
        return;
    }
    let r = unsafe { *regs_ptr };
    run_guarded(|st| {
        let grp = r.rdx as u32;
        let key = fnv1a_key(24, grp as u64, 0, 0);
        emit_dedup(st, key, false, format!("PrepareMovieGrp grp=0x{grp:08X}"));
    });
}

// ---------------------------------------------------------------------------
// v0.2.1 Ceiling boxes / Interior entity sets / Visual states / Prop vis (3)
// ---------------------------------------------------------------------------

unsafe extern "win64" fn before_activate_int_ent_set(regs_ptr: *mut RegsEx) {
    if regs_ptr.is_null() {
        return;
    }
    let r = unsafe { *regs_ptr };
    run_guarded(|st| {
        let int_id = r.rcx as i32;
        let set_hash = r.rdx as u32;
        let a2 = r.r8 as u32;
        let a3 = r.r9 as u32;
        let key = fnv1a_key(25, int_id as u64, set_hash as u64, ((a2 as u64) << 32) | (a3 as u64));
        emit_dedup(
            st,
            key,
            true,
            format!("ActivateIntEntSet int={int_id} set=0x{set_hash:08X} a2={a2} a3={a3}"),
        );
    });
}

unsafe extern "win64" fn before_update_visual_state(regs_ptr: *mut RegsEx) {
    if regs_ptr.is_null() {
        return;
    }
    let r = unsafe { *regs_ptr };
    run_guarded(|st| {
        let model64 = read_entity_model64(&st.host, r.rcx as usize);
        let a1 = r.rdx as u32;
        let a2 = r.r8 as u32;
        let a3 = r.r9 as u32;
        let vyb = is_vyb_u64(model64) || is_vyb_u32(a1) || is_vyb_u32(a2);
        let key = fnv1a_key(26, model64, a1 as u64, a2 as u64);
        emit_dedup(
            st,
            key,
            vyb,
            format!("UpdateVisualState model64=0x{model64:016X} a1=0x{a1:08X} a2=0x{a2:08X} a3=0x{a3:08X}"),
        );
    });
}

unsafe extern "win64" fn before_override_prop_vis_grp(regs_ptr: *mut RegsEx) {
    if regs_ptr.is_null() {
        return;
    }
    let r = unsafe { *regs_ptr };
    run_guarded(|st| {
        let grp = r.rcx as u32;
        let val = r.rdx as u32;
        let vyb = is_vyb_u32(grp);
        let key = fnv1a_key(27, grp as u64, val as u64, 0);
        emit_dedup(
            st,
            key,
            vyb,
            format!("OverridePropVisGrp grp=0x{grp:08X} val=0x{val:X}"),
        );
    });
}

unsafe extern "win64" fn before_force_prop_state(regs_ptr: *mut RegsEx) {
    if regs_ptr.is_null() {
        return;
    }
    let r = unsafe { *regs_ptr };
    run_guarded(|st| {
        let obj = r.rcx as usize;
        let state_hash = r.rdx as u32;
        if obj == 0 {
            return;
        }
        let ent = st.host.read_u64(obj.wrapping_add(0x08)).unwrap_or(0) & !0xFu64;
        let model64 = read_entity_model64(&st.host, ent as usize);
        if is_vyb_u64(model64) {
            let mut light_cnt: Option<u32> = None;
            let mut mesh_cnt: Option<u32> = None;
            let guid = st.host.read_u32((ent as usize).wrapping_add(0x9c)).unwrap_or(0);
            if guid != 0
                && !IN_REPLAY_PIN_RT.load(Ordering::Acquire)
                && let Some(call_win64) = st.call_win64
                && IN_REPLAY_PIN_RT
                    .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                    .is_ok()
            {
                let _guard = ReplayPinRtGuard;
                let g_args: [u64; 1] = [guid as u64];
                let mut lights_ptr: u64 = 0;
                let mut exc_l: u32 = 0;
                let ok_l = unsafe {
                    call_win64(
                        st.host.base + RVA_GET_ENTITY_LIGHTS_DATA,
                        g_args.as_ptr(),
                        g_args.len(),
                        &mut lights_ptr,
                        &mut exc_l,
                    )
                };
                if ok_l && exc_l == 0 && lights_ptr != 0 {
                    let lp = lights_ptr as usize;
                    light_cnt = st.host.read_u32(lp.wrapping_add(0x2c));
                    mesh_cnt = st.host.read_u32(lp.wrapping_add(0x3c));
                    mesh_emitter_pass(st, ent, "fixture", 3 ^ ((state_hash as u64) << 8), EmitterMode::Dump);
                    set_lighting_loadout(st, ent, guid, lp, state_hash);
                }
            }
            let key = fnv1a_key(36, model64, state_hash as u64, 0);
            let lights_str = match light_cnt {
                Some(n) => n.to_string(),
                None => "?".to_string(),
            };
            let meshes_str = match mesh_cnt {
                Some(n) => n.to_string(),
                None => "?".to_string(),
            };
            emit_dedup(
                st,
                key,
                true,
                format!("ForcePropState model64=0x{model64:016X} state=0x{state_hash:08X} lights={lights_str} meshes={meshes_str}"),
            );
        }
    });
}

// ---------------------------------------------------------------------------
// v0.2.1 Mission NPC / Population / Scenario Groups (3 hooks)
// ---------------------------------------------------------------------------

unsafe extern "win64" fn before_create_ped_wf(regs_ptr: *mut RegsEx) {
    if regs_ptr.is_null() {
        return;
    }
    let r = unsafe { *regs_ptr };
    run_guarded(|st| {
        let (x, y, z) = read_xyz(&st.host, r.rdx as usize).unwrap_or((0.0, 0.0, 0.0));
        let in_vyb = in_vyb_aabb(x, y, z);
        let rsp = r.rsp as usize;
        let rec = if in_vyb {
            PendingPed {
                in_vyb: true,
                ped_type: r.rcx as u32,
                x,
                y,
                z,
                heading: r.xmm_f32(2),
                with_flags: (r.r9 & 0xFF) as u8,
                u38: st.host.read_u64(rsp.wrapping_add(0x38)).unwrap_or(0),
                u50: st.host.read_u64(rsp.wrapping_add(0x50)).unwrap_or(0),
                u58: st.host.read_u32(rsp.wrapping_add(0x58)).unwrap_or(0),
            }
        } else {
            PendingPed {
                in_vyb: false,
                ped_type: 0,
                x: 0.0,
                y: 0.0,
                z: 0.0,
                heading: 0.0,
                with_flags: 0,
                u38: 0,
                u50: 0,
                u58: 0,
            }
        };
        let tid = current_tid(st);
        if let Ok(mut map) = st.pending_ped_wf.try_lock() {
            let stack = map.entry(tid).or_default();
            if stack.len() < 4 {
                stack.push(rec);
            }
        }
    });
}

unsafe extern "win64" fn after_create_ped_wf(regs_ptr: *mut RegsEx) {
    if regs_ptr.is_null() {
        return;
    }
    let r = unsafe { *regs_ptr };
    run_guarded(|st| {
        let tid = current_tid(st);
        let pending = st
            .pending_ped_wf
            .try_lock()
            .ok()
            .and_then(|mut map| map.get_mut(&tid).and_then(|v| v.pop()));
        let Some(p) = pending else {
            return;
        };
        if !p.in_vyb {
            return;
        }
        let ped_handle = r.rax;
        track_vyb_ped(st, ped_handle);
        let key = fnv1a_key(
            28,
            ped_handle,
            p.u38,
            ((p.x.to_bits() as u64) << 32) | (p.y.to_bits() as u64),
        );
        emit_npc(
            st,
            key,
            format!(
                "CreatePedWF ped=0x{ped_handle:016X} type={} pos=({:.2},{:.2},{:.2}) hdg={:.1} r9={} model_or_u38=0x{:016X} u50=0x{:016X} u58=0x{:08X}",
                p.ped_type, p.x, p.y, p.z, p.heading, p.with_flags, p.u38, p.u50, p.u58
            ),
        );
    });
}

unsafe extern "win64" fn before_set_scen_grp_en(regs_ptr: *mut RegsEx) {
    if regs_ptr.is_null() {
        return;
    }
    let r = unsafe { *regs_ptr };
    run_guarded(|st| {
        let grp = r.rcx as u32;
        let en = (r.rdx & 0xFF) as u8;
        let key = fnv1a_key(29, grp as u64, en as u64, 0);
        emit_tagged(
            st,
            key,
            "[POP] ",
            false,
            format!("SetScenGrpEn grp=0x{grp:08X} en={en}"),
        );
    });
}

unsafe extern "win64" fn before_shader_bind(regs_ptr: *mut RegsEx) {
    if regs_ptr.is_null() {
        return;
    }
    // Render-thread hot path: no locks, no allocation.
    let ent = unsafe { (*regs_ptr).rdx };
    if ent == 0 {
        return;
    }
    for (slot, hits) in BIND_CHILD.iter().zip(&BIND_HITS) {
        let cur = slot.load(Ordering::Relaxed);
        if cur == 0 {
            break;
        }
        if cur == ent {
            hits.fetch_add(1, Ordering::Relaxed);
            break;
        }
    }
}

/// Gives the club staircases their whole-staircase video mesh (see `STAIRS_FULL`).
unsafe extern "win64" fn before_create_mesh_child(regs_ptr: *mut RegsEx) {
    if regs_ptr.is_null() {
        return;
    }
    let src = unsafe { (*regs_ptr).r8 };
    if src == 0 || src & 7 != 0 {
        return;
    }
    // SAFETY: the callee dereferences this pointer unconditionally as its first action.
    let model = unsafe { (src as *const u64).read() };
    let Some(ix) = STAIRS_FULL.iter().position(|(vu, _)| *vu == model) else {
        return;
    };
    // The callee only reads the id through this pointer; the table is `'static`.
    unsafe { (*regs_ptr).r8 = &raw const STAIRS_FULL[ix].1 as u64 };
    run_guarded(|st| {
        emit_tagged(
            st,
            fnv1a_key(48, model, 0, 0),
            "[VYB-STAIRS] ",
            true,
            format!("mesh 0x{model:016X} -> 0x{:016X}", STAIRS_FULL[ix].1),
        );
    });
}

/// Runs on render jobs for every mesh light; must stay lock- and allocation-free.
unsafe extern "win64" fn before_build_light_instances(regs_ptr: *mut RegsEx) {
    if regs_ptr.is_null() {
        return;
    }
    let child = unsafe { (*regs_ptr).rdx };
    if child == 0 {
        return;
    }
    let tracked = VIDEO_MESH.iter().find(|v| {
        v.child.load(Ordering::Acquire) == child && v.seen_ms.load(Ordering::Acquire) != 0
    });
    let Some(v) = tracked else {
        if PARTY_SEEN_MS.load(Ordering::Relaxed) != 0 {
            run_guarded(|st| party_by_model(st, child as usize));
        }
        return;
    };
    let seen = v.seen_ms.load(Ordering::Acquire);
    run_guarded(|st| {
        if now_ms(st).saturating_sub(seen) > VIDEO_MESH_TTL_MS {
            return;
        }
        let c = child as usize;
        // `child` is the live draw argument; make sure the pool slot was not reused.
        if read_u8(&st.host, c + 0x30) != Some(0x0a)
            || st.host.read_u32(c + 0x9c).map(u64::from) != Some(v.guid.load(Ordering::Acquire))
        {
            return;
        }
        let n = st.host.read_u32(c + 0xf4).unwrap_or(0).min(256) as usize;
        let arr = st.host.read_u64(c + 0xf8).unwrap_or(0) as usize;
        let n_attr = st.host.read_u32(c + 0xe4).unwrap_or(0) as usize;
        let attrs = st.host.read_u64(c + 0xe8).unwrap_or(0) as usize;
        if arr == 0 || arr & 3 != 0 {
            return;
        }
        let led = v.led.load(Ordering::Acquire);
        let party = led & 0xff00_0000 == LED_PALETTE;
        let led_rgba = led_color(led, now_ms(st));
        let gain = f32::from_bits(VIDEO_GAIN.load(Ordering::Relaxed));
        for ei in 0..n {
            let em = arr + ei * EMITTER_STRIDE;
            let Some(color) = st.host.read_u32(em + EM_COLOR) else { return };
            if led != 0 && !party {
                // SAFETY: as below.
                unsafe { ((em + EM_COLOR) as *mut u32).write_volatile(led_rgba) };
            } else if !party && color & 0x00ff_ffff == 0 {
                // SAFETY: just read above; the engine rewrites this heap array itself every frame.
                unsafe { ((em + EM_COLOR) as *mut u32).write_volatile(0xffff_ffff) };
            }
            let attr = (attrs != 0 && ei < n_attr)
                .then(|| st.host.read_u64(attrs + ei * 8))
                .flatten()
                .filter(|a| *a != 0);
            // Emissive-only surfaces (stairs) need the authored intensity (1000-2000). For
            // light-casting screens the light record already carries it: the emitter is a 1.0 factor.
            let casts_light = attr
                .and_then(|a| st.host.read_u32(a as usize + ATTR_FLAGS))
                .is_some_and(|f| f & ATTRF_EMISSIVE_ONLY == 0);
            if party {
                // SAFETY: as above.
                unsafe { ((em + EM_COLOR) as *mut u32).write_volatile(led_rgba) };
            }
            let authored = attr
                .and_then(|a| {
                    if casts_light {
                        Some(1.0f32.to_bits())
                    } else {
                        st.host.read_u32(a as usize + ATTR_INTENSITY)
                    }
                })
                .map(f32::from_bits)
                .filter(|i| i.is_finite() && *i > 0.0 && *i <= 100_000.0);
            let gain = if led == 0 {
                gain
            } else if party && casts_light {
                f32::from_bits(SCREEN_TUNE.load(Ordering::Relaxed))
                    * PARTY_SCREEN_GAIN.load(Ordering::Relaxed) as f32
                    / 100.0
            } else if party {
                gain * PARTY_GAIN.load(Ordering::Relaxed) as f32 / 100.0
            } else if authored.is_some_and(|i| i >= 1000.0) {
                LED_PANEL_GAIN.load(Ordering::Relaxed) as f32 / 100.0
            } else {
                LED_STRIP_GAIN.load(Ordering::Relaxed) as f32 / 100.0
            };
            if party && let Some(a) = attr {
                let tint = (led & LED_PALETTE_SPO == 0).then_some(led_rgba);
                if let Some(i) = party_attr(st, a as usize, tint, gain, None) {
                    // The light record of a light-casting screen already carries the intensity.
                    let i = if casts_light { 1.0 } else { i };
                    unsafe { ((em + EM_INTENSITY) as *mut u32).write_volatile(i.to_bits()) };
                }
                continue;
            }
            if let Some(i) = authored {
                unsafe { ((em + EM_INTENSITY) as *mut u32).write_volatile((i * gain).to_bits()) };
            }
        }
        v.fixes.fetch_add(1, Ordering::Relaxed);
    });
}

unsafe extern "win64" fn before_set_amb_spawn_grp_act(regs_ptr: *mut RegsEx) {
    if regs_ptr.is_null() {
        return;
    }
    let r = unsafe { *regs_ptr };
    run_guarded(|st| {
        let idx = r.rcx as i32;
        let en = (r.rdx & 0xFF) as u8;
        let key = fnv1a_key(30, idx as u64, en as u64, 0);
        emit_tagged(
            st,
            key,
            "[POP] ",
            false,
            format!("SetAmbSpawnGrpAct idx={idx} en={en}"),
        );
    });
}

// ---------------------------------------------------------------------------
// Background writer thread & shutdown flush
// ---------------------------------------------------------------------------

fn drain_to_file(st: &State) {
    let Some(path) = capture_log() else { return };
    let lines: Vec<String> = match st.queue.lock() {
        Ok(mut q) => q.drain(..).collect(),
        Err(_) => return,
    };
    if lines.is_empty() {
        return;
    }
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(mut f) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        for line in lines {
            let _ = writeln!(f, "{line}");
        }
        let _ = f.flush();
    }
}

fn spawn_writer() {
    let _ = thread::Builder::new()
        .name("vyb-capture-log".into())
        .spawn(|| {
            while !SHUTDOWN_FLAG.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(250));
                if let Some(st) = STATE.get() {
                    drain_to_file(st);
                }
            }
            if let Some(st) = STATE.get() {
                let dropped = DROPPED_EVENTS.load(Ordering::Relaxed);
                let tracked = st.vyb_peds.try_lock().map(|s| s.len()).unwrap_or(0);
                push_line(
                    st,
                    format!("--- club-vyb-screens v{VERSION} shutdown (tracked_peds={tracked} dropped={dropped}) ---"),
                    false,
                );
                drain_to_file(st);
            }
        });
}

extern "C" fn on_shutdown() {
    let _ = catch_unwind(|| {
        HOOK_GATE.store(0, Ordering::Relaxed);
        SHUTDOWN_FLAG.store(true, Ordering::Relaxed);
        if let Some(st) = STATE.get() {
            let dropped = DROPPED_EVENTS.load(Ordering::Relaxed);
            let tracked = st.vyb_peds.try_lock().map(|s| s.len()).unwrap_or(0);
            push_line(
                st,
                format!("--- club-vyb-screens v{VERSION} shutdown flush (tracked_peds={tracked} dropped={dropped}) ---"),
                true,
            );
            drain_to_file(st);
        }
    });
}

// ---------------------------------------------------------------------------
// PengVIn ABI v2 entry point
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub unsafe extern "C" fn pengvin_mod_v2(
    session: &Session,
    _ini_path: *const c_char,
    install: &mut Install,
    listeners: &mut Listeners,
) -> bool {
    let res = catch_unwind(AssertUnwindSafe(|| {
        if session.major != 2 || (session.size as usize) < std::mem::size_of::<Host>() + 8 {
            return false;
        }
        let host = session.host;
        if (host.image_size, host.timestamp) != GAME_BUILD {
            host.log("club-vyb-screens: this is not game version 1.0.2.1, the plugin stays off");
            return false;
        }
        let has_host_ext = (session.size as usize) >= 432;
        let win32_tid = has_host_ext.then_some(session.host_ext.win32_tid);
        let call_win64 = has_host_ext.then_some(session.host_ext.call_win64);
        let is_readable = has_host_ext.then_some(session.host_ext.is_readable);

        let _ = STATE.set(State {
            host,
            win32_tid,
            write: has_host_ext.then_some(session.host_ext.write),
            emitter_orig: Mutex::new(HashMap::new()),
            call_win64,
            is_readable,
            start: Instant::now(),
            dedup: Mutex::new(HashSet::new()),
            queue: Mutex::new(VecDeque::new()),
            vyb_peds: Mutex::new(HashSet::new()),
            bink_attached_pins: Mutex::new(HashMap::new()),
            pin_rt_slots: Mutex::new(HashMap::new()),
            pending_bink: Mutex::new(HashMap::new()),
            pending_bink_low1: Mutex::new(HashMap::new()),
            pending_bink_low2: Mutex::new(HashMap::new()),
            pending_pin_closest: Mutex::new(HashMap::new()),
            pending_pin_guid: Mutex::new(HashMap::new()),
            pending_ped: Mutex::new(HashMap::new()),
            pending_ped_wf: Mutex::new(HashMap::new()),
        });
        let Some(st) = STATE.get() else {
            return false;
        };

        push_line(
            st,
            format!(
                "=== club-vyb-screens v{VERSION} init base=0x{:X} image_size=0x{:X} ts=0x{:X} host_ext={} ===",
                host.base, host.image_size, host.timestamp, has_host_ext
            ),
            false,
        );

        let base = host.base;
        let mut ok_count = 0usize;
        let specs: [(&str, usize, &[u8], Option<abi::CallbackEx>, Option<abi::CallbackEx>); 35] = [
            ("BlipPlace", RVA_BLIP_PLACE, &PRO_BLIP_PLACE, Some(before_blip_place), Some(after_blip_place)),
            ("SetPinRT_core", RVA_SET_PIN_RT_CORE, &PRO_SET_PIN_RT_CORE, Some(before_set_pin_rt_core), None),
            ("SetBinkHash", RVA_SET_BINK_HASH, &PRO_SET_BINK_HASH, Some(before_set_bink_hash), Some(after_set_bink_hash)),
            ("UpdateBinkMapEnt", RVA_UPDATE_BINK_MAP_ENT, &PRO_UPDATE_BINK_MAP_ENT, Some(before_update_bink_map_ent), None),
            ("UpdateBinkModel", RVA_UPDATE_BINK_MODEL, &PRO_UPDATE_BINK_MODEL, Some(before_update_bink_model), None),
            ("PinClosest", RVA_PIN_CLOSEST, &PRO_PIN_CLOSEST, Some(before_pin_closest), Some(after_pin_closest)),
            ("PinByGuid", RVA_PIN_BY_GUID, &PRO_PIN_BY_GUID, Some(before_pin_by_guid), Some(after_pin_by_guid)),
            ("SetLightsGrpState", RVA_SET_LIGHTS_GRP_STATE, &PRO_SET_LIGHTS_GRP_STATE, Some(before_set_lights_grp_state), None),
            ("CreatePed_univ", RVA_CREATE_PED_UNIV, &PRO_CREATE_PED_UNIV, Some(before_create_ped), Some(after_create_ped)),
            ("TaskScenAtPos_in", RVA_TASK_SCEN_AT_POS, &PRO_TASK_SCEN_AT_POS, Some(before_task_scen_at_pos), None),
            ("TaskScenInPlaceH_in", RVA_TASK_SCEN_IN_PLACE_H, &PRO_TASK_SCEN_IN_PLACE_H, Some(before_task_scen_in_place_h), None),
            ("TaskScenInPlace_in", RVA_TASK_SCEN_IN_PLACE, &PRO_TASK_SCEN_IN_PLACE, Some(before_task_scen_in_place), None),
            ("TaskUseScenPt_in", RVA_TASK_USE_SCEN_PT, &PRO_TASK_USE_SCEN_PT, Some(before_task_use_scen_pt), None),
            ("PlayScriptedAnim_in", RVA_PLAY_SCRIPTED_ANIM, &PRO_PLAY_SCRIPTED_ANIM, Some(before_play_scripted_anim), None),
            ("CreateAnimScene_in", RVA_CREATE_ANIM_SCENE, &PRO_CREATE_ANIM_SCENE, Some(before_create_anim_scene), None),
            ("TaskEnterAnimScene_in", RVA_TASK_ENTER_ANIM_SCENE, &PRO_TASK_ENTER_ANIM_SCENE, Some(before_task_enter_anim_scene), None),
            ("BinkOpenOpts1", RVA_BINK_OPEN_OPTS_1, &PRO_BINK_OPEN_OPTS_1, Some(before_bink_open_opts_1), None),
            ("BinkOpenOpts2", RVA_BINK_OPEN_OPTS_2, &PRO_BINK_OPEN_OPTS_2, Some(before_bink_open_opts_2), None),
            ("BinkOpen_low1", RVA_BINK_OPEN_LOW1, &PRO_BINK_OPEN_LOW1, Some(before_bink_open_low1), Some(after_bink_open_low1)),
            ("BinkOpen_low2", RVA_BINK_OPEN_LOW2, &PRO_BINK_OPEN_LOW2, Some(before_bink_open_low2), Some(after_bink_open_low2)),
            ("AttachBinkEntRT", RVA_ATTACH_BINK_ENT_RT, &PRO_ATTACH_BINK_ENT_RT, Some(before_attach_bink_ent_rt), None),
            ("AttachBinkEnt", RVA_ATTACH_BINK_ENT, &PRO_ATTACH_BINK_ENT, Some(before_attach_bink_ent), None),
            ("UpdateBinkOnEnt", RVA_UPDATE_BINK_ON_ENT, &PRO_UPDATE_BINK_ON_ENT, Some(before_update_bink_on_ent), None),
            ("QueueBinkMedia", RVA_QUEUE_BINK_MEDIA, &PRO_QUEUE_BINK_MEDIA, Some(before_queue_bink_media), None),
            ("PrepareMovieGrp", RVA_PREPARE_MOVIE_GRP, &PRO_PREPARE_MOVIE_GRP, Some(before_prepare_movie_grp), None),
            ("ActivateIntEntSet", RVA_ACTIVATE_INT_ENT_SET, &PRO_ACTIVATE_INT_ENT_SET, Some(before_activate_int_ent_set), None),
            ("UpdateVisualState", RVA_UPDATE_VISUAL_STATE, &PRO_UPDATE_VISUAL_STATE, Some(before_update_visual_state), None),
            ("OverridePropVisGrp", RVA_OVERRIDE_PROP_VIS_GRP, &PRO_OVERRIDE_PROP_VIS_GRP, Some(before_override_prop_vis_grp), None),
            ("CreatePedWF", RVA_CREATE_PED_WITH_FLAGS, &PRO_CREATE_PED_WITH_FLAGS, Some(before_create_ped_wf), Some(after_create_ped_wf)),
            ("SetScenGrpEn", RVA_SET_SCEN_GRP_EN_HASH, &PRO_SET_SCEN_GRP_EN_HASH, Some(before_set_scen_grp_en), None),
            ("SetAmbSpawnGrpAct", RVA_SET_AMB_SPAWN_GRP_ACT, &PRO_SET_AMB_SPAWN_GRP_ACT, Some(before_set_amb_spawn_grp_act), None),
            ("ForcePropState", RVA_FORCE_PROP_STATE, &PRO_FORCE_PROP_STATE, Some(before_force_prop_state), None),
            ("ShaderBind", RVA_SHADER_BIND, &PRO_SHADER_BIND, Some(before_shader_bind), None),
            ("CreateMeshChild", RVA_CREATE_MESH_CHILD, &PRO_CREATE_MESH_CHILD, Some(before_create_mesh_child), None),
            ("BuildLightInst", RVA_BUILD_LIGHT_INSTANCES, &PRO_BUILD_LIGHT_INSTANCES, Some(before_build_light_instances), None),
        ];

        let mut summary = String::new();
        for (name, rva, expected, before, after) in specs {
            let ok = unsafe { install.entry_ex(base + rva, expected, before, after, Some(&HOOK_GATE)) };
            if ok {
                ok_count += 1;
            }
            use std::fmt::Write;
            let _ = write!(&mut summary, " {name}={}", if ok { "OK" } else { "SKIP" });
        }

        let header = format!(
            "club-vyb-screens v{VERSION}: installed {ok_count}/{} hooks |{summary}",
            specs.len()
        );
        push_line(st, header, true);
        drain_to_file(st);

        if ok_count == 0 {
            HOOK_GATE.store(0, Ordering::Relaxed);
            return false;
        }

        spawn_writer();
        listeners.shutdown = Some(on_shutdown);
        true
    }));
    res.unwrap_or(false)
}
