#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::cell::{Cell, RefCell};
use std::panic::{AssertUnwindSafe, catch_unwind};

use micro_link::{End, Halt, Line, Links, MAX_REASON, Machine, Next, drive};
use micro_ports::Clock;
use micro_testkit::FakeHost;
use micro_vm::{Code, Exit, Run, TURN_STEPS, Vm};

mod fake;

use fake::{FakeLine, News};

/// Keeps the line for the first `start`.
#[derive(Default)]
struct FakeMachine {
    line: RefCell<Option<FakeLine>>,
    args: RefCell<Vec<String>>,
}

impl Machine for FakeMachine {
    type Line = FakeLine;

    fn cores(&self) -> usize {
        2
    }

    fn start(&self, args: Vec<String>, _: usize) -> Result<FakeLine, &'static str> {
        *self.args.borrow_mut() = args;
        self.line.take().ok_or("no more cores")
    }
}

struct Running<'a, 'b> {
    links: &'a Links<FakeMachine>,
    vm: Vm<'b>,
    host: FakeHost,
    /// When its wait ends, if it ever does by itself.
    until: Option<u64>,
    exit: Option<Exit>,
}

impl Running<'_, '_> {
    /// Runs until the program waits or ends.
    fn step(&mut self) {
        let waits = Cell::new(None);
        let result = drive(
            self.links,
            &mut self.vm,
            &mut self.host,
            || waits.get().is_some(),
            |vm, host| vm.run(host, TURN_STEPS),
            |_, wait| waits.set(Some(wait.until_ns)),
        );
        self.until = waits.get().flatten();
        match result {
            Err(Halt::Stopped) => {}
            result => {
                self.links.finish(&self.vm, &result);
                self.exit = Some(result.unwrap());
            }
        }
    }
}

/// Runs a program and the VM that it starts on this thread. A VM goes on only
/// for news or for its time, so news that is lost stops the test.
fn play(bytes: &[u8], room: usize) -> [(Exit, String); 2] {
    let ([line, other], news): (_, News) = FakeLine::pair(room);
    let machine = FakeMachine {
        line: RefCell::new(Some(line)),
        ..FakeMachine::default()
    };
    let parent = Links::new(machine, None);
    let child = Links::new(FakeMachine::default(), Some(other));
    parent.with_registry(|first| {
        child.with_registry(|second| {
            let mut vms = [(&parent, first), (&child, second)].map(|(links, registry)| Running {
                links,
                vm: Vm::load_with_registry(bytes, registry).unwrap(),
                host: FakeHost::new(),
                until: None,
                exit: None,
            });
            vms[0].step();
            let args = parent.machine().args.borrow().clone();
            vms[1].vm.set_args(&args).unwrap();
            vms[1].step();
            while vms.iter().any(|vm| vm.exit.is_none()) {
                let mut ran = false;
                for (vm, news) in vms.iter_mut().zip(news.iter()) {
                    let due = vm.until.is_some_and(|until| until <= vm.host.now_ns());
                    if vm.exit.is_none() && (news.take() || due) {
                        vm.step();
                        ran = true;
                    }
                }
                if !ran {
                    let running = vms.iter().filter(|vm| vm.exit.is_none());
                    let due = running.filter_map(|vm| vm.until).min();
                    assert!(due.is_some(), "both wait for ever");
                    vms.iter_mut().for_each(|vm| vm.host.wait_for(due));
                }
            }
            vms.map(|vm| {
                let text = String::from_utf8(vm.host.stdout().to_vec()).unwrap();
                (vm.exit.unwrap(), text)
            })
        })
    })
}

#[test]
fn two_vms_talk_through_a_bounded_pipe() {
    let bytes = include_bytes!("../../../../fixtures/link/pair.agcb");
    let [(first, one), (second, two)] = play(bytes, 2000);
    let text = format!("{one}---\n{two}");
    assert_eq!(text, include_str!("../../../../fixtures/link/pair.stdout"));
    assert_eq!(first, Exit::Code(0));
    let Exit::Failed(diagnostic) = second else {
        panic!("{second:?}");
    };
    assert_eq!(diagnostic.code, Code::RuntimeIndexOutOfRange);
}

#[test]
fn what_is_over_a_limit_is_refused_and_a_dropped_peer_closes() {
    let bytes = include_bytes!("../../../../fixtures/link/limits.agcb");
    let [(first, one), (second, two)] = play(bytes, 1000);
    let text = format!("{one}---\n{two}");
    assert_eq!(
        text,
        include_str!("../../../../fixtures/link/limits.stdout")
    );
    assert_eq!([first, second], [Exit::Code(0); 2]);
}

#[test]
fn a_resource_stays_in_its_vm() {
    let bytes = include_bytes!("../../../../fixtures/link/held.agcb");
    let [(first, _), _] = play(bytes, 100);
    let Exit::Failed(diagnostic) = first else {
        panic!("{first:?}");
    };
    assert_eq!(diagnostic.code, Code::RuntimeHost);
}

#[test]
fn every_way_out_tells_the_other_vm() {
    type Links = micro_link::Links<FakeMachine>;
    type Row = (&'static str, fn(&Links), End);
    let rows: [Row; 3] = [
        ("panic", |_| panic!("inside"), End::Crashed),
        ("early return", |_| {}, End::Crashed),
        (
            "told before",
            |links| links.leave(End::Ended, ""),
            End::Ended,
        ),
    ];
    for (name, body, end) in rows {
        let ([parent, child], news) = FakeLine::pair(1);
        let next = || parent.change(|pipe, side| (pipe.next(side), false));
        assert_eq!(next(), Next::Empty);
        let _ = catch_unwind(AssertUnwindSafe(move || {
            let links = Links::new(FakeMachine::default(), Some(child));
            body(&links);
        }));
        assert!(news[0].get(), "{name}");
        assert_eq!(next(), Next::Over(end), "{name}");
        let mut reason = String::with_capacity(MAX_REASON);
        parent.change(|pipe, _| (pipe.copy_reason(&mut reason), false));
        assert_eq!(reason.is_empty(), end == End::Ended, "{name}");
    }
}
