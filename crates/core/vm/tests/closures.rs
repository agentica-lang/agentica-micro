#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
#![allow(clippy::unwrap_used, clippy::panic)]

//! `CLOSURE` and `CALL_VALUE` (18.4.5) on whole files built by `common`: the
//! snapshot of the captures, their place after the parameters, the checks of
//! a call and their spans. The codes and spans are those of the C VM
//! (`vm/interp.c` `call_value`): a value that is not a function is
//! `RUNTIME-INTERNAL` at span 0, a call that does not match the function is
//! the same code at the call, and the 10,000th frame is the stack limit at the
//! call.

mod common;

use common::*;
use micro_vm::MAX_FRAMES;

/// `f1(x) = x - c0 + c1`: one parameter, two captures.
fn adder() -> F {
    F {
        params: 1,
        registers: 4,
        code: vec![
            op(STEP, 1, 0, 0),
            op(SUB_I, 3, 0, 1),
            op(ADD_I, 0, 3, 2),
            op(RETURN, 0, 0, 0),
        ],
    }
}

fn main_calling(argc: u16, tail: Vec<[u16; 4]>) -> Vec<u8> {
    let mut code = vec![
        op(STEP, 1, 0, 0),
        opx(CONST, 0, 0),
        opx(CONST, 1, 1),
        opx(CLOSURE, 0, 1),
        opx(CONST, 1, 2),
        opx(CONST, 2, 3),
        op(CALL_VALUE, 0, argc, 0),
    ];
    code.extend(tail);
    let main = F {
        params: 0,
        registers: 4,
        code,
    };
    file_captures(
        &[],
        &[K::Int(100), K::Int(5), K::Int(30), K::Int(40)],
        0,
        &[main, adder()],
        &[0, 2],
        0,
    )
}

#[test]
fn a_call_takes_the_captures_after_the_parameters_and_returns_into_its_register() {
    // The parameter is 30 and the captures are 100 and 5, main's R0 and R1
    // when CLOSURE ran (main sets R1 to 30 afterwards: a snapshot): 30 - 100
    // + 5.
    let bytes = main_calling(1, vec![op(RETURN, 0, 0, 0)]);
    assert_eq!(run(&bytes, None), "ok -65 steps=2");
}

#[test]
fn a_function_value_has_a_text_and_lives_in_a_list() {
    let value = F {
        params: 0,
        registers: 3,
        code: vec![
            op(STEP, 1, 0, 0),
            opx(CLOSURE, 0, 1),
            op(MOVE, 1, 0, 0),
            op(LIST, 0, 0, 2),
            op(RETURN, 0, 0, 0),
        ],
    };
    let unit = F {
        params: 0,
        registers: 1,
        code: vec![op(STEP, 1, 0, 0), op(RETURN, 0, 0, 0)],
    };
    let bytes = file(&[], 0, &[value, unit], 0);
    assert_eq!(run(&bytes, None), "ok [<Fn>, <Fn>] steps=1");
}

#[test]
fn a_call_that_does_not_match_is_an_internal_error_at_the_call() {
    // two arguments for a function of one parameter: span of CALL_VALUE (6)
    let bytes = main_calling(2, vec![op(RETURN, 0, 0, 0)]);
    assert_eq!(run(&bytes, None), "err RUNTIME-INTERNAL span=6 steps=1");
}

#[test]
fn a_value_that_is_not_a_function_is_an_internal_error_at_span_zero() {
    let main = F {
        params: 0,
        registers: 2,
        code: vec![
            op(STEP, 1, 0, 0),
            opx(CONST, 0, 0),
            op(CALL_VALUE, 0, 0, 0),
            op(RETURN, 0, 0, 0),
        ],
    };
    let bytes = file(&[K::Int(1)], 0, &[main], 0);
    assert_eq!(run(&bytes, None), "err RUNTIME-INTERNAL span=0 steps=1");
}

/// Every frame makes a function value of function 1 (no captures) and calls
/// it, so main and each callee run the same three instructions.
fn endless_calls() -> Vec<u8> {
    let code = vec![
        op(STEP, 1, 0, 0),
        opx(CLOSURE, 0, 1),
        op(CALL_VALUE, 0, 0, 0),
        op(RETURN, 0, 0, 0),
    ];
    let frame = || F {
        params: 0,
        registers: 2,
        code: code.clone(),
    };
    file(&[], 0, &[frame(), frame()], 0)
}

