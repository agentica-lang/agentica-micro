#![allow(
    clippy::disallowed_macros,
    clippy::disallowed_methods,
    clippy::panic,
    clippy::unwrap_used
)]

mod common;

use common::*;
use micro_ports::{Clock, Console, Memory, StdinRead, WriteError};
use micro_testkit::{Counting, FakeHost, StdinEvent};
use micro_vm::{Code, Exit, Run, Span, Status, TURN_STEPS, Vm, Wait, run_to_end};

#[global_allocator]
static COUNTING: Counting = Counting;

const SPAWN: u32 = 0;
const AWAIT: u32 = 1;
const PRINT: u32 = 2;

#[test]
fn scheduler_rows() {
    let builtin = [("Task.spawn", 2), ("Task.await", 1), ("IO.inspect", 1)];
    let main = F {
        params: 0,
        registers: 4,
        code: vec![
            op(STEP, 1, 0, 0),
            opx(CLOSURE, 0, 1),
            opx(CONST, 1, 0),
            opx(CALL_BUILTIN, 0, SPAWN),
            opx(CLOSURE, 2, 1),
            opx(CONST, 3, 1),
            opx(CALL_BUILTIN, 2, SPAWN),
            opx(CALL_BUILTIN, 0, AWAIT),
            opx(CALL_BUILTIN, 2, AWAIT),
            op(RETURN, 0, 0, 0),
        ],
    };
    let worker = F {
        params: 1,
        registers: 2,
        code: vec![
            op(STEP, 1, 0, 0),
            op(MOVE, 1, 0, 0),
            opx(CALL_BUILTIN, 1, PRINT),
            op(STEP, 2001, 0, 0),
            op(MOVE, 1, 0, 0),
            opx(CALL_BUILTIN, 1, PRINT),
            op(STEP, 1999, 0, 0),
            op(MOVE, 1, 0, 0),
            opx(CALL_BUILTIN, 1, PRINT),
            op(STEP, 1, 0, 0),
            op(MOVE, 1, 0, 0),
            opx(CALL_BUILTIN, 1, PRINT),
            op(RETURN, 0, 0, 0),
        ],
    };
    let busy = file_with(&builtin, &[K::Int(1), K::Int(2)], 0, &[main, worker], 0);
    let main = F {
        params: 0,
        registers: 2,
        code: vec![
            op(STEP, 1, 0, 0),
            opx(CLOSURE, 0, 1),
            opx(CONST, 1, 0),
            opx(CALL_BUILTIN, 0, SPAWN),
            opx(GLOBAL_SET, 0, 0),
            opx(CALL_BUILTIN, 0, AWAIT),
            op(RETURN, 0, 0, 0),
        ],
    };
    let worker = F {
        params: 1,
        registers: 1,
        code: vec![
            op(STEP, 1, 0, 0),
            opx(GLOBAL, 0, 0),
            opx(CALL_BUILTIN, 0, AWAIT),
            op(RETURN, 0, 0, 0),
        ],
    };
    let cycle = file_with(&builtin, &[K::Nil], 1, &[main, worker], 0);
    for (bytes, result, stdout, steps) in [
        (busy, Ok(Exit::Code(0)), "1\n2\n1\n1\n2\n2\n1\n2\n", 8005),
        (
            cycle,
            Ok(Exit::Failed(
                micro_vm::Diagnostic::new(Code::RuntimeTaskCrashed).at(Span(5)),
            )),
            "",
            2,
        ),
    ] {
        for budget in [TURN_STEPS, 31] {
            let mut vm = Vm::load(&bytes).unwrap();
            let mut host = FakeHost::new().with_max_waits(0);
            assert_eq!(
                run_to_end(&mut vm, &mut host, budget, |host, wait| host
                    .wait_for(wait.until_ns)),
                result
            );
            assert_eq!(host.stdout(), stdout.as_bytes());
            assert_eq!(vm.steps(), steps);
        }
    }

    let mut vm = Vm::load(include_bytes!("../../../../fixtures/tasks/wake.agcb")).unwrap();
    let mut host = FakeHost::new().with_max_waits(0);
    assert_eq!(
        run_to_end(&mut vm, &mut host, TURN_STEPS, |host, wait| host
            .wait_for(wait.until_ns)),
        Ok(Exit::Code(0))
    );
    assert_eq!(host.stdout(), b"3\nfirst\nsecond\n0\n");

    let mut vm = Vm::load(include_bytes!(
        "../../../../fixtures/conformance/task-stdin.agcb"
    ))
    .unwrap();
    let mut script = Vec::new();
    script.resize_with(20, || StdinEvent::Pending);
    script.push(StdinEvent::Chunk(
        include_bytes!("../../../../fixtures/conformance/task-stdin.stdin").to_vec(),
    ));
    let mut host = FakeHost::new().with_stdin_script(script);
    assert_eq!(
        run_to_end(&mut vm, &mut host, TURN_STEPS, |host, wait| host
            .wait_for(wait.until_ns)),
        Ok(Exit::Code(0))
    );
    assert_eq!(
        host.stdout(),
        b"5000\n[\"first line\", \"second\", \"third\"]\ntrue\n"
    );

    let start = Counting::live();
    let (peak, exit) = Counting::peak_of(|| {
        let bytes = include_bytes!("../../../../fixtures/tasks/reclaim.agcb");
        let mut vm = Vm::load(bytes).unwrap();
        run_to_end(
            &mut vm,
            &mut FakeHost::new().with_max_waits(0),
            TURN_STEPS,
            |host, wait| host.wait_for(wait.until_ns),
        )
    });
    assert_eq!(exit, Ok(Exit::Code(0)));
    assert_eq!(Counting::live(), start);
    assert!(peak < 64 * 1024, "live allocations peaked at {peak} bytes");
}

