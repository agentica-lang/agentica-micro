#![allow(clippy::unwrap_used, clippy::panic)]

//! The interpreter core: registers, calls, tail calls, globals, `STEP` and the
//! limits, on whole files built by `common`. A row is the file, an optional
//! step limit and what the run gives: the value `main` returned, or the code
//! and span of the failure, then the steps charged.

mod common;

use common::*;
use micro_testkit::FakeHost;
use micro_vm::{Exit, MAX_FRAMES, Run, Status, TURN_STEPS, Vm};

fn run(bytes: &[u8], limit: Option<u64>) -> String {
    let mut vm = Vm::load(bytes).unwrap();
    if let Some(limit) = limit {
        vm.set_max_steps(limit);
    }
    let mut host = FakeHost::new();
    let status = loop {
        match vm.run(&mut host, TURN_STEPS) {
            Status::Yielded => {}
            other => break other,
        }
    };
    let steps = vm.steps();
    match status {
        Status::Finished(Exit::Code(0)) => {
            let mut text = String::new();
            vm.result().unwrap().write_debug(&mut text).unwrap();
            format!("ok {text} steps={steps}")
        }
        Status::Finished(Exit::Failed(d)) => {
            let span = d.span.map_or(-1, |s| i64::from(s.0));
            format!("err {} span={span} steps={steps}", d.code)
        }
        other => panic!("{other:?}"),
    }
}

fn main_only(constants: &[K], registers: u32, code: Vec<[u16; 4]>) -> Vec<u8> {
    file(
        constants,
        0,
        &[F {
            params: 0,
            registers,
            code,
        }],
        0,
    )
}

/// `main` calls `f` with the argument in R[1]; `f` returns what `body` makes.
fn call_f(arg: i64, f: F) -> Vec<u8> {
    let main = F {
        params: 0,
        registers: 3,
        code: vec![
            op(STEP, 1, 0, 0),
            opx(CONST, 1, 0),
            opx(CALL, 1, 1),
            op(RETURN, 1, 0, 0),
        ],
    };
    file(&[K::Int(arg)], 0, &[main, f], 0)
}

#[test]
fn registers_hold_constants_and_moves() {
    let rows = [
        (K::Int(42), "ok 42 steps=1"),
        (K::Float(2.5), "ok 2.5 steps=1"),
        (K::Str("hi"), "ok \"hi\" steps=1"),
    ];
    for (k, expected) in rows {
        let code = vec![
            op(STEP, 1, 0, 0),
            opx(CONST, 0, 0),
            op(MOVE, 1, 0, 0),
            op(RETURN, 1, 0, 0),
        ];
        assert_eq!(run(&main_only(&[k], 2, code), None), expected);
    }
}

#[test]
fn a_call_passes_the_window_and_returns_into_the_result_register() {
    let f = F {
        params: 1,
        registers: 2,
        code: vec![op(STEP, 1, 0, 0), op(MOVE, 1, 0, 0), op(RETURN, 1, 0, 0)],
    };
    assert_eq!(run(&call_f(7, f), None), "ok 7 steps=2");
}

#[test]
fn a_tail_call_replaces_the_frame() {
    let f = F {
        params: 1,
        registers: 1,
        code: vec![op(STEP, 1, 0, 0), op(RETURN, 0, 0, 0)],
    };
    let main = F {
        params: 0,
        registers: 1,
        code: vec![
            op(STEP, 1, 0, 0),
            opx(CONST, 0, 0),
            opx(TAIL_CALL, 0, 1),
            op(RETURN, 0, 0, 0),
        ],
    };
    let bytes = file(&[K::Int(3)], 0, &[main, f], 0);
    assert_eq!(run(&bytes, None), "ok 3 steps=2");
}

#[test]
fn a_tail_call_loop_does_not_grow_the_stack() {
    let spin = F {
        params: 0,
        registers: 1,
        code: vec![op(STEP, 1, 0, 0), opx(TAIL_CALL, 0, 1), op(RETURN, 0, 0, 0)],
    };
    let main = F {
        params: 0,
        registers: 1,
        code: vec![op(STEP, 1, 0, 0), opx(TAIL_CALL, 0, 1), op(RETURN, 0, 0, 0)],
    };
    let bytes = file(&[], 0, &[main, spin], 0);
    assert_eq!(
        run(&bytes, Some(100_000)),
        "err RUNTIME-STEP-LIMIT span=0 steps=100000"
    );
}

