#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
#![allow(clippy::expect_used, clippy::panic)]

use micro_ports::{
    HostCall, HostCancel, HostFunction, HostNode as N, HostRegistry, HostRelease, HostReturn,
    HostTree, HostType as T, HostValue as V,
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
    let mut vm = Vm::load_with_registry(bytes, HostRegistry::new(functions)).expect("load");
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
        let mut functions = [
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
        functions[1] = FakeHost::echo(&[T::Message], T::Message);
        let crosses = match ty {
            T::Bytes => Ok(b"true\n".to_vec()),
            _ => Err(Code::RuntimeHost),
        };
        assert_eq!(run(bytes, &functions), crosses, "{ty:?} in a message");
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
            Vm::load_with_registry(program!("Int"), HostRegistry::new(functions)),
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
        let error = Vm::load_with_registry(program!("Int"), HostRegistry::new(&functions))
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
        Vm::load_with_registry(program!("worker"), HostRegistry::new(&functions)).expect("load");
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
            let mut vm =
                Vm::load_with_registry(bytes, HostRegistry::new(&functions)).expect("load");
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
            let message = [T::Message];
            let deep = ["Board.links", "Board.trees"].map(|key| echo(key, &message));
            assert_eq!(run(program!("deep"), &deep), Ok(b"true\ntrue\n".to_vec()));
            let functions = [echo("Board.echo", &[T::Result(&T::Int)])];
            for functions in [functions, [echo("Board.echo", &message)]] {
                assert_eq!(
                    run(program!("chain"), &functions),
                    Ok(b"true\n{\"a\": \"b\"}\ntrue\nouter\n".to_vec())
                );
            }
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
            Vm::load_with_registry(program!("list"), HostRegistry::new(&functions)).expect("load");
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
        let error = Vm::load_with_registry(program!("ambiguous"), HostRegistry::new(&functions))
            .err()
            .expect("ambiguous");
        assert_eq!(error.code(), Code::LoadAmbiguousHostType);
        assert!(matches!(error,LoadError::AmbiguousHostType {name: actual} if actual == name));
    }
}

fn drive_board(
    bytes: &[u8],
    board: &Board,
    complete: impl FnMut(&Board) -> Result<V, &'static str>,
) -> (Result<Vec<u8>, Code>, Vec<HostRelease>, Vec<u64>) {
    drive_board_in(bytes, board, usize::MAX, complete)
}

fn drive_board_in(
    bytes: &[u8],
    board: &Board,
    room: usize,
    mut complete: impl FnMut(&Board) -> Result<V, &'static str>,
) -> (Result<Vec<u8>, Code>, Vec<HostRelease>, Vec<u64>) {
    let functions = board.functions();
    let cancels = Cancels::new();
    let hook = cancels.hook();
    let registry = HostRegistry::new(&functions).on_cancel(&hook);
    let mut vm = Vm::load_with_registry(bytes, registry).expect("load");
    let mut host = FakeHost::new();
    let output = Counting::with_limit(room, || {
        loop {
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
        }
    });
    let releases = vm.take_releases();
    let cancelled = cancelled_tickets(cancels.take());
    for ticket in &cancelled {
        assert!(!vm.complete_host(*ticket, Ok(V::Void)).expect("late"));
    }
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
        Ok(V::Bytes(board.take_serial(8)))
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

fn cancelled_tickets(cancelled: Vec<HostCancel>) -> Vec<u64> {
    cancelled.into_iter().map(|cancel| cancel.ticket).collect()
}

/// What the `on_cancel` hook heard. It has room for a few cancels, so the
/// hook allocates nothing under a heap limit.
struct Cancels(std::cell::RefCell<Vec<HostCancel>>);

impl Cancels {
    fn new() -> Self {
        Self(std::cell::RefCell::new(Vec::with_capacity(8)))
    }

    fn hook(&self) -> impl Fn(HostCancel) + '_ {
        |cancel| self.0.borrow_mut().push(cancel)
    }

    fn take(&self) -> Vec<HostCancel> {
        self.0.take()
    }
}

fn sorted_ids(releases: &[HostRelease]) -> Vec<u64> {
    let mut ids: Vec<u64> = releases.iter().map(|release| release.id).collect();
    ids.sort_unstable();
    ids
}

fn pending_tickets(board: &Board) -> Vec<u64> {
    std::iter::from_fn(|| board.take_pending()).collect()
}

#[test]
fn every_held_resource_is_released_at_exit() {
    for (bytes, output, ids, tickets) in [
        (
            program!("exit-held").as_slice(),
            &b"done\n"[..],
            vec![0, 1, 2],
            vec![0],
        ),
        (program!("exit-parked"), b"", vec![0], vec![0]),
        (program!("exit-map"), b"", vec![0], vec![]),
    ] {
        let board = Board::new();
        let (exit, releases, cancelled) = drive_board(bytes, &board, |_| panic!("completed"));
        assert_eq!(exit, Ok(output.to_vec()));
        assert_eq!(sorted_ids(&releases), ids);
        assert_eq!(cancelled, tickets);
        assert_eq!(pending_tickets(&board), tickets);
    }
}