#[test]
fn stdin_eof_rows() {
    let bytes = include_bytes!("../../../../fixtures/tasks/stdin-eof.agcb");
    for (next_input, expected) in [
        (StdinEvent::Eof, "eof late\n"),
        (StdinEvent::Chunk(b"next\n".to_vec()), "line late: next\n"),
    ] {
        let mut vm = Vm::load(bytes).unwrap();
        let mut host = FakeHost::new().with_stdin_script(vec![
            StdinEvent::Pending,
            StdinEvent::Pending,
            StdinEvent::Pending,
            StdinEvent::EofOnce,
            StdinEvent::Pending,
            next_input,
        ]);
        assert_eq!(
            run_to_end(&mut vm, &mut host, TURN_STEPS, |host, wait| host
                .wait_for(wait.until_ns)),
            Ok(Exit::Code(0))
        );
        assert_eq!(
            host.stdout(),
            format!("ready first\nready second\neof first\neof second\nready late\n{expected}")
                .as_bytes()
        );
    }
}

#[test]
fn cyclic_task_results_under_a_heap_limit() {
    let start = Counting::live();
    for wrapped in [false, true] {
        let mut code = vec![op(STEP, 1, 0, 0), opx(CONST, 2, 0)];
        for _ in 0..256 {
            code.extend([
                opx(CLOSURE, 0, 1),
                opx(CALL_BUILTIN, 0, SPAWN),
                opx(GLOBAL_SET, 0, 0),
                opx(CALL_BUILTIN, 0, AWAIT),
                op(MOVE, 1, 0, 0),
            ]);
            if !wrapped {
                code.extend([opx(CALL_BUILTIN, 1, AWAIT), opx(CALL_BUILTIN, 1, 2)]);
            }
            code.extend([op(MOVE, 0, 2, 0), op(MOVE, 1, 2, 0)]);
        }
        code.extend([opx(GLOBAL_SET, 2, 0), op(RETURN, 2, 0, 0)]);
        let main = F {
            params: 0,
            registers: 3,
            code,
        };
        let mut code = vec![opx(GLOBAL, 0, 0)];
        if wrapped {
            code.push(op(LIST, 0, 0, 1));
        }
        code.push(op(RETURN, 0, 0, 0));
        if wrapped {
            code.insert(0, op(STEP, 1, 0, 0));
        }
        let worker = F {
            params: 0,
            registers: 1,
            code,
        };
        let bytes = file_with(
            &[("Task.spawn", 1), ("Task.await", 1), ("Task.id", 1)],
            &[K::Nil],
            1,
            &[main, worker],
            0,
        );
        let before_vm = Counting::live();
        {
            let mut vm = Vm::load(&bytes).unwrap();
            let exit = Counting::with_limit(16 * 1024, || {
                run_to_end(
                    &mut vm,
                    &mut FakeHost::new().with_max_waits(0),
                    TURN_STEPS,
                    |host, wait| host.wait_for(wait.until_ns),
                )
                .unwrap()
            });
            if wrapped {
                assert!(
                    matches!(exit, Exit::Failed(d) if d.code == micro_vm::Code::RuntimeHeapLimit)
                );
                assert_eq!(exit.process_code(), 70);
            } else {
                assert_eq!(exit, Exit::Code(0));
            }
        }
        assert_eq!(Counting::live(), before_vm);
    }
    assert_eq!(Counting::live(), start);
}

