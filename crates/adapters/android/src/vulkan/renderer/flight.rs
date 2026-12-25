//! What a frame needs of its own while the GPU draws it. There are two, which
//! change places at each submit, so the next frame may be made meanwhile.
//!
//! The processor writes only to the buffers of `now`, after `settle`. What the
//! frames share they only read, or the queue orders it: the image of the
//! texts by its barriers, and the depth of a scene by the dependency of its
//! pass. To destroy anything, wait for the device.

use super::scene::HostBuffer;
use super::{
    CommandBufferAllocateInfo, FenceCreateInfo, Handle, NULL, OK, QueryPoolCreateInfo, Renderer,
    SemaphoreCreateInfo, WAIT_NS, vkAllocateCommandBuffers, vkCmdResetQueryPool,
    vkCmdWriteTimestamp, vkCreateFence, vkCreateQueryPool, vkCreateSemaphore, vkDestroyFence,
    vkDestroyQueryPool, vkDestroySemaphore, vkGetFenceStatus, vkGetQueryPoolResults,
    vkWaitForFences,
};

// `VkPipelineStageFlagBits` and `VkQueryResultFlagBits`.
const TOP: u32 = 0x1;
const BOTTOM: u32 = 0x2000;
const BITS_64: u32 = 0x1;

pub(super) struct Flight {
    pub(super) commands: Handle,
    pub(super) image_ready: Handle,
    /// The GPU ended the frame.
    pub(super) done: Handle,
    /// When the GPU began and ended it. Null when it has no clock.
    pub(super) clock: Handle,
    pub(super) timed: bool,
    /// They grow with the frames.
    pub(super) quads: Option<HostBuffer>,
    pub(super) texts: Option<HostBuffer>,
    pub(super) instances: Option<HostBuffer>,
}

impl Flight {
    pub(super) const NONE: Self = Self {
        commands: NULL,
        image_ready: NULL,
        done: NULL,
        clock: NULL,
        timed: false,
        quads: None,
        texts: None,
        instances: None,
    };

    fn has_sync(&self) -> bool {
        !(self.image_ready.is_null() || self.done.is_null())
    }

    pub(super) fn is_ready(&self) -> bool {
        !self.commands.is_null() && self.has_sync()
    }
}

impl Renderer {
    /// The commands of both frames and of the uploads.
    // SAFETY: called on the render thread, which owns every handle; `pool` is
    // live, and has no other commands.
    pub(super) unsafe fn make_commands(&mut self, pool: Handle) -> bool {
        let info = CommandBufferAllocateInfo {
            s_type: 40,
            next: std::ptr::null(),
            command_pool: pool,
            level: 0,
            count: 3,
        };
        let mut made = [NULL; 3];
        // SAFETY: as this function, with room for the three.
        if unsafe { vkAllocateCommandBuffers(self.device, &info, made.as_mut_ptr()) } != OK {
            return false;
        }
        [
            self.now.commands,
            self.before.commands,
            self.upload_commands,
        ] = made;
        true
    }

    // SAFETY: as `make_commands`.
    pub(super) unsafe fn make_sync(&mut self) -> bool {
        if self.now.has_sync() && self.before.has_sync() {
            return true;
        }
        // SAFETY: as this function; a half made one is destroyed.
        unsafe {
            self.drop_sync();
            let (device, bits) = (self.device, self.clock_bits);
            let made = [&mut self.now, &mut self.before].into_iter().all(|flight| {
                flight.image_ready = semaphore(device);
                flight.done = ended_fence(device);
                // A frame goes without it.
                flight.clock = clock(device, bits);
                flight.has_sync()
            });
            if !made {
                self.drop_sync();
            }
            made
        }
    }

    // SAFETY: as `make_commands`, once the device is idle.
    pub(super) unsafe fn drop_sync(&mut self) {
        for flight in [&mut self.now, &mut self.before] {
            // SAFETY: as this function; a null handle is ignored.
            unsafe {
                vkDestroySemaphore(self.device, flight.image_ready, std::ptr::null());
                vkDestroyFence(self.device, flight.done, std::ptr::null());
                vkDestroyQueryPool(self.device, flight.clock, std::ptr::null());
            }
            flight.image_ready = NULL;
            flight.done = NULL;
            flight.clock = NULL;
            flight.timed = false;
        }
    }

