//! The profile of a run (feature `profile`): what each function, opcode and
//! builtin did, and the stacks sampled every some steps. The turn loop calls
//! `before` and `count` around each instruction, and nothing else knows of
//! it. The rows are those of `AGENTICA_VM_TRACE=profile` in the C VM
//! (`vm/profile.c`); `docs/design.md` says where they differ.

use alloc::vec::Vec;
use core::fmt::{self, Write};

use micro_builtins::Builtin;
use micro_diag::{Code, Diagnostic};
use micro_format::{Instr, Op, Program};
use micro_ports::{Clock, Host, Memory};
use micro_value::clones_and_drops;

use super::{Flow, Frame, HEAP_MARGIN, Vm};

/// The most frames of a stack; a deeper one keeps its two ends around `...`.
const STACK_FRAMES: usize = 512;
/// The most distinct stacks. The weight of later ones goes to `[truncated]`.
const STACKS: usize = 8192;
/// The most rows of a kind.
const TOP: usize = 30;
const TOP_FILES: usize = 12;
const TOP_PAIRS: usize = 20;

#[derive(Clone, Copy, Default)]
struct FunctionCount {
    calls: u64,
    steps: u64,
}

#[derive(Clone, Copy, Default)]
struct BuiltinCount {
    calls: u64,
    ns: u64,
}

#[derive(Clone, Copy, Default)]
struct OpCount {
    count: u64,
    clones: u64,
    drops: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Place {
    Function(u32),
    /// The native frame of a builtin that calls a block.
    Builtin(u32),
    /// The frames that `STACK_FRAMES` leaves out.
    Cut,
}

struct Stack {
    places: Vec<Place>,
    weight: u64,
}

pub(super) struct Profile {
    began_ns: u64,
    functions: Vec<FunctionCount>,
    /// The steps of native loops, such as one per number of a range.
    native_steps: u64,
    builtins: Vec<BuiltinCount>,
    ops: Vec<OpCount>,
    /// By the number of the first opcode times the count of opcodes, plus that
    /// of the second.
    pairs: Vec<u64>,
    /// The instruction before in the running frame.
    last: Option<Op>,
    /// Steps between two samples, 0 for none, and those left to the next.
    every: u64,
    left: u64,
    /// In the order of their places.
    stacks: Vec<Stack>,
    /// The bytes of the places of all the stacks.
    held: usize,
    sample: Vec<Place>,
    truncated: u64,
}

pub(super) struct Before {
    instr: Instr,
    frames: usize,
    steps: u64,
    clones: usize,
    drops: usize,
    /// The time, for a builtin.
    ns: u64,
}

fn add(total: &mut u64, n: u64) {
    *total = total.saturating_add(n);
}

fn since(now: usize, before: usize) -> u64 {
    u64::try_from(now.wrapping_sub(before)).unwrap_or(u64::MAX)
}

fn at<T>(items: &[T], index: u32) -> Option<&T> {
    items.get(usize::try_from(index).ok()?)
}

fn at_mut<T>(items: &mut [T], index: u32) -> Option<&mut T> {
    items.get_mut(usize::try_from(index).ok()?)
}

fn zeros<T: Copy + Default>(n: usize) -> Result<Vec<T>, Diagnostic> {
    let mut items = Vec::new();
    items
        .try_reserve_exact(n)
        .map_err(|_| Diagnostic::new(Code::RuntimeHeapLimit))?;
    items.resize(n, T::default());
    Ok(items)
}

/// Every opcode, in the order of its number.
fn all_ops() -> impl Iterator<Item = Op> {
    (0..=u16::MAX).map_while(Op::from_u16)
}

impl Profile {
    fn new(program: &Program<'_>, began_ns: u64, every: u64) -> Result<Self, Diagnostic> {
        let mut sample = Vec::new();
        sample
            .try_reserve_exact(if every == 0 { 0 } else { STACK_FRAMES })
            .map_err(|_| Diagnostic::new(Code::RuntimeHeapLimit))?;
        let ops = all_ops().count();
        Ok(Self {
            began_ns,
            functions: zeros(program.functions.len())?,
            native_steps: 0,
            builtins: zeros(program.builtins.len())?,
            ops: zeros(ops)?,
            pairs: zeros(ops.saturating_mul(ops))?,
            last: None,
            every,
            left: every,
            stacks: Vec::new(),
            held: 0,
            sample,
            truncated: 0,
        })
    }

