#![allow(clippy::disallowed_macros, clippy::panic, clippy::unwrap_used)]

use micro_ports::Clock;
use micro_testkit::{Counting, FakeHost};
use micro_vm::{Exit, Run, Status, TURN_STEPS, Vm, run_to_end};

#[global_allocator]
static COUNTING: Counting = Counting;

#[test]
fn wait_results_match_c_vm() {
    for (bytes, output, waits, final_ns) in [
        (
            include_bytes!("../../../../fixtures/tasks/channel_timeouts.agcb").as_slice(),
            "channel.timeout\n42\nchannel.timeout\n1\n3\n",
            5,
            1_183_000_000,
        ),
        (
            include_bytes!("../../../../fixtures/conformance/channel-full-empty.agcb").as_slice(),
            "empty recv: channel: timed out\nsend a: ok\nsend b: ok\nsend c: channel: timed out\nfalse\na\nsend c again: ok\nb\nc\nempty recv: channel: timed out\nfalse\n<Channel>\n",
            0,
            0,
        ),
        (
            include_bytes!("../../../../fixtures/tasks/unlink_waiters.agcb").as_slice(),
            "send 2: channel.timeout\nawait 2: timed out\n0\nsent 1\n1\nsent 3\n3\nawait 1: 42\nawait 3: 42\n",
            3,
            41_000_000,
        ),
    ] {
        let mut vm = Vm::load(bytes).unwrap();
        let mut host = FakeHost::new().with_max_waits(waits);
        assert_eq!(
            run_to_end(&mut vm, &mut host, TURN_STEPS, |host, wait| host
                .wait_for(wait.until_ns)),
            Ok(Exit::Code(0))
        );
        assert_eq!(host.stdout(), output.as_bytes());
        assert_eq!(host.now_ns(), final_ns);
    }
}