#[test]
fn no_release_or_cancel_is_lost_at_the_heap_limit() {
    // Each callback keeps its arguments and leaves only `slack` bytes
    // free, so the VM's own bookkeeping after the call runs out of heap.
    let ballast = std::cell::RefCell::new(Vec::<u8>::new());
    let slack = std::cell::Cell::new(0);
    let minted = std::cell::Cell::new(0);
    let parked = std::cell::Cell::new(false);
    let kept = std::cell::RefCell::new(Vec::new());
    let fill = |args: Vec<V>| {
        drop(ballast.take());
        drop(kept.replace(args));
        let room = Counting::available().saturating_sub(slack.get());
        *ballast.borrow_mut() = Vec::with_capacity(room);
    };
    let functions = [
        HostFunction {
            key: "Board.create",
            params: &[],
            returns: HostReturn::Value(T::Resource("Counter")),
            call: &|args| {
                let id = minted.replace(minted.get() + 1);
                fill(args);
                Ok(HostCall::Done(V::Resource(id)))
            },
        },
        HostFunction {
            key: "Board.bump",
            params: &[T::Resource("Counter"), T::Int],
            returns: HostReturn::Value(T::Int),
            call: &|args| match args.as_slice() {
                [_, V::Int(by)] => Ok(HostCall::Done(V::Int(*by))),
                _ => Err("expected a counter and an increment"),
            },
        },
        HostFunction {
            key: "Board.current",
            params: &[T::Resource("Counter")],
            returns: HostReturn::Value(T::Int),
            call: &|_| Ok(HostCall::Done(V::Int(0))),
        },
        HostFunction {
            key: "Board.read",
            params: &[T::Int],
            returns: HostReturn::Value(T::Bytes),
            call: &|args| {
                parked.set(true);
                fill(args);
                Ok(HostCall::Pending(9))
            },
        },
    ];
    for bytes in [
        program!("exit-held").as_slice(),
        program!("exit-parked"),
        program!("exit-map"),
        program!("drop"),
        program!("park-cancel"),
    ] {
        for room in 0..512 {
            slack.set(room);
            minted.set(0);
            parked.set(false);
            let cancels = Cancels::new();
            let hook = cancels.hook();
            let registry = HostRegistry::new(&functions).on_cancel(&hook);
            let mut vm = Vm::load_with_registry(bytes, registry).expect("load");
            let mut host = FakeHost::new();
            Counting::with_limit(1 << 20, || {
                while let Status::Yielded = vm.run(&mut host, u32::MAX) {}
            });
            drop(ballast.take());
            drop(kept.take());
            assert!(matches!(vm.run(&mut host, 1), Status::Finished(_)));
            let releases = vm.take_releases();
            let ids: Vec<u64> = (0..minted.get()).collect();
            assert_eq!(sorted_ids(&releases), ids, "slack {room}");
            let tickets = if parked.get() { vec![9] } else { vec![] };
            assert_eq!(cancelled_tickets(cancels.take()), tickets, "slack {room}");
        }
    }
}

#[test]
fn a_resource_id_returned_twice_is_released_once() {
    let functions = [
        HostFunction {
            key: "Board.create",
            params: &[],
            returns: HostReturn::Value(T::Resource("Counter")),
            call: &|_| Ok(HostCall::Done(V::Resource(7))),
        },
        HostFunction {
            key: "Board.bump",
            params: &[T::Resource("Counter"), T::Int],
            returns: HostReturn::Value(T::Int),
            call: &|args| match args.as_slice() {
                [V::Resource(7), V::Int(by)] => Ok(HostCall::Done(V::Int(*by))),
                _ => Err("unknown counter"),
            },
        },
    ];
    let mut vm =
        Vm::load_with_registry(program!("drop"), HostRegistry::new(&functions)).expect("load");
    let mut host = FakeHost::new();
    let mut releases = Vec::new();
    loop {
        match vm.run(&mut host, 1) {
            Status::Yielded => releases.extend(vm.take_releases()),
            status => {
                assert_eq!(status, Status::Finished(Exit::Code(0)));
                break;
            }
        }
    }
    releases.extend(vm.take_releases());
    assert_eq!(host.stdout(), b"3\n4\n");
    assert_eq!(
        releases,
        vec![HostRelease {
            name: "Counter",
            id: 7
        }]
    );
}

#[test]
fn two_tasks_parked_on_one_ticket_name_the_ticket() {
    let functions = [HostFunction {
        key: "Board.read",
        params: &[T::Int],
        returns: HostReturn::Value(T::Bytes),
        call: &|_| Ok(HostCall::Pending(5)),
    }];
    let cancels = Cancels::new();
    let hook = cancels.hook();
    let registry = HostRegistry::new(&functions).on_cancel(&hook);
    let mut vm = Vm::load_with_registry(program!("park-same"), registry).expect("load");
    let mut host = FakeHost::new();
    let exit = run_to_end(&mut vm, &mut host, 1000, |_, _| panic!("parked")).expect("run");
    assert!(matches!(exit, Exit::Failed(d) if d.code == Code::RuntimeTaskCrashed));
    assert!(
        matches!(host.notices.as_slice(), [notice] if String::from_utf8_lossy(notice).contains("ticket"))
    );
    assert_eq!(cancelled_tickets(cancels.take()), vec![5]);
}

fn open_and_wait<'a>() -> [HostFunction<'a>; 2] {
    [
        HostFunction {
            key: "Board.open",
            params: &[],
            returns: HostReturn::Value(T::Resource("Counter")),
            call: &|_| Ok(HostCall::Pending(200)),
        },
        HostFunction {
            key: "Board.wait",
            params: &[],
            returns: HostReturn::Value(T::Void),
            call: &|_| Ok(HostCall::Pending(100)),
        },
    ]
}

type Outcome = fn() -> Result<V, &'static str>;

