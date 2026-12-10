# Design

A small VM for Agentica bytecode (`.agcb`) on WASI, the browser, ESP32 and
Raspberry Pi Pico. The plan and the reasons for a second VM are in issue #1.
This file is the architecture. `AGENTS.md` has the rules, and
`crates/tests/tests/architecture.rs` enforces the ones a machine can check.

A crate folder is created with its first code. A crate with no code is not a
workspace member, so the tree in section 9 lists crates that do not exist yet.

## 1. Shape

The VM is a pure function from a program, a host and a budget to a series of
effects. Everything that touches the machine is behind a trait, so the same
core runs on four kinds of target and in a unit test with no I/O.

```text
  adapters    native   wasi   browser   esp32   pico
  (outside)   one crate per target: a host, an entry point, the wait
                          |
                          | depend inward
                          v
  core        vm --> builtins --> value --+
  (inside)     |         |                +--> diag
               +--> format ----------------+
               +--> ports (traits)
              no_std + alloc, no unsafe, no I/O, no clock, no threads
```

Hexagonal (ports and adapters) is used because there are four real adapters
and a fifth, the in-memory fake host of the tests. Bounded contexts are used
because the core has parts that change for different reasons: the file
format, the values, the library and the execution. Each gets a crate and a
small public API. DDD stops there: no aggregates, repositories or service
layers, since nothing in a VM needs them.

## 2. Contexts

| Crate (folder) | Owns | Depends on |
|---|---|---|
| `micro-diag` (`core/diag`) | Every stable diagnostic code (`Code`, one list) and the `Diagnostic` type (code, optional span). | nothing |
| `micro-format` (`core/format`) | The `.agcb` file: header and versions, sections, the opcode list, the loader rules, the immutable `Program`. | diag |
| `micro-ports` (`core/ports`) | The traits the host implements: `Clock`, `Console` (stdout, stderr, stdin), `Memory`, `Files`. No logic. | nothing |
| `micro-value` (`core/value`) | Values: `Rc` payloads, persistent `List` and `Map`, iterative drop and traversal. No collector (section 5). | diag |
| `micro-builtins` (`core/builtins`) | The `core` profile: each builtin by its upstream key and arity, JSON, the refusal of what is outside the profile. | value, diag, ports |
| `micro-vm` (`core/vm`) | `Vm::load`, linking, the interpreter, steps, frames, the scheduler, timers, the resource table, limits, `run_to_end`. | format, value, diag, ports, builtins |
| `micro-native`, `micro-wasi`, `micro-browser`, `micro-esp32`, `micro-pico` (`adapters/*`) | One host per target, its entry point, its wait, its memory region. | vm, ports |
| `micro-testkit` (`testkit`) | Test support: fixture tables, `FakeHost`, an `.agcb` writer. Std only. | ports |
| `micro-tests` (`tests`) | Tests that cross crates: the dependency rule, the conformance tier. | testkit, vm |

Why these cuts:

- `format` knows no values and no builtins. A file is checked for structure
  (counts, indexes, jump targets, the step rule) before any value exists, and
  the checks run without a value. The builtin names of a file are resolved
  afterwards, by the linker in `vm`, so `format` never imports `builtins`.
- `value` knows no bytecode and no host. Memory is its only subject.
- `builtins` never calls the interpreter. A builtin that runs user code
  (`List.map`) is a state machine: each step returns `Done(value)`,
  `Fail(diagnostic)`, `Call(function, args)` or `Wait(...)`. The C VM does the
  same (`docs/vm/03-ir-and-bytecode.md` §4.3), and it lets a task block inside
  a callback with one stack and no threads.
- `diag` is its own small crate because `builtins` and `vm` both return
  diagnostics, `builtins` may not depend on `vm`, and putting the type in
  `value` would make the values crate own an error domain. A crate of one
  type is cheaper than a wrong edge. It is also the one home of the codes: a
  macro makes the enum, `ALL` and `as_str` from one list, so a code is one
  line and cannot be spelled two ways. Codes owned by each context as
  constants were rejected: `RUNTIME-HEAP-LIMIT` and the other shared codes need
  one owner anyway, and the goldens' vocabulary is one list.
- `Vm::load(bytes)` wraps `format`. An adapter calls `micro-vm` and
  `micro-ports` and nothing else; `vm` re-exports `Diagnostic` and `LoadError`
  for it. The test enforces that an adapter has no edge to `format`.
