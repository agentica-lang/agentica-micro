#![no_std]
#![no_main]

extern crate alloc;

mod heap;
mod host;
mod wiring;

use core::panic::PanicInfo;

use cortex_m_rt::entry;
use cortex_m_semihosting::{debug, hprintln};
use micro_board::{Board, drive};
use micro_ports::Memory;
use micro_vm::{Code, Diagnostic, Exit, Span, TURN_STEPS, Vm, run_to_end};

use crate::host::{QemuHost, clock_cs};
use crate::wiring::QemuWiring;

struct Sample {
    name: &'static str,
    bytes: &'static [u8],
    expected_exit: i32,
    expected_code: Option<&'static str>,
    expected_steps: Option<u64>,
    expected_stdout: &'static str,
    expected_stderr: &'static str,
    heap_limit: Option<usize>,
    require_printed_prefix: bool,
}

const HEAP_LIMIT_TEXT: &str =
    "agentica: RUNTIME-HEAP-LIMIT: the program needs more memory than --max-heap allows\n";

const SAMPLES: &[Sample] = &[
    Sample {
        name: "arithmetic",
        bytes: include_bytes!("../../../../fixtures/conformance/arithmetic.agcb"),
        expected_exit: 0,
        expected_code: None,
        expected_steps: Some(131),
        expected_stdout: concat!(
            "12\n22\n-85\n-3\n2\n-3\n-2\n",
            "-9223372036854775808\n-9223372036854775808\n0\n",
            "9223372036854775807\n1\n10\n12\n14\n15\n"
        ),
        expected_stderr: "",
        heap_limit: None,
        require_printed_prefix: false,
    },
    Sample {
        name: "strings",
        bytes: include_bytes!("../../../../fixtures/conformance/strings.agcb"),
        expected_exit: 0,
        expected_code: None,
        expected_steps: Some(278),
        expected_stdout: concat!(
            "ababab!\n!\n\n\u{00e9}\u{1f600}\n",
            "\"\" == \"\": true, != false\n",
            "\"a\" == \"\": false, != true\n",
            "\"abc\" == \"abd\": false, != true\n",
            "\"abc\" == \"ab\": false, != true\n",
            "\"\u{00e9}\" == \"e\u{0301}\": false, != true\n",
            "\"\u{00e9}\" == \"\u{00e9}\": true, != false\n",
            "\"\u{1f600}\" == \"\u{1f600}\": true, != false\n",
            "\"ab\" == \"ab\": true, != false\n",
            "no newline then end\nio puts\nio print\n",
            "-9223372036854775808\n0.30000000000000004\n"
        ),
        expected_stderr: "to stderr\n42\n",
        heap_limit: None,
        require_printed_prefix: false,
    },
    Sample {
        name: "lists",
        bytes: include_bytes!("../../../../fixtures/conformance/lists.agcb"),
        expected_exit: 0,
        expected_code: None,
        expected_steps: Some(3241),
        expected_stdout: concat!(
            "[3, -1, 9223372036854775807]\n",
            "[1.5, -0.0, 0.3333333333333333, +inf.0, -inf.0, +nan.0, 1e+21]\n",
            "[\"plain\", \"quote \\\" and \\\\\", \"tab\\tnew\\nline\", \"\", \"\u{03bb} \u{1f600}\"]\n",
            "[true, false]\n[]\n[[1, 2], [], [3]]\n[[[\"a\"], []], [[\"b\", \"c\"]]]\n",
            "ints [3, -1, 9223372036854775807], deeper [[[\"a\"], []], [[\"b\", \"c\"]]], empty []\n",
            "[[1, 2], [], [3]]\n",
            "[\"plain\", \"quote \\\" and \\\\\", \"tab\\tnew\\nline\", \"\", \"\u{03bb} \u{1f600}\"]\n",
            "[[[\"a\"], []], [[\"b\", \"c\"]]]\n",
            "quote \" and \\\n\"quote \\\" and \\\\\"\n6\nc\n[8, 10]\n10\n0\n",
            "row [1, 2]\n1\nrow []\nrow [3]\n3\n",
            "\"plain\" \"quote \\\" and \\\\\" \"tab\\tnew\\nline\" 4\n",
            "10\n20\n30\n[30]\n3\n-1\n9223372036854775807\n1 2 \n3 \n22\n\n"
        ),
        expected_stderr: "[nil]\n",
        heap_limit: None,
        require_printed_prefix: false,
    },
    Sample {
        name: "maps",
        bytes: include_bytes!("../../../../fixtures/conformance/maps.agcb"),
        expected_exit: 0,
        expected_code: None,
        expected_steps: Some(371),
        expected_stdout: concat!(
            "{\"Ana\": 31, \"Bo\": 4, \"Cy\": 27}\n4\n58\n{\"b\": 3, \"a\": 5, \"c\": 4}\n",
            "{3: \"three\", -1: \"minus one\", 9223372036854775807: \"max\", 0: \"\"}\n",
            "minus one\n\"max\"\n{}\n{}\n",
            "{\"tab\\there\": \"q\\\"uote\", \"\u{03bb} \u{1f600}\": \"back\\\\slash\", \"\": \"empty key\", \"nl\\n\": \"\\r\"}\n",
            "back\\slash\nempty key\n",
            "ages {\"Ana\": 31, \"Bo\": 4, \"Cy\": 27}, empty {}, odd {\"tab\\there\": \"q\\\"uote\", \"\u{03bb} \u{1f600}\": \"back\\\\slash\", \"\": \"empty key\", \"nl\\n\": \"\\r\"}\n",
            "{\"Ana\": 31, \"Bo\": 4, \"Cy\": 27}\n",
            "{\"tab\\there\": \"q\\\"uote\", \"\u{03bb} \u{1f600}\": \"back\\\\slash\", \"\": \"empty key\", \"nl\\n\": \"\\r\"}\n",
            "{\"f\": 1.5, \"nan\": 0.0, \"big\": 1e+21}\n",
            "{1: true, 2: false, 3: true}\n",
            "{\"outer\": {\"inner\": [1, 2, 3]}, \"other\": {}}\n3\n",
            "[{1: \"one\", 2: \"two\"}, {}, {1: \"uno\"}]\none\n",
            "{\"xs\": [[1], []], \"ys\": []}\n",
            "Stock(name: \"shop\", counts: {\"apple\": 3, \"pear\": 0})\n3\n",
            "filled {7: \"seven\"}\nblank\n[Slot.Filled({}), Slot.Blank]\n",
            "ok({\"pi\": 3.14, \"neg\": -0.0})\nerror(\"no \\\"map\\\"\")\n3.14\n",
            "{\"low\": 3, \"high\": 20}\n30\n",
            "{\"good\": ok(1), \"bad\": error(\"nope\")}\n",
            "{1: {2: {3: {4: \"deep\"}}}}\ndeep\n",
            "{\"Ana\": 31, \"Bo\": 4, \"Cy\": 27}\n{\"Zed\": 0}\n"
        ),
        expected_stderr: "{\"Ana\": 31, \"Bo\": 4, \"Cy\": 27}\n",
        heap_limit: None,
        require_printed_prefix: false,
    },
    Sample {
        name: "closures",
        bytes: include_bytes!("../../../../fixtures/conformance/closures.agcb"),
        expected_exit: 0,
        expected_code: None,
        expected_steps: Some(768),
        expected_stdout: concat!(
            "16\n17\n18\n2000\n[\"n1005\", \"n1006\"]\n20\n30\n8\n12\n11\n42\n",
            "neg -6\nsq 36\n12\n27\n-1997\n[1, 200, 300]\n[1, 2, 3]\n",
            "[ok(3), ok(2)]\n[ok(3), error(\"bad input\"), ok(2)]\n",
            "small 1 n\nsmall 0 n\ncase 0 0\ncase 1 100\nnone\n5012\nvisit 1\nvisit 2\n[1, 2]\n"
        ),
        expected_stderr: "",
        heap_limit: None,
        require_printed_prefix: false,
    },
    Sample {
        name: "results",
        bytes: include_bytes!("../../../../fixtures/conformance/results.agcb"),
        expected_exit: 0,
        expected_code: None,
        expected_steps: Some(1123),
        expected_stdout: concat!(
            "ok(1)\nerror(\"bad\")\nok()\nok(\"text\")\nerror(\"tab\\there\")\n",
            "ok([ok(1.5), ok(-0.0)])\nok(ok(nil))\n[error(\"x\"), ok(2)]\nok(1)\n",
            "a=ok(1) b=error(\"bad\") c=ok()\nok(\"text\")\nok(\"text\")\n",
            "error(\"tab\\there\")\nok()\nPair(left: ok(3), right: error(\"r\"))\n",
            "Wrap.Held(ok(true))\nWrap.Held(error(\"no\"))\ntrue\nfalse\ntrue\n\n",
            "bad\ntab\there\n1\ntext\n1\n9\nfallback\nok(4)\n",
            "error(\"odd \\\"7\\\"\\n\")\nok(2)\nerror(\"odd \\\"3\\\"\\n\")\n",
            "error(\"odd \\\"5\\\"\\n\")\nok(2)\nok(1)\nboth on\nok()\n",
            "error(\"flag is off\")\nerror(\"flag is off\")\nok 1\nerror bad\nok 3\n",
            "done\nfailed\n4\n-1\nitem error x\nitem 2\npass\nok(6)\n",
            "error(\"odd \\\"3\\\"\\n\")\nok(6)\nerror(\"odd \\\"1\\\"\\n\")\n",
            "ok(\"half 2\")\nok(\"half 3\")\nerror(\"odd \\\"1\\\"\\n\")\n",
            "error(\"outer\")\nouter error outer\nerror(\"inner\")\n",
            "inner error inner\nok(2)\ninner ok 2\ncalled 3\nerror(\"\")\nerror(\"\")\n\n",
            "[Deep(inner: ok(error(\"in\"))), Deep(inner: ok(ok(1))), Deep(inner: error(\"out\"))]\n",
            "[Deep(inner: ok(error(\"q\\\"\")))]\n"
        ),
        expected_stderr: "error(\"bad\")\n",
        heap_limit: None,
        require_printed_prefix: false,
    },
    Sample {
        name: "int-bits",
        bytes: include_bytes!("../../../../fixtures/conformance/int-bits.agcb"),
        expected_exit: 0,
        expected_code: None,
        expected_steps: Some(357),
        expected_stdout: concat!(
            "8\n14\n6\n255\n-9223372036854775807\n-9223372036854775808\n-1\n0\n",
            "9223372036854775807\n-9223372036854775808\n-256\n1\n2\n",
            "4611686018427387904\n-9223372036854775808\n0\n0\n0\n-2\n",
            "-9223372036854775808\n-9223372036854775808\n-2\n0\n768\n-4\n3\n",
            "-1\n-1\n-2\n-1\n-2\n1\n0\n0\n-1\n",
            "-1\n5\n-5\n15\n-1\n9223372036854775807\n1\n0\n0\n1\n0\n16\n",
            "mask 0: 0\nmask 1: 1\nmask 8: 255\nmask 16: 65535\n",
            "mask 32: 4294967295\nmask 63: 9223372036854775807\nmask 64: -1\n",
            "true\nfalse\n-7\n"
        ),
        expected_stderr: "",
        heap_limit: None,
        require_printed_prefix: false,
    },
    Sample {
        name: "lists-heap-limit",
        bytes: include_bytes!("../../../../fixtures/conformance/lists.agcb"),
        expected_exit: 70,
        expected_code: Some("RUNTIME-HEAP-LIMIT"),
        expected_steps: None,
        expected_stdout: "",
        expected_stderr: "",
        heap_limit: Some(4096),
        require_printed_prefix: false,
    },
    Sample {
        name: "lists-heap-limit-after-print",
        bytes: include_bytes!("../../../../fixtures/conformance/lists.agcb"),
        expected_exit: 70,
        expected_code: Some("RUNTIME-HEAP-LIMIT"),
        expected_steps: None,
        expected_stdout: concat!(
            "[3, -1, 9223372036854775807]\n",
            "[1.5, -0.0, 0.3333333333333333, +inf.0, -inf.0, +nan.0, 1e+21]\n",
            "[\"plain\", \"quote \\\" and \\\\\", \"tab\\tnew\\nline\", \"\", \"\u{03bb} \u{1f600}\"]\n",
            "[true, false]\n[]\n[[1, 2], [], [3]]\n[[[\"a\"], []], [[\"b\", \"c\"]]]\n",
            "ints [3, -1, 9223372036854775807], deeper [[[\"a\"], []], [[\"b\", \"c\"]]], empty []\n",
            "[[1, 2], [], [3]]\n",
            "[\"plain\", \"quote \\\" and \\\\\", \"tab\\tnew\\nline\", \"\", \"\u{03bb} \u{1f600}\"]\n",
            "[[[\"a\"], []], [[\"b\", \"c\"]]]\n",
            "quote \" and \\\n\"quote \\\" and \\\\\"\n6\nc\n[8, 10]\n10\n0\n",
            "row [1, 2]\n1\nrow []\nrow [3]\n3\n",
            "\"plain\" \"quote \\\" and \\\\\" \"tab\\tnew\\nline\" 4\n",
            "10\n20\n30\n[30]\n3\n-1\n9223372036854775807\n1 2 \n3 \n22\n\n"
        ),
        expected_stderr: "[nil]\n",
        heap_limit: Some(5632),
        require_printed_prefix: true,
    },
];

