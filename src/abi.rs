//! The parts of PengVIn's mod interface (`pengvin-mod`, ABI 1.x) in use here. All of them exist since ABI 1.2.
pub use pengvin_mod::hooks::{HookCallback, Regs as RegsEx};
use pengvin_mod::{LogLevel, hooks::Memory};

/// Where the game is in memory, guarded reads from it, and the log.
#[derive(Clone, Copy)]
pub struct Host {
    pub base: usize,
    pub image_size: u32,
    pub timestamp: u32,
    memory: Memory,
    api: pengvin_mod::Host,
}

impl Host {
    pub fn new(api: pengvin_mod::Host) -> Self {
        Self {
            base: api.title_base(),
            image_size: api.title_image_size(),
            timestamp: api.title_timestamp(),
            memory: api.memory(),
            api,
        }
    }

    #[inline]
    pub fn read(&self, address: usize, out: &mut [u8]) -> bool {
        address != 0 && !out.is_empty() && self.memory.read(address, out)
    }

    pub fn read_u32(&self, address: usize) -> Option<u32> {
        let mut b = [0u8; 4];
        self.read(address, &mut b).then(|| u32::from_le_bytes(b))
    }

    #[inline]
    pub fn read_u64(&self, address: usize) -> Option<u64> {
        let mut b = [0u8; 8];
        self.read(address, &mut b).then(|| u64::from_le_bytes(b))
    }

    pub fn log(&self, line: &str) {
        self.api.log(LogLevel::Info, line);
    }
}