#[test]
fn the_frame_limit_is_10000_frames() {
    let main = F {
        params: 0,
        registers: 1,
        code: vec![op(STEP, 1, 0, 0), opx(CALL, 0, 1), op(RETURN, 0, 0, 0)],
    };
    let f = F {
        params: 0,
        registers: 1,
        code: vec![op(STEP, 1, 0, 0), opx(CALL, 0, 1), op(RETURN, 0, 0, 0)],
    };
    let bytes = file(&[], 0, &[main, f], 0);
    assert_eq!(
        run(&bytes, None),
        format!("err RUNTIME-STACK-OVERFLOW span=1 steps={MAX_FRAMES}")
    );
}

#[test]
fn globals_are_set_by_the_entry_and_read_by_main() {
    let start = F {
        params: 0,
        registers: 1,
        code: vec![
            op(STEP, 1, 0, 0),
            opx(CONST, 0, 0),
            opx(GLOBAL_SET, 0, 0),
            opx(TAIL_CALL, 0, 1),
            op(RETURN, 0, 0, 0),
        ],
    };
    let main = F {
        params: 0,
        registers: 1,
        code: vec![op(STEP, 1, 0, 0), opx(GLOBAL, 0, 0), op(RETURN, 0, 0, 0)],
    };
    let bytes = file(&[K::Int(5)], 1, &[start, main], 0);
    assert_eq!(run(&bytes, None), "ok 5 steps=2");

    let unset = F {
        params: 0,
        registers: 1,
        code: vec![op(STEP, 1, 0, 0), opx(GLOBAL, 0, 0), op(RETURN, 0, 0, 0)],
    };
    assert_eq!(
        run(&file(&[], 1, &[unset], 0), None),
        "err RUNTIME-INTERNAL span=1 steps=1"
    );
}

#[test]
fn the_step_limit_fails_at_span_s_plus_k() {
    let code = || {
        vec![
            op(STEP, 1, 0, 0),
            op(STEP, 3, 0, 0),
            opx(CONST, 0, 0),
            op(RETURN, 0, 0, 0),
        ]
    };
    let bytes = main_only(&[K::Int(1)], 1, code());
    let rows = [
        (None, "ok 1 steps=4"),
        (Some(4), "ok 1 steps=4"),
        (Some(3), "err RUNTIME-STEP-LIMIT span=3 steps=3"),
        (Some(1), "err RUNTIME-STEP-LIMIT span=1 steps=1"),
        (Some(0), "err RUNTIME-STEP-LIMIT span=0 steps=0"),
    ];
    for (limit, expected) in rows {
        assert_eq!(run(&bytes, limit), expected, "{limit:?}");
    }
}

#[test]
fn a_turn_ends_at_a_step_when_its_budget_is_spent() {
    let code = vec![
        op(STEP, 1, 0, 0),
        op(STEP, 1, 0, 0),
        opx(CONST, 0, 0),
        op(RETURN, 0, 0, 0),
    ];
    let bytes = main_only(&[K::Int(1)], 1, code);
    let mut vm = Vm::load(&bytes).unwrap();
    let mut host = FakeHost::new();
    assert_eq!(vm.run(&mut host, 1), Status::Yielded);
    assert_eq!(vm.run(&mut host, 1), Status::Yielded);
    assert_eq!(vm.run(&mut host, 1), Status::Finished(Exit::Code(0)));
    assert_eq!(vm.run(&mut host, 1), Status::Finished(Exit::Code(0)));
    assert_eq!(vm.steps(), 2);
}

#[test]
fn what_is_not_there_yet_is_an_internal_error() {
    let no_match = vec![
        op(STEP, 1, 0, 0),
        op(NO_MATCH, 0, 0, 0),
        op(RETURN, 0, 0, 0),
    ];
    assert_eq!(
        run(&main_only(&[], 1, no_match), None),
        "err RUNTIME-INTERNAL span=1 steps=1"
    );
    let bytes = vec![op(STEP, 1, 0, 0), opx(CONST, 0, 0), op(RETURN, 0, 0, 0)];
    assert_eq!(
        run(&main_only(&[K::Bytes(b"ab")], 1, bytes), None),
        "err RUNTIME-INTERNAL span=1 steps=1"
    );
}