#[test]
fn turn_costs_match_the_pinned_scheduler() {
    const STEPS: u64 = 1552;
    let bytes = include_bytes!("../../../../fixtures/tasks/turn_costs.agcb");
    let expected = include_str!("../../../../fixtures/tasks/turn_costs.expected");
    for budget in [TURN_STEPS, 31] {
        let mut vm = Vm::load(bytes).unwrap();
        vm.set_max_steps(STEPS);
        let mut host = FakeHost::new().with_max_waits(0);
        assert_eq!(
            run_to_end(&mut vm, &mut host, budget, |host, wait| host
                .wait_for(wait.until_ns)),
            Ok(Exit::Code(0))
        );
        let actual = str::from_utf8(host.stdout()).unwrap();
        assert_eq!(actual, expected);
        assert_eq!(vm.steps(), STEPS);
    }
}

#[test]
fn timer_rows() {
    let builtin = [
        ("Task.spawn", 2),
        ("Task.await", 1),
        ("Task.sleep", 1),
        ("IO.inspect", 1),
    ];

    // Two sleepers with the same deadline wake in sleep-call order.
    let main = F {
        params: 0,
        registers: 4,
        code: vec![
            op(STEP, 1, 0, 0),
            opx(CLOSURE, 0, 1),
            opx(CONST, 1, 0),
            opx(CALL_BUILTIN, 0, 0),
            opx(CLOSURE, 2, 1),
            opx(CONST, 3, 1),
            opx(CALL_BUILTIN, 2, 0),
            opx(CALL_BUILTIN, 0, 1),
            opx(CALL_BUILTIN, 2, 1),
            op(RETURN, 0, 0, 0),
        ],
    };
    let sleeper = F {
        params: 1,
        registers: 2,
        code: vec![
            op(STEP, 1, 0, 0),
            opx(CONST, 1, 2),
            opx(CALL_BUILTIN, 1, 2),
            op(MOVE, 1, 0, 0),
            opx(CALL_BUILTIN, 1, 3),
            op(RETURN, 0, 0, 0),
        ],
    };
    let ties = file_with(
        &builtin,
        &[K::Int(1), K::Int(2), K::Int(10)],
        0,
        &[main, sleeper],
        0,
    );
    let mut vm = Vm::load(&ties).unwrap();
    let mut host = FakeHost::new();
    assert_eq!(
        run_to_end(&mut vm, &mut host, TURN_STEPS, |host, wait| host
            .wait_for(wait.until_ns)),
        Ok(Exit::Code(0))
    );
    assert_eq!(host.stdout(), b"1\n2\n");
    assert_eq!(host.now_ns(), 11_000_000);

    // Different deadlines: Waiting reports the earliest deadline; tasks wake in deadline order.
    let main = F {
        params: 0,
        registers: 6,
        code: vec![
            op(STEP, 1, 0, 0),
            opx(CLOSURE, 0, 1),
            opx(CONST, 1, 0), // 30 ms
            opx(CALL_BUILTIN, 0, 0),
            opx(CLOSURE, 2, 1),
            opx(CONST, 3, 1), // 10 ms
            opx(CALL_BUILTIN, 2, 0),
            opx(CALL_BUILTIN, 0, 1),
            opx(CALL_BUILTIN, 2, 1),
            op(RETURN, 0, 0, 0),
        ],
    };
    let sleeper_echo_fn = || F {
        params: 1,
        registers: 2,
        code: vec![
            op(STEP, 1, 0, 0),
            op(MOVE, 1, 0, 0),
            opx(CALL_BUILTIN, 1, 2),
            op(MOVE, 1, 0, 0),
            opx(CALL_BUILTIN, 1, 3),
            op(RETURN, 0, 0, 0),
        ],
    };
    let earliest = file_with(
        &builtin,
        &[K::Int(30), K::Int(10)],
        0,
        &[main, sleeper_echo_fn()],
        0,
    );
    let mut vm = Vm::load(&earliest).unwrap();
    let mut host = FakeHost::new();
    let mut waits = Vec::new();
    assert_eq!(
        run_to_end(&mut vm, &mut host, TURN_STEPS, |host, wait| {
            waits.push(wait);
            host.wait_for(wait.until_ns);
        }),
        Ok(Exit::Code(0))
    );
    assert_eq!(host.stdout(), b"10\n30\n");
    assert_eq!(
        waits,
        vec![
            Wait {
                until_ns: Some(11_000_000),
                stdin: false,
                host: false,
                net: false,
            },
            Wait {
                until_ns: Some(31_000_000),
                stdin: false,
                host: false,
                net: false,
            },
        ]
    );

    // A sleeper whose deadline passes during a busy task's turn wakes to the back of ready,
    // behind the yielded busy task.
    struct AdvancingHost {
        inner: FakeHost,
        now_ns: u64,
        step_ns: u64,
    }
    impl Clock for AdvancingHost {
        fn now_ns(&self) -> u64 {
            self.now_ns
        }
    }
    impl Memory for AdvancingHost {
        fn available(&self) -> usize {
            self.inner.available()
        }
    }
    impl Console for AdvancingHost {
        fn write_stdout(&mut self, bytes: &[u8]) -> Result<(), WriteError> {
            self.now_ns = self.now_ns.saturating_add(self.step_ns);
            self.inner.write_stdout(bytes)
        }
        fn write_stderr(&mut self, bytes: &[u8]) -> Result<(), WriteError> {
            self.inner.write_stderr(bytes)
        }
        fn read_stdin(&mut self, buf: &mut [u8]) -> StdinRead {
            self.inner.read_stdin(buf)
        }
    }
    let main = F {
        params: 0,
        registers: 4,
        code: vec![
            op(STEP, 1, 0, 0),
            opx(CLOSURE, 0, 1),
            opx(CONST, 1, 0),
            opx(CALL_BUILTIN, 0, 0),
            opx(CLOSURE, 2, 2),
            opx(CONST, 3, 1),
            opx(CALL_BUILTIN, 2, 0),
            opx(CALL_BUILTIN, 0, 1),
            opx(CALL_BUILTIN, 2, 1),
            op(RETURN, 0, 0, 0),
        ],
    };
    let busy = F {
        params: 1,
        registers: 2,
        code: vec![
            op(STEP, 1, 0, 0),
            op(MOVE, 1, 0, 0),
            opx(CALL_BUILTIN, 1, 3),
            op(STEP, 2001, 0, 0),
            opx(CONST, 1, 2),
            opx(CALL_BUILTIN, 1, 3),
            op(RETURN, 0, 0, 0),
        ],
    };
    let interleave = file_with(
        &builtin,
        &[K::Int(1), K::Int(100), K::Int(200), K::Int(10)],
        0,
        &[main, sleeper_echo_fn(), busy],
        0,
    );
    let mut vm = Vm::load(&interleave).unwrap();
    let mut host = AdvancingHost {
        inner: FakeHost::new(),
        now_ns: 0,
        step_ns: 2_000_000,
    };
    assert_eq!(
        run_to_end(&mut vm, &mut host, TURN_STEPS, |host, wait| {
            if let Some(ns) = wait.until_ns {
                host.now_ns = host.now_ns.max(ns);
            }
        }),
        Ok(Exit::Code(0))
    );
    assert_eq!(host.inner.stdout(), b"100\n200\n1\n");

    // Negative sleep fails with RUNTIME-INVALID-DURATION at span + 1.
    let neg = file_with(
        &[("Task.sleep", 1)],
        &[K::Int(-1)],
        0,
        &[F {
            params: 0,
            registers: 1,
            code: vec![
                op(STEP, 1, 0, 0),
                opx(CONST, 0, 0),
                opx(CALL_BUILTIN, 0, 0),
                op(RETURN, 0, 0, 0),
            ],
        }],
        0,
    );
    let mut vm = Vm::load(&neg).unwrap();
    let mut host = FakeHost::new().with_max_waits(0);
    assert_eq!(
        run_to_end(&mut vm, &mut host, TURN_STEPS, |host, wait| host
            .wait_for(wait.until_ns)),
        Ok(Exit::Failed(
            micro_vm::Diagnostic::new(Code::RuntimeInvalidDuration).at(Span(3))
        ))
    );

    let huge = file_with(
        &[("Task.sleep", 1)],
        &[K::Int(i64::MAX)],
        0,
        &[F {
            params: 0,
            registers: 1,
            code: vec![
                op(STEP, 1, 0, 0),
                opx(CONST, 0, 0),
                opx(CALL_BUILTIN, 0, 0),
                op(RETURN, 0, 0, 0),
            ],
        }],
        0,
    );
    let mut vm = Vm::load(&huge).unwrap();
    let mut host = FakeHost::new();
    let waiting = Status::Waiting(Wait {
        until_ns: None,
        stdin: false,
        host: false,
        net: false,
    });
    assert_eq!(vm.run(&mut host, TURN_STEPS), waiting);
    host.wait_for(Some(u64::MAX));
    assert_eq!(vm.run(&mut host, TURN_STEPS), waiting);
}