#[test]
fn a_completed_call_that_never_resumes_is_cancelled() {
    let outcomes: [(Outcome, Vec<u64>); 3] = [
        (|| Err("boom"), vec![]),
        (|| Ok(V::Bytes(vec![1, 2, 3])), vec![]),
        (|| Ok(V::Resource(5)), vec![5]),
    ];
    for (bytes, output) in [
        (program!("done-cancel").as_slice(), &b"cancelled\n"[..]),
        (program!("done-exit"), b"end\n"),
    ] {
        for (outcome, released) in &outcomes {
            let functions = open_and_wait();
            let cancels = Cancels::new();
            let hook = cancels.hook();
            let registry = HostRegistry::new(&functions).on_cancel(&hook);
            let mut vm = Vm::load_with_registry(bytes, registry).expect("load");
            let mut host = FakeHost::new();
            let mut releases = Vec::new();
            loop {
                let status = vm.run(&mut host, 1000);
                releases.extend(vm.take_releases());
                match status {
                    Status::Yielded => {}
                    Status::Waiting(wait) if wait.host => {
                        assert!(vm.complete_host(100, Ok(V::Void)).expect("wait"));
                        assert!(vm.complete_host(200, outcome()).expect("open"));
                    }
                    status => {
                        assert_eq!(status, Status::Finished(Exit::Code(0)));
                        break;
                    }
                }
            }
            assert_eq!(host.stdout(), output);
            assert_eq!(&sorted_ids(&releases), released, "one release per resource");
            assert_eq!(
                cancels.take(),
                vec![HostCancel {
                    ticket: 200,
                    outcome: Some(outcome())
                }],
                "the unread outcome comes back with its ticket"
            );
        }
    }
}

#[test]
fn system_exit_hands_back_the_bytes_main_never_read() {
    let functions = [
        HostFunction {
            key: "Board.create",
            params: &[],
            returns: HostReturn::Value(T::Resource("Counter")),
            call: &|_| Ok(HostCall::Done(V::Resource(1))),
        },
        HostFunction {
            key: "Board.current",
            params: &[T::Resource("Counter")],
            returns: HostReturn::Value(T::Int),
            call: &|_| Ok(HostCall::Done(V::Int(0))),
        },
        HostFunction {
            key: "Board.read",
            params: &[T::Int],
            returns: HostReturn::Value(T::Bytes),
            call: &|_| Ok(HostCall::Pending(7)),
        },
    ];
    let cancels = Cancels::new();
    let hook = cancels.hook();
    let registry = HostRegistry::new(&functions).on_cancel(&hook);
    let mut vm = Vm::load_with_registry(program!("exit-parked"), registry).expect("load");
    let mut host = FakeHost::new();
    let mut releases = Vec::new();
    let mut completed = false;
    loop {
        let status = vm.run(&mut host, 1);
        releases.extend(vm.take_releases());
        completed |= !completed && vm.complete_host(7, Ok(V::Bytes(vec![9; 4]))).expect("read");
        if let Status::Finished(exit) = status {
            assert_eq!(exit, Exit::Code(0));
            break;
        }
    }
    assert!(completed);
    assert_eq!(host.stdout(), b"");
    assert_eq!(sorted_ids(&releases), vec![1]);
    assert_eq!(
        cancels.take(),
        vec![HostCancel {
            ticket: 7,
            outcome: Some(Ok(V::Bytes(vec![9; 4])))
        }]
    );
}

#[test]
fn a_held_outcome_is_never_lost_at_the_heap_limit() {
    let functions = open_and_wait();
    let mut failed = 0;
    for slack in 0..1024 {
        let cancels = Cancels::new();
        let hook = cancels.hook();
        let registry = HostRegistry::new(&functions).on_cancel(&hook);
        let mut vm = Vm::load_with_registry(program!("done-cancel"), registry).expect("load");
        let mut host = FakeHost::new();
        loop {
            match vm.run(&mut host, u32::MAX) {
                Status::Waiting(wait) if wait.host => break,
                Status::Yielded => {}
                status => panic!("{status:?}"),
            }
        }
        assert!(vm.complete_host(100, Ok(V::Void)).expect("wait"));
        assert!(vm.complete_host(200, Ok(V::Resource(5))).expect("open"));
        let mut ballast = Vec::<u8>::new();
        let status = Counting::with_limit(1 << 20, || {
            ballast = Vec::with_capacity(Counting::available().saturating_sub(slack));
            loop {
                match vm.run(&mut host, u32::MAX) {
                    Status::Yielded => {}
                    status => break status,
                }
            }
        });
        drop(ballast);
        failed += usize::from(matches!(status, Status::Finished(Exit::Failed(_))));
        assert_eq!(sorted_ids(&vm.take_releases()), vec![5], "slack {slack}");
        assert_eq!(
            cancels.take(),
            vec![HostCancel {
                ticket: 200,
                outcome: Some(Ok(V::Resource(5)))
            }],
            "slack {slack} {status:?}"
        );
    }
    assert!(failed > 0, "no slack hit the limit");
}

#[test]
fn a_completed_resource_is_released_once_accepted_and_kept_by_the_host_if_refused() {
    let minted = std::cell::Cell::new(0);
    let [open, wait] = open_and_wait();
    let functions = [
        HostFunction {
            key: "Board.create",
            params: &[],
            returns: HostReturn::Value(T::Resource("Counter")),
            call: &|_| {
                Ok(HostCall::Done(V::Resource(
                    minted.replace(minted.get() + 1),
                )))
            },
        },
        open,
        wait,
    ];
    let (mut refused, mut accepted_runs) = (0, 0);
    for slack in 0..2048 {
        minted.set(0);
        let registry = HostRegistry::new(&functions).on_cancel(&|_| {});
        let mut vm = Vm::load_with_registry(program!("done-heap"), registry).expect("load");
        let mut host = FakeHost::new();
        let mut ballast = Vec::<u8>::new();
        let mut accepted = None;
        Counting::with_limit(1 << 20, || {
            while let status @ (Status::Yielded | Status::Waiting(_)) = vm.run(&mut host, u32::MAX)
            {
                if !matches!(status, Status::Waiting(wait) if wait.host) {
                    continue;
                }
                if vm.complete_host(100, Ok(V::Void)).expect("wait") {
                    continue;
                }
                ballast = Vec::with_capacity(Counting::available().saturating_sub(slack));
                let ok = vm.complete_host(200, Ok(V::Resource(99))).unwrap_or(false);
                accepted = Some(ok);
                if !ok {
                    break;
                }
            }
        });
        drop(ballast);
        if accepted == Some(true) {
            while let Status::Yielded | Status::Waiting(_) = vm.run(&mut host, u32::MAX) {}
        }
        let releases = vm.take_releases();
        let released = releases.iter().filter(|release| release.id == 99).count();
        match accepted {
            Some(true) => {
                accepted_runs += 1;
                assert_eq!(released, 1, "slack {slack}");
            }
            Some(false) => {
                refused += 1;
                assert_eq!(released, 0, "slack {slack}");
            }
            None => panic!("slack {slack}: never completed"),
        }
    }
    assert!(
        refused > 0 && accepted_runs > 0,
        "{refused} {accepted_runs}"
    );
}

