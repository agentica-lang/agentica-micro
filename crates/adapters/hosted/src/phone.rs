//! The `Phone` host module (`boards/android/phone.agc`): opening a url,
//! sharing text, the clipboard, the language, a vibration and the motion
//! sensors, through the `Ops` bridge that an adapter answers, as `Extras.java` or
//! `page/phone.js`. Every call is charged to the limits of `phone.agc` before the
//! bridge is touched.
//! The sensors themselves come back as `Event.Sensor` (see `event.rs` of
//! `micro-canvas`); this module only turns them on and off.

use micro_ports::{
    HostCall, HostFunction, HostNode, HostRegistry, HostReturn, HostTree, HostType, HostValue,
};

use crate::heap;

/// The longest text of `open_url`, `share_text`, `clipboard_set` and
/// `clipboard_get`, in UTF-8 bytes.
pub const MAX_TEXT: usize = 64 * 1024;
/// The longest tag of `language`, in bytes; a longer one reads as "und".
pub const MAX_TAG: usize = 256;
/// The longest vibration, in milliseconds.
pub const MAX_MS: i64 = 10_000;

/// The bridge to the phone. `clipboard_get` writes what is on the clipboard
/// into `out` (cut at its length) and gives how many bytes it wrote, or
/// -1 when the phone gives nothing. `language` writes the tag, "und" for
/// no language, and gives its length, or -1 when it does not fit or cannot
/// be read.
pub trait Ops {
    fn open_url(&self, url: &str);
    fn share_text(&self, text: &str);
    fn clipboard_set(&self, text: &str);
    fn clipboard_get(&self, out: &mut [u8]) -> i32;
    fn language(&self, out: &mut [u8]) -> i32;
    fn vibrate(&self, ms: i64);
    fn sensors(&self, on: bool);
    /// Stops the sensors, once the program is over.
    fn release(&self);
}

pub const ARGUMENTS: &str = "unexpected arguments";
const BAD_TEXT: &str = "a text is 1 to 65536 bytes, without NUL";
const BAD_MS: &str = "a vibration is 0 to 10000 ms";
const FAILED: &str = "the phone could not do that";
pub const NO_PHONE: &str = "only the first VM has Phone";

pub type Call = Result<HostCall, &'static str>;
type Handler<'a> = dyn Fn(Vec<HostValue>) -> Call + 'a;

pub struct Phone<'a> {
    ops: &'a dyn Ops,
    released: std::cell::Cell<bool>,
}

/// Dropping the phone stops the sensors too, so a VM panic unwinding
/// through the run unregisters them as a finished program does;
/// `release` itself stops them only once, however it is reached.
impl Drop for Phone<'_> {
    fn drop(&mut self) {
        self.release();
    }
}

/// A text within the limits of `phone.agc`.
fn text(arg: &HostValue) -> Result<&str, &'static str> {
    let HostValue::String(text) = arg else {
        return Err(ARGUMENTS);
    };
    if text.is_empty() || text.len() > MAX_TEXT || text.contains('\0') {
        return Err(BAD_TEXT);
    }
    Ok(text)
}

fn done(value: HostValue) -> Call {
    Ok(HostCall::Done(value))
}

impl<'a> Phone<'a> {
    pub fn new(ops: &'a dyn Ops) -> Self {
        Self {
            ops,
            released: std::cell::Cell::new(false),
        }
    }

    /// Stops the sensors, as `Sound` releases its pool. Only the first
    /// call (or the drop, on a panic) reaches the bridge.
    pub fn release(&self) {
        if !self.released.replace(true) {
            heap::host_io(|| self.ops.release());
        }
    }

    fn send(&self, args: &[HostValue], what: impl Fn(&dyn Ops, &str)) -> Call {
        let [arg] = args else {
            return Err(ARGUMENTS);
        };
        let text = text(arg)?;
        heap::host_io(|| what(self.ops, text));
        done(HostValue::Void)
    }

