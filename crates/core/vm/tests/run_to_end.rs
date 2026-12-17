#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
#![allow(clippy::expect_used, clippy::panic)]

use micro_ports::{Clock, Host};
use micro_testkit::FakeHost;
use micro_vm::{Exit, Run, Status, Stuck, Wait, run_to_end};

/// A VM that plays a fixed list of statuses.
struct Script(std::vec::IntoIter<Status>);

impl<H: Host> Run<H> for Script {
    fn run(&mut self, _host: &mut H, _budget: u32) -> Status {
        self.0.next().expect("the script ended before Finished")
    }
}

fn script(statuses: Vec<Status>) -> Script {
    Script(statuses.into_iter())
}

fn wait(until_ns: Option<u64>, stdin: bool) -> Status {
    Status::Waiting(Wait {
        until_ns,
        stdin,
        host: false,
        net: false,
    })
}

fn drive(vm: &mut Script, host: &mut FakeHost) -> Result<Exit, Stuck> {
    run_to_end(vm, host, 100, |host, w| host.wait_for(w.until_ns))
}

#[test]
fn an_hour_of_sleep_takes_no_real_time() {
    const HOUR_NS: u64 = 3_600_000_000_000;
    let mut vm = script(vec![
        Status::Yielded,
        wait(Some(HOUR_NS), false),
        wait(None, true),
        Status::Finished(Exit::Code(3)),
    ]);
    let mut host = FakeHost::new();
    assert_eq!(drive(&mut vm, &mut host), Ok(Exit::Code(3)));
    assert_eq!(host.now_ns(), HOUR_NS);
}

#[test]
fn waiting_for_nothing_is_stuck() {
    let mut host = FakeHost::new();
    assert_eq!(
        drive(&mut script(vec![wait(None, false)]), &mut host),
        Err(Stuck)
    );
}

#[test]
#[should_panic(expected = "waited 3 times")]
fn a_vm_that_never_finishes_fails_the_test_instead_of_hanging_it() {
    let mut vm = script(vec![wait(Some(1), false); 10]);
    let _ = drive(&mut vm, &mut FakeHost::new().with_max_waits(3));
}
