//! The `Store` host module (`boards/android/store.agc`): key-value
//! pairs, private files and bundled assets, through the `Ops` bridge
//! that `Store.java` answers. Every call is charged to the limits of
//! `boards/android/store.agc` before the bridge is touched, so past a
//! limit nothing is written and no partial file is left behind.

use micro_hosted::heap;
use micro_ports::{
    HostCall, HostFunction, HostNode, HostRegistry, HostReturn, HostTree, HostType, HostValue,
};

/// The longest key or name, in UTF-8 bytes.
pub const MAX_NAME: usize = 256;
/// The longest value of a key, in UTF-8 bytes.
pub const MAX_VALUE: usize = 64 * 1024;
/// The longest private file or bundled asset, in bytes.
pub const MAX_FILE: usize = 1024 * 1024;

/// Operation numbers are shared with `Store.java`.
#[repr(i32)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Op {
    KvGet,
    KvSet,
    KvDelete,
    ReadFile,
    WriteFile,
    ReadAsset,
}

/// The bridge to Java. The answer is how many bytes `out` took, -1
/// when there is nothing under `name`, -2 when it is past the limit
/// and -3 for any other failure.
pub trait Ops {
    fn call(&self, op: Op, name: &str, value: &[u8], out: &mut [u8]) -> i32;
}

const ARGUMENTS: &str = "unexpected arguments";
const BAD_KEY: &str = "a key or name is 1 to 256 bytes";
const NUL_VALUE: &str = "a value cannot contain NUL";
const BAD_PATH: &str = "a name is a relative path: no empty, \".\" or \"..\" part and no backslash";
const TOO_BIG: &str = "past the store limit";
const NOT_THERE: &str = "there is nothing under that name";
const FAILED: &str = "the store could not do that";
const NO_STORE: &str = "only the first VM has the store";
const NOT_TEXT: &str = "what is kept is not text";

type Call = Result<HostCall, &'static str>;

pub struct Store<'a> {
    ops: &'a dyn Ops,
}

/// A key: bounded, but otherwise any text (a ".." or a backslash is a
/// legal key, only the size is not).
fn key(name: &str) -> Result<(), &'static str> {
    if name.is_empty() || name.len() > MAX_NAME || name.contains('\0') {
        return Err(BAD_KEY);
    }
    Ok(())
}

/// A private file or asset path: relative, and inside its space. A
/// part is at most 255 bytes, the most a filesystem name can hold.
fn path(name: &str) -> Result<(), &'static str> {
    key(name)?;
    if name.starts_with('/')
        || name.contains('\\')
        || name
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == ".." || part.len() > 255)
    {
        return Err(BAD_PATH);
    }
    Ok(())
}

fn text(arg: &HostValue) -> Result<&str, &'static str> {
    match arg {
        HostValue::String(text) => Ok(text),
        _ => Err(ARGUMENTS),
    }
}

fn done(value: HostValue) -> Call {
    Ok(HostCall::Done(value))
}

impl<'a> Store<'a> {
    pub fn new(ops: &'a dyn Ops) -> Self {
        Self { ops }
    }

