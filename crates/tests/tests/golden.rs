//! The goldens that a phase committed in `fixtures/conformance/`, run in
//! process on `FakeHost` (18.7 of the format spec): each must be in the `core`
//! profile by its row of the MANIFEST, give its exit code, stdout, stderr,
//! diagnostic code and steps, and pass the `--max-steps` sweep of
//! `micro_testkit::golden::check_sweep`.
//!
//! `MICRO_GOLDEN_DIR=<absolute dir>` runs the `.agcb` and `.expected` of that
//! folder instead and only reports which pass (how a phase picks the goldens
//! it adds); it is refused when `CI` is set.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use micro_testkit::golden::{self, Golden, Observed};
use micro_testkit::{Counting, FakeHost, StdinEvent};
use micro_vm::{Code, Exit, HEAP_MARGIN, Run, Status, TURN_STEPS, Vm};

#[global_allocator]
static COUNTING: Counting = Counting;

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/conformance")
}

fn run(
    bytes: &[u8],
    args: &[String],
    stdin: Option<&[u8]>,
    limit: Option<u64>,
) -> Result<Observed, String> {
    let mut vm = load(bytes, args)?;
    if let Some(limit) = limit {
        vm.set_max_steps(limit);
    }
    let mut host = host(stdin);
    observe(finish(&mut vm, &mut host)?, vm.steps(), &host)
}

fn load<'a>(bytes: &'a [u8], args: &[String]) -> Result<Vm<'a>, String> {
    let mut vm = Vm::load(bytes).map_err(|e| format!("refused: {e}"))?;
    vm.set_args(args)
        .map_err(|d| format!("arguments: {}", d.code))?;
    Ok(vm)
}

fn host(stdin: Option<&[u8]>) -> FakeHost {
    match stdin {
        Some(bytes) if !bytes.is_empty() => {
            FakeHost::new().with_stdin_script(vec![StdinEvent::Chunk(bytes.to_vec())])
        }
        _ => FakeHost::new(),
    }
}

fn finish(vm: &mut Vm<'_>, host: &mut FakeHost) -> Result<Exit, &'static str> {
    loop {
        match vm.run(host, TURN_STEPS) {
            Status::Yielded => {}
            Status::Finished(exit) => return Ok(exit),
            Status::Waiting(_) => return Err("the run waits"),
        }
    }
}

fn observe(exit: Exit, steps: u64, host: &FakeHost) -> Result<Observed, String> {
    let code = match exit {
        Exit::Code(_) => None,
        Exit::Failed(d) => Some(d.code.as_str().to_string()),
    };
    Ok(Observed {
        exit: exit.process_code(),
        code,
        steps: Some(steps),
        stdout: String::from_utf8(host.stdout().to_vec()).map_err(|e| e.to_string())?,
        stderr: String::from_utf8(host.stderr().to_vec()).map_err(|e| e.to_string())?,
    })
}

fn check(
    name: &str,
    bytes: &[u8],
    args: &[String],
    stdin: Option<&[u8]>,
    golden: &Golden,
) -> Result<(), String> {
    let found = run(bytes, args, stdin, None).and_then(|seen| golden::check(golden, &seen));
    found.map_err(|e| format!("{name}: {e}"))?;
    let limits = if golden::slow_sweep() {
        golden::sweep_limits(golden.steps)
    } else {
        golden::fast_limits(golden.steps, u64::from(TURN_STEPS))
    };
    let runs = limits
        .into_iter()
        .map(|limit| run(bytes, args, stdin, Some(limit)).map(|seen| (limit, seen)))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("{name}: {e}"))?;
    golden::check_sweep(golden, &runs).map_err(|e| format!("{name} {e}"))
}

struct Entry {
    name: String,
    bytes: Vec<u8>,
    args: Vec<String>,
    stdin: Option<Vec<u8>>,
    golden: Result<Golden, String>,
}

/// The `.agcb` of a folder with their goldens and `.args`; a golden that
/// cannot be read is the error, which the picking mode reports and the table
/// test refuses.
fn goldens(dir: &Path) -> Vec<Entry> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "agcb"))
        .map(|p| p.file_stem().unwrap().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
        .into_iter()
        .map(|name| {
            let bytes = fs::read(dir.join(format!("{name}.agcb"))).unwrap();
            let golden = fs::read_to_string(dir.join(format!("{name}.expected")))
                .map_err(|e| format!("{name}.expected: {e}"))
                .and_then(|text| golden::parse(&text));
            let args = fs::read_to_string(dir.join(format!("{name}.args")))
                .map_or_else(|_| Ok(vec![]), |text| golden::parse_args(&text))
                .unwrap();
            let stdin = fs::read(dir.join(format!("{name}.stdin"))).ok();
            Entry {
                name,
                bytes,
                args,
                stdin,
                golden,
            }
        })
        .collect()
}