fn execute(vm: &mut Vm, host: &mut QemuHost) -> Exit {
    run_to_end(vm, host, TURN_STEPS, |host, wait| {
        if let Some(until) = wait.until_ns {
            host.advance_to(until);
        }
    })
    .unwrap_or_else(|_| Exit::Failed(Diagnostic::new(Code::RuntimeInternal).at(Span(0))))
}

fn run_program(bytes: &'static [u8]) -> ! {
    let board = Board::new(QemuWiring);
    let code = board.with_functions(|registry| match Vm::load_with_registry(bytes, registry) {
        Ok(mut vm) => {
            let mut host = QemuHost::new();
            let exit = drive(&board, &mut vm, &mut host, |host, until, listening| {
                if let (Some(until), false) = (until, listening) {
                    host.advance_to(until);
                }
            })
            .unwrap_or_else(|_| Exit::Failed(Diagnostic::new(Code::RuntimeInternal).at(Span(0))));
            if let Exit::Failed(d) = &exit {
                cortex_m_semihosting::heprint!("{}", vm.diagnostic_text(d));
            }
            exit.process_code()
        }
        Err(error) => {
            cortex_m_semihosting::heprintln!("agentica-micro run: invalid bytecode: {error}");
            2
        }
    });
    let left = board.close_all();
    if left != 0 {
        cortex_m_semihosting::heprintln!(
            "agentica-micro run: {left} board resources were not released"
        );
    }
    const SYS_EXIT_EXTENDED: usize = 0x20;
    let args = [
        debug::Exception::ApplicationExit as u32,
        code.cast_unsigned(),
    ];
    unsafe { cortex_m_semihosting::syscall(SYS_EXIT_EXTENDED, &args) };
    panic!("QEMU did not exit")
}