#[test]
fn the_frame_limit_is_reached_at_the_call_value() {
    assert_eq!(
        run(&endless_calls(), None),
        format!("err RUNTIME-STACK-OVERFLOW span=2 steps={MAX_FRAMES}")
    );
}

#[test]
fn a_call_value_returns_to_a_frame_that_reaches_higher() {
    // main holds 42 in R3, above the extent of the callee's frame: the return
    // must cut the registers back to where they were, not to the callee's base.
    let main = F {
        params: 0,
        registers: 4,
        code: vec![
            op(STEP, 1, 0, 0),
            opx(CONST, 3, 0),
            opx(CLOSURE, 0, 1),
            op(CALL_VALUE, 0, 0, 0),
            op(RETURN, 3, 0, 0),
        ],
    };
    let unit = F {
        params: 0,
        registers: 1,
        code: vec![op(STEP, 1, 0, 0), op(RETURN, 0, 0, 0)],
    };
    let bytes = file(&[K::Int(42)], 0, &[main, unit], 0);
    assert_eq!(run(&bytes, None), "ok 42 steps=2");
}

#[test]
fn a_function_value_has_no_equality_and_is_not_the_same_as_another_kind() {
    let compare = |op_code: u16, other: bool| {
        let main = F {
            params: 0,
            registers: 3,
            code: vec![
                op(STEP, 1, 0, 0),
                opx(CLOSURE, 0, 1),
                if other {
                    opx(CONST, 1, 0)
                } else {
                    op(MOVE, 1, 0, 0)
                },
                op(op_code, 2, 0, 1),
                op(RETURN, 2, 0, 0),
            ],
        };
        let unit = F {
            params: 0,
            registers: 1,
            code: vec![op(STEP, 1, 0, 0), op(RETURN, 0, 0, 0)],
        };
        run(&file(&[K::Int(1)], 0, &[main, unit], 0), None)
    };
    for op_code in [EQ, NE, SAME] {
        assert_eq!(
            compare(op_code, false),
            "err RUNTIME-INTERNAL span=0 steps=1",
            "{op_code}"
        );
    }
    assert_eq!(compare(SAME, true), "ok false steps=1");
}

#[global_allocator]
static COUNTING: micro_testkit::Counting = micro_testkit::Counting;

#[test]
fn closure_header_failure_releases_all_ten_captures() {
    use micro_testkit::{Counting, FakeHost};
    use micro_value::Value;
    use micro_vm::{Code, Exit, Run, Status, Vm};

    let bytes = file_captures(
        &[],
        &[],
        0,
        &[
            F {
                params: 0,
                registers: 10,
                code: vec![op(STEP, 1, 0, 0), opx(CLOSURE, 0, 1), op(RETURN, 0, 0, 0)],
            },
            F {
                params: 0,
                registers: 10,
                code: vec![op(STEP, 1, 0, 0), op(RETURN, 0, 0, 0)],
            },
        ],
        &[0, 10],
        0,
    );
    struct UnlimitedMemory(FakeHost);
    impl micro_ports::Clock for UnlimitedMemory {
        fn now_ns(&self) -> u64 {
            self.0.now_ns()
        }
    }
    impl micro_ports::Console for UnlimitedMemory {
        fn write_stdout(&mut self, bytes: &[u8]) -> Result<(), micro_ports::WriteError> {
            self.0.write_stdout(bytes)
        }
        fn write_stderr(&mut self, bytes: &[u8]) -> Result<(), micro_ports::WriteError> {
            self.0.write_stderr(bytes)
        }
        fn read_stdin(&mut self, buf: &mut [u8]) -> micro_ports::StdinRead {
            self.0.read_stdin(buf)
        }
    }
    impl micro_ports::Memory for UnlimitedMemory {
        fn available(&self) -> usize {
            usize::MAX
        }
    }

    let mut vm = Vm::load(&bytes).unwrap();
    let baseline = Counting::live();
    let mut host = UnlimitedMemory(FakeHost::new());
    let status = Counting::with_limit(10 * size_of::<Value>(), || vm.run(&mut host, 100));
    assert!(
        matches!(
            status,
            Status::Finished(Exit::Failed(d))
                if d.code == Code::RuntimeHeapLimit && d.span == Some(micro_vm::Span(1))
        ),
        "expected RUNTIME-HEAP-LIMIT at CLOSURE span 1, got {status:?}"
    );
    assert!(vm.result().is_none());
    assert_eq!(Counting::live(), baseline);
}
