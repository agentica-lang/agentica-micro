#![allow(
    clippy::disallowed_macros,
    clippy::disallowed_methods,
    clippy::panic,
    clippy::unwrap_used
)]

mod common;

use common::*;
use micro_testkit::{Counting, FakeHost};
use micro_vm::{Code, Exit, Run, Status, Stuck, TURN_STEPS, Vm, run_to_end};

#[global_allocator]
static COUNTING: Counting = Counting;

#[test]
fn channel_rules_match_c_vm() {
    let bytes = include_bytes!("../../../../fixtures/tasks/channel_rules.agcb");
    let expected = "\
sender 1 before
sender 2 before
sender 3 before
recv0: 10
sender 1 ok
observer after-wake-sender
recv1: 1
sender 2 ok
recv2: 2
sender 3 ok
recv3: 3
empty? true
receiver 1 before
receiver 2 before
receiver 3 before
receiver 1 got 100
observer after-wake-receiver
receiver 2 got 200
receiver 3 got 300
sender 11 before
sender 12 before
before close: closed?=false empty?=false
after close: closed?=true empty?=false
sender 11 err: channel.closed channel: closed
sender 12 err: channel.closed channel: closed
drained buffered: 1
after drain: closed?=true empty?=true
closed recv: channel.closed channel: closed
receiver 21 before
receiver 22 before
receiver 21 err: custom.err boom
receiver 22 err: custom.err boom
closed send reason: custom.err boom
<Channel>
unbounded empty?=false closed?=false
";
    for budget in [TURN_STEPS, 31] {
        let mut vm = Vm::load(bytes).unwrap();
        let mut host = FakeHost::new();
        assert_eq!(
            run_to_end(&mut vm, &mut host, budget, |host, wait| host
                .wait_for(wait.until_ns)),
            Ok(Exit::Code(0))
        );
        assert_eq!(String::from_utf8_lossy(host.stdout()), expected);
    }
}

#[test]
fn million_values_leave_live_bytes_at_baseline() {
    let bytes = include_bytes!("../../../../fixtures/tasks/channel_million.agcb");
    let start = Counting::live();
    let (peak, exit) = Counting::peak_of(|| {
        let mut vm = Vm::load(bytes).unwrap();
        let mut host = FakeHost::new().with_max_waits(0);
        let exit = run_to_end(&mut vm, &mut host, TURN_STEPS, |host, wait| {
            host.wait_for(wait.until_ns)
        });
        assert_eq!(host.stdout(), b"499999500000\n");
        exit
    });
    assert_eq!(exit, Ok(Exit::Code(0)));
    assert_eq!(Counting::live(), start);
    assert!(peak < 64 * 1024, "live allocations peaked at {peak} bytes");
}

