#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
#![allow(clippy::unwrap_used, clippy::panic, clippy::arithmetic_side_effects)]
//! The memory of `List.map` and `List.filter` over 10,000 items: the vector
//! of the results is reserved for the whole list at the start, before the
//! first call, and a heap that cannot hold it is `RUNTIME-HEAP-LIMIT` at the
//! call, not an abort. (At the end the list is built from that vector, so the
//! peak is about twice the result.)

use micro_builtins::{Env, Outcome, Stdin, link};
use micro_ports::{Clock, Console, Memory, StdinRead, WriteError};
use micro_testkit::Counting;
use micro_value::{List, Value};

#[global_allocator]
static COUNTING: Counting = Counting;

struct NoHost;

impl Clock for NoHost {
    fn now_ns(&self) -> u64 {
        0
    }
}

impl Memory for NoHost {
    fn available(&self) -> usize {
        usize::MAX
    }
}

impl Console for NoHost {
    fn write_stdout(&mut self, _: &[u8]) -> Result<(), WriteError> {
        Ok(())
    }

    fn write_stderr(&mut self, _: &[u8]) -> Result<(), WriteError> {
        Ok(())
    }

    fn read_stdin(&mut self, _: &mut [u8]) -> StdinRead {
        StdinRead::Eof
    }
}

const N: usize = 10_000;

fn start(key: &str, args: &[Value]) -> Outcome {
    let mut env = Env {
        program_name: "",
        stdin: &mut Stdin::default(),
        cursor: &mut micro_value::TextCursor::default(),
    };
    link(key, 2).unwrap().call(args, &mut NoHost, &mut env)
}

#[test]
fn the_output_is_reserved_once_and_a_full_heap_is_an_error() {
    let items = List::try_build(N, (0..N as i64).map(Value::int)).unwrap();
    let list = Value::try_list(items).unwrap();
    let function = Value::try_function(0, std::iter::empty()).unwrap();
    let asked = N * std::mem::size_of::<Value>();
    for key in ["List.map", "List.filter"] {
        let (extra, Outcome::Start(machine)) =
            Counting::peak_of(|| start(key, &[list.clone(), function.clone()]))
        else {
            panic!("{key}");
        };
        assert!(
            extra >= asked && extra <= asked + 64,
            "{key}: {extra} of {asked}"
        );
        drop(machine);

        let refused =
            Counting::with_limit(asked / 2, || start(key, &[list.clone(), function.clone()]));
        match refused {
            Outcome::FailAt(code, 0) => assert_eq!(code.as_str(), "RUNTIME-HEAP-LIMIT"),
            other => panic!("{key}: {other:?}"),
        }
    }
}
