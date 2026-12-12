use micro_ports::CoarseClock;
use std::ffi::c_int;
use std::sync::OnceLock;

#[cfg(any(
    target_arch = "x86_64",
    target_arch = "riscv32",
    target_arch = "aarch64"
))]
type TimeWord = i64;
#[cfg(not(any(
    target_arch = "x86_64",
    target_arch = "riscv32",
    target_arch = "aarch64"
)))]
type TimeWord = std::ffi::c_long;

const CLOCK_MONOTONIC: c_int = 1;
const CLOCK_MONOTONIC_COARSE: c_int = 6;

#[repr(C)]
#[derive(Default)]
struct Timespec {
    seconds: TimeWord,
    nanos: TimeWord,
}

unsafe extern "C" {
    fn clock_gettime(id: c_int, time: *mut Timespec) -> c_int;
    fn clock_getres(id: c_int, time: *mut Timespec) -> c_int;
}

fn read_ns(id: c_int) -> Option<u64> {
    let mut time = Timespec::default();
    if unsafe { clock_gettime(id, &mut time) } != 0 {
        return None;
    }
    u64::try_from(time.seconds)
        .ok()?
        .checked_mul(1_000_000_000)?
        .checked_add(u64::try_from(time.nanos).ok()?)
}

pub fn exact_ns() -> Option<u64> {
    read_ns(CLOCK_MONOTONIC)
}

fn exact_read_costly() -> Option<bool> {
    match std::env::var("AGENTICA_VM_TEST_COARSE_CLOCK").as_deref() {
        Ok("0") => return Some(false),
        Ok("1") => return Some(true),
        _ => {}
    }
    let mut best = u64::MAX;
    let mut prev = exact_ns()?;
    for _ in 0..16 {
        let now = exact_ns()?;
        best = best.min(now.checked_sub(prev)?);
        prev = now;
    }
    Some(best > 200)
}

fn resolution_ms() -> Option<u64> {
    let mut res = Timespec::default();
    if unsafe { clock_getres(CLOCK_MONOTONIC_COARSE, &mut res) } != 0 || res.seconds != 0 {
        return None;
    }
    let tick = u64::try_from(res.nanos).ok()?.div_ceil(1_000_000);
    (tick <= 10 && exact_read_costly()?).then_some(tick)
}

pub fn tick_ms() -> Option<u64> {
    static TICK: OnceLock<Option<u64>> = OnceLock::new();
    *TICK.get_or_init(resolution_ms)
}

pub fn sample(tick_ms: u64) -> Option<CoarseClock> {
    Some(CoarseClock {
        now_ms: read_ns(CLOCK_MONOTONIC_COARSE)? / 1_000_000,
        tick_ms,
    })
}