    /// Waits until the GPU reads nothing of `now`. `false` when it takes more
    /// than a second: then nothing may be used again.
    // SAFETY: as `make_commands`.
    pub(super) unsafe fn settle(&self) -> bool {
        // SAFETY: as this function.
        unsafe { self.ended(&self.now) }
    }

    /// As `settle`, for both frames.
    // SAFETY: as `make_commands`.
    pub(super) unsafe fn settle_both(&self) -> bool {
        // SAFETY: as this function.
        unsafe { self.ended(&self.now) && self.ended(&self.before) }
    }

    // SAFETY: as `make_commands`.
    unsafe fn ended(&self, flight: &Flight) -> bool {
        // SAFETY: as this function.
        !flight.done.is_null()
            && unsafe { vkWaitForFences(self.device, 1, &flight.done, 1, WAIT_NS) } == OK
    }

    // SAFETY: as `make_commands`; `now` has a clock and records, outside
    // of a pass.
    pub(super) unsafe fn start_clock(&self) {
        let (commands, clock) = (self.now.commands, self.now.clock);
        // SAFETY: as this function.
        unsafe {
            vkCmdResetQueryPool(commands, clock, 0, 2);
            vkCmdWriteTimestamp(commands, TOP, clock, 0);
        }
    }

    // SAFETY: as `start_clock`, after it.
    pub(super) unsafe fn stop_clock(&self) {
        let (commands, clock) = (self.now.commands, self.now.clock);
        // SAFETY: as this function.
        unsafe { vkCmdWriteTimestamp(commands, BOTTOM, clock, 1) };
    }

    /// The milliseconds that the GPU took for the frame that had the place of
    /// `now`.
    // SAFETY: as `make_commands`, after `settle`.
    pub(super) unsafe fn gpu_time(&self) -> Option<f32> {
        if !self.now.timed {
            return None;
        }
        let mut at = [0u64; 2];
        // SAFETY: as this function; the two times of 64 bits have their room.
        let read = unsafe {
            vkGetQueryPoolResults(
                self.device,
                self.now.clock,
                0,
                2,
                size_of_val(&at),
                at.as_mut_ptr().cast(),
                8,
                BITS_64,
            )
        };
        let unused = 64 - self.clock_bits.clamp(1, 64);
        let ticks = (at[1].wrapping_sub(at[0]) << unused) >> unused;
        (read == OK).then_some(ticks as f32 * self.tick)
    }

    /// Whether the GPU has already ended the frame before.
    // SAFETY: as `make_commands`.
    pub(super) unsafe fn is_idle(&self) -> bool {
        // SAFETY: as this function.
        unsafe { vkGetFenceStatus(self.device, self.before.done) == OK }
    }
}

// SAFETY: `device` is live.
unsafe fn semaphore(device: Handle) -> Handle {
    let info = SemaphoreCreateInfo {
        s_type: 9,
        next: std::ptr::null(),
        flags: 0,
    };
    let mut made = NULL;
    // SAFETY: as this function.
    let result = unsafe { vkCreateSemaphore(device, &info, std::ptr::null(), &mut made) };
    if result == OK { made } else { NULL }
}

/// The first wait for it passes.
// SAFETY: `device` is live.
unsafe fn ended_fence(device: Handle) -> Handle {
    let info = FenceCreateInfo {
        s_type: 8,
        next: std::ptr::null(),
        flags: 1,
    };
    let mut made = NULL;
    // SAFETY: as this function.
    let result = unsafe { vkCreateFence(device, &info, std::ptr::null(), &mut made) };
    if result == OK { made } else { NULL }
}

// SAFETY: `device` is live.
unsafe fn clock(device: Handle, bits: u32) -> Handle {
    if bits == 0 {
        return NULL;
    }
    let info = QueryPoolCreateInfo {
        s_type: 11,
        next: std::ptr::null(),
        flags: 0,
        kind: 2,
        count: 2,
        statistics: 0,
    };
    let mut made = NULL;
    // SAFETY: as this function.
    let result = unsafe { vkCreateQueryPool(device, &info, std::ptr::null(), &mut made) };
    if result == OK { made } else { NULL }
}
