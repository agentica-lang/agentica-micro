#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::cell::{Cell, RefCell};
use std::panic::{AssertUnwindSafe, catch_unwind};

use micro_link::{End, Halt, Line, Links, MAX_REASON, Machine, Next, drive};
use micro_ports::{Clock, HostCancel, HostNode, HostRegistry, HostValue};
use micro_testkit::FakeHost;
use micro_vm::{Code, Exit, Run, TURN_STEPS, Vm};

mod fake;

use fake::{FakeLine, TIES, Tie};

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
            |_| {},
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
/// for news or for its time, so news that is lost stops the test. What two
/// copies tell each other comes as late as it can: when nothing else can run.
fn play(tie: Tie, bytes: &[u8], room: usize) -> [(Exit, String); 2] {
    play_with_args(tie, bytes, room, &[], false, &Cell::new(false))
}

fn play_with_args(
    tie: Tie,
    bytes: &[u8],
    room: usize,
    args: &[String],
    defer: bool,
    unread_cancel: &Cell<bool>,
) -> [(Exit, String); 2] {
    let ([line, other], mail) = FakeLine::tied(tie, room);
    let machine = FakeMachine {
        line: RefCell::new(Some(line)),
        ..FakeMachine::default()
    };
    let parent = Links::new(machine, None);
    let child = Links::new(FakeMachine::default(), Some(other));
    parent.with_registry(|first| {
        let cancel = |cancel: HostCancel| {
            if let Some(Ok(HostValue::Compound(tree))) = &cancel.outcome
                && matches!(
                    tree.nodes().last(),
                    Some(HostNode::Scalar(HostValue::Message(_)))
                )
            {
                unread_cancel.set(true);
            }
            first.cancel_hook().unwrap()(cancel);
        };
        let first = HostRegistry::new(first.functions())
            .max_message(first.message_hook().unwrap())
            .on_cancel(&cancel);
        child.with_registry(|second| {
            let mut vms = [(&parent, first), (&child, second)].map(|(links, registry)| Running {
                links,
                vm: Vm::load_with_registry(bytes, registry).unwrap(),
                host: FakeHost::new(),
                until: None,
                exit: None,
            });
            vms[0].vm.set_args(args).unwrap();
            if defer {
                vms[1].vm.defer_task_summary();
            }
            vms[0].step();
            let args = parent.machine().args.borrow().clone();
            vms[1].vm.set_args(&args).unwrap();
            vms[1].step();
            while vms.iter().any(|vm| vm.exit.is_none()) {
                let mut ran = false;
                for (vm, news) in vms.iter_mut().zip(mail.news.iter()) {
                    let due = vm.until.is_some_and(|until| until <= vm.host.now_ns());
                    if vm.exit.is_none() && (news.take() || due) {
                        vm.step();
                        ran = true;
                    }
                }
                if !ran && !mail.deliver_all() {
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
    for tie in TIES {
        let bytes = include_bytes!("../../../../fixtures/link/pair.agcb");
        let unread_cancel = Cell::new(false);
        let [(first, one), (second, two)] =
            play_with_args(tie, bytes, 2000, &[], false, &unread_cancel);
        assert!(
            unread_cancel.get(),
            "the cancelled receive had no unread message"
        );
        let text = format!("{one}---\n{two}");
        assert_eq!(text, include_str!("../../../../fixtures/link/pair.stdout"));
        assert_eq!(first, Exit::Code(0));
        let Exit::Failed(diagnostic) = second else {
            panic!("{second:?}");
        };
        assert_eq!(diagnostic.code, Code::RuntimeIndexOutOfRange);
    }
}

#[test]
fn what_is_over_a_limit_is_refused_and_a_dropped_peer_closes() {
    for tie in TIES {
        let bytes = include_bytes!("../../../../fixtures/link/limits.agcb");
        let [(first, one), (second, two)] = play(tie, bytes, 1000);
        let text = format!("{one}---\n{two}");
        assert_eq!(
            text,
            include_str!("../../../../fixtures/link/limits.stdout")
        );
        assert_eq!([first, second], [Exit::Code(0); 2]);
    }
}

#[test]
fn a_resource_stays_in_its_vm() {
    let bytes = include_bytes!("../../../../fixtures/link/held.agcb");
    let [(first, _), _] = play(Tie::Shared, bytes, 100);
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
    let ties = TIES.into_iter().flat_map(|tie| rows.map(|row| (tie, row)));
    for (tie, (name, body, end)) in ties {
        let ([parent, child], mail) = FakeLine::tied(tie, 1);
        let next = || parent.change(|pipe, side| (pipe.next(side), false));
        assert_eq!(next(), Next::Empty);
        let _ = catch_unwind(AssertUnwindSafe(move || {
            let links = Links::new(FakeMachine::default(), Some(child));
            body(&links);
        }));
        mail.deliver_all();
        assert!(mail.news[0].get(), "{name}");
        assert_eq!(next(), Next::Over(end), "{name}");
        let mut reason = String::with_capacity(MAX_REASON);
        parent.change(|pipe, _| (pipe.copy_reason(&mut reason), false));
        assert_eq!(reason.is_empty(), end == End::Ended, "{name}");
    }
}

#[test]
fn the_child_hears_how_its_parent_finished() {
    for tie in TIES {
        let bytes = include_bytes!("../../../../fixtures/link/exit.agcb");
        let rows = [("normal", "link.ended"), ("crash", "link.crashed")];
        let actual = rows.map(|(mode, _)| {
            let [_, (exit, text)] =
                play_with_args(tie, bytes, 4, &[mode.into()], false, &Cell::new(false));
            assert_eq!(exit, Exit::Code(0));
            text
        });
        assert!(
            rows.iter()
                .zip(&actual)
                .all(|((_, kind), text)| text.starts_with(kind)),
            "{actual:?}"
        );
        for ((mode, kind), text) in rows.into_iter().zip(actual) {
            assert_eq!(text.lines().nth(1), Some(kind), "{mode}: {text}");
            if mode == "crash" {
                assert!(text.contains("RUNTIME-INDEX-OUT-OF-RANGE"), "{text}");
            }
        }
    }
}

#[test]
fn an_unobserved_crash_is_distinct_from_an_explicit_exit_one() {
    for tie in TIES {
        let bytes = include_bytes!("../../../../fixtures/link/exit.agcb");
        let rows = [("worker", false), ("exit", false), ("worker", true)];
        let actual = rows.map(|(mode, defer)| {
            let [(_, text), (exit, _)] =
                play_with_args(tie, bytes, 4, &[mode.into()], defer, &Cell::new(false));
            assert_eq!(exit, Exit::Code(1));
            text
        });
        for ((mode, defer), text) in rows.into_iter().zip(actual) {
            if mode == "worker" {
                assert!(text.starts_with("link.crashed:"), "{defer}: {text}");
                assert!(text.contains("RUNTIME-INDEX-OUT-OF-RANGE"), "{text}");
            } else {
                assert!(text.starts_with("link.ended:"), "{text}");
            }
        }
    }
}

#[test]
fn drive_checks_stopped_before_waiting() {
    let bytes = include_bytes!("../../../../fixtures/link/exit.agcb");
    let links = Links::new(FakeMachine::default(), None);
    let mut host = micro_testkit::FakeHost::default();
    let stopped = Cell::new(false);
    let result = links.with_registry(|registry| {
        let mut vm = Vm::load_with_registry(bytes, registry).unwrap();
        drive(
            &links,
            &mut vm,
            &mut host,
            || stopped.get(),
            |_vm, _host| {
                stopped.set(true);
                micro_vm::Status::Waiting(micro_vm::Wait {
                    until_ns: None,
                    stdin: false,
                    net: true,
                    host: false,
                })
            },
            |_| {},
            |_host, _wait| panic!("wait must not be called after stop"),
        )
    });
    assert_eq!(result, Err(Halt::Stopped));
}
