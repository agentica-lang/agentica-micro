#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
#![allow(clippy::expect_used, clippy::panic)]

use micro_ports::{
    HostCall, HostFunction, HostNode as N, HostRegistry, HostRelease, HostReturn, HostTree,
    HostType as T, HostValue as V,
};
use micro_testkit::{Board, Counting, FakeHost};
use micro_vm::{Code, Exit, HEAP_MARGIN, LoadError, Run, Status, Vm, run_to_end};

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
                call: &|_| Ok(HostCall::Done(sample())),
            },
            FakeHost::echo(&params, ty),
            HostFunction {
                key: "Board.check",
                params: &[ty],
                returns: HostReturn::Value(T::Bool),
                call: &|args| {
                    Ok(HostCall::Done(V::Bool(match (args.as_slice(), sample()) {
                        ([V::Float32(x)], V::Float32(y)) => x.to_bits() == y.to_bits(),
                        ([x], y) => *x == y,
                        _ => false,
                    })))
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
            Ok(HostCall::Done(V::Void))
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
            [V::Int(1)] => Ok(HostCall::Done(V::Int(42))),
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
                    call: &|_| sample.take().map(HostCall::Done).ok_or("already read"),
                },
                FakeHost::echo(&params, ty),
                HostFunction {
                    key: "Board.check",
                    params: &params,
                    returns: HostReturn::Value(T::Bool),
                    call: &|args| {
                        Ok(HostCall::Done(V::Bool(match args.as_slice() {
                            [V::String(s)] => s.len() == SIZE && s.bytes().all(|b| b == b'x'),
                            [V::Bytes(b)] => b.len() == SIZE && b.iter().all(|x| *x == 255),
                            _ => false,
                        })))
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

fn echo<'a>(key: &'a str, params: &'a [T; 1]) -> HostFunction<'a> {
    HostFunction {
        key,
        ..FakeHost::echo(params, params[0])
    }
}

#[test]
fn compound_round_trips() {
    const POINT: T = T::Struct("Point", &[T::Int, T::Optional(&T::String)]);
    const READING: T = T::Enum(
        "Reading",
        &[("Off", &[]), ("On", &[POINT, T::List(&T::Int)])],
    );
    let functions = || {
        [
            echo("Board.list", &[T::List(&T::Int)]),
            echo("Board.ints", &[T::Map(&T::Int, &T::String)]),
            echo("Board.texts", &[T::Map(&T::String, &T::Int)]),
            echo("Board.maybe", &[T::Optional(&T::String)]),
            echo("Board.result", &[T::Result(&T::Int)]),
            echo("Board.done", &[T::Result(&T::Void)]),
            echo("Board.point", &[POINT]),
            echo("Board.reading", &[READING]),
        ]
    };
    assert_eq!(
        run(program!("compound"), &functions()),
        Ok(b"true\n".repeat(10))
    );
    for (key, ty, value) in [
        (
            "Board.ints",
            T::Map(&T::Int, &T::String),
            tree([
                N::Map(2),
                N::Scalar(V::Int(1)),
                N::Scalar(V::String("a".into())),
                N::Scalar(V::Int(1)),
                N::Scalar(V::String("b".into())),
            ]),
        ),
        (
            "Board.ints",
            T::Map(&T::Float, &T::String),
            tree([N::Map(0)]),
        ),
        (
            "Board.point",
            POINT,
            tree([N::Struct("Point"), N::Scalar(V::Int(1))]),
        ),
        (
            "Board.reading",
            READING,
            tree([N::Variant("Reading", "Unknown")]),
        ),
    ] {
        let reply = std::cell::Cell::new(Some(value));
        let callback = |_: Vec<V>| reply.take().map(HostCall::Done).ok_or("already read");
        let mut registry = functions();
        let entry = registry.iter_mut().find(|f| f.key == key).expect("fixture");
        entry.returns = HostReturn::Value(ty);
        entry.call = &callback;
        assert_eq!(run(program!("compound"), &registry), Err(Code::RuntimeHost));
        assert!(reply.take().is_none());
    }
}

#[test]
fn deep_values_round_trip_on_a_small_stack() {
    std::thread::Builder::new()
        .stack_size(128 * 1024)
        .spawn(|| {
            static LINK: T = T::Struct("Link", &[T::Optional(&LINK)]);
            static TREE: T = T::Struct("Tree", &[T::List(&TREE)]);
            let links = [LINK];
            let trees = [TREE];
            let deep = [echo("Board.links", &links), echo("Board.trees", &trees)];
            assert_eq!(run(program!("deep"), &deep), Ok(b"true\ntrue\n".to_vec()));
            let functions = [echo("Board.echo", &[T::Result(&T::Int)])];
            assert_eq!(
                run(program!("chain"), &functions),
                Ok(b"true\n{\"a\": \"b\"}\ntrue\nouter\n".to_vec())
            );
        })
        .expect("spawn")
        .join()
        .expect("round trip");
}

fn tree(nodes: impl IntoIterator<Item = N>) -> V {
    let nodes = nodes.into_iter();
    let mut tree = HostTree::try_with_capacity(nodes.size_hint().0).expect("capacity");
    for node in nodes {
        tree.try_push(node).expect("append");
    }
    V::Compound(tree)
}

#[test]
fn byte_keys_keep_their_order_and_contents() {
    const MAP: T = T::Map(&T::Bytes, &T::String);
    let sample = || {
        tree([
            N::Map(2),
            N::Scalar(V::Bytes(vec![255, 0])),
            N::Scalar(V::String("first".into())),
            N::Scalar(V::Bytes(vec![0])),
            N::Scalar(V::String("last".into())),
        ])
    };
    let functions = [
        HostFunction {
            key: "Board.sample",
            params: &[],
            returns: HostReturn::Value(MAP),
            call: &|_| Ok(HostCall::Done(sample())),
        },
        echo("Board.echo", &[MAP]),
        HostFunction {
            key: "Board.check",
            params: &[MAP],
            returns: HostReturn::Value(T::Bool),
            call: &|args| {
                Ok(HostCall::Done(V::Bool(
                    matches!(args.as_slice(), [value] if *value == sample()),
                )))
            },
        },
    ];
    assert_eq!(
        run(program!("byte-map"), &functions),
        Ok(b"true\n".to_vec())
    );
}

#[test]
fn mismatched_trees_fail_at_the_host_boundary() {
    for value in [
        tree([]),
        tree([N::List(usize::MAX)]),
        tree([N::List(0), N::List(0)]),
        tree([N::List(1), N::Scalar(V::Bool(true))]),
        tree([N::Optional(false)]),
    ] {
        let reply = std::cell::Cell::new(Some(value));
        let function = HostFunction {
            call: &|_| reply.take().map(HostCall::Done).ok_or("already read"),
            ..echo("Board.echo", &[T::List(&T::Int)])
        };
        assert_eq!(run(program!("list"), &[function]), Err(Code::RuntimeHost));
    }
    assert_eq!(
        run(
            program!("list"),
            &[echo("Board.echo", &[T::List(&T::Bool)])]
        ),
        Err(Code::RuntimeHost)
    );
    assert!(HostTree::try_with_capacity(usize::MAX).is_err());
    let mut flat = HostTree::default();
    flat.try_push(N::List(0)).expect("empty");
    assert!(flat.try_push(N::Scalar(tree([]))).is_err());
    assert_eq!(flat.nodes(), &[N::List(0)]);
}

#[test]
fn compound_conversion_fits_the_measured_heap_and_releases_it() {
    let functions = [echo("Board.echo", &[T::List(&T::Int)])];
    let execute = |limit| {
        let mut vm =
            Vm::load_with_registry(program!("list"), HostRegistry(&functions)).expect("load");
        let mut host = FakeHost::new();
        let run = || run_to_end(&mut vm, &mut host, 1000, |_, _| panic!("parked")).expect("run");
        match limit {
            None => Counting::required_room_of(HEAP_MARGIN, run),
            Some(room) => (room, Counting::with_limit(room, run)),
        }
    };
    let (room, exit) = execute(None);
    assert_eq!(exit, Exit::Code(0));
    let baseline = Counting::live();
    assert_eq!(execute(Some(room)).1, Exit::Code(0));
    assert_eq!(Counting::live(), baseline);
    assert!(
        matches!(execute(Some(room.saturating_sub(1))).1, Exit::Failed(d) if d.code == Code::RuntimeHeapLimit)
    );
    assert_eq!(Counting::live(), baseline);
}

#[test]
fn ambiguous_types_fail_at_link_time() {
    for (name, ty) in [
        ("Point", T::Struct("Point", &[T::Int])),
        ("Colour", T::Enum("Colour", &[("Red", &[])])),
    ] {
        let functions = [
            HostFunction {
                key: "Board.point",
                params: &[],
                returns: HostReturn::Value(if name == "Point" { ty } else { T::Int }),
                call: &|_| Err("never called"),
            },
            HostFunction {
                key: "Board.colour",
                params: &[],
                returns: HostReturn::Value(ty),
                call: &|_| Err("never called"),
            },
        ];
        let error = Vm::load_with_registry(program!("ambiguous"), HostRegistry(&functions))
            .err()
            .expect("ambiguous");
        assert_eq!(error.code(), Code::LoadAmbiguousHostType);
        assert!(matches!(error,LoadError::AmbiguousHostType {name: actual} if actual == name));
    }
}

fn drive_board(
    bytes: &[u8],
    board: &Board,
    mut complete: impl FnMut(&Board) -> Result<V, &'static str>,
) -> (Result<Vec<u8>, Code>, Vec<HostRelease>, Vec<u64>) {
    let functions = board.functions();
    let mut vm = Vm::load_with_registry(bytes, HostRegistry(&functions)).expect("load");
    let mut host = FakeHost::new();
    let output = loop {
        match vm.run(&mut host, 1000) {
            Status::Yielded => {}
            Status::Waiting(wait) if wait.host => {
                let ticket = board.take_pending().expect("parked ticket");
                assert!(
                    !vm.complete_host(ticket.saturating_add(1_000_000), Ok(V::Void))
                        .expect("complete")
                );
                let outcome = complete(board);
                assert!(vm.complete_host(ticket, outcome).expect("complete"));
                assert!(
                    !vm.complete_host(ticket, Ok(V::Void))
                        .expect("complete again")
                );
            }
            Status::Waiting(wait) => panic!("unexpected wait {wait:?}"),
            Status::Finished(Exit::Code(0)) => break Ok(host.stdout().to_owned()),
            Status::Finished(Exit::Failed(d)) => break Err(d.code),
            Status::Finished(Exit::Code(n)) => panic!("exit {n}"),
        }
    };
    let releases = vm.take_releases();
    let cancelled = vm.take_cancelled();
    (output, releases, cancelled)
}

#[test]
fn counter_resources_round_trip() {
    let board = Board::new();
    let (output, releases, cancelled) =
        drive_board(program!("counter"), &board, |_| panic!("parked"));
    assert_eq!(output, Ok(b"2\n2\n5\n0\n7\n".to_vec()));
    let mut ids: Vec<u64> = releases.iter().map(|release| release.id).collect();
    ids.sort_unstable();
    assert_eq!(ids, vec![0, 1, 2]);
    assert!(releases.iter().all(|release| release.name == "Counter"));
    assert!(cancelled.is_empty());
}

#[test]
fn dropped_counter_is_released_to_the_host() {
    let board = Board::new();
    let (output, releases, cancelled) = drive_board(program!("drop"), &board, |_| panic!("parked"));
    assert_eq!(output, Ok(b"3\n4\n".to_vec()));
    let mut ids: Vec<u64> = releases.iter().map(|release| release.id).collect();
    ids.sort_unstable();
    assert_eq!(ids, vec![0, 1]);
    assert!(cancelled.is_empty());
}

#[test]
fn a_resource_of_the_wrong_type_is_a_host_error() {
    static PORT: [T; 1] = [T::Resource("Port")];
    let functions = [
        HostFunction {
            key: "Board.create",
            params: &[],
            returns: HostReturn::Value(T::Resource("Counter")),
            call: &|_| Ok(HostCall::Done(V::Resource(0))),
        },
        HostFunction {
            key: "Board.current",
            params: &PORT,
            returns: HostReturn::Value(T::Int),
            call: &|_| Ok(HostCall::Done(V::Int(0))),
        },
    ];
    assert_eq!(
        run(program!("mismatch"), &functions),
        Err(Code::RuntimeHost)
    );
}

#[test]
fn a_parked_call_wakes_with_the_host_result() {
    let board = Board::new();
    let (output, _, cancelled) = drive_board(program!("park"), &board, |board| {
        board.feed_serial(b"abc");
        Ok(V::Bytes(board.take_serial(3)))
    });
    assert_eq!(output, Ok(b"spawned\n294\n".to_vec()));
    assert!(cancelled.is_empty());
}

#[test]
fn a_host_error_on_completion_crashes_the_caller() {
    let board = Board::new();
    let (output, _, _) = drive_board(program!("park"), &board, |_| Err("offline"));
    assert_eq!(output, Err(Code::RuntimeTaskCrashed));
}

#[test]
fn a_cancelled_parked_call_tells_the_host() {
    let board = Board::new();
    let (output, _, cancelled) =
        drive_board(program!("park-cancel"), &board, |_| panic!("completed"));
    assert_eq!(output, Ok(b"true\ncancelled\n".to_vec()));
    assert_eq!(cancelled, vec![board.take_pending().expect("ticket")]);
}

#[test]
fn one_parked_task_does_not_block_another() {
    let board = Board::new();
    let (output, _, _) = drive_board(program!("park-two"), &board, |board| {
        board.feed_serial(b"xy");
        Ok(V::Bytes(board.take_serial(2)))
    });
    assert_eq!(output, Ok(b"7\n241\n".to_vec()));
}