    fn call(&self, op: Op, name: &str, value: &[u8], out: &mut [u8]) -> Result<i32, &'static str> {
        match heap::host_io(|| self.ops.call(op, name, value, out)) {
            -1 => Err(NOT_THERE),
            -2 => Err(TOO_BIG),
            found if found >= 0 && (found as usize) <= out.len() => Ok(found),
            _ => Err(FAILED),
        }
    }

    fn get(&self, args: &[HostValue]) -> Call {
        let [arg] = args else {
            return Err(ARGUMENTS);
        };
        let name = text(arg)?;
        key(name)?;
        let mut out = vec![0; MAX_VALUE];
        let found = match self.call(Op::KvGet, name, &[], &mut out) {
            Ok(found) => found as usize,
            Err(NOT_THERE) => {
                let mut tree = HostTree::default();
                tree.try_push(HostNode::Optional(false))
                    .map_err(|_| FAILED)?;
                return done(HostValue::Compound(tree));
            }
            Err(message) => return Err(message),
        };
        out.truncate(found);
        let value = String::from_utf8(out).map_err(|_| NOT_TEXT)?;
        let mut tree = HostTree::default();
        tree.try_push(HostNode::Optional(true))
            .map_err(|_| FAILED)?;
        tree.try_push(HostNode::Scalar(HostValue::String(value)))
            .map_err(|_| FAILED)?;
        done(HostValue::Compound(tree))
    }

    fn set(&self, args: &[HostValue]) -> Call {
        let [name, value] = args else {
            return Err(ARGUMENTS);
        };
        let (name, value) = (text(name)?, text(value)?);
        key(name)?;
        if value.len() > MAX_VALUE {
            return Err(TOO_BIG);
        }
        if value.contains('\0') {
            return Err(NUL_VALUE);
        }
        self.call(Op::KvSet, name, value.as_bytes(), &mut [])?;
        done(HostValue::Void)
    }

    fn delete(&self, args: &[HostValue]) -> Call {
        let [arg] = args else {
            return Err(ARGUMENTS);
        };
        let name = text(arg)?;
        key(name)?;
        match self.call(Op::KvDelete, name, &[], &mut []) {
            Ok(_) | Err(NOT_THERE) => done(HostValue::Void),
            Err(message) => Err(message),
        }
    }

    fn read(&self, op: Op, args: &[HostValue]) -> Result<Vec<u8>, &'static str> {
        let [arg] = args else {
            return Err(ARGUMENTS);
        };
        let name = text(arg)?;
        path(name)?;
        let mut out = vec![0; MAX_FILE];
        let found = self.call(op, name, &[], &mut out)? as usize;
        out.truncate(found);
        Ok(out)
    }

    fn read_text(&self, args: &[HostValue]) -> Call {
        let bytes = self.read(Op::ReadFile, args)?;
        let text = String::from_utf8(bytes).map_err(|_| NOT_TEXT)?;
        done(HostValue::String(text))
    }

    fn read_bytes(&self, args: &[HostValue]) -> Call {
        Ok(HostCall::Done(HostValue::Bytes(
            self.read(Op::ReadFile, args)?,
        )))
    }

    fn asset(&self, args: &[HostValue]) -> Call {
        Ok(HostCall::Done(HostValue::Bytes(
            self.read(Op::ReadAsset, args)?,
        )))
    }

    fn write(&self, args: &[HostValue], as_text: bool) -> Call {
        let [name, value] = args else {
            return Err(ARGUMENTS);
        };
        let name = text(name)?;
        path(name)?;
        let bytes: &[u8] = match value {
            HostValue::String(value) if as_text => value.as_bytes(),
            HostValue::Bytes(bytes) if !as_text => bytes,
            _ => return Err(ARGUMENTS),
        };
        if bytes.len() > MAX_FILE {
            return Err(TOO_BIG);
        }
        self.call(Op::WriteFile, name, bytes, &mut [])?;
        done(HostValue::Void)
    }

    /// Runs `body` with the registry of the module; the VM that uses it
    /// lives inside `body`.
    pub fn with_functions<R>(&self, body: impl FnOnce(HostRegistry<'_>) -> R) -> R {
        with_registry(self, body)
    }
}

fn with_registry<R>(store: &Store<'_>, body: impl FnOnce(HostRegistry<'_>) -> R) -> R {
    use HostType::{Bytes, String, Void};
    let result = HostReturn::Result;
    let get = |args: Vec<HostValue>| store.get(&args);
    let set = |args: Vec<HostValue>| store.set(&args);
    let delete = |args: Vec<HostValue>| store.delete(&args);
    let read_text = |args: Vec<HostValue>| store.read_text(&args);
    let read_bytes = |args: Vec<HostValue>| store.read_bytes(&args);
    let write_text = |args: Vec<HostValue>| store.write(&args, true);
    let write_bytes = |args: Vec<HostValue>| store.write(&args, false);
    let asset = |args: Vec<HostValue>| store.asset(&args);
    let calls: [&dyn Fn(Vec<HostValue>) -> Call; 8] = [
        &get,
        &set,
        &delete,
        &read_text,
        &write_text,
        &read_bytes,
        &write_bytes,
        &asset,
    ];
    let function = |key, params, returns, call| HostFunction {
        key,
        params,
        returns,
        call,
    };
    let functions = [
        function(
            "Store.get",
            &[String],
            HostReturn::Value(HostType::Optional(&String)),
            calls[0],
        ),
        function("Store.set", &[String, String], result(Void), calls[1]),
        function("Store.delete", &[String], result(Void), calls[2]),
        function("Store.read_text", &[String], result(String), calls[3]),
        function(
            "Store.write_text",
            &[String, String],
            result(Void),
            calls[4],
        ),
        function("Store.read_bytes", &[String], result(Bytes), calls[5]),
        function(
            "Store.write_bytes",
            &[String, Bytes],
            result(Void),
            calls[6],
        ),
        function("Store.asset", &[String], result(Bytes), calls[7]),
    ];
    body(HostRegistry::new(&functions))
}

/// Runs `body` with a `Store` registry whose calls all fail, for child VMs.
pub fn without_store<R>(body: impl FnOnce(HostRegistry<'_>) -> R) -> R {
    use HostType::{Bytes, String, Void};
    let result = HostReturn::Result;
    let fail = |_: Vec<HostValue>| Err(NO_STORE);
    let handler: &dyn Fn(Vec<HostValue>) -> Call = &fail;
    let function = |key, params, returns| HostFunction {
        key,
        params,
        returns,
        call: handler,
    };
    let functions = [
        function(
            "Store.get",
            &[String],
            HostReturn::Value(HostType::Optional(&String)),
        ),
        function("Store.set", &[String, String], result(Void)),
        function("Store.delete", &[String], result(Void)),
        function("Store.read_text", &[String], result(String)),
        function("Store.write_text", &[String, String], result(Void)),
        function("Store.read_bytes", &[String], result(Bytes)),
        function("Store.write_bytes", &[String, Bytes], result(Void)),
        function("Store.asset", &[String], result(Bytes)),
    ];
    body(HostRegistry::new(&functions))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Mutex;

    use super::*;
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
