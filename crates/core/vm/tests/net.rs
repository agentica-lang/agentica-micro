#![allow(clippy::panic, clippy::unwrap_used)]

use micro_testkit::{Counting, FakeHost, FakeNet};
use micro_vm::{Code, Exit, Run, Status, Vm};

#[global_allocator]
static COUNTING: Counting = Counting;

/// The `.stdout` files are what the C VM prints over real sockets, but for the
/// two `turn_` programs, whose sources say why.
macro_rules! programs {
    ($($name:literal),*) => {
        [$((
            $name,
            include_bytes!(concat!("../../../../fixtures/net/", $name, ".agcb")).as_slice(),
            include_str!(concat!("../../../../fixtures/net/", $name, ".stdout")),
        )),*]
    };
}

/// The address for `silent`, which never answers.
const SILENT: [&str; 2] = ["10.255.255.1", "80"];

/// With `late`, news and the next deadline come at the same moment.
fn finish(vm: &mut Vm<'_>, host: &mut FakeHost, net: &FakeNet, steps: u32, late: bool) -> Status {
    loop {
        match vm.run(host, steps) {
            Status::Yielded => {}
            Status::Waiting(wait) => {
                assert!(wait.net || wait.until_ns.is_some(), "nothing ends the wait");
                if late {
                    host.wait_for(wait.until_ns);
                } else {
                    net.wait(host, wait.net, wait.until_ns);
                }
            }
            end => return end,
        }
    }
}

#[test]
fn programs_print_what_the_c_vm_prints_and_close_every_socket() {
    for (name, bytes, stdout) in programs!(
        "owners",
        "waits",
        "sends",
        "ends",
        "silent",
        "writes",
        "write_fails",
        "settled",
        "turn_send",
        "turn_read"
    ) {
        for steps in [1, 7, 10_000] {
            let net = FakeNet::default();
            let mut host = FakeHost::default();
            let mut vm = Vm::load(bytes).unwrap();
            vm.set_net(&net);
            vm.set_args(&SILENT).unwrap();
            let end = finish(&mut vm, &mut host, &net, steps, name == "turn_read");
            assert_eq!(end, Status::Finished(Exit::Code(0)), "{name} {steps}");
            assert_eq!(String::from_utf8_lossy(host.stdout()), stdout, "{name}");
            assert_eq!(net.open(), 0, "{name}");
        }
    }
}

#[cfg(feature = "http")]
#[test]
fn http_response_deadline_uses_the_fake_clock() {
    use micro_ports::Net;

    let net = FakeNet::default();
    let mut host = FakeHost::default();
    let bytes = include_bytes!("../../../../fixtures/net/http_client.agcb");
    let mut vm = Vm::load(bytes).unwrap();
    vm.set_net(&net);
    vm.set_args(&["http://127.0.0.1:8000", "timeout"]).unwrap();
    let listener = u64::MAX;
    assert!(matches!(
        net.listen(listener, "localhost", 8000),
        Ok(Some(_))
    ));
    assert_eq!(
        finish(&mut vm, &mut host, &net, 10_000, false),
        Status::Finished(Exit::Code(0))
    );
    assert_eq!(host.stdout(), b"timeout: error(net.timeout, none)\n");
    net.close(listener, Vec::new());
    assert_eq!(net.open(), 0);
}

#[test]
fn tcp_is_unsupported_without_a_network() {
    let (_, bytes, _) = programs!("waits")[0];
    let mut host = FakeHost::default();
    let mut vm = Vm::load(bytes).unwrap();
    let Status::Finished(Exit::Failed(error)) = vm.run(&mut host, 10_000) else {
        panic!("the call must fail");
    };
    assert_eq!(error.code, Code::RuntimeUnsupportedBuiltin);
}

#[test]
fn tls_is_unsupported_without_tls() {
    let (_, bytes, _) = programs!("tls")[0];
    for with_net in [false, true] {
        let net = FakeNet::default();
        let mut host = FakeHost::default();
        let mut vm = Vm::load(bytes).unwrap();
        if with_net {
            vm.set_net(&net);
        }
        let Status::Finished(Exit::Failed(error)) = vm.run(&mut host, 10_000) else {
            panic!("the call must fail");
        };
        assert_eq!(error.code, Code::RuntimeUnsupportedBuiltin);
    }
}

#[test]
fn tls_programs_match_expected_and_close_every_socket() {
    let (name, bytes, stdout) = programs!("tls")[0];
    for steps in [1, 7, 10_000] {
        let net = FakeNet::with_tls();
        let mut host = FakeHost::default();
        let mut vm = Vm::load(bytes).unwrap();
        vm.set_net(&net);
        let end = finish(&mut vm, &mut host, &net, steps, false);
        assert_eq!(end, Status::Finished(Exit::Code(0)), "{name} {steps}");
        assert_eq!(String::from_utf8_lossy(host.stdout()), stdout, "{name}");
        assert_eq!(net.open(), 0, "{name}");
    }
}

#[test]
fn a_heap_limit_at_any_point_ends_the_run_and_closes_every_socket() {
    for (name, bytes, _) in programs!(
        "owners",
        "waits",
        "sends",
        "ends",
        "silent",
        "writes",
        "write_fails",
        "settled",
        "turn_send",
        "turn_read"
    ) {
        let mut ended = [0, 0];
        for room in (12..28).map(|shift| 1 << shift) {
            let net = FakeNet::default();
            let mut host = FakeHost::new();
            let mut vm = Vm::load(bytes).unwrap();
            vm.set_net(&net);
            vm.set_args(&SILENT).unwrap();
            let end = Counting::with_limit(room, || {
                finish(&mut vm, &mut host, &net, 10_000, name == "turn_read")
            });
            match end {
                Status::Finished(Exit::Code(0)) => ended[0] += 1,
                Status::Finished(Exit::Failed(error)) => {
                    assert_eq!(error.code, Code::RuntimeHeapLimit, "{name} {room}");
                    ended[1] += 1;
                }
                other => panic!("{name} {room}: {other:?}"),
            }
            Counting::with_limit(0, || drop(vm));
            assert_eq!(net.open(), 0, "{name} {room}");
        }
        assert!(ended.iter().all(|n| *n > 0), "{name}: {ended:?}");
    }
}
