#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
#![allow(clippy::expect_used, clippy::panic)]

use micro_ports::{HostFunction, HostRegistry, HostReturn, HostType as T, HostValue as V};
use micro_testkit::FakeHost;
use micro_vm::{Code, Exit, LoadError, Vm, run_to_end};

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
                call: &|args| Ok(V::Bool(matches!(args.as_slice(), [x] if *x == sample()))),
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
