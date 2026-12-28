//! What the renderer does after a failure: one more try, or the Java painter.
//! A try costs a stop of up to a second, so failures that go on must end in Java.

use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Cause {
    /// The surface of the window is lost.
    Surface,
    /// A frame did not end in time.
    Late,
    Memory,
    /// The device is lost, and with it all that was made with it.
    Device,
    Other,
}

impl Cause {
    /// Whether the next window may bring it back with no new request, as a
    /// program asks only at its start.
    pub(crate) fn may_pass(self) -> bool {
        self != Self::Other
    }

    /// Whether a new window does not make it good by itself.
    pub(crate) fn outlives_window(self) -> bool {
        matches!(self, Self::Device | Self::Memory)
    }
}

/// Why a call of Vulkan failed, by its name and its `VkResult`.
pub(crate) fn cause(call: &str, result: i32) -> Cause {
    match (call, result) {
        // The second one is what Android gives for a new surface when its side
        // of the window is gone (`api_connect` fails).
        (_, -1000000000 | -1000000001) => Cause::Surface,
        ("vkWaitForFences", 2) => Cause::Late,
        // Of the processor, the GPU, a map, too many (each buffer and image has
        // a memory of its own) and the pool of the descriptors.
        (_, -1 | -2 | -5 | -10 | -12 | -1000069000) => Cause::Memory,
        (_, -4) => Cause::Device,
        _ => Cause::Other,
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Step {
    /// A new surface and swapchain, with the caches as they are.
    Surface,
    /// As `Surface`, after the images, texts and meshes are freed.
    Caches,
    /// Everything again, from the device on.
    Device,
    GiveUp,
}

#[derive(Debug, Clone, Copy)]
struct Try {
    /// Since any one start.
    at: Duration,
    /// Those presented since then.
    frames: u32,
}

/// What was tried before. A failure is the second in a row, and gives up, when
/// no frame came after the try, or few did in a short time.
#[derive(Debug, Default)]
pub(crate) struct Recovery {
    retried: Option<Try>,
    renewed: Option<Try>,
    /// A failure of these tries in a row may pass.
    may_pass: bool,
}

impl Recovery {
    const APART: Duration = Duration::from_secs(if cfg!(feature = "faults") { 1 } else { 10 });
    const GOOD: u32 = 60;

    pub(crate) fn step(&mut self, cause: Cause, now: Duration) -> Step {
        let apart = |it: Try| it.frames > 0 && now >= it.at + Self::APART;
        let over = |it: Try| it.frames >= Self::GOOD || apart(it);
        if self.retried.is_none_or(over) && self.renewed.is_none_or(over) {
            self.may_pass = false;
        }
        self.may_pass |= cause.may_pass();
        let made = Some(Try { at: now, frames: 0 });
        match cause {
            Cause::Other => Step::GiveUp,
            Cause::Device if self.renewed.is_none_or(apart) => {
                self.renewed = made;
                self.retried = None;
                Step::Device
            }
            Cause::Device => Step::GiveUp,
            _ if self.retried.is_none_or(over) => {
                self.retried = made;
                match cause {
                    Cause::Memory => Step::Caches,
                    _ => Step::Surface,
                }
            }
            _ => Step::GiveUp,
        }
    }

    /// After it gave up: whether the next window turns the renderer on again.
    pub(crate) fn waits_for_window(&self) -> bool {
        self.may_pass
    }

    pub(crate) fn presented(&mut self) {
        for it in [&mut self.retried, &mut self.renewed].into_iter().flatten() {
            it.frames = it.frames.saturating_add(1);
        }
    }

    /// The program asks: that is worth a try with no frame since the last one,
    /// but not a sooner one.
    pub(crate) fn asked(&mut self) {
        for it in [&mut self.retried, &mut self.renewed].into_iter().flatten() {
            it.frames = it.frames.max(1);
        }
    }

    /// As `asked`. And what failed with the window before says nothing of this
    /// one.
    pub(crate) fn new_window(&mut self) {
        self.asked();
        self.retried = None;
        self.may_pass = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ash::vk::Result;

    #[test]
    #[rustfmt::skip]
    fn each_failure_has_its_cause() {
        for (call, result, wanted) in [
            ("vkQueuePresentKHR", Result::ERROR_SURFACE_LOST_KHR, Cause::Surface),
            ("vkCreateAndroidSurfaceKHR", Result::ERROR_NATIVE_WINDOW_IN_USE_KHR, Cause::Surface),
            ("vkWaitForFences", Result::TIMEOUT, Cause::Late),
            ("vkWaitForFences", Result::ERROR_DEVICE_LOST, Cause::Device),
            ("vkQueueSubmit", Result::ERROR_DEVICE_LOST, Cause::Device),
            ("vkAllocateMemory", Result::ERROR_OUT_OF_DEVICE_MEMORY, Cause::Memory),
            ("vkMapMemory", Result::ERROR_OUT_OF_HOST_MEMORY, Cause::Memory),
            ("vkMapMemory", Result::ERROR_MEMORY_MAP_FAILED, Cause::Memory),
            ("vkAllocateMemory", Result::ERROR_TOO_MANY_OBJECTS, Cause::Memory),
            ("vkAllocateDescriptorSets", Result::ERROR_OUT_OF_POOL_MEMORY, Cause::Memory),
            ("vkAllocateDescriptorSets", Result::ERROR_FRAGMENTED_POOL, Cause::Memory),
            ("vkCreateDevice", Result::ERROR_INITIALIZATION_FAILED, Cause::Other),
        ] {
            assert_eq!(cause(call, result.as_raw()), wanted, "{call} {result:?}");
        }
    }

    const SOON: u64 = 100;
    const LATER: u64 = Recovery::APART.as_millis() as u64;
    const GOOD: u32 = Recovery::GOOD;

    /// Each row is a failure: the milliseconds and the good frames since the
    /// one before, and what is done.
    #[test]
    #[rustfmt::skip]
    fn a_second_failure_in_a_row_gives_up() {
        use Cause::{Device, Late, Memory, Other, Surface};
        use Step::GiveUp;
        let table: &[&[(u64, u32, Cause, Step)]] = &[
            &[(SOON, 0, Other, GiveUp), (SOON, 0, Surface, Step::Surface)],
            &[(SOON, 0, Surface, Step::Surface), (SOON, 0, Surface, GiveUp)],
            // One good frame between them is not enough.
            &[(SOON, 0, Late, Step::Surface), (SOON, 1, Memory, GiveUp)],
            &[
                (SOON, 0, Memory, Step::Caches),
                (SOON, GOOD, Memory, Step::Caches),
                (SOON, GOOD - 1, Memory, GiveUp),
            ],
            // A program that seldom draws, and one that never can.
            &[(SOON, 0, Late, Step::Surface), (LATER, 1, Late, Step::Surface)],
            &[(SOON, 0, Late, Step::Surface), (LATER, 0, Late, GiveUp)],
            // Many frames are not enough for a device.
            &[
                (SOON, 0, Device, Step::Device),
                (LATER - 1, GOOD, Device, GiveUp),
                (1, 0, Device, Step::Device),
                (LATER, 0, Device, GiveUp),
            ],
            // In the middle of another recovery, each kind has its one try.
            &[
                (SOON, 0, Surface, Step::Surface),
                (0, 0, Device, Step::Device),
                (0, 0, Surface, Step::Surface),
                (0, 0, Device, GiveUp),
            ],
        ];
        for (number, rows) in table.iter().enumerate() {
            let mut recovery = Recovery::default();
            let mut now = Duration::ZERO;
            for (after, frames, cause, step) in *rows {
                now += Duration::from_millis(*after);
                (0..*frames).for_each(|_| recovery.presented());
                assert_eq!(recovery.step(*cause, now), *step, "row {number}, {now:?}");
            }
        }
    }

    /// Each row: the failures in a row until it gave up, whether the next
    /// window turns it on, whether that one leaves the last failure as it is,
    /// and what the same failure gets there, soon and later.
    #[test]
    #[rustfmt::skip]
    fn the_next_window_tries_again() {
        use Cause::{Device, Late, Memory, Other, Surface};
        use Step::GiveUp;
        let table: &[(&[Cause], bool, bool, Step, Step)] = &[
            (&[Surface, Surface], true, false, Step::Surface, Step::Surface),
            (&[Late, Late], true, false, Step::Surface, Step::Surface),
            (&[Memory, Memory], true, true, Step::Caches, Step::Caches),
            (&[Device, Device], true, true, GiveUp, Step::Device),
            (&[Other], false, false, GiveUp, GiveUp),
            // The last one is not the only one that counts.
            (&[Surface, Other], true, false, GiveUp, GiveUp),
        ];
        for (failures, waits, stays, soon, later) in table {
            for (after, wanted) in [(SOON, soon), (LATER, later)] {
                let mut recovery = Recovery::default();
                let steps = failures.iter().map(|it| recovery.step(*it, Duration::ZERO));
                assert_eq!(steps.last(), Some(GiveUp), "{failures:?}");
                assert_eq!(recovery.waits_for_window(), *waits, "{failures:?}");
                let last = failures[failures.len() - 1];
                assert_eq!(last.outlives_window(), *stays, "{failures:?}");
                recovery.new_window();
                let step = recovery.step(last, Duration::from_millis(after));
                assert_eq!(step, *wanted, "{failures:?} after {after}");
            }
        }
    }

    #[test]
    fn a_failure_of_long_ago_does_not_wait_for_a_window() {
        for (after, frames, waits) in [
            (SOON, 1, true),
            (SOON, GOOD, false),
            (LATER, 1, false),
            (LATER, 0, true),
        ] {
            let mut recovery = Recovery::default();
            recovery.step(Cause::Surface, Duration::ZERO);
            (0..frames).for_each(|_| recovery.presented());
            recovery.step(Cause::Other, Duration::from_millis(after));
            let row = format!("{after} ms, {frames} frames");
            assert_eq!(recovery.waits_for_window(), waits, "{row}");
        }
    }

    #[test]
    fn a_request_is_worth_a_try_but_no_sooner() {
        let mut recovery = Recovery::default();
        let mut lost = |asked: bool, at: u64| {
            if asked {
                recovery.asked();
            }
            recovery.step(Cause::Device, Duration::from_millis(at))
        };
        assert_eq!(lost(false, 0), Step::Device);
        assert_eq!(lost(true, SOON), Step::GiveUp);
        assert_eq!(lost(true, LATER), Step::Device);
    }
}