#[test]
fn time_builtins_and_timer_heap_limit() {
    let time_bytes = file_with(
        &[
            ("Time.now_ms", 0),
            ("Time.monotonic_ms", 0),
            ("Time.monotonic_ns", 0),
            ("Task.sleep", 1),
            ("IO.inspect", 1),
        ],
        &[K::Int(25)],
        0,
        &[F {
            params: 0,
            registers: 2,
            code: vec![
                op(STEP, 1, 0, 0),
                opx(CALL_BUILTIN, 0, 0),
                opx(CALL_BUILTIN, 0, 4),
                opx(CONST, 0, 0),
                opx(CALL_BUILTIN, 0, 3),
                opx(CALL_BUILTIN, 0, 1),
                opx(CALL_BUILTIN, 0, 4),
                opx(CALL_BUILTIN, 0, 2),
                opx(CALL_BUILTIN, 0, 4),
                op(RETURN, 0, 0, 0),
            ],
        }],
        0,
    );
    let mut vm = Vm::load(&time_bytes).unwrap();
    let mut host = FakeHost::new().with_wall_ms(Some(1_700_000_000_123));
    assert_eq!(
        run_to_end(&mut vm, &mut host, TURN_STEPS, |host, wait| host
            .wait_for(wait.until_ns)),
        Ok(Exit::Code(0))
    );
    assert_eq!(host.stdout(), b"1700000000123\n26\n26000000\n");

    // Unavailable wall clock returns RUNTIME-INTERNAL.
    let mut vm = Vm::load(&time_bytes).unwrap();
    let mut host = FakeHost::new().with_wall_ms(None);
    assert_eq!(
        run_to_end(&mut vm, &mut host, TURN_STEPS, |host, wait| host
            .wait_for(wait.until_ns)),
        Ok(Exit::Failed(
            micro_vm::Diagnostic::new(Code::RuntimeInternal).at(Span(1))
        ))
    );

    // Timer storage growth is fallible and bounded by --max-heap.
    let main = F {
        params: 0,
        registers: 3,
        code: vec![
            op(STEP, 1, 0, 0),
            opx(CLOSURE, 0, 1),
            opx(CONST, 1, 0),
            opx(CALL_BUILTIN, 0, 0),
            opx(JUMP, 0, 0),
        ],
    };
    let sleeper = F {
        params: 1,
        registers: 1,
        code: vec![
            op(STEP, 1, 0, 0),
            op(MOVE, 0, 0, 0),
            opx(CALL_BUILTIN, 0, 1),
            op(RETURN, 0, 0, 0),
        ],
    };
    let flood = file_with(
        &[("Task.spawn", 2), ("Task.sleep", 1)],
        &[K::Int(1000)],
        0,
        &[main, sleeper],
        0,
    );
    let mut vm = Vm::load(&flood).unwrap();
    let exit = Counting::with_limit(8 * 1024, || {
        run_to_end(
            &mut vm,
            &mut FakeHost::new().with_max_waits(0),
            TURN_STEPS,
            |host, wait| host.wait_for(wait.until_ns),
        )
        .unwrap()
    });
    assert!(matches!(exit, Exit::Failed(d) if d.code == Code::RuntimeHeapLimit));
}