    fn clipboard_get(&self, args: &[HostValue]) -> Call {
        if !args.is_empty() {
            return Err(ARGUMENTS);
        }
        let mut out = vec![0; MAX_TEXT];
        let written = heap::host_io(|| self.ops.clipboard_get(&mut out));
        let mut tree = HostTree::default();
        let mut push = |node| tree.try_push(node).map_err(|_| FAILED);
        match written {
            -1 => push(HostNode::Optional(false))?,
            found if found >= 0 && (found as usize) <= out.len() => {
                let mut bytes = &out[..found as usize];
                while std::str::from_utf8(bytes).is_err() && !bytes.is_empty() {
                    bytes = &bytes[..bytes.len() - 1];
                }
                let text = String::from_utf8(bytes.to_vec()).map_err(|_| FAILED)?;
                push(HostNode::Optional(true))?;
                push(HostNode::Scalar(HostValue::String(text)))?;
            }
            _ => return Err(FAILED),
        }
        done(HostValue::Compound(tree))
    }

    fn language(&self, args: &[HostValue]) -> Call {
        if !args.is_empty() {
            return Err(ARGUMENTS);
        }
        let mut out = [0; MAX_TAG];
        let written = heap::host_io(|| self.ops.language(&mut out));
        let tag = usize::try_from(written)
            .ok()
            .and_then(|length| std::str::from_utf8(out.get(..length)?).ok())
            .filter(|tag| !tag.is_empty())
            .unwrap_or("und");
        done(HostValue::String(tag.to_owned()))
    }

    fn vibrate(&self, args: &[HostValue]) -> Call {
        let [HostValue::Int(ms)] = args else {
            return Err(ARGUMENTS);
        };
        if !(0..=MAX_MS).contains(ms) {
            return Err(BAD_MS);
        }
        heap::host_io(|| self.ops.vibrate(*ms));
        done(HostValue::Void)
    }

    fn sensors(&self, args: &[HostValue]) -> Call {
        let [HostValue::Bool(on)] = args else {
            return Err(ARGUMENTS);
        };
        heap::host_io(|| self.ops.sensors(*on));
        done(HostValue::Void)
    }

    pub fn calls(&self) -> Calls<'_> {
        Calls([
            Box::new(|args| self.send(&args, |ops, text| ops.open_url(text))),
            Box::new(|args| self.send(&args, |ops, text| ops.share_text(text))),
            Box::new(|args| self.send(&args, |ops, text| ops.clipboard_set(text))),
            Box::new(|args| self.clipboard_get(&args)),
            Box::new(|args| self.language(&args)),
            Box::new(|args| self.vibrate(&args)),
            Box::new(|args| self.sensors(&args)),
        ])
    }

    /// Runs `body` with the registry of the module; the VM that uses
    /// it lives inside `body`.
    pub fn with_functions<R>(&self, body: impl FnOnce(HostRegistry<'_>) -> R) -> R {
        body(HostRegistry::new(&self.calls().functions()))
    }
}

/// What the functions of a `Phone` do.
pub struct Calls<'a>([Box<Handler<'a>>; 7]);

impl Calls<'_> {
    /// They all fail, for child VMs.
    pub fn without_phone() -> Self {
        Self(std::array::from_fn(|_| {
            Box::new(|_: Vec<HostValue>| Err(NO_PHONE)) as _
        }))
    }

    pub fn functions(&self) -> [HostFunction<'_>; 7] {
        use HostType::{Bool, Int, String, Void};
        const TEXT: HostType = HostType::Optional(&String);
        let [
            open_url,
            share_text,
            clipboard_set,
            clipboard_get,
            language,
            vibrate,
            sensors,
        ] = self.0.each_ref().map(|call| &**call);
        let function = |key, params, returns, call| HostFunction {
            key,
            params,
            returns: HostReturn::Value(returns),
            call,
        };
        [
            function("Phone.open_url", &[String], Void, open_url),
            function("Phone.share_text", &[String], Void, share_text),
            function("Phone.clipboard_set", &[String], Void, clipboard_set),
            function("Phone.clipboard_get", &[], TEXT, clipboard_get),
            function("Phone.language", &[], String, language),
            function("Phone.vibrate", &[Int], Void, vibrate),
            function("Phone.sensors", &[Bool], Void, sensors),
        ]
    }
}

/// Runs `body` with a `Phone` registry whose calls all fail, for
/// child VMs.
pub fn without_phone<R>(body: impl FnOnce(HostRegistry<'_>) -> R) -> R {
    body(HostRegistry::new(&Calls::without_phone().functions()))
}
