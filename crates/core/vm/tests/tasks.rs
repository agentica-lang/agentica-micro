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