#[test]
fn channel_error_and_wrong_tag_rows() {
    let new1_bad_zero = file_with(
        &[("Channel.new", 1)],
        &[K::Int(0)],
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
    let new1_bad_neg = file_with(
        &[("Channel.new", 1)],
        &[K::Int(-5)],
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
    let new1_bad_big = file_with(
        &[("Channel.new", 1)],
        &[K::Int(1_048_577)],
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
    let send_neg_timeout = file_with(
        &[("Channel.new", 0), ("Channel.send", 3)],
        &[K::Int(1), K::Int(-1)],
        0,
        &[F {
            params: 0,
            registers: 3,
            code: vec![
                op(STEP, 1, 0, 0),
                opx(CALL_BUILTIN, 0, 0),
                opx(CONST, 1, 0),
                opx(CONST, 2, 1),
                opx(CALL_BUILTIN, 0, 1),
                op(RETURN, 0, 0, 0),
            ],
        }],
        0,
    );
    let recv_neg_timeout = file_with(
        &[("Channel.new", 0), ("Channel.recv", 2)],
        &[K::Int(-1)],
        0,
        &[F {
            params: 0,
            registers: 2,
            code: vec![
                op(STEP, 1, 0, 0),
                opx(CALL_BUILTIN, 0, 0),
                opx(CONST, 1, 0),
                opx(CALL_BUILTIN, 0, 1),
                op(RETURN, 0, 0, 0),
            ],
        }],
        0,
    );
    let close2_non_error = file_with(
        &[("Channel.new", 0), ("Channel.close", 2)],
        &[K::Str("nope")],
        0,
        &[F {
            params: 0,
            registers: 2,
            code: vec![
                op(STEP, 1, 0, 0),
                opx(CALL_BUILTIN, 0, 0),
                opx(CONST, 1, 0),
                opx(CALL_BUILTIN, 0, 1),
                op(RETURN, 0, 0, 0),
            ],
        }],
        0,
    );
    let wrong_tag_send = file_with(
        &[("Channel.send", 3)],
        &[K::Int(1), K::Int(2)],
        0,
        &[F {
            params: 0,
            registers: 3,
            code: vec![
                op(STEP, 1, 0, 0),
                opx(CONST, 0, 0),
                opx(CONST, 1, 0),
                opx(CONST, 2, 1),
                opx(CALL_BUILTIN, 0, 0),
                op(RETURN, 0, 0, 0),
            ],
        }],
        0,
    );
    let wrong_tag_closed = file_with(
        &[("Channel.closed?", 1)],
        &[K::Int(1)],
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

    for (bytes, expected) in [
        (new1_bad_zero, "err RUNTIME-INVALID-COUNT span=3 steps=1"),
        (new1_bad_neg, "err RUNTIME-INVALID-COUNT span=3 steps=1"),
        (new1_bad_big, "err RUNTIME-INVALID-COUNT span=3 steps=1"),
        (
            send_neg_timeout,
            "err RUNTIME-INVALID-DURATION span=7 steps=1",
        ),
        (
            recv_neg_timeout,
            "err RUNTIME-INVALID-DURATION span=5 steps=1",
        ),
        (close2_non_error, "err RUNTIME-INTERNAL span=0 steps=1"),
        (wrong_tag_send, "err RUNTIME-INTERNAL span=0 steps=1"),
        (wrong_tag_closed, "err RUNTIME-INTERNAL span=0 steps=1"),
    ] {
        assert_eq!(run_on(&bytes, None, "p", FakeHost::new()).line, expected);
    }
}

#[test]
fn all_tasks_parked_on_channels_is_stuck() {
    let single_recv = file_with(
        &[("Channel.new", 1), ("Channel.recv", 2)],
        &[K::Int(1), K::Int(5000)],
        0,
        &[F {
            params: 0,
            registers: 2,
            code: vec![
                op(STEP, 1, 0, 0),
                opx(CONST, 0, 0),
                opx(CALL_BUILTIN, 0, 0),
                opx(CONST, 1, 1),
                opx(CALL_BUILTIN, 0, 1),
                op(RETURN, 0, 0, 0),
            ],
        }],
        0,
    );
    let mut vm = Vm::load(&single_recv).unwrap();
    let mut host = FakeHost::new().with_max_waits(0);
    assert_eq!(
        run_to_end(&mut vm, &mut host, TURN_STEPS, |host, wait| host
            .wait_for(wait.until_ns)),
        Err(Stuck)
    );

    let two_parked = file_with(
        &[("Channel.new", 1), ("Channel.recv", 2), ("Task.spawn", 2)],
        &[K::Int(1), K::Int(5000)],
        0,
        &[
            F {
                params: 0,
                registers: 4,
                code: vec![
                    op(STEP, 1, 0, 0),
                    opx(CONST, 0, 0),
                    opx(CALL_BUILTIN, 0, 0), // ch1
                    opx(CONST, 1, 0),
                    opx(CALL_BUILTIN, 1, 0), // ch2
                    opx(CLOSURE, 2, 1),
                    op(MOVE, 3, 1, 0),
                    opx(CALL_BUILTIN, 2, 2), // spawn(worker, ch2)
                    opx(CONST, 1, 1),
                    opx(CALL_BUILTIN, 0, 1), // ch1.recv(5000) -> parks
                    op(RETURN, 0, 0, 0),
                ],
            },
            F {
                params: 1,
                registers: 2,
                code: vec![
                    op(STEP, 1, 0, 0),
                    opx(CONST, 1, 1),
                    opx(CALL_BUILTIN, 0, 1), // ch2.recv(5000) -> parks
                    op(RETURN, 0, 0, 0),
                ],
            },
        ],
        0,
    );
    let mut vm = Vm::load(&two_parked).unwrap();
    let mut host = FakeHost::new().with_max_waits(0);
    assert_eq!(
        run_to_end(&mut vm, &mut host, TURN_STEPS, |host, wait| host
            .wait_for(wait.until_ns)),
        Err(Stuck)
    );
}

#[test]
fn channel_heap_limit_and_self_cycle_reclamation() {
    // Unbounded channel growing until heap limit fails with RUNTIME-HEAP-LIMIT
    // and returns live bytes to baseline on drop.
    let grow_loop = file_with(
        &[("Channel.new", 0), ("Channel.send", 3)],
        &[K::Int(1), K::Int(5000)],
        0,
        &[F {
            params: 0,
            registers: 4,
            code: vec![
                op(STEP, 1, 0, 0),
                opx(CALL_BUILTIN, 0, 0), // r0 = ch
                // loop at pc=2:
                op(STEP, 1, 0, 0),
                op(MOVE, 1, 0, 0),
                opx(CONST, 2, 0),
                opx(CONST, 3, 1),
                opx(CALL_BUILTIN, 1, 1), // ch.send(1, 5000)
                opx(JUMP, 0, 2),
            ],
        }],
        0,
    );

    let self_hold = file_with(
        &[("Channel.new", 0), ("Channel.send", 3)],
        &[K::Int(5000)],
        0,
        &[F {
            params: 0,
            registers: 4,
            code: vec![
                op(STEP, 1, 0, 0),
                opx(CALL_BUILTIN, 0, 0), // r0 = ch
                op(STEP, 1, 0, 0),
                op(MOVE, 1, 0, 0),
                op(MOVE, 2, 0, 0),
                opx(CONST, 3, 0),
                opx(CALL_BUILTIN, 1, 1), // ch.send(ch, 5000)
                opx(JUMP, 0, 2),
            ],
        }],
        0,
    );

    let baseline = Counting::live();
    let mut host = FakeHost::new();
    let mut vm = Vm::load(&grow_loop).unwrap();
    let status = Counting::with_limit(32 * 1024, || {
        loop {
            match vm.run(&mut host, TURN_STEPS) {
                Status::Yielded => {}
                other => break other,
            }
        }
    });
    assert!(matches!(
        status,
        Status::Finished(Exit::Failed(d)) if d.code == Code::RuntimeHeapLimit
    ));
    drop(vm);
    assert_eq!(Counting::live(), baseline);

    let mut vm = Vm::load(&self_hold).unwrap();
    let status = Counting::with_limit(32 * 1024, || {
        loop {
            match vm.run(&mut host, TURN_STEPS) {
                Status::Yielded => {}
                other => break other,
            }
        }
    });
    assert!(matches!(
        status,
        Status::Finished(Exit::Failed(d)) if d.code == Code::RuntimeHeapLimit
    ));
    drop(vm);
    assert_eq!(Counting::live(), baseline);
}

#[test]
fn million_channels_created_and_dropped_are_reclaimed() {
    let bytes = file_with(
        &[("Channel.new", 0), ("Channel.send", 3)],
        &[
            K::Int(0),
            K::Int(1),
            K::Int(1_000_000),
            K::Int(5000),
            K::Int(42),
        ],
        0,
        &[F {
            params: 0,
            registers: 7,
            code: vec![
                op(STEP, 1, 0, 0),
                opx(CONST, 0, 0),
                opx(CONST, 1, 1),
                opx(CONST, 2, 2),
                // pc=4: loop head
                op(STEP, 4, 0, 0),
                op(LT_I, 3, 0, 2),
                opx(JUMP_IF_FALSE, 3, 14),
                opx(CALL_BUILTIN, 4, 0), // r4 = Channel.new()
                opx(CONST, 6, 4),        // r6 = 42
                op(LIST, 5, 6, 1),       // r5 = [42] (heap value)
                opx(CONST, 6, 3),        // r6 = 5000
                opx(CALL_BUILTIN, 4, 1), // ch.send([42], 5000); drops ch with [42] buffered
                op(ADD_I, 0, 0, 1),
                opx(JUMP, 0, 4),
                op(RETURN, 0, 0, 0),
            ],
        }],
        0,
    );

    let start = Counting::live();
    let (peak, exit) = Counting::peak_of(|| {
        let mut vm = Vm::load(&bytes).unwrap();
        let mut host = FakeHost::new().with_max_waits(0);
        run_to_end(&mut vm, &mut host, TURN_STEPS, |host, wait| {
            host.wait_for(wait.until_ns)
        })
    });
    assert_eq!(exit, Ok(Exit::Code(0)));
    assert_eq!(Counting::live(), start);
    assert!(peak < 512 * 1024, "live allocations peaked at {peak} bytes");
}
