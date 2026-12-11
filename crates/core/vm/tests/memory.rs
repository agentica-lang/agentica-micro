#![allow(clippy::unwrap_used, clippy::arithmetic_side_effects, clippy::panic)]
//! Heap margin at `STEP`, worst-case unasked allocation, and whole-run
//! live-byte cleanup after `RUNTIME-HEAP-LIMIT`.

mod common;

use common::{
    CALL, CALL_BUILTIN, CONST, F, JUMP, K, LIST, MAP, RETURN, STEP, file, file_with, op, opx,
};
use micro_testkit::{Counting, FakeHost};
use micro_value::Value;
use micro_vm::{Code, Exit, HEAP_MARGIN, Run, Span, Status, TURN_STEPS, Vm, run_to_end};

#[global_allocator]
static COUNTING: Counting = Counting;

#[test]
fn step_margin_stops_just_below_and_passes_at_margin() {
    let bytes = file(
        &[K::Int(42)],
        0,
        &[F {
            params: 0,
            registers: 1,
            code: vec![op(STEP, 1, 0, 0), opx(CONST, 0, 0), op(RETURN, 0, 0, 0)],
        }],
        0,
    );

    let mut host = FakeHost::new();
    let mut vm = Vm::load(&bytes).unwrap();
    let status = Counting::with_limit(HEAP_MARGIN - 1, || vm.run(&mut host, TURN_STEPS));
    assert_eq!(
        status,
        Status::Finished(Exit::Failed(
            micro_vm::Diagnostic::new(Code::RuntimeHeapLimit).at(Span(0))
        ))
    );
    assert!(vm.result().is_none());

    let mut vm = Vm::load(&bytes).unwrap();
    let status = Counting::with_limit(HEAP_MARGIN, || vm.run(&mut host, TURN_STEPS));
    assert_eq!(status, Status::Finished(Exit::Code(0)));
    assert_eq!(vm.result().and_then(Value::as_int), Some(42));
}

#[test]
fn single_instruction_allocations_stay_below_heap_margin() {
    let mut host = FakeHost::new();

    // Build a 32-element list in one `LIST` instruction.
    let mut list_code = vec![op(STEP, 1, 0, 0)];
    list_code.extend((0..32_u16).map(|r| opx(CONST, r + 1, 0)));
    list_code.push(op(LIST, 0, 1, 32));
    list_code.push(op(RETURN, 0, 0, 0));
    let list_bytes = file(
        &[K::Int(7)],
        0,
        &[F {
            params: 0,
            registers: 33,
            code: list_code,
        }],
        0,
    );
    let mut vm = Vm::load(&list_bytes).unwrap();
    let (list_peak, status) = Counting::peak_of(|| vm.run(&mut host, TURN_STEPS));
    assert_eq!(status, Status::Finished(Exit::Code(0)));
    assert!(
        list_peak < HEAP_MARGIN,
        "32-item LIST allocated {list_peak} >= {HEAP_MARGIN}"
    );

    // Build a 16-entry map in one `MAP` instruction.
    let mut constants = Vec::new();
    let mut map_code = vec![op(STEP, 1, 0, 0)];
    for i in 0..16_u16 {
        constants.push(K::Int(i64::from(i)));
        map_code.push(opx(CONST, 1 + 2 * i, i.into()));
        map_code.push(opx(CONST, 2 + 2 * i, i.into()));
    }
    map_code.push(op(MAP, 0, 1, 16));
    map_code.push(op(RETURN, 0, 0, 0));
    let map_bytes = file(
        &constants,
        0,
        &[F {
            params: 0,
            registers: 33,
            code: map_code,
        }],
        0,
    );
    let mut vm = Vm::load(&map_bytes).unwrap();
    let (map_peak, status) = Counting::peak_of(|| vm.run(&mut host, TURN_STEPS));
    assert_eq!(status, Status::Finished(Exit::Code(0)));
    assert!(
        map_peak < HEAP_MARGIN,
        "16-entry MAP allocated {map_peak} >= {HEAP_MARGIN}"
    );

    // Call a frame with 16 registers (`CALL` + `RETURN`).
    let call_bytes = file(
        &[],
        0,
        &[
            F {
                params: 0,
                registers: 1,
                code: vec![op(STEP, 1, 0, 0), opx(CALL, 0, 1), op(RETURN, 0, 0, 0)],
            },
            F {
                params: 0,
                registers: 16,
                code: vec![op(RETURN, 0, 0, 0)],
            },
        ],
        0,
    );
    let mut vm = Vm::load(&call_bytes).unwrap();
    let (call_peak, status) = Counting::peak_of(|| vm.run(&mut host, TURN_STEPS));
    assert_eq!(status, Status::Finished(Exit::Code(0)));
    assert!(
        call_peak < HEAP_MARGIN,
        "CALL frame allocated {call_peak} >= {HEAP_MARGIN}"
    );
}

#[test]
fn whole_run_live_bytes_return_to_baseline_after_heap_limit() {
    let bytes = file_with(
        &[("List.append", 2)],
        &[K::Int(1)],
        0,
        &[F {
            params: 0,
            registers: 3,
            code: vec![
                op(STEP, 1, 0, 0),
                op(LIST, 1, 0, 0),
                opx(CONST, 2, 0),
                op(STEP, 1, 0, 0),
                opx(CALL_BUILTIN, 1, 0),
                opx(JUMP, 0, 3),
            ],
        }],
        0,
    );

    let baseline = Counting::live();
    let mut host = FakeHost::new();
    let mut vm = Vm::load(&bytes).unwrap();
    let exit = Counting::with_limit(64 * 1024, || {
        run_to_end(&mut vm, &mut host, TURN_STEPS, |host, wait| {
            host.wait_for(wait.until_ns);
        })
    })
    .unwrap();
    assert!(
        matches!(exit, Exit::Failed(d) if d.code == Code::RuntimeHeapLimit),
        "expected RUNTIME-HEAP-LIMIT, got {exit:?}"
    );
    assert!(vm.result().is_none());
    drop(vm);
    assert_eq!(Counting::live(), baseline);
}