#[test]
fn await_cycle_reports_the_call_span() {
    for (bytes, line) in [
        (
            include_bytes!("../../../../fixtures/tasks/await_self.agcb").as_slice(),
            2,
        ),
        (
            include_bytes!("../../../../fixtures/tasks/await_cycle.agcb").as_slice(),
            2,
        ),
        (
            include_bytes!("../../../../fixtures/tasks/await_cycle_three.agcb").as_slice(),
            6,
        ),
    ] {
        let mut vm = Vm::load(bytes).unwrap();
        vm.set_json_diagnostics(true);
        let mut host = FakeHost::new().with_max_waits(0);
        let exit = run_to_end(&mut vm, &mut host, TURN_STEPS, |host, wait| {
            host.wait_for(wait.until_ns)
        });
        let Ok(Exit::Failed(diag)) = exit else {
            panic!("expected an await cycle, got {exit:?}");
        };
        assert_eq!(diag.code.as_str(), "RUNTIME-TASK-CRASHED");
        let range = format!(
            r#""range":{{"end":{{"column":38,"line":{line}}},"start":{{"column":3,"line":{line}}}}}"#
        );
        let stderr = std::str::from_utf8(host.stderr()).unwrap();
        let first = stderr.lines().next().unwrap();
        assert!(first.contains(r#""code":"RUNTIME-TASK-AWAIT-CYCLE""#));
        assert!(first.contains(&range));
    }
}

#[test]
fn long_channel_deadlines_keep_their_order() {
    let bytes = include_bytes!("../../../../fixtures/tasks/long_deadlines.agcb");
    let mut vm = Vm::load(bytes).unwrap();
    let mut host = FakeHost::new().with_max_waits(2);
    let mut deadlines = [None; 2];
    let mut next_deadline = deadlines.iter_mut();
    assert_eq!(
        run_to_end(&mut vm, &mut host, TURN_STEPS, |host, wait| {
            *next_deadline.next().unwrap() = wait.until_ns;
            host.wait_for(wait.until_ns);
        }),
        Ok(Exit::Code(0))
    );
    assert_eq!(
        deadlines,
        [
            Some(10_000_000_000_001_000_000),
            Some(11_000_000_000_001_000_000)
        ]
    );
    assert_eq!(host.stdout(), b"10000000000000\n11000000000000\n");
}

#[test]
fn invalid_durations_report_the_timeout_argument() {
    let bytes = include_bytes!("../../../../fixtures/tasks/invalid_timeout.agcb");
    for (mode, ms, line, start, end) in [
        ("await", "0", 12, 24, 26),
        ("await", "-1", 12, 24, 26),
        ("recv", "-1", 9, 17, 19),
    ] {
        let mut vm = Vm::load(bytes).unwrap();
        vm.set_args(&["invalid_timeout.agcb", mode, ms]).unwrap();
        let mut host = FakeHost::new().with_max_waits(0);
        let exit = run_to_end(&mut vm, &mut host, TURN_STEPS, |host, wait| {
            host.wait_for(wait.until_ns)
        });
        let Ok(Exit::Failed(diag)) = exit else {
            panic!("expected an invalid duration, got {exit:?}");
        };
        assert_eq!(diag.code.as_str(), "RUNTIME-INVALID-DURATION");
        let range = format!(
            r#""range":{{"end":{{"column":{end},"line":{line}}},"start":{{"column":{start},"line":{line}}}}}"#
        );
        assert!(vm.diagnostic_json(&diag).contains(&range));
    }
}

#[test]
fn million_timed_receives_keep_memory_bounded() {
    let bytes = include_bytes!("../../../../fixtures/tasks/channel_timeout_million.agcb");
    let baseline = Counting::live();
    let (peak, exit) = Counting::peak_of(|| {
        let mut vm = Vm::load(bytes).unwrap();
        let mut host = FakeHost::new().with_max_waits(1_000_000);
        let exit = run_to_end(&mut vm, &mut host, TURN_STEPS, |host, wait| {
            host.wait_for(wait.until_ns)
        });
        if exit == Ok(Exit::Code(0)) {
            assert_eq!(host.stdout(), b"1000000\n");
        }
        exit
    });
    assert_eq!(exit, Ok(Exit::Code(0)));
    assert_eq!(Counting::live(), baseline);
    assert!(peak < 64 * 1024, "live allocations peaked at {peak} bytes");
}

#[test]
fn channel_timeout_starts_after_the_peer_turn() {
    for (bytes, output) in [
        (
            include_bytes!("../../../../fixtures/tasks/channel_recv_start.agcb").as_slice(),
            "poll: error(\"channel: timed out\", kind: \"channel.timeout\")\n67108864\nreader: ok(42)\n",
        ),
        (
            include_bytes!("../../../../fixtures/tasks/channel_send_start.agcb").as_slice(),
            "1\npoll: error(\"channel: timed out\", kind: \"channel.timeout\")\n67108864\nwriter: ok()\n2\n",
        ),
    ] {
        let mut vm = Vm::load(bytes).unwrap();
        let mut host = FakeHost::new().with_max_waits(1);
        assert_eq!(vm.run(&mut host, TURN_STEPS), Status::Yielded);
        assert_eq!(vm.run(&mut host, TURN_STEPS), Status::Yielded);
        host.wait_for(Some(10_000_000));
        assert_eq!(
            run_to_end(&mut vm, &mut host, TURN_STEPS, |host, wait| host
                .wait_for(wait.until_ns)),
            Ok(Exit::Code(0))
        );
        assert_eq!(host.stdout(), output.as_bytes());
    }
}

#[test]
fn ready_writer_runs_before_polling_an_expired_reader() {
    let bytes = include_bytes!("../../../../fixtures/tasks/channel_recv_start.agcb");
    let mut vm = Vm::load(bytes).unwrap();
    let mut host = FakeHost::new().with_max_waits(1);
    for _ in 0..3 {
        assert_eq!(vm.run(&mut host, TURN_STEPS), Status::Yielded);
    }
    host.wait_for(Some(10_000_000));
    assert_eq!(
        run_to_end(&mut vm, &mut host, TURN_STEPS, |host, wait| host
            .wait_for(wait.until_ns)),
        Ok(Exit::Code(0))
    );
    assert_eq!(
        host.stdout(),
        b"poll: error(\"channel: timed out\", kind: \"channel.timeout\")\n67108864\nreader: ok(42)\n"
    );
}

#[test]
fn equal_sleep_and_await_deadlines_fire_in_insertion_order() {
    let bytes = include_bytes!("../../../../fixtures/tasks/timer_order.agcb");
    let mut vm = Vm::load(bytes).unwrap();
    let mut host = FakeHost::new().with_max_waits(1);
    assert_eq!(vm.run(&mut host, TURN_STEPS), Status::Yielded);
    let Status::Waiting(wait) = vm.run(&mut host, TURN_STEPS) else {
        panic!("expected both tasks to wait");
    };
    assert_eq!(wait.until_ns, Some(3_000_000));
    host.wait_for(wait.until_ns);
    assert_eq!(
        run_to_end(&mut vm, &mut host, TURN_STEPS, |host, wait| host
            .wait_for(wait.until_ns)),
        Ok(Exit::Code(0))
    );
    assert_eq!(host.stdout(), b"Await.TimedOut\n42\n");
}

#[test]
#[ignore = "release timing check"]
fn shared_deadline_expires_receivers_in_fifo_order() {
    use std::time::{Duration, Instant};

    let bytes = include_bytes!("../../../../fixtures/tasks/channel_batch_expiry.agcb");
    let mut vm = Vm::load(bytes).unwrap();
    let mut host = FakeHost::new().with_max_waits(2);
    let mut waits = 0;
    let mut expiry_time = Duration::ZERO;
    loop {
        match vm.run(&mut host, TURN_STEPS) {
            Status::Yielded => {}
            Status::Waiting(wait) => {
                waits += 1;
                host.wait_for(wait.until_ns);
                if waits == 1 {
                    assert_eq!(wait.until_ns, Some(101_000_000));
                    let start = Instant::now();
                    assert_eq!(vm.run(&mut host, TURN_STEPS), Status::Yielded);
                    expiry_time = start.elapsed();
                }
            }
            Status::Finished(exit) => {
                assert_eq!(exit, Exit::Code(0));
                break;
            }
        }
    }
    let mut rows = std::str::from_utf8(host.stdout()).unwrap().lines();
    for expected in 0..32_768 {
        assert_eq!(rows.next().unwrap().parse::<usize>().unwrap(), expected);
    }
    assert_eq!(rows.next(), Some("0"));
    assert_eq!(rows.next(), None);
    eprintln!("32,768 receivers expired in {expiry_time:?}");
    assert!(expiry_time < Duration::from_millis(50));
}

#[test]
fn successful_timed_awaits_release_the_timer_slots() {
    let bytes = include_bytes!("../../../../fixtures/tasks/early_await_million.agcb");
    let baseline = Counting::live();
    Counting::with_limit(64 * 1024, || {
        let mut vm = Vm::load(bytes).unwrap();
        let mut host = FakeHost::new().with_max_waits(0);
        assert_eq!(
            run_to_end(&mut vm, &mut host, TURN_STEPS, |host, wait| host
                .wait_for(wait.until_ns)),
            Ok(Exit::Code(0))
        );
        assert_eq!(host.stdout(), b"1000000\n");
    });
    assert_eq!(Counting::live(), baseline);
}

#[test]
fn bulk_channel_close_disarms_all_readers() {
    let bytes = include_bytes!("../../../../fixtures/tasks/channel_bulk_close.agcb");
    let mut vm = Vm::load(bytes).unwrap();
    let mut host = FakeHost::new().with_max_waits(1);
    assert_eq!(
        run_to_end(&mut vm, &mut host, TURN_STEPS, |host, wait| host
            .wait_for(wait.until_ns)),
        Ok(Exit::Code(0))
    );
    assert_eq!(host.stdout(), b"4096\n");
    assert_eq!(host.now_ns(), 3_600_006_000_000);
}
