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
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use micro_testkit::golden::{self, Golden, Observed};
use micro_testkit::{Counting, FakeHost, FakeNet, StdinEvent};
use micro_vm::{Code, Exit, HEAP_MARGIN, TURN_STEPS, Vm, run_to_end};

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
    let net = FakeNet::default();
    let mut vm = load(bytes, args, &net)?;
    if let Some(limit) = limit {
        vm.set_max_steps(limit);
    }
    let mut host = host(stdin);
    observe(finish(&mut vm, &mut host, &net)?, vm.steps(), &host)
}

fn load<'a>(bytes: &'a [u8], args: &[String], net: &'a FakeNet) -> Result<Vm<'a>, String> {
    let mut vm = Vm::load(bytes).map_err(|e| format!("refused: {e}"))?;
    vm.set_net(net);
    vm.set_json_diagnostics(true);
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

fn finish(vm: &mut Vm<'_>, host: &mut FakeHost, net: &FakeNet) -> Result<Exit, &'static str> {
    run_to_end(vm, host, TURN_STEPS, |host, wait| {
        net.wait(host, wait.net, wait.until_ns);
    })
    .map_err(|_| "the run is stuck")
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
        .map(|name| read_golden(dir, name))
        .collect()
}

fn read_golden(dir: &Path, name: String) -> Entry {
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
    const CHILD: &str = "MICRO_HEAP_SWEEP_GOLDEN";
    if let Ok(name) = std::env::var(CHILD) {
        let entry = read_golden(&folder(), name);
        check_heap_sweep(&entry, entry.golden.as_ref().unwrap(), golden::slow_sweep()).unwrap();
        return;
    }
    let all = goldens(&folder());
    assert!(!all.is_empty(), "the heap sweep needs committed goldens");
    let executable = std::env::current_exe().unwrap();
    check_parallel(&all, |entry, _| {
        let child = Command::new(&executable)
            .args([
                "--exact",
                "every_committed_golden_passes_the_heap_sweep",
                "--nocapture",
            ])
            .env(CHILD, &entry.name)
            .output()
            .map_err(|e| format!("{}: {e}", entry.name))?;
        if child.status.success() {
            Ok(())
        } else {
            Err(format!(
                "{}: {}\n{}",
                entry.name,
                child.status,
                String::from_utf8_lossy(&child.stderr)
            ))
        }
    });
}

fn heap_limits(peak: usize, need: usize, slow: bool) -> Vec<usize> {
    let first = HEAP_MARGIN.saturating_add(1);
    let mut limits = vec![
        0,
        HEAP_MARGIN.saturating_sub(1),
        HEAP_MARGIN,
        first,
        peak,
        need.saturating_sub(1),
        need,
    ];
    let intervals = if slow { 32 } else { 2 };
    let span = need.saturating_sub(first);
    limits.extend((1..intervals).map(|i| {
        let offset = (span as u128 * i as u128) / intervals as u128;
        first.saturating_add(usize::try_from(offset).unwrap())
    }));
    limits.sort_unstable();
    limits.dedup();
    limits
}

fn check_heap_sweep(entry: &Entry, golden: &Golden, slow: bool) -> Result<(), String> {
    let (peak, need, _) = run_with_heap(entry, golden, None)?;
    let mut exhausted = false;
    let mut completed = false;
    for limit in heap_limits(peak, need, slow) {
        let (_, _, heap_failure) = run_with_heap(entry, golden, Some(limit))?;
        if heap_failure == (limit >= need) {
            return Err(format!(
                "{limit} bytes: unexpected outcome for measured need {need}"
            ));
        }
        exhausted |= heap_failure;
        completed |= !heap_failure;
    }
    if !completed || (!exhausted && need != 0) {
        return Err("the sweep did not cover both heap outcomes".into());
    }
    Ok(())
}

fn run_with_heap(
    entry: &Entry,
    golden: &Golden,
    limit: Option<usize>,
) -> Result<(usize, usize, bool), String> {
    {
        let mut stderr = io::stderr().lock();
        match limit {
            Some(limit) => writeln!(stderr, "heap budget: {limit} bytes"),
            None => writeln!(stderr, "heap budget: measuring without a cap"),
        }
        .and_then(|()| stderr.flush())
        .map_err(|e| e.to_string())?;
    }

    let baseline = Counting::live();
    let net = FakeNet::default();
    let mut vm = load(&entry.bytes, &entry.args, &net)?;
    let mut host = host(entry.stdin.as_deref());
    let run = || finish(&mut vm, &mut host, &net);
    let (peak, (need, exit)) = match limit {
        None => Counting::peak_of(|| Counting::required_room_of(HEAP_MARGIN, run)),
        Some(limit) => (0, (0, Counting::with_limit(limit, run))),
    };
    let (report, teardown_allocated) = Counting::with_limit(0, || {
        Counting::set_limit(0);
        let report = match exit {
            Ok(Exit::Failed(d)) if d.code == Code::RuntimeHeapLimit => Some(vm.diagnostic_json(&d)),
            _ => None,
        };
        let attempts = Counting::attempts();
        let steps = vm.steps();
        drop(vm);
        ((report, steps), Counting::attempts() != attempts)
    });
    let (report, steps) = report;
    let heap_failure = report.is_some();
    let outcome = check_heap_outcome(golden, exit?, steps, &host, report.as_deref(), limit);
    drop(report);
    drop(host);
    let left_open = net.open();
    drop(net);
    outcome?;
    if left_open != 0 {
        return Err(format!("{left_open} sockets left open"));
    }
    if Counting::live() != baseline {
        return Err(format!(
            "live bytes after teardown: {}, expected {baseline}",
            Counting::live()
        ));
    }
    if teardown_allocated {
        return Err("teardown attempted to allocate".into());
    }
    Ok((peak, need, heap_failure))
}

fn check_heap_outcome(
    golden: &Golden,
    exit: Exit,
    steps: u64,
    host: &FakeHost,
    report: Option<&str>,
    limit: Option<usize>,
) -> Result<(), String> {
    if let (Some(report), Some(_)) = (report, limit) {
        let expected = concat!(
            "{\"code\":\"RUNTIME-HEAP-LIMIT\",",
            "\"message\":\"the program needs more memory than --max-heap allows\"}\n"
        );
        if exit.process_code() == 70
            && golden.stdout.as_bytes().starts_with(host.stdout())
            && golden.stderr.as_bytes().starts_with(host.stderr())
            && report == expected
        {
            return Ok(());
        }
        return Err(format!(
            "invalid heap failure: {:?}, report {report:?}",
            observe(exit, steps, host)?
        ));
    }
    golden::check(golden, &observe(exit, steps, host)?)
}