fn pick(dir: &Path) {
    assert!(
        std::env::var_os("CI").is_none(),
        "MICRO_GOLDEN_DIR is not for CI"
    );
    assert!(
        dir.is_absolute(),
        "MICRO_GOLDEN_DIR must be an absolute path"
    );
    for e in goldens(dir) {
        let found = e
            .golden
            .and_then(|g| check(&e.name, &e.bytes, &e.args, e.stdin.as_deref(), &g));
        match found {
            Ok(()) => println!("pass {}", e.name),
            Err(why) => println!("FAIL {} {}", e.name, why.lines().next().unwrap_or_default()),
        }
    }
}

#[test]
fn every_committed_golden_passes_in_process() {
    if let Some(dir) = std::env::var_os("MICRO_GOLDEN_DIR") {
        return pick(Path::new(&dir));
    }
    let manifest = fs::read_to_string(folder().join("MANIFEST")).unwrap();
    let all = goldens(&folder());
    assert!(!all.is_empty(), "a phase commits the goldens it makes pass");
    for e in &all {
        let name = &e.name;
        let row = manifest
            .lines()
            .find(|l| l.starts_with(&format!("{name}\t")))
            .unwrap_or_default();
        assert!(
            row.split('\t').nth(1) == Some("core"),
            "{name} is not a core golden"
        );
        for sidecar in ["env", "channel"] {
            assert!(
                !folder().join(format!("{name}.{sidecar}")).exists(),
                "{name}: {sidecar}"
            );
        }
    }
    check_parallel(&all, |e, g| {
        check(&e.name, &e.bytes, &e.args, e.stdin.as_deref(), g)
    });
}

fn check_parallel(all: &[Entry], check: impl Fn(&Entry, &Golden) -> Result<(), String> + Sync) {
    let threads = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(all.len());
    let next = AtomicUsize::new(0);
    let failures: Vec<String> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..threads)
            .map(|_| {
                s.spawn(|| {
                    let mut failed = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(e) = all.get(i) else { break };
                        let res = e
                            .golden
                            .as_ref()
                            .map_err(Clone::clone)
                            .and_then(|g| check(e, g));
                        if let Err(err) = res {
                            failed.push(err);
                        }
                    }
                    failed
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap())
            .collect()
    });
    assert!(
        failures.is_empty(),
        "{} golden(s) failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn every_committed_golden_passes_the_heap_sweep() {
    let all = goldens(&folder());
    assert!(!all.is_empty(), "the heap sweep needs committed goldens");
    let slow = golden::slow_sweep();
    check_parallel(&all, |entry, golden| {
        check_heap_sweep(entry, golden, slow).map_err(|e| format!("{}: {e}", entry.name))
    });
}

fn check_heap_sweep(entry: &Entry, golden: &Golden, slow: bool) -> Result<(), String> {
    let peak = run_with_heap(entry, golden, None, true)?;
    let first = HEAP_MARGIN + 1;
    let last = first + peak;
    let intervals = if slow { 32 } else { 2 };
    let mut previous = None;
    for i in 0..=intervals {
        let limit = first + peak * i / intervals;
        if previous == Some(limit) {
            continue;
        }
        run_with_heap(entry, golden, Some(limit), limit == last)
            .map_err(|e| format!("{limit} bytes: {e}"))?;
        previous = Some(limit);
    }
    Ok(())
}

fn run_with_heap(
    entry: &Entry,
    golden: &Golden,
    limit: Option<usize>,
    must_match: bool,
) -> Result<usize, String> {
    let baseline = Counting::live();
    let mut vm = load(&entry.bytes, &entry.args)?;
    let mut host = host(entry.stdin.as_deref());
    let (peak, (exit, steps, teardown_allocated)) = Counting::peak_of(|| {
        Counting::with_limit(limit.unwrap_or(usize::MAX), || {
            let exit = finish(&mut vm, &mut host);
            let steps = vm.steps();
            Counting::set_limit(0);
            let attempts = Counting::attempts();
            drop(vm);
            (exit, steps, Counting::attempts() != attempts)
        })
    });
    let outcome = check_heap_outcome(golden, exit?, steps, &host, must_match);
    drop(host);
    outcome?;
    if Counting::live() != baseline {
        return Err(format!(
            "live bytes after teardown: {}, expected {baseline}",
            Counting::live()
        ));
    }
    if teardown_allocated {
        return Err("teardown attempted to allocate".into());
    }
    Ok(peak)
}

fn check_heap_outcome(
    golden: &Golden,
    exit: Exit,
    steps: u64,
    host: &FakeHost,
    must_match: bool,
) -> Result<(), String> {
    if !must_match && matches!(exit, Exit::Failed(d) if d.code == Code::RuntimeHeapLimit) {
        if exit.process_code() == 70 && golden.stdout.as_bytes().starts_with(host.stdout()) {
            return Ok(());
        }
        return Err(format!(
            "invalid heap failure: {:?}",
            observe(exit, steps, host)?
        ));
    }
    golden::check(golden, &observe(exit, steps, host)?)
}
