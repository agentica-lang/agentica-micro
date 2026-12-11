#![allow(
    clippy::disallowed_macros,
    clippy::disallowed_methods,
    clippy::panic,
    clippy::unwrap_used
)]

mod common;

use common::*;
use micro_testkit::{Counting, FakeHost, StdinEvent};
use micro_vm::{Exit, Stuck, TURN_STEPS, Vm, run_to_end};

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
    let stuck = file_with(&builtin, &[K::Nil], 1, &[main, worker], 0);
    for (bytes, result, stdout, steps) in [
        (busy, Ok(Exit::Code(0)), "1\n2\n1\n1\n2\n2\n1\n2\n", 8005),
        (stuck, Err(Stuck), "", 2),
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
    const STEPS: u64 = 1494;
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
