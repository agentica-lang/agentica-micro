#![allow(clippy::expect_used, clippy::panic)]

use micro_ports::{Clock, Host};
use micro_testkit::FakeHost;
use micro_vm::{Exit, Run, Status, Stuck, Wait, run_to_end};

/// A VM that plays a fixed list of statuses.
struct Script(std::vec::IntoIter<Status>);

impl Script {
    fn new(statuses: Vec<Status>) -> Self {
        Self(statuses.into_iter())
    }
}

impl<H: Host> Run<H> for Script {
    fn run(&mut self, _host: &mut H, _budget: u32) -> Status {
        self.0.next().expect("the script ended before Finished")
    }
}

fn sleep_until(ns: u64) -> Status {
    Status::Waiting(Wait {
        until_ns: Some(ns),
        stdin: false,
    })
}

#[test]
fn yields_are_resumed_until_the_program_finishes() {
    let mut vm = Script::new(vec![
        Status::Yielded,
        Status::Yielded,
        Status::Finished(Exit::Code(3)),
    ]);
    let mut host = FakeHost::new();
    let got = run_to_end(&mut vm, &mut host, 100, |_, _| panic!("no wait expected"));
    assert_eq!(got, Ok(Exit::Code(3)));
}

#[test]
fn a_sleep_of_an_hour_takes_no_real_time() {
    const HOUR_NS: u64 = 3_600_000_000_000;
    let mut vm = Script::new(vec![sleep_until(HOUR_NS), Status::Finished(Exit::Code(0))]);
    let mut host = FakeHost::new();
    let got = run_to_end(&mut vm, &mut host, 100, |host, wait| {
        host.advance_to(wait.until_ns.expect("a deadline"));
    });
    assert_eq!(got, Ok(Exit::Code(0)));
    assert_eq!(host.now_ns(), HOUR_NS);
}

#[test]
fn waiting_for_stdin_calls_wait() {
    let waiting = Status::Waiting(Wait {
        until_ns: None,
        stdin: true,
    });
    let mut vm = Script::new(vec![waiting, Status::Finished(Exit::Code(0))]);
    let mut host = FakeHost::new();
    let mut waits = 0;
    run_to_end(&mut vm, &mut host, 100, |_, _| waits += 1).unwrap();
    assert_eq!(waits, 1);
}

#[test]
fn waiting_for_nothing_is_stuck() {
    let nothing = Status::Waiting(Wait {
        until_ns: None,
        stdin: false,
    });
    let mut vm = Script::new(vec![nothing]);
    let mut host = FakeHost::new();
    let got = run_to_end(&mut vm, &mut host, 100, |_, _| panic!("no wait expected"));
    assert_eq!(got, Err(Stuck));
}
