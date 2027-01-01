//! The tests of `Store` (`micro_hosted::store`) as the app has it, over the
//! bridge that `Store.java` answers.

mod tests {
    use std::collections::BTreeMap;
    use std::num::NonZeroUsize;
    use std::sync::Mutex;

    use micro_hosted::heap;
    use micro_hosted::store::{
        BAD_KEY, BAD_PATH, Call, MAX_FILE, MAX_NAME, MAX_VALUE, NO_STORE, NOT_THERE, NUL_VALUE, Op,
        Ops, Store, TOO_BIG, without_store,
    };
    use micro_ports::{HostCall, HostNode, HostTree, HostValue};

    use crate::surface::{Surface, Taken};

    type Maps = (BTreeMap<String, Vec<u8>>, BTreeMap<String, Vec<u8>>);

    /// The bridge in memory: one map for keys, one for files, one for
    /// the bundled assets of the fixture.
    struct Fake {
        state: Mutex<Maps>,
    }

    impl Fake {
        fn new() -> Self {
            Self {
                state: Mutex::new((BTreeMap::new(), BTreeMap::new())),
            }
        }
    }

    impl Ops for Fake {
        fn call(&self, op: Op, name: &str, value: &[u8], out: &mut [u8]) -> i32 {
            let (keys, files) = &mut *self.state.lock().unwrap();
            let copy = |from: &[u8], out: &mut [u8]| -> i32 {
                if from.len() > out.len() {
                    return -2;
                }
                out[..from.len()].copy_from_slice(from);
                from.len() as i32
            };
            match op {
                Op::KvGet => match keys.get(name) {
                    Some(found) => copy(found, out),
                    None => -1,
                },
                Op::KvSet => {
                    keys.insert(name.into(), value.to_vec());
                    0
                }
                Op::KvDelete => {
                    keys.remove(name);
                    0
                }
                Op::ReadFile => match files.get(name) {
                    Some(found) => copy(found, out),
                    None => -1,
                },
                Op::WriteFile => {
                    files.insert(name.into(), value.to_vec());
                    0
                }
                Op::ReadAsset => match name {
                    "hello.txt" => copy(b"bundled hello\n", out),
                    _ => -1,
                },
            }
        }
    }

    fn values(args: &[&str]) -> Vec<HostValue> {
        args.iter()
            .map(|arg| HostValue::String((*arg).into()))
            .collect()
    }

    /// Runs `body` with the registry over `fake` and hands it a caller
    /// by key and arguments.
    fn offered(body: impl FnOnce(&dyn Fn(&str, Vec<HostValue>) -> Call)) {
        let fake = Fake::new();
        let store = Store::new(&fake);
        store.with_functions(|registry| {
            let call = |key: &str, args: Vec<HostValue>| {
                let function = registry
                    .functions()
                    .iter()
                    .find(|function| function.key == key)
                    .unwrap();
                (function.call)(args)
            };
            body(&call);
        });
    }

    /// The program goes on after it.
    #[test]
    fn a_read_with_no_room_is_an_error() {
        offered(|call| {
            let written = [
                call("Store.set", values(&["a", "ok"])),
                call("Store.write_text", values(&["a", "ok"])),
            ];
            assert!(written.iter().all(Result::is_ok), "{written:?}");
            let read = || {
                ["Store.get", "Store.read_text", "Store.asset"]
                    .map(|key| call(key, values(&["a"])).err())
            };
            let limit = heap::RunLimit::thread(NonZeroUsize::new(MAX_VALUE / 2));
            let refused = read();
            drop(limit);
            assert_eq!(refused, [Some("no memory for what is kept"); 3]);
            assert_eq!(read(), [None, None, Some(NOT_THERE)]);
        });
    }

    #[test]
    fn round_trips_and_refusals() {
        offered(|call| {
            // Each row: key, arguments, and what the call answers.
            for (what, args, want) in [
                ("Store.get", values(&["name"]), "none"),
                ("Store.set", values(&["name", "Ada"]), "ok"),
                ("Store.get", values(&["name"]), "Ada"),
                ("Store.set", values(&["name", "Grace"]), "ok"),
                ("Store.get", values(&["name"]), "Grace"),
                ("Store.delete", values(&["name"]), "ok"),
                ("Store.get", values(&["name"]), "none"),
                ("Store.delete", values(&["name"]), "ok"),
                ("Store.write_text", values(&["a.txt", "hello"]), "ok"),
                ("Store.read_text", values(&["a.txt"]), "hello"),
                ("Store.read_text", values(&["nope.txt"]), "err"),
                ("Store.asset", values(&["hello.txt"]), "bundled hello"),
                ("Store.asset", values(&["nope.txt"]), "err"),
            ] {
                let answer = call(what, args);
                let seen = match (what, &answer) {
                    ("Store.get", Ok(HostCall::Done(HostValue::Compound(tree)))) => {
                        let nodes = tree.nodes();
                        match nodes {
                            [HostNode::Optional(false)] => "none".to_string(),
                            [
                                HostNode::Optional(true),
                                HostNode::Scalar(HostValue::String(text)),
                            ] => text.clone(),
                            _ => format!("{answer:?}"),
                        }
                    }
                    ("Store.read_text", Ok(HostCall::Done(HostValue::String(text)))) => {
                        text.clone()
                    }
                    ("Store.asset", Ok(HostCall::Done(HostValue::Bytes(bytes)))) => {
                        String::from_utf8(bytes.clone()).unwrap()
                    }
                    (_, Ok(_)) => "ok".to_string(),
                    (_, Err(_)) => "err".to_string(),
                };
                assert_eq!(seen.trim_end(), want, "{what}");
            }
            // Bytes round trip.
            let written = call(
                "Store.write_bytes",
                vec![
                    HostValue::String("d.bin".into()),
                    HostValue::Bytes(vec![0, 1, 255]),
                ],
            );
            assert_eq!(written, Ok(HostCall::Done(HostValue::Void)));
            assert_eq!(
                call("Store.read_bytes", values(&["d.bin"])),
                Ok(HostCall::Done(HostValue::Bytes(vec![0, 1, 255])))
            );
            // Exactly at each cap still round-trips.
            let big = "x".repeat(MAX_VALUE);
            assert_eq!(
                call("Store.set", values(&["big", &big])),
                Ok(HostCall::Done(HostValue::Void))
            );
            match call("Store.get", values(&["big"])) {
                Ok(HostCall::Done(HostValue::Compound(tree))) => {
                    let nodes = tree.into_nodes();
                    assert_eq!(
                        nodes,
                        [
                            HostNode::Optional(true),
                            HostNode::Scalar(HostValue::String(big)),
                        ]
                    );
                }
                other => panic!("get at the cap: {other:?}"),
            }
            let blob = vec![7_u8; MAX_FILE];
            assert_eq!(
                call(
                    "Store.write_bytes",
                    vec![
                        HostValue::String("at-cap.bin".into()),
                        HostValue::Bytes(blob.clone()),
                    ],
                ),
                Ok(HostCall::Done(HostValue::Void))
            );
            assert_eq!(
                call("Store.read_bytes", values(&["at-cap.bin"])),
                Ok(HostCall::Done(HostValue::Bytes(blob)))
            );
        });
    }

