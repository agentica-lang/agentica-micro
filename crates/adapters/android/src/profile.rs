//! Profiles of a running app (feature `profile`). An app that draws has no
//! end, so the developer opens and closes a window of time with a system
//! property, and each VM writes what it did in it.

use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};

use micro_hosted::heap;
use micro_ports::Clock;
use micro_vm::{Status, Vm, Wait};

const SAMPLE_STEPS: u64 = 1000;
/// Between two reads of the property. A VM that waits longer wakes for it.
const POLL_NS: u64 = 100_000_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Format {
    Report,
    Folded(u64),
}

impl Format {
    /// `report`, `folded` or `folded:STEPS`; anything else is no window.
    fn read(text: &str) -> Option<Self> {
        let (name, sample) = text.split_once(':').unwrap_or((text, ""));
        match name {
            "report" => Some(Self::Report),
            "folded" => {
                let steps = sample.parse().ok().filter(|n| *n != 0);
                Some(Self::Folded(steps.unwrap_or(SAMPLE_STEPS)))
            }
            _ => None,
        }
    }
}

/// The folder that `adb pull` reads and the shell makes before a window. The
/// app id of a build is the name of its process, the first word of `cmdline`.
pub fn folder(cmdline: &[u8]) -> PathBuf {
    let id = cmdline.split(|&b| b == 0).next().unwrap_or_default();
    let id = String::from_utf8_lossy(id);
    format!("/sdcard/Android/data/{id}/files/profile").into()
}

struct Window {
    format: Format,
    /// False when there was no memory to count: it writes no file.
    counts: bool,
    began_ns: u64,
    busy_ns: u64,
}

/// The windows of one VM.
pub struct Profiler<'a> {
    /// 1 is the VM of the app; `Link.start` makes the others.
    pub vm: usize,
    pub args: &'a [String],
    pub folder: &'a Path,
    pub ask: &'a dyn Fn() -> String,
    /// Whether another VM shared the process, and its counts of clones.
    pub shared: &'a dyn Fn() -> bool,
    pub log: &'a dyn Fn(&str),
    next_poll_ns: u64,
    window: Option<Window>,
}

impl<'a> Profiler<'a> {
    pub fn new(
        vm: usize,
        args: &'a [String],
        folder: &'a Path,
        ask: &'a dyn Fn() -> String,
        shared: &'a dyn Fn() -> bool,
        log: &'a dyn Fn(&str),
    ) -> Self {
        Self {
            vm,
            args,
            folder,
            ask,
            shared,
            log,
            next_poll_ns: 0,
            window: None,
        }
    }

