#![cfg(target_os = "linux")]

use micro_hosted::StdClock;
use micro_ports::Clock;
use std::process::Command;

#[test]
fn forced_clock_modes() {
    const MODE: &str = "AGENTICA_VM_TEST_COARSE_CLOCK";
    if std::env::var_os("MICRO_CLOCK_CHILD").is_some() {
        let clock = StdClock::new();
        let sample = clock.coarse();
        assert_eq!(sample.is_some(), std::env::var(MODE).unwrap() == "1");
        if let Some(sample) = sample {
            assert!((1..=10).contains(&sample.tick_ms));
            assert!(sample.now_ms <= clock.now_ns() / 1_000_000);
        }
        return;
    }
    for mode in ["0", "1"] {
        let status = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "forced_clock_modes"])
            .env("MICRO_CLOCK_CHILD", "1")
            .env(MODE, mode)
            .status()
            .unwrap();
        assert!(status.success(), "{MODE}={mode}");
    }
}