fn run_sample(sample: &Sample) -> Result<(usize, u64), ()> {
    let mut vm = match Vm::load(sample.bytes) {
        Ok(vm) => vm,
        Err(e) => {
            hprintln!("FAIL {}: load error {:?}", sample.name, e);
            return Err(());
        }
    };
    let mut host = QemuHost::new();
    let heap_left_after_load = host.available();
    let _limit = heap::RunLimit::new(sample.heap_limit);

    let exit = execute(&mut vm, &mut host);
    let steps = vm.steps();
    let exit_code = exit.process_code();
    let diag_code = match &exit {
        Exit::Failed(d) => Some(d.code.as_str()),
        Exit::Code(_) => None,
    };

    if exit_code != sample.expected_exit || diag_code != sample.expected_code {
        hprintln!(
            "FAIL {}: exit={} code={:?}, expected exit={} code={:?}",
            sample.name,
            exit_code,
            diag_code,
            sample.expected_exit,
            sample.expected_code
        );
        return Err(());
    }

    if let Some(expected_steps) = sample.expected_steps
        && steps != expected_steps
    {
        hprintln!(
            "FAIL {}: steps={}, expected {}",
            sample.name,
            steps,
            expected_steps
        );
        return Err(());
    }

    if sample.expected_code == Some("RUNTIME-HEAP-LIMIT") {
        if !sample
            .expected_stdout
            .as_bytes()
            .starts_with(host.stdout.as_slice())
        {
            hprintln!("FAIL {}: stdout is not a golden prefix", sample.name);
            return Err(());
        }
        if sample.require_printed_prefix && host.stdout.is_empty() {
            hprintln!("FAIL {}: expected output before heap limit", sample.name);
            return Err(());
        }
        if !sample
            .expected_stderr
            .as_bytes()
            .starts_with(host.stderr.as_slice())
        {
            hprintln!("FAIL {}: stderr is not a golden prefix", sample.name);
            return Err(());
        }
        if let Exit::Failed(d) = &exit {
            if vm.diagnostic_text(d) != HEAP_LIMIT_TEXT {
                hprintln!("FAIL {}: heap diagnostic mismatch", sample.name);
                return Err(());
            }
        } else {
            hprintln!("FAIL {}: expected Exit::Failed", sample.name);
            return Err(());
        }
    } else {
        if host.stdout.as_slice() != sample.expected_stdout.as_bytes() {
            hprintln!("FAIL {}: stdout mismatch", sample.name);
            return Err(());
        }
        if host.stderr.as_slice() != sample.expected_stderr.as_bytes() {
            hprintln!("FAIL {}: stderr mismatch", sample.name);
            return Err(());
        }
    }

    hprintln!(
        "PASS {} steps={} heap_left_after_load={}B",
        sample.name,
        steps,
        heap_left_after_load
    );
    Ok((heap_left_after_load, steps))
}