#[test]
fn repeated_sleeps_return_to_baseline() {
    const SLEEPS: i64 = 100_000;
    let bytes = file_with(
        &[("Task.sleep", 1)],
        &[K::Int(0), K::Int(1), K::Int(SLEEPS)],
        0,
        &[F {
            params: 0,
            registers: 3,
            code: vec![
                op(STEP, 1, 0, 0),
                opx(CONST, 0, 0), // i = 0
                opx(CONST, 1, 2), // limit = 100_000
                op(STEP, 1, 0, 0),
                op(LT_I, 2, 0, 1),
                opx(JUMP_IF_FALSE, 2, 11),
                opx(CONST, 2, 1),
                opx(CALL_BUILTIN, 2, 0),
                opx(CONST, 2, 1),
                op(ADD_I, 0, 0, 2),
                opx(JUMP, 0, 3),
                op(RETURN, 0, 0, 0),
            ],
        }],
        0,
    );
    let start = Counting::live();
    {
        let mut vm = Vm::load(&bytes).unwrap();
        let mut host = FakeHost::new().with_max_waits(100_000);
        assert_eq!(
            run_to_end(&mut vm, &mut host, TURN_STEPS, |host, wait| host
                .wait_for(wait.until_ns)),
            Ok(Exit::Code(0))
        );
        assert_eq!(host.now_ns(), (SLEEPS as u64) * 2_000_000);
    }
    assert_eq!(Counting::live(), start);
}