- The interpreter and the scheduler stay in one crate (modules `interp` and
  `sched`). They share the task state and nothing varies between them. Split
  only if the crate outgrows review size.
- `testkit` and `tests` are outside the core on purpose: they may use `std`,
  and `tests` needs both `vm` and `testkit`, which a dev-dependency of `vm`
  could not give without a cycle.

### Dependency rule

Arrows point inward: an adapter may use `vm` and `ports`; `vm` may use the other
core crates; `diag` and `ports` use nothing of the workspace. Core crates have
no external dependencies, no `std`, no `unsafe`, no build script and no proc
macro. A core crate and an adapter may dev-depend on `micro-testkit` and on
nothing else of the workspace.

The test reads the real graph from `cargo tree` (normal, build and dev edges,
transitive too), so every way of writing a dependency is seen. It also checks
that each core `lib.rs` has `#![no_std]` and `#![forbid(unsafe_code)]` as a
whole line, that each core manifest uses the workspace lints, and that every
crate folder under `crates/` is a member. CI builds `micro-vm` for
`thumbv6m-none-eabi`, a target with no `std`, so a stray `std::` fails there.

## 3. Ports

```text
Clock    now_ns() -> u64                monotonic
Console  write_stdout / write_stderr    bytes, -> Result<(), WriteError>
         read_stdin(buf) -> Bytes(n >= 1) | Pending | Eof    never blocks
Memory   available() -> usize           bytes left in the region (section 5)
Files    where the target has a disk (issue #1)
```

`Memory` and `Files` are added to the crate with their first user.

The core never waits, so there is no `sleep` or `poll` port. `Vm::run(host,
budget)` (`Vm` implements the `Run` trait with its first interpreter step) runs
until the turn budget ends, the program ends, or every task is
parked, and returns a status the adapter acts on:

```text
Status::Yielded                      the budget is used; call run again
Status::Waiting(Wait)                nothing runs before until_ns or input
Status::Finished(Exit)               main returned, or a diagnostic ended it
```

`run_to_end(vm, host, budget, wait)` in `micro-vm` is the one loop over this
status. The `wait` callback is the one place that waits: `poll_oneoff` on WASI,
a light sleep on a board, `thread::sleep` on a desktop. In the browser, which
cannot block, the adapter does not use the loop: it runs one turn, and on
`Waiting` it schedules the next turn with `setTimeout`. In a test the callback
moves the clock of `FakeHost` to `until_ns` (`FakeHost::wait_for`, which also
fails the test after too many waits, so a VM that never progresses cannot hang
it). A program that sleeps for an hour
runs in microseconds, and a wait for nothing (no deadline, no input) is
`Err(Stuck)`.

Timers are VM state: the scheduler keeps the deadlines and compares them with
`Clock::now_ns`. The host only says what time it is.

## 4. Data flow: `.agcb` to output

```text
bytes (.agcb, untrusted)
  -> Vm::load(bytes)
       format: Reader (bounds checked), header and versions, sections,
               structural rules            -> Program | LoadError (LOAD-*)
       vm:     link each (builtin key, arity) to a builtins entry or a
               refusal; constants -> values; globals; the entry
  -> the adapter's loop, or the test's (run_to_end):
       vm.run(host, budget)
         scheduler picks a task -> interpreter runs a turn:
           STEP charges the budget (RUNTIME-STEP-LIMIT; the turn ends)
           CALL_BUILTIN -> builtins::call(args, host) -> Done|Fail|Call|Wait
           a big allocation asks Memory first (RUNTIME-HEAP-LIMIT)
         -> Status
       Waiting -> the adapter waits, then calls run again
  -> Console writes (stdout, stderr) and the exit code
```

A `.agcb` is untrusted input. The loader follows the rules of the C VM
(`docs/vm/08-loader-and-cli.md` §8): counts are checked against the bytes left
before anything is allocated, and the load asks `Memory` before it allocates
what a file's counts imply. After a file
loads, a wrong tag or bound is a `RUNTIME-INTERNAL` value, not a panic. The
lints `unwrap_used`, `expect_used`, `panic`, `indexing_slicing`,
`arithmetic_side_effects`, `cast_possible_truncation`, `unreachable`, `todo`
and `unimplemented` are denied in every core crate, and release builds keep
`overflow-checks`.

## 5. Memory

There is no tracing collector.

- **Values are immutable, so they cannot form a cycle.** A value is an enum
  whose payloads are `alloc::rc::Rc` (`Rc<str>`, list and map nodes, ...).
  Counting frees each value when its last owner goes: no roots, no safe
  points, no pause. It is `Rc`, not `Arc`: one scheduler, one thread.
