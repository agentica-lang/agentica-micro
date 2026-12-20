//! The `NetRandom` host module (`boards/net/random.agc`): entropy from
//! `/dev/urandom`, read exactly. It is the one source the hosted targets
//! share: nothing is seeded from a clock. Where `/dev/urandom` cannot be
//! opened or read in full, the call refuses instead of giving fewer
//! bytes than asked.

use std::fs::File;
use std::io::Read;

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
    if *count > MAX_BYTES {
        return Err(TOO_MANY);
    }
    if *count < 1 {
        return Err(BAD_COUNT);
    }
    let asked = *count as usize;
    let mut got = vec![0_u8; asked];
    let read = File::open("/dev/urandom").and_then(|mut file| file.read_exact(&mut got));
    read.map_err(|_| REFUSED)?;
    Ok(HostCall::Done(HostValue::Bytes(got)))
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

    #[test]
    fn asks_give_exactly_the_count() {
        for count in [1, 4, 16, 64] {
            assert_eq!(size(&ask(count).unwrap()), usize::try_from(count).unwrap());
        }
    }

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
}