#[entry]
fn main() -> ! {
    heap::init();
    #[cfg(user_program)]
    const PROGRAM: Option<&[u8]> = Some(include_bytes!(concat!(env!("OUT_DIR"), "/program.agcb")));
    #[cfg(not(user_program))]
    const PROGRAM: Option<&[u8]> = None;
    if let Some(bytes) = PROGRAM {
        run_program(bytes);
    }
    hprintln!(
        "qemu-vm: pointer_width={} region={}B",
        usize::BITS,
        heap::HEAP_BYTES
    );

    let start_cs = clock_cs();
    let mut total_steps = 0u64;
    let mut ok = true;

    for sample in SAMPLES {
        match run_sample(sample) {
            Ok((_, steps)) => total_steps = total_steps.saturating_add(steps),
            Err(()) => ok = false,
        }
    }

    let elapsed_cs = clock_cs().saturating_sub(start_cs) as u64;
    match total_steps.saturating_mul(100).checked_div(elapsed_cs) {
        None => {
            hprintln!(
                "summary: samples={} total_steps={} emulated_elapsed_cs=<10ms emulated_steps_per_sec=<10ms live_after={}B",
                SAMPLES.len(),
                total_steps,
                heap::live_bytes()
            );
        }
        Some(steps_per_sec) => {
            hprintln!(
                "summary: samples={} total_steps={} emulated_elapsed_cs={} emulated_steps_per_sec={} live_after={}B",
                SAMPLES.len(),
                total_steps,
                elapsed_cs,
                steps_per_sec,
                heap::live_bytes()
            );
        }
    }

    if ok {
        debug::exit(debug::EXIT_SUCCESS);
    } else {
        debug::exit(debug::EXIT_FAILURE);
    }
    loop {
        cortex_m::asm::nop();
    }
}

#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    hprintln!("PANIC: {}", info);
    debug::exit(debug::EXIT_FAILURE);
    loop {
        cortex_m::asm::nop();
    }
}
