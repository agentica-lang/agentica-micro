//! The `Store` host module (`boards/android/store.agc`) on any target: key-value
//! pairs, private files and bundled assets. `Calls` charges every call to the
//! limits of `boards/android/store.agc` before the storage is asked, so past a
//! limit nothing is written and no partial file is left behind. An adapter
//! whose storage answers at once gives `Store` its `Ops`; one that has to wait
//! parks the call and uses `Want::answer` later.

use micro_ports::{
    HostCall, HostFunction, HostNode, HostRegistry, HostReturn, HostTree, HostType, HostValue,
};

use crate::heap;

/// The longest key or name, in UTF-8 bytes.
pub const MAX_NAME: usize = 256;
/// The longest value of a key, in UTF-8 bytes.
pub const MAX_VALUE: usize = 64 * 1024;
/// The longest private file or bundled asset, in bytes.
pub const MAX_FILE: usize = 1024 * 1024;

/// Operation numbers are shared with `Store.java` and `page/store.js`.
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

/// The bridge to the storage. The answer is how many bytes `out` took, -1
/// when there is nothing under `name`, -2 when it is past the limit
/// and -3 for any other failure.
pub trait Ops {
    fn call(&self, op: Op, name: &str, value: &[u8], out: &mut [u8]) -> i32;
}

const ARGUMENTS: &str = "unexpected arguments";
pub const BAD_KEY: &str = "a key or name is 1 to 256 bytes";
pub const NUL_VALUE: &str = "a value cannot contain NUL";
pub const BAD_PATH: &str =
    "a name is a relative path: no empty, \".\" or \"..\" part and no backslash";
pub const TOO_BIG: &str = "past the store limit";
pub const NOT_THERE: &str = "there is nothing under that name";
const FAILED: &str = "the store could not do that";
pub const NO_STORE: &str = "only the first VM has the store";
const NO_MEMORY: &str = "no memory for what is kept";
const NOT_TEXT: &str = "what is kept is not text";

pub type Call = Result<HostCall, &'static str>;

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

/// What a call wants of the storage.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Want {
    pub op: Op,
    /// Text goes in or comes out, and not bytes.
    text: bool,
}

impl Want {
    /// The most bytes that the storage may find.
    pub fn most(self) -> usize {
        match self.op {
            Op::KvGet => MAX_VALUE,
            Op::ReadFile | Op::ReadAsset => MAX_FILE,
            Op::KvSet | Op::KvDelete | Op::WriteFile => 0,
        }
    }

    /// What the call returns, for an answer as that of `Ops::call`.
    pub fn answer(self, found: i32, mut out: Vec<u8>) -> Result<HostValue, &'static str> {
        let found = match found {
            -1 => Err(NOT_THERE),
            -2 => Err(TOO_BIG),
            found if found >= 0 && (found as usize) <= out.len() => Ok(found as usize),
            _ => Err(FAILED),
        };
        match (self.op, found) {
            (Op::KvGet, Err(NOT_THERE)) => return optional(None),
            (Op::KvDelete, Err(NOT_THERE)) => return Ok(HostValue::Void),
            (_, found) => out.truncate(found?),
        }
        let text = |out| String::from_utf8(out).map_err(|_| NOT_TEXT);
        match self.op {
            Op::KvGet => optional(Some(text(out)?)),
            Op::KvSet | Op::KvDelete | Op::WriteFile => Ok(HostValue::Void),
            Op::ReadFile if self.text => Ok(HostValue::String(text(out)?)),
            Op::ReadFile | Op::ReadAsset => Ok(HostValue::Bytes(out)),
        }
    }
}

fn optional(text: Option<String>) -> Result<HostValue, &'static str> {
    let mut tree = HostTree::default();
    let some = HostNode::Optional(text.is_some());
    let text = text.map(|text| HostNode::Scalar(HostValue::String(text)));
    for node in [some].into_iter().chain(text) {
        tree.try_push(node).map_err(|_| FAILED)?;
    }
    Ok(HostValue::Compound(tree))
}

