//! Exact C-ABI mirror of PengVIn's `pengvin-mod` crate (ABI 2.5).
//! Offsets and sizes are pinned at compile time to match `pengvin-mod/src/{lib,hooks,session}.rs`.

use std::ffi::{c_char, c_void};
use std::mem::{offset_of, size_of};
use std::sync::atomic::AtomicU64;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Host {
    pub base: usize,
    pub image_size: u32,
    pub timestamp: u32,
    pub context: usize,
    read: unsafe extern "C" fn(usize, *mut u8, usize) -> bool,
    log: unsafe extern "C" fn(usize, *const u8, usize),
    show: unsafe extern "C" fn(usize, *const c_void),
}

// SAFETY: Host function pointers are guaranteed thread-safe by pengvin-mod ABI.
unsafe impl Send for Host {}
unsafe impl Sync for Host {}

impl Host {
    #[inline]
    pub fn read(&self, address: usize, out: &mut [u8]) -> bool {
        if address == 0 || out.is_empty() {
            return false;
        }
        unsafe { (self.read)(address, out.as_mut_ptr(), out.len()) }
    }

    #[inline]
    pub fn read_u32(&self, address: usize) -> Option<u32> {
        let mut b = [0u8; 4];
        self.read(address, &mut b).then(|| u32::from_le_bytes(b))
    }

    #[inline]
    pub fn read_u64(&self, address: usize) -> Option<u64> {
        let mut b = [0u8; 8];
        self.read(address, &mut b).then(|| u64::from_le_bytes(b))
    }

    #[inline]
    pub fn read_f32(&self, address: usize) -> Option<f32> {
        self.read_u32(address).map(f32::from_bits)
    }

