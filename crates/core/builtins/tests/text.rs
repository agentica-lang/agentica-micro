#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
#![allow(clippy::unwrap_used, clippy::panic)]
//! `String.upcase`, `downcase` and `trim`, against `fixtures/builtins/text.tsv`
//! (written by `text_peer.py` from Python's `str`): the rows that name a text,
//! and a digest of the result for every assigned code point of each plane.

use micro_builtins::{Env, Outcome, Stdin, link};
use micro_ports::{Clock, Console, Memory, StdinRead, WriteError};
use micro_value::Value;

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

fn run(op: &str, s: &str) -> String {
    let entry = link(&format!("String.{op}"), 1).unwrap();
    match entry.call(
        &[Value::try_string(s).unwrap()],
        &mut NoHost,
        &mut Env {
            program_name: "",
            stdin: &mut Stdin::default(),
            cursor: &mut micro_value::TextCursor::default(),
        },
    ) {
        Outcome::Done(v) => v.as_str().unwrap().to_string(),
        other => panic!("{op}: {other:?}"),
    }
}

fn text(hex: &str) -> String {
    let bytes: Vec<u8> = if hex == "-" {
        vec![]
    } else {
        hex.as_bytes()
            .chunks(2)
            .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
            .collect()
    };
    String::from_utf8(bytes).unwrap()
}

fn fnv(data: &[u8]) -> String {
    let hash = data.iter().fold(0xCBF2_9CE4_8422_2325_u64, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01B3)
    });
    format!("{hash:016x}")
}

#[test]
fn the_results_agree_with_the_python_peer() {
    assert_eq!(
        char::UNICODE_VERSION,
        (17, 0, 0),
        "the toolchain moved: rerun all-code-points.agc (testing.md)"
    );
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../fixtures/builtins/text.tsv");
    let file = std::fs::read_to_string(path).unwrap();
    let mut lines = file.lines();
    let assigned: Vec<(u32, u32)> = lines
        .next()
        .unwrap()
        .strip_prefix("# assigned ")
        .unwrap()
        .split(' ')
        .map(|r| {
            let (low, high) = r.split_once('-').unwrap();
            (
                u32::from_str_radix(low, 16).unwrap(),
                u32::from_str_radix(high, 16).unwrap(),
            )
        })
        .collect();
    let (mut bulk, mut named) = (0, 0);
    for line in lines.filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = line.split('\t').collect();
        match f[0] {
            op @ ("upcase" | "downcase") => {
                let plane: u32 = f[1].parse().unwrap();
                let mut all = String::new();
                for cp in assigned
                    .iter()
                    .flat_map(|&(low, high)| low..=high)
                    .filter(|cp| cp >> 16 == plane)
                {
                    all.push(char::from_u32(cp).unwrap());
                    all.push('\n');
                }
                assert_eq!(fnv(run(op, &all).as_bytes()), f[2], "{op} of plane {plane}");
                bulk += 1;
            }
            row if row.starts_with("row-upcase")
                || row.starts_with("row-downcase")
                || row.starts_with("row-trim") =>
            {
                let op = &row["row-".len()..];
                assert_eq!(run(op, &text(f[1])), text(f[2]), "{op} {:?}", text(f[1]));
                named += 1;
            }
            "inspect" | "inspect-after-a" | "row-inspect" => {}
            other => panic!("{other}"),
        }
    }
    assert_eq!((bulk, named), (14, 17 + 18 + 10 + 4));
}

fn quoted(s: &str) -> String {
    let mut out = String::new();
    Value::try_string(s).unwrap().write_debug(&mut out).unwrap();
    out
}

/// Not run in CI: the output of `all-code-points.agc` under the pinned
/// `agentica run` (`MICRO_ALL_CODE_POINTS=that file`) against every scalar
/// value, which the peer rows cannot do for the characters that Python's data
/// lacks. Run it when the pin or the toolchain moves.
#[test]
#[ignore = "needs MICRO_ALL_CODE_POINTS from the pinned binary"]
fn every_code_point_agrees_with_the_pinned_binary() {
    let path = std::env::var_os("MICRO_ALL_CODE_POINTS").unwrap();
    let file = std::fs::read_to_string(path).unwrap();
    let mut seen = 0;
    for line in file.lines() {
        let (cp, rest) = line.split_once(' ').unwrap();
        let s = char::from_u32(cp.parse().unwrap()).unwrap().to_string();
        let want = format!(
            "{} | {} | {} | {}",
            quoted(&run("upcase", &s)),
            quoted(&run("downcase", &s)),
            quoted(&s),
            quoted(&format!("a{s}"))
        );
        assert_eq!(rest, want, "code point {cp}");
        seen += 1;
    }
    assert_eq!(seen, 0x11_0000 - 0x800);
}

#[test]
fn final_sigma_agrees_with_std_for_every_scalar_value() {
    for cp in 0..=0x10_FFFFu32 {
        let Some(c) = char::from_u32(cp) else {
            continue;
        };
        for sample in [format!("aΣ{c}"), format!("aΣ{c}a"), format!("{c}Σ")] {
            assert_eq!(
                run("downcase", &sample),
                sample.to_lowercase(),
                "U+{cp:04X} in {sample:?}"
            );
        }
    }
}