- **`List` and `Map` are persistent structures**, like the C VM's 32-way trie
  (`docs/vm/17-lists.md`): an update copies the path from the root to the
  changed leaf and shares the rest, so it costs O(log n) bytes. This is the
  design because the VM cannot rely on a sole owner: `kept = kept.push(x)`
  copies `kept` into a call window, so the count is 2 while the push runs, and
  a flat vector would copy the whole list each time (O(n²) for a loop).
  `Rc::make_mut` is an optimization on top: a node that this owner holds alone
  is updated in place. Correctness never depends on it.
- **Mutable runtime resources are not values.** Channels, tasks and, with
  ATS, tables live in a resource table in `vm`. An id is an index plus a
  generation, so an id kept after its slot was freed and reused never reaches
  the new resource: the lookup fails with a diagnostic. A value that names a
  resource holds a handle, an `Rc` token. When the last copy of the handle
  drops, the token's drop puts the id on a free queue (a shared list that the
  table reads), and the VM frees the entry at the next turn boundary, so a
  resource lives as long as a handle does, not only until it is closed. A
  closed resource is freed at once. A running task is owned by the scheduler
  until it ends; when it ends, its result stays in the entry while a handle
  lives (awaited or not) and is dropped at once if none does. The one leak: a
  channel whose own buffer holds its own handle keeps itself alive. It is
  documented, and the heap limit bounds it.
- **The allocator is the counter.** There is no per-value budget handle. Each
  target reserves one fixed region at start, and its allocator knows how many
  bytes are live. On a board it is a global allocator over a static array; on
  a hosted target it is the system allocator wrapped in a counting allocator
  with a limit. Both live in the adapter, where `unsafe` is allowed. A drop
  frees by itself through `dealloc`, so nothing is credited by hand. The size of
  the region is the target's `--max-heap`.
- **Ask before a big allocation.** Big buffers (a string being built, a list
  chunk) grow with `try_reserve`, which asks the real allocator and returns an
  error instead of aborting, so fragmentation is seen too. A failure ends the
  run with `RUNTIME-HEAP-LIMIT` (the code and exit 70 of the C VM,
  `docs/vm/05-values-execution-builtins.md` §6.3), never a crash. Small nodes
  (`Rc::new`) cannot fail softly: Rust aborts. So at each `STEP` the VM reads
  `Memory::available()` and ends the run when it is below a margin, which is
  larger than what one instruction can allocate without asking. If a test shows
  a first-fit list failing small requests despite the margin, a size-class
  pool for small nodes removes the case.
- **A simple allocator first.** First-fit with a free list is enough to start;
  it is the adapter's choice behind `GlobalAlloc`. Size-class pools come only
  if a measurement shows fragmentation.
- **Deep values never recurse.** Drop, equality, printing, hashing and JSON
  encoding use an explicit stack in `value`; JSON decoding and any other
  walk that cannot be iterative stop at a depth limit with a diagnostic. The
  small stack of a board is the reason. Drop moves the children out with
  `Option::take` or `mem::take` onto a work list and continues only for
  children this owner holds alone (`Rc::try_unwrap`). The list grows with
  `try_reserve`; if that fails (only at the limit, where the run is ending), the
  remaining children are forgotten, never dropped recursively and never an
  abort. The output of a print is built with `try_reserve` too.
- **No raw mutable buffer** reaches a program. A buffer a program can write in
  place would be a language change, decided upstream.
