//! What went wrong, for the log: the last call of Vulkan that failed on this
//! thread, by its name and that of its result.

use super::super::recovery::{Cause, cause};
use super::{DeviceProperties, OK};
use std::cell::Cell;
use std::fmt;

/// `VkResult`.
const RESULTS: &[(i32, &str)] = &[
    (0, "SUCCESS"),
    (1, "NOT_READY"),
    (2, "TIMEOUT"),
    (5, "INCOMPLETE"),
    (-1, "ERROR_OUT_OF_HOST_MEMORY"),
    (-2, "ERROR_OUT_OF_DEVICE_MEMORY"),
    (-3, "ERROR_INITIALIZATION_FAILED"),
    (-4, "ERROR_DEVICE_LOST"),
    (-5, "ERROR_MEMORY_MAP_FAILED"),
    (-6, "ERROR_LAYER_NOT_PRESENT"),
    (-7, "ERROR_EXTENSION_NOT_PRESENT"),
    (-8, "ERROR_FEATURE_NOT_PRESENT"),
    (-9, "ERROR_INCOMPATIBLE_DRIVER"),
    (-10, "ERROR_TOO_MANY_OBJECTS"),
    (-11, "ERROR_FORMAT_NOT_SUPPORTED"),
    (-12, "ERROR_FRAGMENTED_POOL"),
    (-13, "ERROR_UNKNOWN"),
    (-1000000000, "ERROR_SURFACE_LOST_KHR"),
    (-1000000001, "ERROR_NATIVE_WINDOW_IN_USE_KHR"),
    (1000001003, "SUBOPTIMAL_KHR"),
    (-1000001004, "ERROR_OUT_OF_DATE_KHR"),
    (-1000012000, "ERROR_INVALID_SHADER_NV"),
    (-1000069000, "ERROR_OUT_OF_POOL_MEMORY"),
];

#[derive(Clone, Copy)]
pub(super) enum Fault {
    Call(&'static str, i32),
    /// No call failed, but the phone does not have it.
    Missing(&'static str),
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Call(call, result) => match RESULTS.iter().find(|row| row.0 == *result) {
                Some((_, name)) => write!(f, "{call}: {name}"),
                None => write!(f, "{call}: VkResult {result}"),
            },
            Self::Missing(what) => write!(f, "no {what}"),
        }
    }
}

thread_local! {
    static LAST: Cell<Option<Fault>> = const { Cell::new(None) };
}

pub(super) fn note(fault: Fault) {
    LAST.set(Some(fault));
}

pub(super) fn missing(what: &'static str) {
    note(Fault::Missing(what));
}

/// Whether there is none of `what`.
pub(super) fn lacks(it: bool, what: &'static str) -> bool {
    if it {
        missing(what);
    }
    it
}

/// The last fault, for the log.
pub(super) fn last() -> String {
    LAST.get().map_or(String::new(), |fault| fault.to_string())
}

/// Why the last fault was.
pub(super) fn last_cause() -> Cause {
    match LAST.get() {
        Some(Fault::Call(call, result)) => cause(call, result),
        _ => Cause::Other,
    }
}

/// For a fault that another way made good.
pub(super) fn forget() {
    LAST.set(None);
}

/// Whether the call failed, and then it is the last one.
pub(super) fn noted(call: &'static str, result: i32) -> bool {
    if result != OK {
        note(Fault::Call(call, result));
    }
    result != OK
}

/// `what`, with the last fault, which is forgotten.
pub(super) fn explained(what: &str) -> String {
    match LAST.take() {
        Some(fault) => format!("{what} ({fault})"),
        None => what.to_owned(),
    }
}

/// Makes the call, but where a test build has a failure in its place.
macro_rules! called {
    ($name:expr, $call:expr) => {
        match $crate::vulkan::renderer::fault::planned($name) {
            Some(result) => {
                // What comes after it relies on the wait.
                if $name == "vkDeviceWaitIdle" {
                    let _ = $call;
                }
                result
            }
            None => $call,
        }
    };
}
pub(super) use called;

/// `failed!(vkName(..))`, or with the name of a loaded function before.
macro_rules! failed {
    ($call:ident($($given:expr),* $(,)?)) => {
        $crate::vulkan::renderer::fault::failed!(stringify!($call), $call($($given),*))
    };
    ($name:expr, $call:expr) => {
        $crate::vulkan::renderer::fault::noted(
            $name,
            $crate::vulkan::renderer::fault::called!($name, $call),
        )
    };
}
pub(super) use failed;

#[cfg(not(feature = "faults"))]
pub(super) fn planned(_: &str) -> Option<i32> {
    None
}

