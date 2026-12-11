#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
#![allow(clippy::unwrap_used, clippy::arithmetic_side_effects, clippy::panic)]
//! The `STEP` cutoff for 4096 bytes of slack, and allocation-free
//! whole-run teardown after `RUNTIME-HEAP-LIMIT`.

mod common;

use common::{
    ADD_I, CALL_BUILTIN, CLOSURE, CONST, F, JUMP, K, LIST, RETURN, STEP, Shapes, file, file_shapes,
    file_with, op, opx,
};
use micro_ports::{Clock, Console, Memory, StdinRead, WriteError};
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

    let baseline = Counting::live();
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
    drop(vm);
    assert_eq!(Counting::live(), baseline);

    let mut vm = Vm::load(&bytes).unwrap();
    let status = Counting::with_limit(HEAP_MARGIN, || vm.run(&mut host, TURN_STEPS));
    assert_eq!(status, Status::Finished(Exit::Code(0)));
    assert_eq!(vm.result().and_then(Value::as_int), Some(42));
    drop(vm);
    assert_eq!(Counting::live(), baseline);
}

#[test]
fn native_callback_turn_checks_heap_margin() {
    use std::cell::Cell;

    struct DropBelowAfter {
        inner: FakeHost,
        reads: Cell<usize>,
        drop_after: usize,
    }
    impl Clock for DropBelowAfter {
        fn now_ns(&self) -> u64 {
            self.inner.now_ns()
        }
    }
    impl Console for DropBelowAfter {
        fn write_stdout(&mut self, bytes: &[u8]) -> Result<(), WriteError> {
            self.inner.write_stdout(bytes)
        }
        fn write_stderr(&mut self, bytes: &[u8]) -> Result<(), WriteError> {
            self.inner.write_stderr(bytes)
        }
        fn read_stdin(&mut self, buf: &mut [u8]) -> StdinRead {
            self.inner.read_stdin(buf)
        }
    }
    impl Memory for DropBelowAfter {
        fn available(&self) -> usize {
            let n = self.reads.get();
            self.reads.set(n + 1);
            if n < self.drop_after {
                HEAP_MARGIN
            } else {
                HEAP_MARGIN - 1
            }
        }
    }

    // 4-element list mapped over a 2-instruction callback (no STEP inside).
    let mut list_code = vec![op(STEP, 1, 0, 0)];
    list_code.extend((0..4_u16).map(|r| opx(CONST, r + 2, 0)));
    list_code.push(op(LIST, 0, 2, 4));
    list_code.push(opx(CLOSURE, 1, 1));
    list_code.push(opx(CALL_BUILTIN, 0, 0));
    list_code.push(op(RETURN, 0, 0, 0));
    let bytes = file_with(
        &[("List.map", 2)],
        &[K::Int(1)],
        0,
        &[
            F {
                params: 0,
                registers: 6,
                code: list_code,
            },
            F {
                params: 1,
                registers: 1,
                code: vec![op(ADD_I, 0, 0, 0), op(RETURN, 0, 0, 0)],
            },
        ],
        0,
    );

    let baseline = Counting::live();
    let mut host = DropBelowAfter {
        inner: FakeHost::new(),
        reads: Cell::new(0),
        drop_after: 2,
    };
    let mut vm = Vm::load(&bytes).unwrap();
    let status = vm.run(&mut host, TURN_STEPS);
    assert!(
        matches!(
            status,
            Status::Finished(Exit::Failed(d))
                if d.code == Code::RuntimeHeapLimit && d.span == Some(Span(7))
        ),
        "expected RUNTIME-HEAP-LIMIT at CALL_BUILTIN span 7 mid-map, got {status:?}"
    );
    assert!(host.reads.get() > 2);
    drop(vm);
    assert_eq!(Counting::live(), baseline);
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
    let requests = Counting::attempts();
    Counting::with_limit(0, || drop(vm));
    assert_eq!(Counting::attempts(), requests);
    assert_eq!(Counting::live(), baseline);
}

#[test]
fn loading_many_variants_stores_the_enum_name_once() {
    let labels: Vec<_> = (0..256).map(|i| format!("Variant{i}")).collect();
    let variants: Vec<_> = labels.iter().map(|label| (label.as_str(), 1)).collect();
    let load_bytes = |name| {
        let bytes = file_shapes(
            &Shapes {
                structs: &[],
                enums: &[(name, &variants)],
                updates: &[],
                builtins: &[],
            },
            &[],
            &[F {
                params: 0,
                registers: 1,
                code: vec![op(RETURN, 0, 0, 0)],
            }],
        );
        let baseline = Counting::live();
        let vm = Vm::load(&bytes).unwrap();
        let held = Counting::live() - baseline;
        drop(vm);
        assert_eq!(Counting::live(), baseline);
        held
    };
    let short = "EnumName";
    let long = short.repeat(8192);
    assert_eq!(
        load_bytes(&long) - load_bytes(short),
        long.len() - short.len()
    );
}