- **The boundary differs from the C VM's.** The C VM counts its own bytes;
  this VM counts what the allocator says, so the byte at which
  `RUNTIME-HEAP-LIMIT` happens is different. The conformance tier checks only
  the gross cases (a run over a limit ends with the code and exit 70, and its
  stdout is a prefix of the unlimited run's). The exact boundary is tested here,
  with the allocator of the tests.

How tests exercise memory. `testkit` has a counting allocator (live bytes,
total bytes ever allocated, an optional limit, `available()`), installed in a
test binary with `#[global_allocator]`; `FakeHost` reports `Memory` from it. A
test gives the VM a tiny region (a few KiB) and checks:

- a loop that grows a list, and one that doubles a string, end with
  `RUNTIME-HEAP-LIMIT` and its exit code, the output before it intact;
- the boundary: a value that fits exactly runs, and one byte less fails;
- after the error and the drop of the VM, live bytes are back to the start,
  so nothing leaked;
- persistence is linear: 10,000 `kept = kept.push(x)` allocate O(n) bytes in
  total, not O(n²). The test runs n and 2n pushes and requires that the total
  bytes allocated for 2n is under 2.5 times the total for n; a flat vector gives
  about 4. The same for `Map.put`. The counter is deterministic, so the test
  does not time anything;
- a million channels created and dropped are reclaimed: the table is empty and
  live bytes return to the start; a stale id after close and reuse is refused;
- a list nested a million deep drops, compares and prints on a thread with a
  small stack, and JSON nested past the depth limit gives its diagnostic.

## 6. Decisions

- **Rust, `no_std` + alloc, no `unsafe` in the core.** The values need no
  pointer tricks. If the spike shows that speed or size needs `unsafe`, one
  module of `value` takes it, with its own decision recorded.
- **Limits, set by the adapter.** `max_steps` and the heap region. A board
  gives a small region; running out is a diagnostic, not an abort.
- **A profile, not a subset by accident.** `core` is a table in `builtins`:
  Int, Float, String, List, Map, JSON, tasks, timers, stdio, and files where
  the target has them. A
  builtin outside it is linked to a refusal and fails when called with
  `PROFILE-UNSUPPORTED-BUILTIN`. A program that never calls it still runs, and
  no program gets a different answer.
- **One bytecode version at a time.** `FORMAT_VERSION` and `AGENTICA_VERSION`
  in `format/src/version.rs` pin an upstream release, and a file from another
  release is refused. No code reads older files, as in the C VM.
- **Diagnostic codes are the interface.** `LOAD-*` (the file), `RUNTIME-*`
  (the codes and meaning of the upstream goldens), `PROFILE-*` (only this VM).
  Tests assert codes and spans, never message text.
- **A pull model for waiting** (section 3): it makes the browser possible and
  the tests instant.

## 7. Test seams

Each seam is a place where a test replaces the world, so the suite is
in-memory and deterministic (`AGENTS.md` has the rules, the skill's
`references/testing.md` the recipes):

- bytes in: `.hex` fixtures and the `.agcb` writer of `testkit`, independent of
  the decoder;
- time and I/O: `FakeHost`, with a scripted stdin and closable stdout;
- waiting: the `wait` callback of `run_to_end`;
- memory: the limit as a parameter (section 5);
- the C VM: its goldens, run through the same `Vm` and `FakeHost` (the
  conformance tier).

## 8. Versions

The bytecode format is specified upstream in `docs/vm/18-bytecode-format.md`
of `agentica-lang/agentica` (upstream PR #2228, branch `docs/bytecode-spec`;
until it is in the upstream master, `docs/vm/03-ir-and-bytecode.md` §4 and
`docs/vm/08-loader-and-cli.md` §8 hold the same facts). Its section 18.1 says
when the format version and the Agentica version change, and that a reader
accepts a file only when both match. `format/src/version.rs` holds the two
values this VM reads.

## 9. Folder tree

```text
Cargo.toml, Cargo.lock, rust-toolchain.toml, clippy.toml
AGENTS.md
docs/design.md                 this file
.agents/skills/micro-development/
.github/workflows/ci.yml
crates/
  core/                        no_std + alloc, pure
    diag/                      micro-diag
    format/                    micro-format
    ports/                     micro-ports
    value/                     micro-value
    builtins/                  micro-builtins
    vm/                        micro-vm
  adapters/                    one crate per target: host + entry point
    native/  wasi/  browser/  esp32/  pico/
  testkit/                     micro-testkit (dev only)
  tests/                       micro-tests: architecture rules, conformance
fixtures/
  format/<area>/               <case>.hex + <case>.expect  (hand built)
  conformance/                 <name>.agcb + <name>.expected  (upstream goldens)
```

When a board gets its HAL crate and its toolchain (Xtensa for ESP32), it
becomes a workspace of its own under `adapters/<board>/`, with its own
`rust-toolchain.toml` and lock file, and the root `exclude` lists it. The core
does not change.

## 10. Out of scope

- A JIT. The interpreter is the only engine.
- Threads and a multi-core scheduler. One scheduler, one thread; the multicore
  rules of the C VM do not apply.
- TLS, TCP, HTTP, processes, `extern` native calls (FFI), the environment and
  sockets. They fail with `PROFILE-UNSUPPORTED-BUILTIN`.
- A compiler. The official `agentica compile` of the pinned release makes
  every `.agcb`.
- Session loads (`run --session`) and the REPL.
- Reading more than one format version.