#[test]
fn crash_and_cancel_outcomes_match_c_vm() {
    macro_rules! row {
        ($name:literal, $exit:expr, $code:expr, $waits:expr) => {
            (
                include_bytes!(concat!("../../../../fixtures/tasks/", $name, ".agcb")).as_slice(),
                include_str!(concat!("../../../../fixtures/tasks/", $name, ".stdout")),
                include_str!(concat!("../../../../fixtures/tasks/", $name, ".stderr")),
                $exit,
                $code,
                $waits,
            )
        };
    }
    for (bytes, stdout, stderr, status, code, waits) in [
        row!("crash_timeout", 0, None, 1),
        row!("native_crash", 0, None, 2),
        row!("crash_chain", 1, Some("RUNTIME-TASK-CRASHED"), 0),
        row!("cancel_waits", 0, None, 0),
        row!("cancel_explicit", 0, None, 0),
    ] {
        let mut vm = Vm::load(bytes).unwrap();
        vm.set_json_diagnostics(true);
        let mut host = FakeHost::new()
            .with_max_waits(waits)
            .with_stdin_script(vec![StdinEvent::Pending, StdinEvent::Pending]);
        let exit = run_to_end(&mut vm, &mut host, TURN_STEPS, |host, wait| {
            host.wait_for(wait.until_ns)
        })
        .unwrap();
        assert_eq!(exit.process_code(), status);
        assert_eq!(host.notices.concat(), host.stderr());
        let mut actual = String::from_utf8(host.stderr().to_vec()).unwrap();
        let found = if let Exit::Failed(diag) = exit {
            actual.push_str(&vm.diagnostic_json(&diag));
            Some(diag.code.as_str())
        } else {
            None
        };
        assert_eq!(found, code);
        assert_eq!(host.stdout(), stdout.as_bytes());
        assert_eq!(actual, stderr);
    }
}