#[test]
fn nested_resource_returns_fail_at_link_time() {
    const COUNTER: T = T::Resource("Counter");
    const LIST: T = T::List(&COUNTER);
    for ty in [
        LIST,
        T::Map(&T::Int, &COUNTER),
        T::Struct("Holder", &[COUNTER]),
        T::Enum("Held", &[("One", &[COUNTER])]),
        T::Optional(&LIST),
    ] {
        let functions = [HostFunction {
            key: "Board.many",
            params: &[],
            returns: HostReturn::Value(ty),
            call: &|_| Err("never called"),
        }];
        let error = Vm::load_with_registry(program!("many"), HostRegistry::new(&functions))
            .err()
            .expect("nested resource");
        assert_eq!(error.code(), Code::LoadHostNestedResource, "{ty:?}");
    }
    for returns in [
        HostReturn::Value(T::Optional(&COUNTER)),
        HostReturn::Value(T::Result(&COUNTER)),
        HostReturn::Result(COUNTER),
    ] {
        let functions = [HostFunction {
            key: "Board.maybe",
            params: &[],
            returns,
            call: &|_| Err("never called"),
        }];
        assert!(Vm::load_with_registry(program!("maybe"), HostRegistry::new(&functions)).is_ok());
    }
}

#[test]
fn a_returned_resource_that_fails_conversion_is_released() {
    let ballast = std::cell::RefCell::new(Vec::<u8>::new());
    let slack = std::cell::Cell::new(usize::MAX);
    let reply = std::cell::Cell::new(None);
    let functions = [HostFunction {
        key: "Board.maybe",
        params: &[],
        returns: HostReturn::Value(T::Optional(&T::Resource("Counter"))),
        call: &|_| {
            drop(ballast.take());
            let room = Counting::available().saturating_sub(slack.get());
            *ballast.borrow_mut() = Vec::with_capacity(room);
            reply.take().map(HostCall::Done).ok_or("already read")
        },
    }];
    let seven = vec![HostRelease {
        name: "Counter",
        id: 7,
    }];
    let shaped = || tree([N::Optional(true), N::Scalar(V::Resource(7))]);
    for (value, room, expected) in [
        (V::Resource(7), usize::MAX, Err(Code::RuntimeHost)),
        (shaped(), usize::MAX, Ok(b"true\n".to_vec())),
    ]
    .into_iter()
    .chain((0..256).map(|room| (shaped(), room, Err(Code::RuntimeHeapLimit))))
    {
        slack.set(room);
        reply.set(Some(value));
        let mut vm =
            Vm::load_with_registry(program!("maybe"), HostRegistry::new(&functions)).expect("load");
        let mut host = FakeHost::new();
        let exit = Counting::with_limit(1 << 20, || {
            run_to_end(&mut vm, &mut host, 1000, |_, _| panic!("parked")).expect("run")
        });
        drop(ballast.take());
        let output = match exit {
            Exit::Code(0) => Ok(host.stdout().to_owned()),
            Exit::Failed(d) => Err(d.code),
            Exit::Code(n) => panic!("exit {n}"),
        };
        if room == usize::MAX {
            assert_eq!(output, expected);
        }
        assert_eq!(vm.take_releases(), seven, "slack {room}");
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Event {
    Bump(u64),
    Release(u64),
    Cancel(u64),
}

fn shared_completion(bytes: &[u8], id: u64) -> (Vec<u8>, Vec<Event>) {
    let log = std::cell::RefCell::new(Vec::new());
    let [open, wait] = open_and_wait();
    let functions = [
        HostFunction {
            key: "Board.create",
            params: &[],
            returns: HostReturn::Value(T::Resource("Counter")),
            call: &|_| Ok(HostCall::Done(V::Resource(5))),
        },
        open,
        wait,
        HostFunction {
            key: "Board.bump",
            params: &[T::Resource("Counter"), T::Int],
            returns: HostReturn::Value(T::Int),
            call: &|args| match args.as_slice() {
                [V::Resource(id), V::Int(by)] => {
                    log.borrow_mut().push(Event::Bump(*id));
                    Ok(HostCall::Done(V::Int(*by)))
                }
                _ => Err("expected a counter and an increment"),
            },
        },
    ];
    let hook = |cancel: HostCancel| log.borrow_mut().push(Event::Cancel(cancel.ticket));
    let registry = HostRegistry::new(&functions).on_cancel(&hook);
    let mut vm = Vm::load_with_registry(bytes, registry).expect("load");
    let mut host = FakeHost::new();
    loop {
        let status = vm.run(&mut host, 1000);
        log.borrow_mut()
            .extend(vm.take_releases().iter().map(|r| Event::Release(r.id)));
        match status {
            Status::Yielded => {}
            Status::Waiting(wait) if wait.host => {
                assert!(vm.complete_host(100, Ok(V::Void)).expect("wait"));
                assert!(vm.complete_host(200, Ok(V::Resource(id))).expect("open"));
            }
            status => {
                assert_eq!(status, Status::Finished(Exit::Code(0)));
                break;
            }
        }
    }
    (host.stdout().to_owned(), log.take())
}

#[test]
fn a_completed_resource_is_held_until_its_last_copy_drops() {
    let released_once_after_use = |events: &[Event], id| {
        let releases: Vec<usize> = (0..events.len())
            .filter(|&i| events[i] == Event::Release(id))
            .collect();
        let last_bump = events.iter().rposition(|event| *event == Event::Bump(id));
        matches!(releases.as_slice(), [at] if last_bump.is_none_or(|bump| bump < *at))
    };
    let (output, events) = shared_completion(program!("share-done"), 5);
    assert_eq!(output, b"2\n1\n");
    assert!(released_once_after_use(&events, 5), "{events:?}");
    for id in [5, 9] {
        let (output, events) = shared_completion(program!("share-cancel"), id);
        assert_eq!(output, b"2\n");
        assert!(released_once_after_use(&events, 5), "{events:?}");
        assert!(released_once_after_use(&events, id), "{events:?}");
        assert!(events.contains(&Event::Cancel(200)), "{events:?}");
    }
}

#[test]
fn a_drain_that_does_not_fit_keeps_its_entries() {
    let board = Board::new();
    let functions = board.functions();
    let mut vm =
        Vm::load_with_registry(program!("drop"), HostRegistry::new(&functions)).expect("load");
    let mut host = FakeHost::new();
    while let Status::Yielded = vm.run(&mut host, 1000) {}
    Counting::with_limit(0, || assert!(vm.take_releases().is_empty()));
    assert_eq!(sorted_ids(&vm.take_releases()), vec![0, 1]);
}

fn drive_log(
    bytes: &[u8],
    functions: &[HostFunction<'_>],
    log: &std::cell::RefCell<Vec<Event>>,
    mut complete: impl FnMut(&mut Vm<'_>),
) -> (Exit, Vec<u8>) {
    let hook = |cancel: HostCancel| log.borrow_mut().push(Event::Cancel(cancel.ticket));
    let registry = HostRegistry::new(functions).on_cancel(&hook);
    let mut vm = Vm::load_with_registry(bytes, registry).expect("load");
    let mut host = FakeHost::new();
    loop {
        let status = vm.run(&mut host, 1000);
        log.borrow_mut()
            .extend(vm.take_releases().iter().map(|r| Event::Release(r.id)));
        match status {
            Status::Yielded => {}
            Status::Waiting(wait) if wait.host => complete(&mut vm),
            Status::Finished(exit) => return (exit, host.stdout().to_owned()),
            status => panic!("{status:?}"),
        }
    }
}

#[test]
fn completed_optional_resource_of_a_cancelled_task_is_released() {
    let log = std::cell::RefCell::new(Vec::new());
    let [_, wait] = open_and_wait();
    let functions = [
        HostFunction {
            key: "Board.maybe",
            params: &[],
            returns: HostReturn::Value(T::Optional(&T::Resource("Counter"))),
            call: &|_| Ok(HostCall::Pending(200)),
        },
        wait,
    ];
    let (exit, output) = drive_log(program!("maybe-cancel"), &functions, &log, |vm| {
        assert!(vm.complete_host(100, Ok(V::Void)).expect("wait"));
        let some = tree([N::Optional(true), N::Scalar(V::Resource(5))]);
        assert!(vm.complete_host(200, Ok(some)).expect("maybe"));
    });
    let mut log = log.take();
    log.sort_by_key(|event| matches!(event, Event::Release(_)));
    assert_eq!(
        (exit, output.as_slice()),
        (Exit::Code(0), &b"cancelled\n"[..])
    );
    assert_eq!(log, vec![Event::Cancel(200), Event::Release(5)]);
}

#[test]
fn exit_releases_a_completed_resource_main_never_read() {
    let log = std::cell::RefCell::new(Vec::new());
    let functions = open_and_wait();
    let (exit, output) = drive_log(program!("exit-main"), &functions, &log, |vm| {
        assert!(vm.complete_host(100, Ok(V::Void)).expect("wait"));
        assert!(vm.complete_host(200, Ok(V::Resource(5))).expect("open"));
    });
    let mut log = log.take();
    log.sort_by_key(|event| matches!(event, Event::Release(_)));
    assert_eq!((exit, output.as_slice()), (Exit::Code(0), &b""[..]));
    assert_eq!(log, vec![Event::Cancel(200), Event::Release(5)]);
}

/// Documented behavior: a cancel can name a ticket the host has already
/// completed and handed out again, so hosts never reuse a ticket id.
#[test]
fn a_stale_cancel_names_a_reused_ticket() {
    let log = std::cell::RefCell::new(Vec::new());
    let [_, wait] = open_and_wait();
    let functions = [
        HostFunction {
            key: "Board.read",
            params: &[T::Int],
            returns: HostReturn::Value(T::Int),
            call: &|args| match args.as_slice() {
                [V::Int(n)] => Ok(HostCall::Pending(n.unsigned_abs())),
                _ => Err("expected a ticket"),
            },
        },
        wait,
    ];
    let mut gaps = 0;
    let mut cancelled_while_reparked = false;
    let (exit, output) = drive_log(program!("ticket-reuse"), &functions, &log, |vm| {
        gaps += 1;
        if gaps == 1 {
            assert!(vm.complete_host(100, Ok(V::Void)).expect("wait"));
            assert!(vm.complete_host(1, Ok(V::Int(10))).expect("first read"));
        } else {
            cancelled_while_reparked = log.borrow().contains(&Event::Cancel(1));
            assert!(vm.complete_host(1, Ok(V::Int(20))).expect("second read"));
        }
    });
    assert_eq!((exit, output.as_slice()), (Exit::Code(0), &b"20\n"[..]));
    assert!(cancelled_while_reparked, "{:?}", log.borrow());
}

#[test]
fn the_host_hears_a_cancel_before_the_next_call_of_the_turn() {
    #[derive(Debug, PartialEq)]
    enum Step {
        Cancel(HostCancel),
        Mark,
    }
    let read: [Option<Outcome>; 2] = [None, Some(|| Ok(V::Bytes(b"ab".to_vec())))];
    for outcome in read {
        let steps = std::cell::RefCell::new(Vec::new());
        let functions = [
            HostFunction {
                key: "Board.read",
                params: &[T::Int],
                returns: HostReturn::Value(T::Bytes),
                call: &|_| Ok(HostCall::Pending(200)),
            },
            HostFunction {
                key: "Board.wait",
                params: &[],
                returns: HostReturn::Value(T::Void),
                call: &|_| Ok(HostCall::Pending(100)),
            },
            HostFunction {
                key: "Board.mark",
                params: &[T::Int],
                returns: HostReturn::Value(T::Int),
                call: &|args| {
                    steps.borrow_mut().push(Step::Mark);
                    Ok(HostCall::Done(
                        args.into_iter().next().ok_or("no argument")?,
                    ))
                },
            },
        ];
        let hook = |cancel| steps.borrow_mut().push(Step::Cancel(cancel));
        let registry = HostRegistry::new(&functions).on_cancel(&hook);
        let mut vm = Vm::load_with_registry(program!("cancel-call"), registry).expect("load");
        let mut host = FakeHost::new();
        let mut turns = 0;
        loop {
            match vm.run(&mut host, u32::MAX) {
                Status::Yielded => {}
                Status::Waiting(wait) if wait.host => {
                    turns += 1;
                    assert!(vm.complete_host(100, Ok(V::Void)).expect("wait"));
                    if let Some(outcome) = outcome {
                        assert!(vm.complete_host(200, outcome()).expect("read"));
                    }
                }
                status => {
                    assert_eq!(status, Status::Finished(Exit::Code(0)));
                    break;
                }
            }
        }
        assert_eq!((turns, host.stdout()), (1, &b"1\n"[..]));
        let cancel = HostCancel {
            ticket: 200,
            outcome: outcome.map(|outcome| outcome()),
        };
        assert_eq!(steps.take(), vec![Step::Cancel(cancel), Step::Mark]);
    }
}

type Call<'a> = &'a dyn Fn(Vec<V>) -> Result<HostCall, &'static str>;

/// `Board.read(n)` parks on ticket 200 + n; `Board.wait` on ticket 100.
fn reader_board<'a>(read: Call<'a>) -> [HostFunction<'a>; 2] {
    [
        HostFunction {
            key: "Board.read",
            params: &[T::Int],
            returns: HostReturn::Value(T::Bytes),
            call: read,
        },
        HostFunction {
            key: "Board.wait",
            params: &[],
            returns: HostReturn::Value(T::Void),
            call: &|_| Ok(HostCall::Pending(100)),
        },
    ]
}

fn counted_read(reads: &std::cell::Cell<u64>, args: Vec<V>) -> Result<HostCall, &'static str> {
    match args.as_slice() {
        [V::Int(n)] => {
            reads.set(reads.get().saturating_add(1));
            Ok(HostCall::Pending(n.unsigned_abs().saturating_add(200)))
        }
        _ => Err("expected a count"),
    }
}

#[test]
fn parking_without_a_hook_is_refused() {
    for (bytes, code) in [
        (program!("park-main").as_slice(), Code::RuntimeHost),
        (program!("park-task"), Code::RuntimeTaskCrashed),
    ] {
        let reads = std::cell::Cell::new(0);
        let read = |args| counted_read(&reads, args);
        let functions = reader_board(&read);
        let mut vm = Vm::load_with_registry(bytes, HostRegistry::new(&functions)).expect("load");
        let mut host = FakeHost::new();
        let exit = run_to_end(&mut vm, &mut host, 1000, |_, _| panic!("parked")).expect("run");
        assert!(
            matches!(exit, Exit::Failed(d) if d.code == code),
            "{exit:?}"
        );
        assert_eq!(reads.get(), 1, "the callback ran once before the refusal");
    }
}

#[test]
fn one_cancel_of_a_task_tree_reports_every_parked_read_once() {
    let reads = std::cell::Cell::new(0);
    let read = |args| counted_read(&reads, args);
    let functions = reader_board(&read);
    let cancels = Cancels::new();
    let hook = cancels.hook();
    let registry = HostRegistry::new(&functions).on_cancel(&hook);
    let mut vm = Vm::load_with_registry(program!("cancel-tree"), registry).expect("load");
    let mut host = FakeHost::new();
    let mut seen = Vec::new();
    loop {
        let status = vm.run(&mut host, u32::MAX);
        seen.extend(cancels.take());
        match status {
            Status::Yielded => {}
            Status::Waiting(wait) if wait.host => {
                assert_eq!(reads.get(), 2);
                assert!(vm.complete_host(100, Ok(V::Void)).expect("wait"));
            }
            status => {
                assert_eq!(status, Status::Finished(Exit::Code(0)));
                break;
            }
        }
    }
    assert_eq!(host.stdout(), b"true\ncancelled\n");
    assert!(seen.iter().all(|cancel| cancel.outcome.is_none()));
    let mut tickets = cancelled_tickets(seen);
    tickets.sort_unstable();
    assert_eq!(tickets, vec![201, 202]);
}

#[test]
fn a_ticket_is_open_while_parked_or_unread() {
    let waits = std::cell::Cell::new(100_u64);
    let functions = [
        HostFunction {
            key: "Board.read",
            params: &[T::Int],
            returns: HostReturn::Value(T::Bytes),
            call: &|args| match args.as_slice() {
                [V::Int(n)] => Ok(HostCall::Pending(n.unsigned_abs().saturating_add(200))),
                _ => Err("expected a count"),
            },
        },
        HostFunction {
            key: "Board.wait",
            params: &[],
            returns: HostReturn::Value(T::Void),
            call: &|_| {
                waits.set(waits.get().saturating_add(1));
                Ok(HostCall::Pending(waits.get()))
            },
        },
    ];
    let cancels = Cancels::new();
    let hook = cancels.hook();
    let registry = HostRegistry::new(&functions).on_cancel(&hook);
    let mut vm = Vm::load_with_registry(program!("open-ticket"), registry).expect("load");
    let mut host = FakeHost::new();
    let mut turn = |vm: &mut Vm<'_>| loop {
        match vm.run(&mut host, u32::MAX) {
            Status::Yielded => {}
            status => break status,
        }
    };
    let open = |vm: &Vm<'_>| -> Vec<u64> {
        [101, 102, 103, 201, 202, 203, 999]
            .into_iter()
            .filter(|ticket| vm.host_open(*ticket))
            .collect()
    };
    assert!(matches!(turn(&mut vm), Status::Waiting(w) if w.host));
    assert_eq!(open(&vm), vec![101, 201, 202, 203], "parked");
    assert!(
        vm.complete_host(201, Ok(V::Bytes(b"a".to_vec())))
            .expect("read")
    );
    assert!(vm.complete_host(101, Ok(V::Void)).expect("wait"));
    assert_eq!(open(&vm), vec![101, 201, 202, 203], "completed, unread");
    assert!(matches!(turn(&mut vm), Status::Waiting(w) if w.host));
    assert_eq!(open(&vm), vec![102, 202, 203], "read");
    assert!(vm.complete_host(102, Ok(V::Void)).expect("wait"));
    assert!(
        vm.complete_host(202, Ok(V::Bytes(b"b".to_vec())))
            .expect("read")
    );
    assert_eq!(open(&vm), vec![102, 202, 203], "completed, unread");
    assert!(matches!(turn(&mut vm), Status::Waiting(w) if w.host));
    assert_eq!(open(&vm), vec![103, 203], "cancelled");
    assert_eq!(
        cancels.take(),
        vec![HostCancel {
            ticket: 202,
            outcome: Some(Ok(V::Bytes(b"b".to_vec())))
        }],
        "cancelled before its task read it"
    );
    assert!(vm.complete_host(103, Ok(V::Void)).expect("wait"));
    assert_eq!(turn(&mut vm), Status::Finished(Exit::Code(0)));
    assert_eq!(open(&vm), Vec::<u64>::new(), "run ended");
    assert_eq!(host.stdout(), b"true\nend\n");
}

