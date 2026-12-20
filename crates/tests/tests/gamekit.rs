#![allow(clippy::unwrap_used, clippy::panic)]
//! The committed host test of the pure GameKit libraries
//! (`pkg/game-loop/*` and friends from agentica-lang/packages,
//! exercised by `fixtures/android/gamekit_test.agc`):
//! the program prints one `FAIL <name>` line per failed check and
//! `gamekit ok` when every check passed, so stdout is the verdict.

use std::fs;
use std::path::Path;

use micro_testkit::FakeHost;
use micro_vm::{Exit, TURN_STEPS, Vm, run_to_end};

#[test]
fn the_gamekit_libraries_pass_their_committed_checks() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/android/gamekit_test.agcb");
    let bytes = fs::read(path).unwrap();
    let mut vm = Vm::load(&bytes).unwrap();
    let mut host = FakeHost::new();
    let exit = run_to_end(&mut vm, &mut host, TURN_STEPS, |host, wait| {
        host.wait_for(wait.until_ns);
    })
    .unwrap();
    assert_eq!(exit, Exit::Code(0));
    assert_eq!(host.stdout(), b"gamekit ok\n");
}