#[test]
fn dropped_crashes_keep_only_the_first_summary_message() {
    #[derive(Default)]
    struct Sink {
        fake: FakeHost,
        records: usize,
    }

    impl Clock for Sink {
        fn now_ns(&self) -> u64 {
            self.fake.now_ns()
        }
    }

    impl Memory for Sink {
        fn available(&self) -> usize {
            self.fake.available()
        }
    }

    impl Console for Sink {
        fn write_stdout(&mut self, bytes: &[u8]) -> Result<(), WriteError> {
            self.fake.write_stdout(bytes)
        }

        fn write_stderr(&mut self, bytes: &[u8]) -> Result<(), WriteError> {
            if bytes.starts_with(b"{\"unobserved_crashes\"") {
                self.fake.write_stderr(bytes)
            } else {
                self.records += 1;
                Ok(())
            }
        }

        fn read_stdin(&mut self, bytes: &mut [u8]) -> StdinRead {
            self.fake.read_stdin(bytes)
        }
    }

    let baseline = Counting::live();
    Counting::with_limit(64 * 1024, || {
        let bytes = include_bytes!("../../../../fixtures/tasks/crash_100k.agcb");
        let mut vm = Vm::load(bytes).unwrap();
        vm.set_json_diagnostics(true);
        let mut host = Sink::default();
        assert_eq!(
            run_to_end(&mut vm, &mut host, TURN_STEPS, |host, wait| host
                .fake
                .wait_for(wait.until_ns)),
            Ok(Exit::Code(1))
        );
        assert_eq!(host.records, 100_000);
        assert_eq!(host.fake.stdout(), b"100000\n");
        assert_eq!(
            host.fake.stderr(),
            include_bytes!("../../../../fixtures/tasks/crash_100k.stderr")
        );
    });
    assert_eq!(Counting::live(), baseline);
}

#[test]
fn native_callbacks_park_and_release_their_machines() {
    macro_rules! row {
        ($name:literal, $waits:expr, $stderr:expr) => {
            (
                include_bytes!(concat!("../../../../fixtures/tasks/", $name, ".agcb")).as_slice(),
                include_bytes!(concat!("../../../../fixtures/tasks/", $name, ".stdout")).as_slice(),
                $waits,
                $stderr,
            )
        };
    }
    for (bytes, stdout, waits, stderr) in [
        row!("native_each", 0, &[][..]),
        row!("native_await", 1, &[][..]),
        row!("native_map", 0, &[][..]),
        row!("native_cancel", 0, &[][..]),
        row!(
            "native_crash",
            2,
            include_bytes!("../../../../fixtures/tasks/native_crash.plain")
        ),
    ] {
        let start = Counting::live();
        {
            let mut vm = Vm::load(bytes).unwrap();
            let mut host = FakeHost::new().with_max_waits(waits);
            let mut count = 0;
            let exit = run_to_end(&mut vm, &mut host, TURN_STEPS, |host, wait| {
                count += 1;
                host.wait_for(wait.until_ns);
            });
            assert_eq!(exit, Ok(Exit::Code(0)));
            assert_eq!(count, waits);
            assert_eq!(host.stdout(), stdout);
            assert_eq!(host.stderr(), stderr);
        }
        assert_eq!(Counting::live(), start);
    }
}

#[test]
fn nested_maps_resume_after_input_at_every_step_limit() {
    const STEPS: u64 = 46;
    let bytes = include_bytes!("../../../../fixtures/tasks/native_nested.agcb");
    let input = include_bytes!("../../../../fixtures/tasks/native_nested.stdin");
    let stdout = include_bytes!("../../../../fixtures/tasks/native_nested.stdout");
    for limit in 1..=STEPS {
        let script = input
            .split_inclusive(|b| *b == b'\n')
            .flat_map(|line| [StdinEvent::Pending, StdinEvent::Chunk(line.to_vec())])
            .collect();
        let mut host = FakeHost::new().with_stdin_script(script);
        let mut vm = Vm::load(bytes).unwrap();
        vm.set_max_steps(limit);
        let mut waits = 0;
        let exit = run_to_end(&mut vm, &mut host, TURN_STEPS, |host, wait| {
            assert_eq!(wait.until_ns, None);
            waits += 1;
            host.wait_for(None);
        })
        .unwrap();
        if limit < STEPS {
            let Exit::Failed(diag) = exit else {
                panic!("limit {limit}: {exit:?}")
            };
            assert_eq!(diag.code.as_str(), "RUNTIME-STEP-LIMIT");
            assert!(stdout.starts_with(host.stdout()));
        } else {
            assert_eq!(exit, Exit::Code(0));
            assert_eq!(host.stdout(), stdout);
            assert_eq!(waits, 4);
        }
    }
}