fn ask(want: Want, args: &[HostValue], keep: impl Fn(Want, &str, &[u8]) -> Call) -> Call {
    let (name, value): (_, &[u8]) = match args {
        [HostValue::String(name)] => (name, &[]),
        [HostValue::String(name), HostValue::String(value)] if want.text => {
            (name, value.as_bytes())
        }
        [HostValue::String(name), HostValue::Bytes(value)] if !want.text => (name, value),
        _ => return Err(ARGUMENTS),
    };
    let most = match want.op {
        Op::KvGet | Op::KvSet | Op::KvDelete => key(name).map(|()| MAX_VALUE),
        Op::ReadFile | Op::WriteFile | Op::ReadAsset => path(name).map(|()| MAX_FILE),
    };
    if value.len() > most? {
        return Err(TOO_BIG);
    }
    if want.op == Op::KvSet && value.contains(&0) {
        return Err(NUL_VALUE);
    }
    keep(want, name, value)
}

type Handler<'a> = dyn Fn(Vec<HostValue>) -> Call + 'a;

/// What the functions of a `Store` do.
pub struct Calls<'a>([Box<Handler<'a>>; 8]);

impl<'a> Calls<'a> {
    /// `keep` gets each call that is within the limits, with the name and the
    /// bytes to write.
    pub fn new(keep: impl Fn(Want, &str, &[u8]) -> Call + Copy + 'a) -> Self {
        let wants = [
            (Op::KvGet, true),
            (Op::KvSet, true),
            (Op::KvDelete, true),
            (Op::ReadFile, true),
            (Op::WriteFile, true),
            (Op::ReadFile, false),
            (Op::WriteFile, false),
            (Op::ReadAsset, false),
        ];
        Self(wants.map(|(op, text)| {
            Box::new(move |args: Vec<HostValue>| ask(Want { op, text }, &args, keep)) as _
        }))
    }

    /// They all fail, for child VMs.
    pub fn without_store() -> Self {
        Self(std::array::from_fn(|_| {
            Box::new(|_: Vec<HostValue>| Err(NO_STORE)) as _
        }))
    }

    pub fn functions(&self) -> [HostFunction<'_>; 8] {
        use HostType::{Bytes, String, Void};
        const TEXT: HostReturn = HostReturn::Value(HostType::Optional(&String));
        let result = HostReturn::Result;
        let [
            get,
            set,
            delete,
            read_text,
            write_text,
            read_bytes,
            write_bytes,
            asset,
        ] = self.0.each_ref().map(|call| &**call);
        let function = |key, params, returns, call| HostFunction {
            key,
            params,
            returns,
            call,
        };
        [
            function("Store.get", &[String], TEXT, get),
            function("Store.set", &[String, String], result(Void), set),
            function("Store.delete", &[String], result(Void), delete),
            function("Store.read_text", &[String], result(String), read_text),
            function(
                "Store.write_text",
                &[String, String],
                result(Void),
                write_text,
            ),
            function("Store.read_bytes", &[String], result(Bytes), read_bytes),
            function(
                "Store.write_bytes",
                &[String, Bytes],
                result(Void),
                write_bytes,
            ),
            function("Store.asset", &[String], result(Bytes), asset),
        ]
    }
}

/// A `Store` whose storage answers at once.
pub struct Store<'a> {
    ops: &'a dyn Ops,
}

impl<'a> Store<'a> {
    pub fn new(ops: &'a dyn Ops) -> Self {
        Self { ops }
    }

    /// Runs `body` with the registry of the module; the VM that uses it
    /// lives inside `body`.
    pub fn with_functions<R>(&self, body: impl FnOnce(HostRegistry<'_>) -> R) -> R {
        let calls = Calls::new(|want, name, value| {
            let mut out = Vec::new();
            out.try_reserve_exact(want.most()).map_err(|_| NO_MEMORY)?;
            out.resize(want.most(), 0);
            let found = heap::host_io(|| self.ops.call(want.op, name, value, &mut out));
            want.answer(found, out).map(HostCall::Done)
        });
        body(HostRegistry::new(&calls.functions()))
    }
}

/// Runs `body` with a `Store` registry whose calls all fail, for child VMs.
pub fn without_store<R>(body: impl FnOnce(HostRegistry<'_>) -> R) -> R {
    body(HostRegistry::new(&Calls::without_store().functions()))
}
