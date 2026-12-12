#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
#![allow(clippy::expect_used, clippy::panic)]

use micro_ports::{HostFunction, HostRegistry, HostReturn, HostType as T, HostValue as V};
use micro_testkit::{Counting, FakeHost};
use micro_vm::{Code, Exit, HEAP_MARGIN, LoadError, Vm, run_to_end};

#[global_allocator]
static COUNTING: Counting = Counting;

macro_rules! program {
    ($name:literal) => {
        include_bytes!(concat!("../../../../fixtures/host/", $name, ".agcb"))
    };
}

fn run(bytes: &[u8], functions: &[HostFunction<'_>]) -> Result<Vec<u8>, Code> {
    let mut vm = Vm::load_with_registry(bytes, HostRegistry(functions)).expect("load");
    let mut host = FakeHost::new();
    match run_to_end(&mut vm, &mut host, 1000, |_, _| panic!("parked")).expect("run") {
        Exit::Code(0) => Ok(host.stdout().to_owned()),
        Exit::Failed(d) => Err(d.code),
        Exit::Code(n) => panic!("exit {n}"),
    }
}

#[test]
fn scalar_calls() {
    for (bytes, ty) in [
        (program!("Int").as_slice(), T::Int),
        (program!("Int8"), T::Int8),
        (program!("Int16"), T::Int16),
        (program!("Int32"), T::Int32),
        (program!("UInt8"), T::UInt8),
        (program!("UInt16"), T::UInt16),
        (program!("UInt32"), T::UInt32),
        (program!("Float"), T::Float),
        (program!("String"), T::String),
        (program!("Bool"), T::Bool),
    ] {
        assert_eq!(
            run(bytes, &[FakeHost::echo(&[ty], ty)]),
            Ok(b"true\n".to_vec()),
            "{ty:?}"
        );
    }
    for (bytes, ty, sample) in [
        (
            program!("Bytes").as_slice(),
            T::Bytes,
            (|| V::Bytes(vec![0, 255, 42])) as fn() -> V,
        ),
        (program!("UInt64").as_slice(), T::UInt64, || {
            V::UInt64(u64::MAX)
        }),
        (program!("Float32").as_slice(), T::Float32, || {
            V::Float32(-1.25)
        }),
        (program!("Float32").as_slice(), T::Float32, || {
            V::Float32(f32::NAN)
        }),
        (program!("Float32").as_slice(), T::Float32, || {
            V::Float32(f32::INFINITY)
        }),
        (program!("Float32").as_slice(), T::Float32, || {
            V::Float32(f32::NEG_INFINITY)
        }),
    ] {
        let params = [ty];
        let functions = [
            HostFunction {
                key: "Board.sample",
                params: &[],
                returns: HostReturn::Value(ty),
                call: &|_| Ok(sample()),
            },
            FakeHost::echo(&params, ty),
            HostFunction {
                key: "Board.check",
                params: &[ty],
                returns: HostReturn::Value(T::Bool),
                call: &|args| {
                    Ok(V::Bool(match (args.as_slice(), sample()) {
                        ([V::Float32(x)], V::Float32(y)) => x.to_bits() == y.to_bits(),
                        ([x], y) => *x == y,
                        _ => false,
                    }))
                },
            },
        ];
        assert_eq!(run(bytes, &functions), Ok(b"true\n".to_vec()));
    }
    let called = std::cell::Cell::new(false);
    let reset = HostFunction {
        key: "Board.reset",
        params: &[],
        returns: HostReturn::Value(T::Void),
        call: &|_| {
            called.set(true);
            Ok(V::Void)
        },
    };
    assert_eq!(run(program!("Void"), &[reset]), Ok(b"true\n".to_vec()));
    assert!(called.get());
}

#[test]
fn exact_links_and_host_failures() {
    for functions in [&[][..], &[FakeHost::echo(&[], T::Int)]] {
        assert!(matches!(
            Vm::load_with_registry(program!("Int"), HostRegistry(functions)),
            Err(LoadError::UnknownBuiltin { key, arity: 1 }) if key == "Board.echo"
        ));
    }
    for function in [
        FakeHost::echo(&[T::Void], T::Void),
        FakeHost::echo(&[T::Bool], T::Bool),
        FakeHost::echo(&[T::Int8], T::Int8),
        FakeHost::echo(&[T::Int], T::String),
        HostFunction {
            call: &|_| Err("offline"),
            ..FakeHost::echo(&[T::Int], T::Int)
        },
    ] {
        assert_eq!(run(program!("Int"), &[function]), Err(Code::RuntimeHost));
    }
    let read = HostFunction {
        key: "Board.read",
        params: &[T::Int],
        returns: HostReturn::Result(T::Int),
        call: &|args| match args.as_slice() {
            [V::Int(1)] => Ok(V::Int(42)),
            _ => Err("offline"),
        },
    };
    assert_eq!(
        run(program!("result"), &[read]),
        Ok(b"42\nhost: offline\n".to_vec())
    );
}

#[test]
fn conflicting_registrations_fail_even_when_unused() {
    for (key, params) in [
        ("Board.echo", &[T::Int][..]),
        ("IO.print", &[T::String]),
        ("File.read_text", &[T::String, T::Int]),
    ] {
        let functions = [
            FakeHost::echo(&[T::Int], T::Int),
            HostFunction {
                key,
                ..FakeHost::echo(params, T::Int)
            },
        ];
        let error = Vm::load_with_registry(program!("Int"), HostRegistry(&functions))
            .err()
            .expect("conflict");
        assert_eq!(error.code(), Code::LoadHostConflict);
        assert!(
            matches!(error, LoadError::HostConflict { key: name, arity } if name == key && arity == params.len())
        );
    }
}

#[test]
fn worker_reports_host_failure_to_its_awaiter() {
    let functions = [HostFunction {
        call: &|_| Err("offline"),
        ..FakeHost::echo(&[T::Int], T::Int)
    }];
    let mut vm =
        Vm::load_with_registry(program!("worker"), HostRegistry(&functions)).expect("load");
    let mut host = FakeHost::new();
    let exit = run_to_end(&mut vm, &mut host, 1000, |_, _| panic!("parked")).expect("run");
    assert!(matches!(exit, Exit::Failed(d) if d.code == Code::RuntimeTaskCrashed));
    assert!(
        matches!(host.notices.as_slice(), [notice] if String::from_utf8_lossy(notice).contains("RUNTIME-HOST"))
    );
}

#[test]
fn buffer_round_trips_obey_the_heap_limit() {
    const SIZE: usize = 8192;
    for (bytes, ty) in [
        (program!("buffer").as_slice(), T::String),
        (program!("Bytes"), T::Bytes),
    ] {
        for room in [HEAP_MARGIN + 512, HEAP_MARGIN + SIZE + 512] {
            let sample = std::cell::Cell::new(Some(if ty == T::String {
                V::String("x".repeat(SIZE))
            } else {
                V::Bytes(vec![255; SIZE])
            }));
            let params = [ty];
            let functions = [
                HostFunction {
                    key: "Board.sample",
                    params: &[],
                    returns: HostReturn::Value(ty),
                    call: &|_| sample.take().ok_or("already read"),
                },
                FakeHost::echo(&params, ty),
                HostFunction {
                    key: "Board.check",
                    params: &params,
                    returns: HostReturn::Value(T::Bool),
                    call: &|args| {
                        Ok(V::Bool(match args.as_slice() {
                            [V::String(s)] => s.len() == SIZE && s.bytes().all(|b| b == b'x'),
                            [V::Bytes(b)] => b.len() == SIZE && b.iter().all(|x| *x == 255),
                            _ => false,
                        }))
                    },
                },
            ];
            let mut vm = Vm::load_with_registry(bytes, HostRegistry(&functions)).expect("load");
            let mut host = FakeHost::new();
            let exit = Counting::with_limit(room, || {
                run_to_end(&mut vm, &mut host, 1000, |_, _| panic!("parked"))
            })
            .expect("run");
            assert!(sample.take().is_none());
            if room < SIZE {
                assert!(matches!(exit, Exit::Failed(d) if d.code == Code::RuntimeHeapLimit));
            } else {
                assert_eq!(exit, Exit::Code(0));
                assert_eq!(host.stdout(), b"true\n");
            }
        }
    }
}