    /// Runs a turn, between the reads of the property and in the time of the
    /// window.
    pub fn turn<C: Clock>(
        &mut self,
        vm: &mut Vm<'_>,
        clock: &mut C,
        turn: impl FnOnce(&mut Vm<'_>, &mut C) -> Status,
    ) -> Status {
        let began = clock.now_ns();
        if began >= self.next_poll_ns {
            self.next_poll_ns = began.saturating_add(POLL_NS);
            let format = heap::host_io(|| Format::read(&(self.ask)()));
            if format != self.window.as_ref().map(|w| w.format) {
                self.close(vm, clock);
                self.open(vm, clock, format);
            }
        }
        let began = clock.now_ns();
        let status = turn(vm, clock);
        if let Some(window) = &mut self.window {
            window.busy_ns += clock.now_ns().saturating_sub(began);
        }
        status
    }

    /// The wait, no longer than to the next read of the property.
    pub fn until_poll(&self, wait: Wait) -> Wait {
        Wait {
            until_ns: Some(wait.until_ns.unwrap_or(u64::MAX).min(self.next_poll_ns)),
            ..wait
        }
    }

    fn open(&mut self, vm: &mut Vm<'_>, clock: &impl Clock, format: Option<Format>) {
        let Some(format) = format else {
            return;
        };
        let sample = match format {
            Format::Report => 0,
            Format::Folded(steps) => steps,
        };
        let counts = vm.start_profile(clock, sample).is_ok();
        if !counts {
            let line = || format!("profile vm={}: no memory to count, no file", self.vm);
            heap::host_io(|| (self.log)(&line()));
        }
        self.window = Some(Window {
            format,
            counts,
            began_ns: clock.now_ns(),
            busy_ns: 0,
        });
    }

    /// Ends the window, if one is open, and writes its report.
    pub fn close(&mut self, vm: &mut Vm<'_>, clock: &impl Clock) {
        let Some(window) = self.window.take().filter(|w| w.counts) else {
            return;
        };
        heap::host_io(|| {
            let wall = clock.now_ns().saturating_sub(window.began_ns);
            let head = format!(
                "profile vm={} args={:?} wall_ms={} busy_ms={} wait_ms={}",
                self.vm,
                self.args,
                wall / 1_000_000,
                window.busy_ns / 1_000_000,
                wall.saturating_sub(window.busy_ns) / 1_000_000
            );
            let (text, ending) = match window.format {
                Format::Report => (self.report(vm, clock, &head), "txt"),
                Format::Folded(_) => {
                    let mut text = String::new();
                    let _ = vm.write_folded(&mut text);
                    (text, "folded")
                }
            };
            let path = self.folder.join(format!("vm-{}.{ending}", self.vm));
            match fs::write(&path, text) {
                Ok(()) => (self.log)(&format!("{head} file={}", path.display())),
                Err(e) => (self.log)(&format!("{head}: cannot write {}: {e}", path.display())),
            }
        });
        vm.stop_profile();
    }

    fn report(&self, vm: &Vm<'_>, clock: &impl Clock, head: &str) -> String {
        let mut rows = String::new();
        let _ = vm.write_profile(clock, &mut rows);
        let shared = (self.shared)();
        let mut text = format!("{head}\n");
        for row in rows.lines() {
            let words: Vec<_> = row
                .split(' ')
                .filter(|w| !shared || !(w.starts_with("clones=") || w.starts_with("drops=")))
                .collect();
            let _ = writeln!(text, "{}", words.join(" "));
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use micro_vm::TURN_STEPS;

    use super::*;
    use crate::run::{AppHost, tests::app_host};

    const CALLS: &[u8] = include_bytes!("../../../../fixtures/bench/calls.agcb");

    /// Runs the program with a window from its turn 10 to its turn 30, and
    /// gives the steps of that time, the file and the log.
    fn window(format: &str, shared: bool) -> (u64, String, Vec<String>) {
        let name = format!("micro-profile-{}-{shared}", std::process::id());
        let folder = std::env::temp_dir().join(name + &format.replace(':', "-"));
        fs::create_dir_all(&folder).unwrap();
        let turn = Cell::new(0);
        let ask = || match turn.get() {
            10..30 => format.to_string(),
            _ => "off".to_string(),
        };
        let lines = std::cell::RefCell::new(Vec::new());
        let log = |line: &str| lines.borrow_mut().push(line.to_string());
        let shared = || shared;
        let args = ["a b".to_string()];
        let mut profiler = Profiler::new(2, &args, &folder, &ask, &shared, &log);
        let mut vm = Vm::load(CALLS).unwrap();
        let mut host = app_host(|_| {});
        let mut steps = [0; 2];
        loop {
            match turn.get() {
                10 => steps[0] = vm.steps(),
                30 => steps[1] = vm.steps(),
                _ => {}
            }
            profiler.next_poll_ns = 0;
            let run =
                |vm: &mut Vm<'_>, host: &mut AppHost<_>| micro_vm::Run::run(vm, host, TURN_STEPS);
            if let Status::Finished(_) = profiler.turn(&mut vm, &mut host, run) {
                break;
            }
            turn.set(turn.get() + 1);
        }
        assert!(turn.get() > 30);
        profiler.close(&mut vm, &host);
        let files: Vec<PathBuf> = fs::read_dir(&folder)
            .unwrap()
            .map(|f| f.unwrap().path())
            .collect();
        let [file] = files.as_slice() else {
            panic!("{files:?}")
        };
        let text = fs::read_to_string(file).unwrap();
        fs::remove_dir_all(&folder).unwrap();
        (steps[1] - steps[0], text, lines.into_inner())
    }

    #[test]
    fn a_window_of_a_running_vm_has_its_own_counts() {
        let (steps, report, log) = window("report", false);
        let mut rows = report.lines();
        let head = rows.next().unwrap();
        assert!(head.starts_with("profile vm=2 args=[\"a b\"] wall_ms="));
        assert!(rows.next().unwrap().contains(&format!(" steps={steps} ")));
        assert!(report.contains(" clones="));
        assert_eq!(log.len(), 1, "{log:?}");
        assert!(log[0].starts_with(head) && log[0].ends_with("vm-2.txt"));

        let (_, shared, _) = window("report", true);
        assert!(!shared.contains("clones=") && !shared.contains("drops="));

        let (steps, folded, _) = window("folded:1", false);
        let weights = folded.lines().map(|l| l.rsplit_once(' ').unwrap().1);
        let sum: u64 = weights.map(|w| w.parse::<u64>().unwrap()).sum();
        assert_eq!(sum, steps);
    }

    #[test]
    fn the_folder_is_of_the_app_id() {
        assert_eq!(
            folder(b"com.example.other\0\0"),
            Path::new("/sdcard/Android/data/com.example.other/files/profile")
        );
    }

    #[test]
    fn the_property_names_a_format() {
        assert_eq!(Format::read("report"), Some(Format::Report));
        assert_eq!(Format::read("folded"), Some(Format::Folded(1000)));
        assert_eq!(Format::read("folded:20"), Some(Format::Folded(20)));
        assert_eq!(Format::read("folded:0"), Some(Format::Folded(1000)));
        assert_eq!(Format::read("off"), None);
        assert_eq!(Format::read(""), None);
    }
}
