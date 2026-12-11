#![allow(clippy::unwrap_used, clippy::panic)]
//! `List.sort_by` against the grid of `fixtures/builtins/sort.tsv`, written by
//! `sort_peer.py` from Python's stable `sorted`: for each row the keys come
//! from the block (answered here), and the items that come back must be in
//! the order of the row.

use micro_builtins::{Env, Next, Outcome, Stdin, link};
use micro_ports::{Clock, Console, StdinRead, WriteError};
use micro_value::{List, Value};

struct NoHost;

impl Clock for NoHost {
    fn now_ns(&self) -> u64 {
        0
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

fn key(kind: &str, text: &str) -> Value {
    match kind {
        "i" => Value::int(text.parse().unwrap()),
        "f" => Value::float(f64::from_bits(u64::from_str_radix(text, 16).unwrap())),
        _ => {
            let text = text.strip_prefix('s').unwrap();
            let bytes: Vec<u8> = text
                .as_bytes()
                .chunks(2)
                .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
                .collect();
            Value::string(String::from_utf8(bytes).unwrap())
        }
    }
}

fn sorted(keys: &[Value]) -> Vec<i64> {
    let items: List = (0..keys.len() as i64).map(Value::int).collect();
    let function = Value::try_function(7, std::iter::empty()).unwrap();
    let mut env = Env {
        program_name: "",
        stdin: &mut Stdin::default(),
    };
    let Outcome::Start(mut machine) = link("List.sort_by", 2).unwrap().call(
        &[Value::list(items), function],
        &mut NoHost,
        &mut env,
    ) else {
        panic!("no machine");
    };
    let mut last = None;
    loop {
        match machine.resume(last.take()).unwrap() {
            Next::Call { arg, acc, .. } => {
                assert!(acc.is_none());
                last = Some(
                    keys.get(usize::try_from(arg.as_int().unwrap()).unwrap())
                        .unwrap()
                        .clone(),
                );
            }
            Next::Done(list) => {
                let list = list.as_list().unwrap();
                return (0..list.len())
                    .map(|i| list.get(i).unwrap().as_int().unwrap())
                    .collect();
            }
        }
    }
}

#[test]
fn the_orders_agree_with_the_python_peer() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../fixtures/builtins/sort.tsv");
    let file = std::fs::read_to_string(path).unwrap();
    let mut rows = 0;
    for line in file.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = line.split('\t').collect();
        let keys: Vec<Value> = f[1]
            .split(' ')
            .filter(|k| !k.is_empty())
            .map(|k| key(f[0], k))
            .collect();
        let want: Vec<i64> = f[2]
            .split(' ')
            .filter(|k| !k.is_empty())
            .map(|k| k.parse().unwrap())
            .collect();
        assert_eq!(sorted(&keys), want, "{line}");
        rows += 1;
    }
    assert_eq!(rows, 129);
}