    fn called(&mut self, function: usize) {
        if let Some(row) = self.functions.get_mut(function) {
            add(&mut row.calls, 1);
        }
    }

    fn paired(&mut self, op: Op) {
        let Some(last) = self.last.replace(op) else {
            return;
        };
        let k = (last as usize)
            .saturating_mul(self.ops.len())
            .saturating_add(op as usize);
        if let Some(pair) = self.pairs.get_mut(k) {
            add(pair, 1);
        }
    }

    /// `ran` steps of the frame on top of `frames`.
    fn stepped(&mut self, program: &Program<'_>, frames: &[Frame], ran: u64, memory: &impl Memory) {
        let Some(top) = frames.last().filter(|_| ran != 0) else {
            return;
        };
        if top.native {
            add(&mut self.native_steps, ran);
        } else if let Some(row) = self.functions.get_mut(top.function) {
            add(&mut row.steps, ran);
        }
        if ran < self.left {
            self.left = self.left.saturating_sub(ran);
            return;
        }
        let over = ran.saturating_sub(self.left);
        if let (Some(more), Some(rest)) =
            (over.checked_div(self.every), over.checked_rem(self.every))
        {
            self.left = self.every.saturating_sub(rest);
            self.sample_stack(
                program,
                frames,
                more.saturating_add(1).saturating_mul(self.every),
                memory,
            );
        }
    }

    #[allow(
        clippy::disallowed_methods,
        reason = "`new` reserves STACK_FRAMES places and the stack list its slot"
    )]
    fn sample_stack(
        &mut self,
        program: &Program<'_>,
        frames: &[Frame],
        weight: u64,
        memory: &impl Memory,
    ) {
        let (head, tail) = if frames.len() > STACK_FRAMES {
            let head = STACK_FRAMES / 2;
            let kept = STACK_FRAMES.saturating_sub(head).saturating_sub(1);
            (head, frames.len().saturating_sub(kept))
        } else {
            (frames.len(), frames.len())
        };
        self.sample.clear();
        let mut caller = None;
        for (k, frame) in frames.iter().enumerate() {
            if k < head || k >= tail {
                self.sample.push(place(program, frame, caller));
            } else if k == head {
                self.sample.push(Place::Cut);
            }
            caller = Some(frame);
        }
        let key = self.sample.as_slice();
        match self
            .stacks
            .binary_search_by(|s| s.places.as_slice().cmp(key))
        {
            Ok(found) => {
                if let Some(stack) = self.stacks.get_mut(found) {
                    add(&mut stack.weight, weight);
                }
            }
            Err(slot) => {
                let mut places = Vec::new();
                if self.stacks.len() >= STACKS
                    || !has_room(&self.stacks, self.held, key.len(), memory)
                    || self.stacks.try_reserve(1).is_err()
                    || places.try_reserve_exact(key.len()).is_err()
                {
                    add(&mut self.truncated, weight);
                    return;
                }
                places.extend_from_slice(key);
                self.held = self.held.saturating_add(size_of_val(key));
                self.stacks.insert(slot, Stack { places, weight });
            }
        }
    }
}

/// Whether one more stack of `places` leaves the program at least as much free
/// heap as all the stacks hold.
fn has_room(stacks: &Vec<Stack>, held: usize, places: usize, memory: &impl Memory) -> bool {
    let list = |slots: usize| slots.saturating_mul(size_of::<Stack>());
    let longer = if stacks.len() == stacks.capacity() {
        list(stacks.len().saturating_mul(2).max(4))
    } else {
        0
    };
    let more = places
        .saturating_mul(size_of::<Place>())
        .saturating_add(longer);
    let all = held
        .saturating_add(list(stacks.capacity()))
        .saturating_add(more);
    memory.available() >= all.saturating_add(more).saturating_add(HEAP_MARGIN)
}