/// Runs the `Message` program with `flat` in place of each message it sends.
fn with_flat(change: &dyn Fn(&mut Vec<u8>)) -> Result<Vec<u8>, Code> {
    let call = |mut args: Vec<V>| {
        if let Some(V::Message(flat)) = args.first_mut() {
            change(flat);
        }
        args.pop().map(HostCall::Done).ok_or("missing argument")
    };
    let echo = HostFunction {
        call: &call,
        ..FakeHost::echo(&[T::Message], T::Message)
    };
    run(program!("Message"), &[echo])
}

#[test]
fn a_message_comes_back_whole_or_not_at_all() {
    let size = std::cell::Cell::new(0);
    let whole = with_flat(&|flat| size.set(flat.len()));
    assert_eq!(whole, Ok(b"true\ntrue\n".to_vec()));
    let longer = with_flat(&|flat| flat.push(0));
    assert_eq!(longer, Err(Code::RuntimeHost));
    for at in 0..size.get() {
        let cut = with_flat(&|flat| flat.truncate(at));
        assert_eq!(cut, Err(Code::RuntimeHost), "cut at {at}");
        // Another byte may be another message, but never a panic.
        for byte in [0, 1, 0x7f, 0x80, 0xff] {
            let _ = with_flat(&|flat| flat.iter_mut().skip(at).take(1).for_each(|b| *b = byte));
        }
    }
}

