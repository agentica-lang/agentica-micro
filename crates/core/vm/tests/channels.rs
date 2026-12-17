#![allow(
    clippy::disallowed_macros,
    clippy::disallowed_methods,
    clippy::panic,
    clippy::unwrap_used
)]

mod common;

use common::*;
use micro_testkit::{Counting, FakeHost};
use micro_vm::{Code, Exit, Run, Status, TURN_STEPS, Vm, run_to_end};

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
fn a_hundred_thousand_values_leave_live_bytes_at_baseline() {
    let bytes = include_bytes!("../../../../fixtures/tasks/channel_100k.agcb");
    let start = Counting::live();
    let (peak, exit) = Counting::peak_of(|| {
        let mut vm = Vm::load(bytes).unwrap();
        let mut host = FakeHost::new().with_max_waits(0);
        let exit = run_to_end(&mut vm, &mut host, TURN_STEPS, |host, wait| {
            host.wait_for(wait.until_ns)
        });
        assert_eq!(host.stdout(), b"4999950000\n");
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

/// 100,000 channels; 1,000,000 in the weekly tier (`MICRO_SLOW=1`), as a soak.
/// The peak does not grow with the count.
#[test]
fn channels_created_and_dropped_are_reclaimed() {
    let count = if micro_testkit::golden::slow_sweep() {
        1_000_000
    } else {
        100_000
    };
    let bytes = file_with(
        &[("Channel.new", 0), ("Channel.send", 3)],
        &[
            K::Int(0),
            K::Int(1),
            K::Int(count),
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
    assert!(peak < 350 * 1024, "live allocations peaked at {peak} bytes");
}

#[test]
fn coarse_clock_deadlines_and_wake_order() {
    let bytes = include_bytes!("../../../../fixtures/tasks/coarse_clock.agcb");
    for (mode, ms, exact, coarse, output) in [
        ("recv", "999", 1020, 1020, ""),
        ("recv", "1000", 1021, 1029, ""),
        ("recv", "1001", 1022, 1030, ""),
        ("send", "999", 1020, 1020, ""),
        ("send", "1000", 1021, 1029, ""),
        ("send", "1001", 1022, 1030, ""),
        ("await", "999", 1021, 1021, ""),
        ("await", "1000", 1021, 1021, ""),
        ("await", "1001", 1023, 1023, ""),
        ("reader", "1003", 1021, 1024, "42\n"),
        ("writer", "1003", 1021, 1024, "sent\n"),
    ] {
        for padded in [false, true] {
            let mut vm = Vm::load(bytes).unwrap();
            vm.set_args(&[mode, ms]).unwrap();
            let mut host = FakeHost::new();
            host.wait_for(Some(20_000_000));
            if padded {
                host = host.with_coarse(micro_ports::CoarseClock {
                    now_ms: 18,
                    tick_ms: 4,
                });
            }
            let mut first = None;
            let exit = run_to_end(&mut vm, &mut host, TURN_STEPS, |host, wait| {
                first.get_or_insert(wait.until_ns.unwrap());
                host.wait_for(wait.until_ns);
            });
            assert_eq!(exit, Ok(Exit::Code(0)), "{mode} {ms}");
            let expected = if padded { coarse } else { exact };
            let stdout = if !padded && !output.is_empty() {
                "channel.timeout\n"
            } else {
                output
            };
            assert_eq!(
                first,
                Some(expected * 1_000_000),
                "{mode} {ms} coarse={padded}"
            );
            assert_eq!(
                host.stdout(),
                stdout.as_bytes(),
                "{mode} {ms} coarse={padded}"
            );
        }
    }
}

#[test]
fn coarse_channel_waits() {
    let bytes = include_bytes!("../../../../fixtures/tasks/coarse_clock.agcb");
    for (mode, ms, deadlines) in [
        ("recv", "9223372036854775807", &[None][..]),
        ("callback", "1000", &[Some(1029u64)][..]),
        ("twice", "1000", &[Some(1029u64), Some(2038)][..]),
    ] {
        let mut vm = Vm::load(bytes).unwrap();
        vm.set_args(&[mode, ms]).unwrap();
        let mut host = FakeHost::new();
        host.wait_for(Some(20_000_000));
        let mut host = host.with_coarse(micro_ports::CoarseClock {
            now_ms: 18,
            tick_ms: 4,
        });
        for deadline in deadlines {
            let until_ns = deadline.map(|ms| ms * 1_000_000u64);
            assert_eq!(
                vm.run(&mut host, TURN_STEPS),
                Status::Waiting(micro_vm::Wait {
                    until_ns,
                    stdin: false,
                    host: false,
                    net: false,
                }),
                "{mode}"
            );
            host.wait_for(Some(until_ns.unwrap_or(u64::MAX)));
        }
        let expected = if mode == "recv" {
            Status::Waiting(micro_vm::Wait {
                until_ns: None,
                stdin: false,
                host: false,
                net: false,
            })
        } else {
            Status::Finished(Exit::Code(0))
        };
        assert_eq!(vm.run(&mut host, TURN_STEPS), expected, "{mode}");
    }
}