/// A native frame sits on the frame whose `CALL_BUILTIN` started it, and the
/// pc of that one is just past the call.
fn place(program: &Program<'_>, frame: &Frame, caller: Option<&Frame>) -> Place {
    if !frame.native {
        return Place::Function(u32::try_from(frame.function).unwrap_or(u32::MAX));
    }
    let call = caller.and_then(|c| {
        let function = program.functions.get(c.function)?;
        function.instruction(c.pc.checked_sub(1)?)
    });
    Place::Builtin(call.map_or(u32::MAX, |i| i.bx()))
}

impl Vm<'_> {
    /// Counts from here on. A stack is kept every `sample` steps, or none
    /// with 0.
    pub fn start_profile(&mut self, clock: &impl Clock, sample: u64) -> Result<(), Diagnostic> {
        self.profile = Some(Profile::new(&self.program, clock.now_ns(), sample)?);
        Ok(())
    }

    /// Counts no more and forgets the counts.
    pub fn stop_profile(&mut self) {
        self.profile = None;
    }

    /// The first frame of a task is entered by no instruction. A task that
    /// ran before is past its first one.
    pub(super) fn count_turn_start(&mut self) {
        let Some(profile) = &mut self.profile else {
            return;
        };
        profile.last = None;
        if let [first] = self.state.frames.as_slice()
            && first.pc == 0
        {
            profile.called(first.function);
        }
    }

    /// The state before the instruction that runs next.
    pub(super) fn before(&self, clock: &impl Clock) -> Option<Before> {
        self.profile.as_ref()?;
        let top = self.state.frames.last()?;
        let instr = self
            .program
            .functions
            .get(top.function)?
            .instruction(top.pc)?;
        let (clones, drops) = clones_and_drops();
        Some(Before {
            instr,
            frames: self.state.frames.len(),
            steps: self.meter.steps,
            clones,
            drops,
            ns: if instr.op == Op::CallBuiltin {
                clock.now_ns()
            } else {
                0
            },
        })
    }

    pub(super) fn count<H: Host>(
        &mut self,
        before: Option<Before>,
        outcome: &Result<Flow, Diagnostic>,
        host: &H,
    ) {
        let (Some(before), Some(profile)) = (before, &mut self.profile) else {
            return;
        };
        let op = before.instr.op;
        // A call that waits runs again, and counts once: when it ends. It has
        // no pair then, because another turn began.
        let ended = u64::from(!matches!(outcome, Ok(Flow::Wait | Flow::Park)));
        profile.paired(op);
        if let Some(row) = profile.ops.get_mut(op as usize) {
            let (clones, drops) = clones_and_drops();
            add(&mut row.count, ended);
            add(&mut row.clones, since(clones, before.clones));
            add(&mut row.drops, since(drops, before.drops));
        }
        let builtin = (op == Op::CallBuiltin).then(|| before.instr.bx());
        if let Some(row) = builtin.and_then(|k| at_mut(&mut profile.builtins, k)) {
            add(&mut row.calls, ended);
            add(&mut row.ns, host.now_ns().saturating_sub(before.ns));
        }
        let frames = self.state.frames.as_slice();
        // Any other instruction steps in the pass of a native loop, which has
        // already entered its block.
        let running = match frames.split_last() {
            Some((block, under)) if op != Op::Step && !block.native => under,
            _ => frames,
        };
        profile.stepped(
            &self.program,
            running,
            self.meter.steps.saturating_sub(before.steps),
            host,
        );
        // Only a call leaves a frame at its first instruction: that one is a
        // `STEP`, before the head of any loop.
        let entered = frames.last().filter(|top| top.pc == 0 && !top.native);
        if let Some(top) = entered {
            profile.called(top.function);
        }
        // A native loop with no pass has left its frame by now.
        let looped = matches!(
            builtin.and_then(|k| at(&self.links, k)),
            Some(Some(Builtin::Native(_)))
        );
        if entered.is_some() || looped || frames.len() != before.frames {
            profile.last = None;
        }
    }

    /// The report, a row a line; nothing when the profile did not start.
    pub fn write_profile(&self, clock: &impl Clock, out: &mut impl Write) -> fmt::Result {
        let Some(profile) = &self.profile else {
            return Ok(());
        };
        let program = &self.program;
        let sum = |counts: &mut dyn Iterator<Item = u64>| counts.fold(0, u64::saturating_add);
        let functions = &profile.functions;
        let builtins = &profile.builtins;
        let ops = &profile.ops;
        writeln!(
            out,
            "profile total wall_ms={} steps={} calls={} builtin_calls={} builtin_ms={} clones={} drops={}",
            clock.now_ns().saturating_sub(profile.began_ns) / 1_000_000,
            sum(&mut functions.iter().map(|f| f.steps)).saturating_add(profile.native_steps),
            sum(&mut functions.iter().map(|f| f.calls)),
            sum(&mut builtins.iter().map(|b| b.calls)),
            sum(&mut builtins.iter().map(|b| b.ns)) / 1_000_000,
            sum(&mut ops.iter().map(|o| o.clones)),
            sum(&mut ops.iter().map(|o| o.drops)),
        )?;
        // The place after the last function is that of the native loops.
        let steps = |k: usize| match functions.get(k) {
            Some(f) => (f.steps, 0),
            None => (profile.native_steps, 0),
        };
        for k in ranked(functions.len().saturating_add(1), steps).take(TOP) {
            let (Some(row), Some(function)) = (functions.get(k), program.functions.get(k)) else {
                writeln!(
                    out,
                    "profile fn calls=0 steps={} name=<native>",
                    profile.native_steps
                )?;
                continue;
            };
            let (file, line) = defined_at(program, function.span);
            writeln!(
                out,
                "profile fn calls={} steps={} name={} at={file}:{line}",
                row.calls, row.steps, function.name
            )?;
        }
        let in_file = |file: usize| {
            let mut total = FunctionCount::default();
            for (function, row) in program.functions.iter().zip(functions) {
                let source = at(&program.spans, function.span).map(|s| usize::try_from(s.source));
                if source == Some(Ok(file)) {
                    add(&mut total.calls, row.calls);
                    add(&mut total.steps, row.steps);
                }
            }
            total
        };
        for k in ranked(program.sources.len(), |k| (in_file(k).steps, 0)).take(TOP_FILES) {
            let FunctionCount { calls, steps } = in_file(k);
            let name = program.sources.get(k).map_or("?", |s| file_name(s.name));
            writeln!(out, "profile file calls={calls} steps={steps} name={name}")?;
        }
        let time = |k: usize| builtins.get(k).map_or((0, 0), |b| (b.ns, b.calls));
        for k in ranked(builtins.len(), time).take(TOP) {
            let (ns, calls) = time(k);
            let name = program.builtins.get(k).map_or("?", |b| shown_name(b.key));
            writeln!(
                out,
                "profile builtin calls={calls} us={} name={name}",
                ns / 1000
            )?;
        }
        let instructions = sum(&mut ops.iter().map(|o| o.count));
        writeln!(out, "profile events instructions={instructions}")?;
        let count = |k: usize| (ops.get(k).map_or(0, |o| o.count), 0);
        for k in ranked(ops.len(), count) {
            let (Some(row), Some(op)) = (ops.get(k), all_ops().nth(k)) else {
                continue;
            };
            writeln!(
                out,
                "profile op count={} share={} clones={} drops={} name={}",
                row.count,
                Share(row.count, instructions),
                row.clones,
                row.drops,
                Name(op)
            )?;
        }
        let pairs = &profile.pairs;
        let all = sum(&mut pairs.iter().copied());
        let times = |k: usize| (pairs.get(k).copied().unwrap_or(0), 0);
        for k in ranked(pairs.len(), times).take(TOP_PAIRS) {
            let op = |n: Option<usize>| n.and_then(|n| all_ops().nth(n));
            let (Some(first), Some(then)) =
                (op(k.checked_div(ops.len())), op(k.checked_rem(ops.len())))
            else {
                continue;
            };
            let (count, _) = times(k);
            writeln!(
                out,
                "profile pair count={count} share={} first={} then={}",
                Share(count, all),
                Name(first),
                Name(then)
            )?;
        }
        Ok(())
    }

    /// The sampled stacks for a flame graph: the frames of one, outermost
    /// first and joined by `;`, then its weight in steps.
    pub fn write_folded(&self, out: &mut impl Write) -> fmt::Result {
        let Some(profile) = &self.profile else {
            return Ok(());
        };
        for stack in &profile.stacks {
            for (k, place) in stack.places.iter().enumerate() {
                if k != 0 {
                    out.write_char(';')?;
                }
                self.write_place(*place, out)?;
            }
            writeln!(out, " {}", stack.weight)?;
        }
        if profile.truncated != 0 {
            writeln!(out, "[truncated] {}", profile.truncated)?;
        }
        Ok(())
    }

    fn write_place(&self, place: Place, out: &mut impl Write) -> fmt::Result {
        match place {
            Place::Function(k) => {
                let Some(function) = at(&self.program.functions, k) else {
                    return out.write_char('?');
                };
                write_frame_text(function.name, out)?;
                if ["block@", "lambda@"]
                    .iter()
                    .any(|word| function.name.starts_with(word))
                {
                    return Ok(());
                }
                let (file, line) = defined_at(&self.program, function.span);
                out.write_char('@')?;
                write_frame_text(file, out)?;
                write!(out, ":{line}")
            }
            Place::Builtin(k) => {
                let name = at(&self.program.builtins, k).map_or("<native>", |b| shown_name(b.key));
                write_frame_text(name, out)
            }
            Place::Cut => out.write_str("..."),
        }
    }
}