#[cfg(feature = "faults")]
pub(super) use plan::{planned, read as read_plan};

/// The failures of a test build: `vkQueueSubmit,-4,2;7` in the text of
/// `App::faults` has the next 2 calls fail with -4, and
/// `vkQueuePresentKHR,hold,1;8` makes one after 8 seconds, to lose a window
/// meanwhile. There may be several before the last number, which is any other
/// one, to have the same again.
#[cfg(feature = "faults")]
mod plan {
    use std::cell::RefCell;
    use std::time::Duration;

    use crate::vulkan::App;

    struct Plan {
        call: String,
        /// `None` holds it.
        result: Option<i32>,
        left: u32,
        log: fn(&str),
    }

    thread_local! {
        static PLANS: RefCell<(String, Vec<Plan>)> = RefCell::default();
    }

    pub(in super::super) fn read(app: App) {
        let text = (app.faults)();
        PLANS.with_borrow_mut(|(last, plans)| {
            if *last == text {
                return;
            }
            let plan = |text: &str| {
                let mut words = text.split(',');
                Some(Plan {
                    call: words.next()?.to_owned(),
                    result: words.next()?.parse().ok(),
                    left: words.next()?.parse().ok()?,
                    log: app.log,
                })
            };
            *plans = text.split(';').filter_map(plan).collect();
            *last = text;
        });
    }

    pub(in super::super) fn planned(call: &str) -> Option<i32> {
        let (result, log) = PLANS.with_borrow_mut(|(_, plans)| {
            let mut plans = plans.iter_mut();
            let plan = plans.find(|plan| plan.left > 0 && plan.call == call)?;
            plan.left -= 1;
            Some((plan.result, plan.log))
        })?;
        if result.is_none() {
            log(&format!("vulkan: holds {call}"));
            std::thread::sleep(Duration::from_secs(8));
        }
        result
    }
}

/// The GPU, who made it, its driver and its Vulkan, for the log.
pub(super) fn gpu(it: &DeviceProperties) -> String {
    let name = it.name.split(|byte| *byte == 0).next().unwrap_or(&[]);
    let name = String::from_utf8_lossy(name);
    let maker = match it.vendor {
        0x1010 => "Imagination".to_owned(),
        0x13B5 => "Arm".to_owned(),
        0x144D => "Samsung".to_owned(),
        0x1AE0 => "Google".to_owned(),
        0x5143 => "Qualcomm".to_owned(),
        0x10005 => "Mesa".to_owned(),
        other => format!("maker {other:#x}"),
    };
    let [driver, vulkan] = [it.driver, it.api].map(|version| {
        let (minor, patch) = (version >> 12 & 0x3FF, version & 0xFFF);
        (version >> 22, minor, patch)
    });
    let (major, minor, patch) = driver;
    // The three high bits are of the variant of Vulkan.
    let api = (vulkan.0 & 0x7F, vulkan.1, vulkan.2);
    format!(
        "vulkan: {name}, {maker}, driver {major}.{minor}.{patch}, Vulkan {}.{}.{}",
        api.0, api.1, api.2
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use ash::vk;

    #[test]
    fn results_have_the_names_of_the_registry() {
        for (result, name) in RESULTS {
            assert_eq!(*name, format!("{:?}", vk::Result::from_raw(*result)));
        }
    }

    #[test]
    fn a_reason_has_the_last_fault_once() {
        assert!(!noted("vkEndCommandBuffer", 0));
        assert_eq!(explained("a"), "a");
        assert!(noted("vkQueueSubmit", -3));
        assert!(noted("vkQueueSubmit", -4));
        assert_eq!(explained("a"), "a (vkQueueSubmit: ERROR_DEVICE_LOST)");
        assert!(noted("vkQueueSubmit", -77));
        assert_eq!(explained("a"), "a (vkQueueSubmit: VkResult -77)");
        missing("usable format");
        assert_eq!(explained("a"), "a (no usable format)");
        assert_eq!(explained("a"), "a");
    }

    #[test]
    fn the_line_of_the_gpu() {
        // SAFETY: it is of numbers only.
        let mut it: DeviceProperties = unsafe { std::mem::zeroed() };
        it.name[..16].copy_from_slice(b"Adreno (TM) 512\0");
        (it.vendor, it.driver) = (0x5143, 512 << 22 | 502 << 12);
        it.api = vk::make_api_version(1, 1, 1, 128);
        let line = "vulkan: Adreno (TM) 512, Qualcomm, driver 512.502.0, Vulkan 1.1.128";
        assert_eq!(gpu(&it), line);
        it.vendor = 0xABCD;
        assert!(gpu(&it).contains(", maker 0xabcd, "));
    }
}
