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

/// Why a call of Vulkan failed, by its name and its `VkResult`.
pub(crate) fn cause(call: &str, result: i32) -> Cause {
    match (call, result) {
        (_, -1000000000) => Cause::Surface,
        ("vkWaitForFences", 2) => Cause::Late,
        // Also too many of them: each buffer and image has a memory of its own.
        (_, -1 | -2 | -10) => Cause::Memory,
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

/// What was tried before. The times are since any one start.
#[derive(Debug, Default)]
pub(crate) struct Recovery {
    retried: Option<Duration>,
    /// Those presented since then.
    frames: u32,
    renewed: Option<Duration>,
}

impl Recovery {
    /// A failure is the second in a row when it comes sooner than this after
    /// a try, and with fewer good frames.
    const APART: Duration = Duration::from_secs(if cfg!(feature = "faults") { 1 } else { 10 });
    const GOOD: u32 = 60;

    pub(crate) fn step(&mut self, cause: Cause, now: Duration) -> Step {
        let recent = |at: Option<Duration>| at.is_some_and(|at| now < at + Self::APART);
        match cause {
            Cause::Other => Step::GiveUp,
            Cause::Device if recent(self.renewed) => Step::GiveUp,
            Cause::Device => {
                self.renewed = Some(now);
                self.retried = None;
                Step::Device
            }
            _ if recent(self.retried) && self.frames < Self::GOOD => Step::GiveUp,
            _ => {
                self.retried = Some(now);
                self.frames = 0;
                match cause {
                    Cause::Memory => Step::Caches,
                    _ => Step::Surface,
                }
            }
        }
    }

    pub(crate) fn presented(&mut self) {
        self.frames = self.frames.saturating_add(1);
    }

    /// What failed with the window before says nothing of this one.
    pub(crate) fn new_window(&mut self) {
        self.retried = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ash::vk::Result;

    #[test]
    fn each_failure_has_its_cause() {
        for (call, result, wanted) in [
            (
                "vkQueuePresentKHR",
                Result::ERROR_SURFACE_LOST_KHR,
                Cause::Surface,
            ),
            ("vkWaitForFences", Result::TIMEOUT, Cause::Late),
            ("vkWaitForFences", Result::ERROR_DEVICE_LOST, Cause::Device),
            ("vkQueueSubmit", Result::ERROR_DEVICE_LOST, Cause::Device),
            (
                "vkAllocateMemory",
                Result::ERROR_OUT_OF_DEVICE_MEMORY,
                Cause::Memory,
            ),
            (
                "vkMapMemory",
                Result::ERROR_OUT_OF_HOST_MEMORY,
                Cause::Memory,
            ),
            (
                "vkAllocateMemory",
                Result::ERROR_TOO_MANY_OBJECTS,
                Cause::Memory,
            ),
            (
                "vkCreateDevice",
                Result::ERROR_INITIALIZATION_FAILED,
                Cause::Other,
            ),
        ] {
            assert_eq!(cause(call, result.as_raw()), wanted, "{call} {result:?}");
        }
    }

    /// Each row is a failure: the milliseconds and the good frames since the
    /// one before, and what is done.
    #[test]
    fn a_second_failure_in_a_row_gives_up() {
        use Cause::{Device, Late, Memory, Other, Surface};
        use Step::GiveUp;
        const SOON: u64 = 100;
        const LATER: u64 = Recovery::APART.as_millis() as u64;
        const GOOD: u32 = Recovery::GOOD;
        let table: &[&[(u64, u32, Cause, Step)]] = &[
            &[(SOON, 0, Other, GiveUp), (SOON, 0, Surface, Step::Surface)],
            &[
                (SOON, 0, Surface, Step::Surface),
                (SOON, 0, Surface, GiveUp),
            ],
            // One good frame between them does not make two of them one each.
            &[(SOON, 0, Late, Step::Surface), (SOON, 1, Memory, GiveUp)],
            &[
                (SOON, 0, Memory, Step::Caches),
                (SOON, GOOD, Memory, Step::Caches),
                (SOON, GOOD - 1, Memory, GiveUp),
            ],
            // A program that seldom draws.
            &[
                (SOON, 0, Late, Step::Surface),
                (LATER, 1, Late, Step::Surface),
            ],
            // A device is renewed by time alone.
            &[
                (SOON, 0, Device, Step::Device),
                (LATER - 1, GOOD, Device, GiveUp),
                (1, 0, Device, Step::Device),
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

    #[test]
    fn a_new_window_starts_again() {
        let mut recovery = Recovery::default();
        let step = |recovery: &mut Recovery| recovery.step(Cause::Surface, Duration::ZERO);
        assert_eq!(step(&mut recovery), Step::Surface);
        recovery.new_window();
        assert_eq!(step(&mut recovery), Step::Surface);
        assert_eq!(step(&mut recovery), Step::GiveUp);
    }
}