/// The indexes below `n` whose key is not zero, the largest key first and the
/// lower index first among equal ones. It looks for each one in turn, because
/// a sort would need memory at the end of a run.
fn ranked(n: usize, key: impl Fn(usize) -> (u64, u64)) -> impl Iterator<Item = usize> {
    let mut last: Option<((u64, u64), usize)> = None;
    core::iter::from_fn(move || {
        let mut best: Option<((u64, u64), usize)> = None;
        for k in 0..n {
            let found = key(k);
            let is_after = last.is_none_or(|(at, j)| found < at || (found == at && k > j));
            if found != (0, 0) && is_after && best.is_none_or(|(most, _)| found > most) {
                best = Some((found, k));
            }
        }
        last = best;
        best.map(|(_, k)| k)
    })
}

fn file_name(name: &str) -> &str {
    name.strip_prefix("./").unwrap_or(name)
}

fn defined_at<'a>(program: &Program<'a>, span: u32) -> (&'a str, u32) {
    at(&program.spans, span)
        .and_then(|s| {
            Some((
                file_name(at(&program.sources, s.source)?.name),
                s.start_line,
            ))
        })
        .unwrap_or(("?", 0))
}

/// The name of the catalog for a key of the file, as the C VM shows it: a
/// variant for Bytes has its own key, with `.bytes` after the name.
fn shown_name(key: &str) -> &str {
    match key {
        "String.interpolated.bytes" => "String.bytes",
        "Bytes.concat.parts" => "Bytes.concat",
        _ => key
            .strip_suffix(".bytes")
            .filter(|name| name.starts_with("__") || name.contains('.'))
            .unwrap_or(key),
    }
}