#[test]
fn a_message_keeps_odd_floats_and_shares_what_holds_nothing() {
    let functions = [FakeHost::echo(&[T::Message], T::Message)];
    let registry = HostRegistry::new(&functions);
    let mut vm = Vm::load_with_registry(program!("message-values"), registry).expect("load");
    let mut host = FakeHost::new();
    let run = || run_to_end(&mut vm, &mut host, 1000, |_, _| panic!("parked")).expect("run");
    let (room, exit) = Counting::required_room_of(HEAP_MARGIN, run);
    assert_eq!(exit, Exit::Code(0));
    assert_eq!(
        String::from_utf8_lossy(host.stdout()),
        "Grid(cells: [Cell.Full(+nan.0), Cell.Full(-0.0), Cell.Full(+inf.0)], best: [some(1), none])\ntrue\n"
    );
    // An object for each of the 10,000 empty values would take 640 KB more.
    assert!(room < 1_000_000, "{room}");
}

#[test]
fn a_message_that_hides_what_cannot_cross_never_reaches_the_host() {
    for (bytes, ty, made) in [
        (
            program!("hidden-resource").as_slice(),
            T::Resource("Counter"),
            V::Resource(1),
        ),
        (program!("hidden-float32"), T::Float32, V::Float32(0.5)),
    ] {
        let made = std::cell::Cell::new(Some(made));
        let functions = [
            HostFunction {
                key: "Board.make",
                params: &[],
                returns: HostReturn::Value(ty),
                call: &|_| made.take().map(HostCall::Done).ok_or("made one already"),
            },
            HostFunction {
                key: "Board.send",
                params: &[T::Message],
                returns: HostReturn::Value(T::Void),
                call: &|_| panic!("{ty:?} crossed"),
            },
        ];
        assert_eq!(run(bytes, &functions), Err(Code::RuntimeHost), "{ty:?}");
    }
}