    #[test]
    fn past_a_limit_nothing_is_kept() {
        offered(|call| {
            let big_value = "x".repeat(MAX_VALUE + 1);
            assert_eq!(call("Store.set", values(&["k", &big_value])), Err(TOO_BIG));
            let mut absent = HostTree::default();
            absent.try_push(HostNode::Optional(false)).unwrap();
            assert_eq!(
                call("Store.get", values(&["k"])),
                Ok(HostCall::Done(HostValue::Compound(absent)))
            );
            let big_file = vec![7_u8; MAX_FILE + 1];
            assert_eq!(
                call(
                    "Store.write_bytes",
                    vec![
                        HostValue::String("big.bin".into()),
                        HostValue::Bytes(big_file)
                    ],
                ),
                Err(TOO_BIG)
            );
            assert_eq!(
                call("Store.read_bytes", values(&["big.bin"])),
                Err(NOT_THERE)
            );
            for name in [
                ".",
                "./a.txt",
                "a/./b.txt",
                "../up.txt",
                "/rooted.txt",
                "a//b.txt",
                "a\\b.txt",
                "trailing/",
            ] {
                assert_eq!(
                    call("Store.write_text", values(&[name, "x"])),
                    Err(BAD_PATH),
                    "{name:?}"
                );
            }
            assert_eq!(call("Store.write_text", values(&["", "x"])), Err(BAD_KEY));
            // One part of 256 bytes fits the name cap but no filesystem.
            let long_part = "n".repeat(256);
            assert_eq!(
                call("Store.write_text", values(&[&long_part, "x"])),
                Err(BAD_PATH)
            );
            assert_eq!(call("Store.set", values(&["k", "a\0b"])), Err(NUL_VALUE));
            // A ".." or a backslash is a legal key: only paths refuse them.
            assert_eq!(
                call("Store.set", values(&["..\\key", "v"])),
                Ok(HostCall::Done(HostValue::Void))
            );
            let long = "n".repeat(MAX_NAME + 1);
            assert_eq!(call("Store.get", values(&[&long])), Err(BAD_KEY));
        });
    }

    #[test]
    fn child_vms_have_no_store() {
        without_store(|registry| {
            for function in registry.functions() {
                let args: Vec<HostValue> = function
                    .params
                    .iter()
                    .map(|_| HostValue::String(String::new()))
                    .collect();
                assert_eq!((function.call)(args), Err(NO_STORE), "{}", function.key);
            }
        });
    }

    const PROGRAM: &[u8] = include_bytes!("../../../../fixtures/android/store.agcb");

    #[test]
    fn the_fixture_program_runs_over_the_bridge() {
        let fake = Fake::new();
        let surface = std::sync::Arc::new(Surface::new());
        assert!(surface.begin(0));
        surface.resize(400.0, 800.0, 800.0);
        let log = std::sync::Arc::new(Mutex::new(Vec::new()));
        let (result, _lines) = std::thread::scope(|scope| {
            let ui_surface = std::sync::Arc::clone(&surface);
            let ui = scope.spawn(move || {
                while !matches!(ui_surface.take(), Taken::Ended) {
                    std::thread::yield_now();
                }
            });
            let out = std::sync::Arc::clone(&log);
            let result = crate::run::run(
                PROGRAM,
                surface.clone(),
                None,
                Some(&fake),
                None,
                None,
                None,
                std::sync::Arc::new(move |line| out.lock().unwrap().push(line.to_string())),
            );
            surface.end();
            (result, ui.join().unwrap())
        });
        assert_eq!(result, Ok(()));
        let lines = log.lock().unwrap();
        assert_eq!(
            lines.iter().map(String::as_str).collect::<Vec<_>>(),
            [
                "none",
                "some Ada",
                "some Grace",
                "none",
                "first line",
                "second line",
                "[0, 1, 2, 255]",
                "bundled hello",
                "",
                "error there is nothing under that name",
            ]
        );
    }
}