/// A part of a total, in percent with two decimals.
struct Share(u64, u64);

impl fmt::Display for Share {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let share = self
            .0
            .saturating_mul(10_000)
            .saturating_add(self.1 / 2)
            .checked_div(self.1)
            .unwrap_or(0);
        write!(out, "{}.{:02}", share / 100, share % 100)
    }
}

/// `CallBuiltin` as `call-builtin`, the spelling of `--dump-ir`.
struct Name(Op);

impl fmt::Display for Name {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        struct Kebab<'a, 'b>(&'a mut fmt::Formatter<'b>, bool);
        impl Write for Kebab<'_, '_> {
            fn write_str(&mut self, text: &str) -> fmt::Result {
                for c in text.chars() {
                    if c.is_ascii_uppercase() && self.1 {
                        self.0.write_char('-')?;
                    }
                    self.1 = true;
                    self.0.write_char(c.to_ascii_lowercase())?;
                }
                Ok(())
            }
        }
        write!(Kebab(out, false), "{:?}", self.0)
    }
}

/// `;` parts two frames and a line ends a stack, so those are `%XX` in a name.
fn write_frame_text(text: &str, out: &mut impl Write) -> fmt::Result {
    for c in text.chars() {
        if matches!(c, ';' | '%') || c.is_ascii_control() {
            write!(out, "%{:02X}", u32::from(c))?;
        } else {
            out.write_char(c)?;
        }
    }
    Ok(())
}