#[test]
fn a_message_inside_another_type_fails_at_load() {
    const LIST: T = T::List(&T::Message);
    let echo = |params, returns| HostFunction {
        returns,
        ..FakeHost::echo(params, T::Message)
    };
    for function in [
        echo(&[LIST], HostReturn::Value(T::Message)),
        echo(&[T::Result(&T::Message)], HostReturn::Value(T::Message)),
        echo(&[T::Message], HostReturn::Value(T::Optional(&T::Message))),
        echo(&[T::Message], HostReturn::Result(T::Result(&T::Message))),
    ] {
        let functions = [function];
        let error = Vm::load_with_registry(program!("Message"), HostRegistry::new(&functions))
            .err()
            .expect("nested message");
        assert_eq!(error.code(), Code::LoadHostNestedMessage);
    }
    for returns in [
        HostReturn::Result(T::Message),
        HostReturn::Value(T::Result(&T::Message)),
    ] {
        let functions = [echo(&[T::Message], returns)];
        assert!(Vm::load_with_registry(program!("Message"), HostRegistry::new(&functions)).is_ok());
    }
}

#[test]
fn a_message_stops_at_the_size_that_the_host_allows() {
    let size = std::cell::Cell::new(0);
    assert!(with_flat(&|flat| size.set(size.get().max(flat.len()))).is_ok());
    for (bytes, max, fits) in [
        (program!("Message").as_slice(), size.get(), true),
        (program!("Message"), size.get() - 1, false),
        (program!("shared"), 1000, false),
    ] {
        let refused = std::cell::Cell::new(false);
        let call = |mut args: Vec<V>| {
            refused.set(refused.get() | matches!(args[0], V::MessageTooBig));
            args.pop().map(HostCall::Done).ok_or("missing argument")
        };
        let functions = [HostFunction {
            call: &call,
            ..FakeHost::echo(&[T::Message], T::Message)
        }];
        let max = |_: &[V]| max;
        let registry = HostRegistry::new(&functions).max_message(&max);
        let mut vm = Vm::load_with_registry(bytes, registry).expect("load");
        let exit = run_to_end(&mut vm, &mut FakeHost::new(), 1000, |_, _| panic!("parked"));
        assert_eq!(exit == Ok(Exit::Code(0)), fits);
        assert_eq!(refused.get(), !fits);
    }
}