    #[inline]
    pub fn log(&self, line: &str) {
        unsafe { (self.log)(self.context, line.as_ptr(), line.len()) }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct RegsEx {
    pub xmm: [[u8; 16]; 16],
    pub rsp: u64,
    pub r15: u64,
    pub r14: u64,
    pub r13: u64,
    pub r12: u64,
    pub rbp: u64,
    pub rdi: u64,
    pub rsi: u64,
    pub rbx: u64,
    pub r11: u64,
    pub r10: u64,
    pub r9: u64,
    pub r8: u64,
    pub rdx: u64,
    pub rcx: u64,
    pub rax: u64,
    pub flags: u64,
    pub ret: u64,
}

impl RegsEx {
    #[inline]
    pub fn xmm_f32(&self, idx: usize) -> f32 {
        let bytes = self.xmm[idx];
        f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
    }
}

pub type CallbackEx = unsafe extern "win64" fn(*mut RegsEx);

#[repr(C)]
#[derive(Clone, Copy)]
pub struct HookEx {
    pub size: u32,
    pub before: Option<CallbackEx>,
    pub after: Option<CallbackEx>,
    pub gate: *const u64,
    pub call_target: usize,
    pub skippable: bool,
}

pub type Stage =
    unsafe extern "C" fn(*mut c_void, usize, *const u8, usize, *const u8, *const c_void) -> bool;
pub type StageEx =
    unsafe extern "C" fn(*mut c_void, usize, *const u8, usize, *const HookEx) -> bool;

#[repr(C)]
pub struct Install {
    context: *mut c_void,
    stage: Stage,
    stage_ex: Option<StageEx>,
}

impl Install {
    /// # Safety
    /// Target prologue bytes must be whole sequential instructions matching `expected`.
    pub unsafe fn entry_ex(
        &mut self,
        address: usize,
        expected: &[u8],
        before: Option<CallbackEx>,
        after: Option<CallbackEx>,
        gate: Option<&AtomicU64>,
    ) -> bool {
        let Some(stage_ex) = self.stage_ex else {
            return false;
        };
        let hook = HookEx {
            size: size_of::<HookEx>() as u32,
            before,
            after,
            gate: gate.map_or(std::ptr::null(), |g| g.as_ptr()),
            call_target: 0,
            skippable: false,
        };
        unsafe { stage_ex(self.context, address, expected.as_ptr(), expected.len(), &hook) }
    }
}

#[repr(C)]
#[derive(Default)]
pub struct Callbacks {
    pub reload: Option<extern "C" fn()>,
    pub keys: Option<unsafe extern "C" fn(*const u8, usize)>,
    pub captures: Option<extern "C" fn(u8) -> bool>,
    pub pad: Option<extern "C" fn(u32, f32, f32) -> u32>,
    pub wheel: Option<extern "C" fn(i32) -> bool>,
}

#[repr(C)]
#[derive(Default)]
pub struct Listeners {
    pub size: u32,
    pub input: Callbacks,
    pub tick: Option<extern "C" fn(u32, f64, bool)>,
    pub shutdown: Option<extern "C" fn()>,
    pub gamepad: Option<extern "C" fn(u32, bool, [u8; 28]) -> u32>,
    pub mouse: Option<extern "C" fn(u8, i32, i32, i32) -> bool>,
    pub overlay: Option<extern "C" fn(*const c_void)>,
    pub gamepad_mut: Option<extern "C" fn(u32, bool, *mut [u8; 28]) -> u32>,
}

#[derive(Clone, Copy)]
#[repr(C)]
pub struct HostExt {
    pub write: unsafe extern "C" fn(usize, *const u8, usize) -> bool,
    pub is_readable: extern "C" fn(usize, usize) -> bool,
    pub call_win64:
        unsafe extern "C" fn(usize, *const u64, usize, *mut u64, *mut u32) -> bool,
    pub find_pattern: unsafe extern "C" fn(usize, usize, *const u8, usize) -> usize,
    pub title_tls_block: extern "C" fn() -> usize,
    pub win32_tid: extern "C" fn() -> u32,
}

unsafe impl Send for HostExt {}
unsafe impl Sync for HostExt {}

/// Exact layout prefix of `pengvin_mod::session::Session` through `host_ext` (`0x1b0` bytes).
#[derive(Clone, Copy)]
#[repr(C)]
pub struct Session {
    pub size: u32,
    pub major: u16,
    pub minor: u16,
    pub host: Host,               // offset 8, size 48
    pub resolve: *const c_void,   // offset 56
    pub invoke: *const c_void,    // offset 64
    pub focus: *const c_void,     // offset 72
    pub audio: [u8; 40],          // offset 80
    pub data_dir: *const c_char,  // offset 120
    pub events: [u8; 32],         // offset 128
    pub streams: [u8; 48],        // offset 160
    pub apu: [u8; 24],            // offset 208
    pub natives_ext: [u8; 24],    // offset 232
    pub fibers: [u8; 32],         // offset 256
    pub input_ext: [u8; 48],      // offset 288
    pub draw2d: [u8; 48],         // offset 336
    pub host_ext: HostExt,        // offset 384, size 48
}

// Compile-time ABI layout pins mirroring pengvin-mod tests.
const _: () = {
    assert!(size_of::<RegsEx>() == 0x190);
    assert!(offset_of!(RegsEx, rsp) == 0x100);
    assert!(offset_of!(RegsEx, r11) == 0x148);
    assert!(offset_of!(RegsEx, rcx) == 0x170);
    assert!(offset_of!(RegsEx, rax) == 0x178);
    assert!(size_of::<HookEx>() == 0x30);
    assert!(size_of::<Host>() == 48);
    assert!(offset_of!(Session, host) == 8);
    assert!(offset_of!(Session, host_ext) == 384);
    assert!(size_of::<HostExt>() == 48);
    assert!(offset_of!(Session, host_ext) + size_of::<HostExt>() == 432);
    assert!(offset_of!(Listeners, shutdown) == 56);
    assert!(size_of::<Listeners>() == 96);
};