/// A frame further down reaches higher than the frames above it: what it holds
/// above their extent must survive their returns and tail calls.
#[test]
fn a_return_and_a_tail_call_keep_the_registers_of_frames_below() {
    let main = |regs: u32, set: u16, call: u16, ret: u16| F {
        params: 0,
        registers: regs,
        code: vec![
            op(STEP, 1, 0, 0),
            opx(CONST, set, 0),
            opx(CALL, call, 1),
            op(RETURN, ret, 0, 0),
        ],
    };
    let leaf = || F {
        params: 0,
        registers: 1,
        code: vec![op(STEP, 1, 0, 0), opx(CONST, 0, 0), op(RETURN, 0, 0, 0)],
    };
    let via = |tail: bool| F {
        params: 0,
        registers: 1,
        code: vec![
            op(STEP, 1, 0, 0),
            opx(if tail { TAIL_CALL } else { CALL }, 0, 2),
            op(RETURN, 0, 0, 0),
        ],
    };
    for tail in [false, true] {
        let bytes = file(&[K::Int(42)], 0, &[main(4, 3, 1, 3), via(tail), leaf()], 0);
        assert_eq!(run(&bytes, None), "ok 42 steps=3", "tail={tail}");
    }
    // the callee has fewer registers than the caller, and a window above 0
    let f = F {
        params: 1,
        registers: 1,
        code: vec![op(STEP, 1, 0, 0), opx(CALL, 0, 2), op(RETURN, 0, 0, 0)],
    };
    let g = F {
        params: 1,
        registers: 1,
        code: vec![op(STEP, 1, 0, 0), op(RETURN, 0, 0, 0)],
    };
    let top = F {
        params: 0,
        registers: 5,
        code: vec![
            op(STEP, 1, 0, 0),
            opx(CONST, 4, 0),
            opx(CONST, 2, 0),
            opx(CALL, 2, 1),
            op(RETURN, 4, 0, 0),
        ],
    };
    let bytes = file(&[K::Int(42)], 0, &[top, f, g], 0);
    assert_eq!(run(&bytes, None), "ok 42 steps=3");
}

#[test]
fn the_result_goes_to_register_a_of_the_caller() {
    // R[3] must survive (42), R[2] is the argument (5) and the callee returns 9
    let top = F {
        params: 0,
        registers: 4,
        code: vec![
            op(STEP, 1, 0, 0),
            opx(CONST, 3, 0),
            opx(CONST, 2, 1),
            opx(CALL, 2, 1),
            op(RETURN, 2, 0, 0),
        ],
    };
    let f = F {
        params: 1,
        registers: 2,
        code: vec![op(STEP, 1, 0, 0), opx(CONST, 1, 2), op(RETURN, 1, 0, 0)],
    };
    let bytes = file(&[K::Int(42), K::Int(5), K::Int(9)], 0, &[top, f], 0);
    assert_eq!(run(&bytes, None), "ok 9 steps=2");
}

#[test]
fn a_tail_call_moves_every_parameter_down_in_order() {
    for (keep, expected) in [(0, 10), (1, 20), (2, 30)] {
        let main = F {
            params: 0,
            registers: 4,
            code: vec![
                op(STEP, 1, 0, 0),
                opx(CONST, 1, 0),
                opx(CONST, 2, 1),
                opx(CONST, 3, 2),
                opx(TAIL_CALL, 1, 1),
                op(RETURN, 0, 0, 0),
            ],
        };
        let h = F {
            params: 3,
            registers: 3,
            code: vec![op(STEP, 1, 0, 0), op(RETURN, keep, 0, 0)],
        };
        let bytes = file(&[K::Int(10), K::Int(20), K::Int(30)], 0, &[main, h], 0);
        assert_eq!(run(&bytes, None), format!("ok {expected} steps=2"));
    }
}

#[test]
fn a_tail_call_at_the_frame_limit_does_not_overflow() {
    // f0 calls f1 and so on, so f(MAX_FRAMES - 1) runs in frame MAX_FRAMES
    let last = MAX_FRAMES - 1;
    let mut functions: Vec<F> = (0..last)
        .map(|i| F {
            params: 0,
            registers: 1,
            code: vec![
                op(STEP, 1, 0, 0),
                opx(CALL, 0, u32::try_from(i + 1).unwrap()),
                op(RETURN, 0, 0, 0),
            ],
        })
        .collect();
    functions.push(F {
        params: 0,
        registers: 1,
        code: vec![
            op(STEP, 1, 0, 0),
            opx(TAIL_CALL, 0, u32::try_from(MAX_FRAMES).unwrap()),
            op(RETURN, 0, 0, 0),
        ],
    });
    functions.push(F {
        params: 0,
        registers: 1,
        code: vec![op(STEP, 1, 0, 0), opx(CONST, 0, 0), op(RETURN, 0, 0, 0)],
    });
    let bytes = file(&[K::Int(42)], 0, &functions, 0);
    assert_eq!(run(&bytes, None), format!("ok 42 steps={}", MAX_FRAMES + 1));
}