#[test]
fn a_wide_message_is_refused_before_scheduling_its_children() {
    for max in [0, 100] {
        let refused = std::cell::Cell::new(false);
        let call = |args: Vec<V>| {
            refused.set(matches!(args[0], V::MessageTooBig));
            Err("oversized")
        };
        let functions = [HostFunction {
            call: &call,
            ..FakeHost::echo(&[T::Message], T::Message)
        }];
        let cap = |_: &[V]| max;
        let registry = HostRegistry::new(&functions).max_message(&cap);
        let mut vm = Vm::load_with_registry(program!("wide-message"), registry).expect("load");
        let mut host = FakeHost::new();
        loop {
            match vm.run(&mut host, 1000) {
                Status::Waiting(wait) => {
                    host.wait_for(wait.until_ns);
                    break;
                }
                Status::Yielded => {}
                status => panic!("{status:?}"),
            }
        }
        let exit = Counting::with_limit(8192, || {
            run_to_end(&mut vm, &mut host, 1000, |_, _| panic!("parked"))
        });
        assert!(refused.get(), "{max}: {exit:?}");
    }
}

#[test]
fn hostile_messages_are_refused_before_they_take_memory() {
    // The tags of `host/message.rs`, and 2^64 - 1 as a size.
    let [void, string, bytes, list, map, record, variant, ok]: [u8; 8] = [4, 5, 6, 7, 8, 9, 10, 12];
    const HUGE: [u8; 10] = [255, 255, 255, 255, 255, 255, 255, 255, 255, 1];
    let mut rows = vec![vec![], vec![200], vec![list, 3, void, void]];
    for tag in [string, bytes, list, map, record, variant] {
        rows.push([&[tag][..], &HUGE, &[void; 8]].concat());
        // More than 64 bits, and a size with no end.
        rows.push([&[tag][..], &[255; 9], &[2], &[void; 8]].concat());
        rows.push([&[tag][..], &[255; 40]].concat());
    }
    rows.push([list, 1].repeat(100_000));
    rows.push([ok].repeat(100_000));
    std::thread::Builder::new()
        .stack_size(128 * 1024)
        .spawn(move || {
            for row in &rows {
                let refused =
                    Counting::with_limit(32 << 20, || with_flat(&|flat| flat.clone_from(row)));
                let head = &row[..row.len().min(12)];
                assert_eq!(refused, Err(Code::RuntimeHost), "{head:?}");
            }
            // Deep and well formed, but not what the program declares.
            let deep = [[list, 1].repeat(100_000), vec![list, 0]].concat();
            let _ = with_flat(&|flat| flat.clone_from(&deep));
        })
        .expect("spawn")
        .join()
        .expect("no crash");
}

#[test]
fn a_message_past_the_heap_limit_ends_the_run() {
    let functions = [FakeHost::echo(&[T::Message], T::Message)];
    let execute = |bytes, limit| {
        let registry = HostRegistry::new(&functions);
        let mut vm = Vm::load_with_registry(bytes, registry).expect("load");
        let mut host = FakeHost::new();
        Counting::with_limit(limit, || {
            run_to_end(&mut vm, &mut host, 1000, |_, _| panic!("parked")).expect("run")
        })
    };
    let refused = |exit| matches!(exit, Exit::Failed(d) if d.code == Code::RuntimeHeapLimit);
    assert!(refused(execute(program!("shared"), 1 << 20)));
    let baseline = Counting::live();
    let mut done = 0;
    for limit in (0..64 * 1024).step_by(64) {
        let exit = execute(program!("Message"), limit);
        assert!(exit == Exit::Code(0) || refused(exit), "{limit}: {exit:?}");
        done += usize::from(exit == Exit::Code(0));
    }
    assert!((1..1024).contains(&done), "{done}");
    assert_eq!(Counting::live(), baseline);
}
