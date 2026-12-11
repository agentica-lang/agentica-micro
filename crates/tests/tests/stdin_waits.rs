#![allow(clippy::unwrap_used, clippy::panic)]
//! A run that reads standard input while the host has none yet: the VM answers
//! `Status::Waiting` with `stdin` set and runs the call again, and the run is
//! the same as one that had the bytes at once.

use std::fs;
use std::path::Path;

use micro_testkit::{FakeHost, StdinEvent};
use micro_vm::{Exit, TURN_STEPS, Vm, run_to_end};

/// stdout, the number of waits, and the exit.
fn run(script: Vec<StdinEvent>) -> (String, u32, Exit) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/cli/stdin-lines.agcb");
    let bytes = fs::read(path).unwrap();
    let mut vm = Vm::load(&bytes).unwrap();
    let mut host = FakeHost::new().with_stdin_script(script);
    let mut waits = 0;
    let exit = run_to_end(&mut vm, &mut host, TURN_STEPS, |host, wait| {
        assert!(wait.stdin && wait.until_ns.is_none());
        waits += 1;
        host.wait_for(wait.until_ns);
    })
    .unwrap();
    (
        String::from_utf8(host.stdout().to_vec()).unwrap(),
        waits,
        exit,
    )
}

#[test]
fn a_wait_for_input_changes_nothing_but_the_wait() {
    let chunk = |s: &str| StdinEvent::Chunk(s.as_bytes().to_vec());
    let (now, waits, exit) = run(vec![chunk("ab\r\ncd\r")]);
    let (later, waited, exit_later) = run(vec![
        StdinEvent::Pending,
        chunk("ab\r"),
        StdinEvent::Pending,
        StdinEvent::Pending,
        chunk("\ncd\r"),
        StdinEvent::Pending,
    ]);
    assert_eq!(now, "\"ab\"\n\"cd\"\n\"\"\n");
    assert_eq!(later, now);
    assert_eq!((waits, waited), (0, 4));
    assert_eq!(exit, exit_later);
    assert!(matches!(exit, Exit::Failed(d) if d.code.as_str() == "RUNTIME-END-OF-INPUT"));
}
