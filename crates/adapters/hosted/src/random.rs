//! The `NetRandom` host module (`boards/net/random.agc`): entropy from
//! `/dev/urandom`, read exactly. It is the one source the hosted targets
//! share: nothing is seeded from a clock. Where `/dev/urandom` cannot be
//! opened or read in full, the call refuses instead of giving fewer
//! bytes than asked.

use std::fs::File;
use std::io::{self, Read};

use micro_ports::{HostCall, HostFunction, HostReturn, HostType, HostValue};

/// The most bytes one call may ask of the host, as the declaration says.
pub const MAX_BYTES: i64 = 64;
const REFUSED: &str = "no entropy source available";
const TOO_MANY: &str = "at most 64 bytes of entropy may be asked";
const BAD_COUNT: &str = "the entropy count must be positive";
const ARGUMENTS: &str = "unexpected arguments";

fn bytes(args: Vec<HostValue>) -> Result<HostCall, &'static str> {
    let [HostValue::Int(count)] = args.as_slice() else {
        return Err(ARGUMENTS);
    };
    entropy(*count, &urandom)
}

/// The entropy of `count` bytes from whatever `open` opens, read in full:
/// the seam the tests inject a failing opener and a short reader through.
/// A count past the cap (or no count at all) is refused before anything is
/// opened, and a source that ends early gives no partial result.
fn entropy(
    count: i64,
    open: &dyn Fn() -> io::Result<Box<dyn Read + Send>>,
) -> Result<HostCall, &'static str> {
    if count > MAX_BYTES {
        return Err(TOO_MANY);
    }
    if count < 1 {
        return Err(BAD_COUNT);
    }
    let asked = usize::try_from(count).map_err(|_| BAD_COUNT)?;
    let mut got = vec![0_u8; asked];
    let read = open().and_then(|mut source| source.read_exact(&mut got));
    read.map_err(|_| REFUSED)?;
    Ok(HostCall::Done(HostValue::Bytes(got)))
}

/// The production opener: `/dev/urandom` of the serving process — a POSIX source, so a host without it
/// refuses the call (fail-closed) instead of falling back to anything weaker.
fn urandom() -> io::Result<Box<dyn Read + Send>> {
    Ok(Box::new(File::open("/dev/urandom")?))
}

/// The function table of the module: one entry, `NetRandom.bytes`.
/// The entry lives for the life of the VM that `body` runs.
pub fn with_functions<R>(body: impl FnOnce(&[HostFunction<'_>]) -> R) -> R {
    let call: &dyn Fn(Vec<HostValue>) -> Result<HostCall, &'static str> = &bytes;
    let functions = [HostFunction {
        key: "NetRandom.bytes",
        params: &[HostType::Int],
        returns: HostReturn::Value(HostType::Bytes),
        call,
    }];
    body(&functions)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(count: i64) -> Result<HostCall, &'static str> {
        bytes(vec![HostValue::Int(count)])
    }

    fn size(call: &HostCall) -> usize {
        match call {
            HostCall::Done(HostValue::Bytes(data)) => data.len(),
            other => panic!("unexpected host call outcome: {other:?}"),
        }
    }

    // The happy asks read the real source, so they stand only where it exists.
    #[cfg(unix)]
    #[test]
    fn asks_give_exactly_the_count() {
        for count in [1, 4, 16, 64] {
            assert_eq!(size(&ask(count).unwrap()), usize::try_from(count).unwrap());
        }
    }

    #[cfg(unix)]
    #[test]
    fn two_asks_differ() {
        let first = ask(16).unwrap();
        let second = ask(16).unwrap();
        assert_ne!(first, second);
    }

    #[test]
    fn past_the_cap_is_refused() {
        assert_eq!(ask(65), Err(TOO_MANY));
        assert_eq!(ask(i64::MAX), Err(TOO_MANY));
    }

    #[test]
    fn a_non_positive_count_is_refused() {
        assert_eq!(ask(0), Err(BAD_COUNT));
        assert_eq!(ask(-1), Err(BAD_COUNT));
    }

    fn failing() -> io::Result<Box<dyn Read + Send>> {
        Err(io::Error::new(io::ErrorKind::NotFound, "no source"))
    }

    /// A reader that gives two bytes and then ends, however much is asked.
    struct ShortReader {
        left: usize,
    }

    impl Read for ShortReader {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let n = self.left.min(buf.len());
            self.left -= n;
            buf[..n].fill(7);
            Ok(n)
        }
    }

    #[test]
    fn a_source_that_cannot_open_is_refused() {
        assert_eq!(entropy(16, &failing), Err(REFUSED));
    }

    #[test]
    fn a_short_source_is_refused_with_nothing_partial() {
        let short =
            || -> io::Result<Box<dyn Read + Send>> { Ok(Box::new(ShortReader { left: 2 })) };
        assert_eq!(entropy(16, &short), Err(REFUSED));
    }

    #[test]
    fn an_injected_source_gives_exactly_the_count() {
        let short =
            || -> io::Result<Box<dyn Read + Send>> { Ok(Box::new(ShortReader { left: 4 })) };
        assert_eq!(size(&entropy(4, &short).unwrap()), 4);
    }

    #[test]
    fn the_cap_is_checked_before_any_source_opens() {
        // The failing opener is never reached past the cap.
        assert_eq!(entropy(65, &failing), Err(TOO_MANY));
    }
}
