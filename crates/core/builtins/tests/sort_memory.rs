#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
#![allow(clippy::unwrap_used, clippy::panic, clippy::arithmetic_side_effects)]
//! The memory of `List.sort_by` over 10,000 items: the keys are reserved at
//! the start, the sort asks for its vectors (the order, its copy, the words of
//! the keys) all at once at the end, and a heap that cannot hold them is
//! `RUNTIME-HEAP-LIMIT`, not an abort.

use micro_builtins::{Env, Next, Outcome, Stdin, link};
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

fn scramble(i: i64) -> i64 {
    i * 7919 % 10_007
}

fn start(limit: Option<usize>) -> Outcome {
    let items = List::try_build(N, (0..N as i64).map(Value::int)).unwrap();
    let function = Value::try_function(0, std::iter::empty()).unwrap();
    let mut env = Env {
        program_name: "",
        stdin: &mut Stdin::default(),
        cursor: &mut micro_value::TextCursor::default(),
    };
    let call = || {
        link("List.sort_by", 2).unwrap().call(
            &[Value::try_list(items).unwrap(), function],
            &mut NoHost,
            &mut env,
        )
    };
    match limit {
        Some(room) => Counting::with_limit(room, call),
        None => call(),
    }
}

/// Answers every key but the last, then asks for the end of the run with
/// `room` bytes of heap more than there is, and says what it took.
fn run(room: usize, key: impl Fn(i64) -> i64) -> (Result<Next, Outcome>, usize) {
    let Outcome::Start(mut machine) = start(None) else {
        panic!("no machine");
    };
    let mut last = None;
    for i in 0..N as i64 {
        assert!(matches!(machine.resume(last.take()), Ok(Next::Call { .. })));
        last = Some(Value::int(key(i)));
    }
    let (extra, end) =
        Counting::peak_of(|| Counting::with_limit(room, || machine.resume(last.take())));
    (end, extra)
}

#[test]
fn the_sort_reserves_its_vectors_and_a_full_heap_is_an_error() {
    let keys = N * std::mem::size_of::<Value>();
    let (extra, Outcome::Start(machine)) = Counting::peak_of(|| start(None)) else {
        panic!("no machine");
    };
    assert!(
        extra >= keys + keys / 2,
        "the keys are reserved at the start: {extra}"
    );
    drop(machine);
    assert!(
        matches!(start(Some(keys / 2)), Outcome::FailAt(code, 0) if code.as_str() == "RUNTIME-HEAP-LIMIT")
    );

    let (end, took) = run(usize::MAX / 2, scramble);
    let Ok(Next::Done(sorted)) = end else {
        panic!("not done");
    };
    let sorted = sorted.as_list().unwrap();
    let first: Vec<i64> = (0..4)
        .map(|i| sorted.get(i).unwrap().as_int().unwrap())
        .collect();
    assert_eq!(first, [0, 8967, 7927, 6887]);
    // the order, its copy and the words of the keys (8 bytes each) first, then the order and the list built
    assert!(took <= N * 40, "{took} bytes");

    for room in [0, took / 8, took / 4, took / 2] {
        match run(room, scramble).0 {
            Err(Outcome::FailAt(code, 0)) => assert_eq!(code.as_str(), "RUNTIME-HEAP-LIMIT"),
            other => panic!("{room}: {other:?}"),
        }
    }

    // a list in order is not sorted: it takes the words of the keys only
    let (end, took) = run(usize::MAX / 2, |i| i);
    assert!(matches!(end, Ok(Next::Done(_))));
    assert!(took <= N * 8 + 64, "{took} bytes");
}

#[test]
fn list_sort_reserves_its_vectors_and_a_full_heap_is_an_error() {
    let scrambled = List::try_build(N, (0..N as i64).map(|i| Value::int(scramble(i)))).unwrap();
    let scrambled_arg = [Value::try_list(scrambled).unwrap()];
    let call = |arg: &[Value; 1], limit: Option<usize>| {
        let mut env = Env {
            program_name: "",
            stdin: &mut Stdin::default(),
            cursor: &mut micro_value::TextCursor::default(),
        };
        let entry = link("List.sort", 1).unwrap();
        let mut run = || entry.call(arg, &mut NoHost, &mut env);
        match limit {
            Some(room) => Counting::with_limit(room, run),
            None => run(),
        }
    };

    let (took, Outcome::Done(sorted_val)) = Counting::peak_of(|| call(&scrambled_arg, None)) else {
        panic!("not done");
    };
    assert_eq!(sorted_val.as_list().unwrap().len(), N);
    assert!(took <= N * 40, "{took} bytes");
    drop(sorted_val);

    for room in [0, took / 8, took / 4, took / 2] {
        match call(&scrambled_arg, Some(room)) {
            Outcome::FailAt(code, 0) => assert_eq!(code.as_str(), "RUNTIME-HEAP-LIMIT"),
            other => panic!("{room}: {other:?}"),
        }
    }

    let reversed = [Value::try_list(
        List::try_build(
            2,
            [
                Value::try_string("b").unwrap(),
                Value::try_string("a").unwrap(),
            ]
            .into_iter(),
        )
        .unwrap(),
    )
    .unwrap()];
    let baseline = Counting::live();
    let result = call(
        &reversed,
        Some(2 * size_of::<Value>() + 2 * size_of::<usize>()),
    );
    assert!(matches!(result, Outcome::FailAt(code, 0) if code.as_str() == "RUNTIME-HEAP-LIMIT"));
    assert_eq!(Counting::live(), baseline);
    assert_eq!(
        reversed[0]
            .as_list()
            .unwrap()
            .get(0)
            .and_then(Value::as_str),
        Some("b")
    );

    let ordered_arg =
        [Value::try_list(List::try_build(N, (0..N as i64).map(Value::int)).unwrap()).unwrap()];
    let (took, Outcome::Done(_)) = Counting::peak_of(|| call(&ordered_arg, None)) else {
        panic!("not done");
    };
    assert!(took <= N * 8 + 64, "{took} bytes");
}
