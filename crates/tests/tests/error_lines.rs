#![allow(clippy::unwrap_used, clippy::panic)]
//! The `--json` line of the C VM (0.44.0-beta.1 `agentica run --json`) for the
//! goldens that fail in a `String` builtin: the code, the file and the range,
//! without the message (a code has one message here). The range of an argument
//! error is the range of the argument, so it shows the offset of its span.

use std::fs;
use std::path::Path;

use micro_testkit::FakeHost;
use micro_vm::{Exit, Run, Status, TURN_STEPS, Vm};

fn line(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/conformance")
        .join(format!("{name}.agcb"));
    let bytes = fs::read(path).unwrap();
    let mut vm = Vm::load(&bytes).unwrap();
    let mut host = FakeHost::new();
    loop {
        match vm.run(&mut host, TURN_STEPS) {
            Status::Yielded => {}
            Status::Finished(Exit::Failed(d)) => return vm.diagnostic_json(&d).into_owned(),
            other => panic!("{name}: {other:?}"),
        }
    }
}

fn without_message(line: &str) -> String {
    let start = line.find(",\"message\":").unwrap();
    let end = line.find(",\"range\"").unwrap();
    format!("{}{}", &line[..start], &line[end..])
}

#[test]
fn a_string_error_is_reported_at_the_call_or_at_its_argument() {
    let rows = [
        (
            "string-repeat",
            "{\"code\":\"RUNTIME-INVALID-COUNT\",\"file\":\"string-repeat.agc\",\"range\":{\"end\":{\"column\":23,\"line\":14},\"start\":{\"column\":18,\"line\":14}}}",
        ),
        (
            "string-to-int-invalid",
            "{\"code\":\"RUNTIME-INVALID-NUMBER\",\"file\":\"string-to-int-invalid.agc\",\"range\":{\"end\":{\"column\":27,\"line\":3},\"start\":{\"column\":8,\"line\":3}}}",
        ),
        (
            "string-to-int-overflow",
            "{\"code\":\"RUNTIME-INTEGER-OVERFLOW\",\"file\":\"string-to-int-overflow.agc\",\"range\":{\"end\":{\"column\":36,\"line\":3},\"start\":{\"column\":8,\"line\":3}}}",
        ),
        (
            "string-to-float-invalid",
            "{\"code\":\"RUNTIME-INVALID-NUMBER\",\"file\":\"string-to-float-invalid.agc\",\"range\":{\"end\":{\"column\":19,\"line\":3},\"start\":{\"column\":8,\"line\":3}}}",
        ),
    ];
    for (name, expected) in rows {
        assert_eq!(
            without_message(&line(name)),
            format!("{expected}\n"),
            "{name}"
        );
    }
}
