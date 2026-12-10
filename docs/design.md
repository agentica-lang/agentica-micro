# Design

A small VM for Agentica bytecode (`.agcb`) on WASI, the browser, ESP32 and
Raspberry Pi Pico. The plan and the reasons for a second VM are in issue #1.
This file is the architecture the crates grow into. The code is built one
context at a time; `AGENTS.md` says what the rules are, and the tests under
`crates/tests/` enforce the ones that a machine can check.

## 1. Shape

One idea: the VM is a pure function from a program, a host and a budget to a
sequence of effects. Everything that touches the machine is behind a trait, so
the same core runs on four kinds of target and in a unit test with no I/O.

```text
              +-------------------------------------------+
  adapters    | native   wasi   browser   esp32   pico    |  one crate per target:
  (outside)   |   host impl + the entry point + the wait  |  they own the machine
              +--------------------+----------------------+
                                   | depend inward
              +--------------------v----------------------+
  core        |  vm  ->  builtins  ->  heap                |  no_std + alloc,
  (inside)    |   |          |                             |  no unsafe, no I/O,
              |   +-> format +-> ports (traits)            |  no clock, no threads
              +-------------------------------------------+
```

Hexagonal (ports and adapters) is used because there are four real adapters
and a fifth, the in-memory fake host of the tests. Bounded contexts are used
because the core has parts that change for different reasons (the file format,
the memory model, the library, the execution); each gets a crate and a small
public API. DDD stops there: no aggregates, repositories or service layers,
since nothing in a VM needs them.

## 2. Contexts

| Crate (folder) | Owns | Depends on |
|---|---|---|
| `micro-format` (`core/format`) | The `.agcb` file: header and versions, sections, the opcode list, the loader rules; the immutable `Program`. Codes `LOAD-*`. | nothing |
| `micro-heap` (`core/heap`) | Values, strings, lists, maps, the heap budget, the precise collector. | nothing |
| `micro-ports` (`core/ports`) | The traits the host implements: `Clock`, `Console` (stdout, stderr, stdin), later `Files`. No logic. | nothing |
| `micro-builtins` (`core/builtins`) | The `core` profile: each builtin by its upstream key and arity, JSON, the refusal of what is outside the profile (`PROFILE-*`). | heap, ports |
| `micro-vm` (`core/vm`) | Linking, the interpreter, steps, call frames, the cooperative scheduler and timers, limits, `RUNTIME-*` diagnostics. | format, heap, ports, builtins |
| `micro-native`, `micro-wasi`, `micro-browser`, `micro-esp32`, `micro-pico` (`adapters/*`) | One host per target and its entry point. | vm, ports |
| `micro-testkit` (`testkit`) | Test support: fixture tables, `FakeHost`, an `.agcb` writer. Std only. | ports |
| `micro-tests` (`tests`) | Tests that cross crates: the dependency rule, the conformance tier. | testkit, vm |

Why these cuts:

- `format` knows no values and no builtins. A file is checked for structure
  (counts, indexes, jump targets, the step rule) before any value exists, and
  the checks run without a heap. The builtin names of a file are resolved
  later, by the linker in `vm`, so `format` never imports `builtins`.
- `heap` knows no bytecode. The collector sees the roots through a visitor
  that `vm` implements, so a collector bug cannot depend on an opcode.
- `builtins` never calls the interpreter. A builtin that runs user code
  (`List.map`) is a state machine: each step returns `Done(value)`,
  `Fail(diagnostic)`, `Call(function, args)` or `Wait(...)`. This is how the
  C VM does it (`docs/vm/03-ir-and-bytecode.md` §4.3), and it is what lets a
  task block inside a callback with one stack and no threads.
- `interpreter` and `scheduler` stay in one crate (modules `interp` and
  `sched`). They share the roots and the task state, and nothing varies
  between them. Split only if the crate grows past review size.
- The `testkit` and `tests` crates are outside the core on purpose: they may
  use `std`, and `tests` needs both `vm` and `testkit`, which a dev-dependency
  of `vm` could not give without a cycle.

### Dependency rule

Arrows point inward: an adapter may use `vm` and `ports`; `vm` may use the
other core crates; `format`, `heap` and `ports` use nothing. Core crates have no
external dependencies, no `std`, and no `unsafe` (`#![forbid(unsafe_code)]`).
`crates/tests/tests/architecture.rs` checks the allowed edges, the two
attributes and that every crate folder is listed. CI builds `micro-vm` for
`thumbv6m-none-eabi`, a target with no `std`, so a stray `std::` fails the
build.

## 3. Ports

```text
Clock    now_ns() -> u64                monotonic
Console  write_stdout / write_stderr    bytes
         read_stdin(buf) -> Bytes(n) | Pending | Eof     never blocks
Files    (planned, after the first spike; absent on boards without a disk)
```

The core never waits. There is no `sleep` or `poll` port. `Clock` and `Console`
exist today; `Vm::run` and `Status` are the intended shape and land with the
interpreter. `Vm::run(host, budget)` runs until the turn budget ends, the program ends, or every task is
parked, and returns a status the adapter acts on:

```text
Status::Yielded                         budget used; call run again
Status::Waiting { until_ns, stdin }     nothing can run before this time or input
Status::Finished(exit)                  main returned, or a diagnostic ended it
```

The adapter owns the wait: `poll_oneoff` on WASI, `setTimeout` in the browser
(which cannot block), a light sleep on a board, `thread::sleep` on a desktop.
The tests own it too: on `Waiting { until_ns }` the test moves `FakeHost`'s
clock to `until_ns` and calls `run` again. So a program that sleeps for an hour
runs in microseconds, and a program that waits for nothing is reported as a
deadlock.

Timers are VM state: the scheduler keeps the deadlines and compares them with
`Clock::now_ns`. The host only says what time it is.

## 4. Data flow: `.agcb` to output

```text
bytes (.agcb, untrusted)
  -> format::decode          Reader (bounds checked), header and versions,
                             sections, structural rules   -> Program | LOAD-* error
  -> vm::Vm::load(program, limits)
                             link each (builtin key, arity) to a builtins entry
                             or a refusal; constants -> values; globals; entry
  -> loop (the adapter's, or the test's):
       vm.run(host, budget)
         scheduler picks a task -> interpreter runs a turn:
           STEP charges the budget (RUNTIME-STEP-LIMIT, yield at turn end)
           CALL_BUILTIN -> builtins::call(heap, host, args)
                            -> Done | Fail | Call | Wait
           safe points (STEP, calls): collect if the heap is over its mark
         -> Status
       Waiting -> the adapter waits, then calls run again
  -> Console writes (stdout, stderr) and the exit code
```

A `.agcb` is untrusted input. The loader follows the rules of the C VM
(`docs/vm/08-loader-and-cli.md` §8): counts are checked against the bytes left
before anything is allocated, and the load has a memory budget. After a file
loads, wrong tags and bounds are `RUNTIME-INTERNAL` values, not panics. The
lints `unwrap_used`, `expect_used`, `panic` and `indexing_slicing` are denied in
every core crate, so the compiler helps with this.

## 5. Decisions

- **Rust, `no_std` + alloc, no `unsafe` in the core.** The heap hands out
  `u32` handles into a table, not raw pointers. This costs some speed and
  gives a collector with no memory errors. If the spike shows it matters, an
  `unsafe` module in `heap` alone needs its own decision.
- **Precise GC that runs only at safe points.** Allocation never collects, so a
  builtin never loses a value in the middle of its work. The VM owns every
  root (registers, frames, globals, task queues, timers), which is what makes a
  simple mark and sweep enough and what the C VM's conservative collector
  cannot offer on wasm.
- **Limits, set by the adapter.** `max_steps` and a heap budget in bytes. A
  board gives a small budget; out of memory is a diagnostic with the same exit
  as the C VM's, not an abort.
- **A profile, not a subset by accident.** `core` is a table in `builtins`:
  Int, Float, String, List, Map, JSON, tasks, timers, stdio, later files. A
  builtin outside it is linked to a refusal and fails when called with
  `PROFILE-UNSUPPORTED-BUILTIN`: a program that never calls it still runs, and
  none gets a different answer.
- **One bytecode version at a time.** `FORMAT_VERSION` and `AGENTICA_VERSION`
  in `format/src/version.rs` are the pin to an upstream release. No
  compatibility code for older files (the C VM has none either).
- **Diagnostic codes are the interface.** `LOAD-*` (the file), `RUNTIME-*`
  (the same codes and meaning as the upstream goldens), `PROFILE-*` (only this
  VM). Tests assert codes and spans, never message text.
- **Pull model for waiting** (section 3): the one decision that makes the
  browser possible and the tests instant.

## 6. Test seams

Each seam below is a place where a test replaces the world, so the whole
suite is in-memory and deterministic (`AGENTS.md` has the rules, the
development skill's `references/testing.md` the recipes):

- bytes in: `.hex` fixtures and the `.agcb` writer of `testkit`, independent of
  the decoder;
- time and I/O: `FakeHost`;
- waiting: the test's own loop over `Status` (section 3);
- the heap: a stress mode that collects at every safe point, so a missing root
  fails at once (planned with the collector);
- the C VM: its goldens, run through the same `Vm` and `FakeHost` (the
  conformance tier).

## 7. Folder tree

```text
Cargo.toml, Cargo.lock, rust-toolchain.toml, clippy.toml
AGENTS.md
docs/design.md                 this file
.agents/skills/micro-development/
.github/workflows/ci.yml
crates/
  core/                        no_std + alloc, pure
    format/                    micro-format
    heap/                      micro-heap
    ports/                     micro-ports
    builtins/                  micro-builtins
    vm/                        micro-vm
  adapters/                    one crate per target: host + entry point
    native/  wasi/  browser/  esp32/  pico/
  testkit/                     micro-testkit (dev only)
  tests/                       micro-tests: architecture rules, conformance tier
fixtures/
  format/<area>/               <case>.hex + <case>.expect  (hand built)
  conformance/                 <name>.agcb + <name>.expected  (upstream goldens)
```

The two boards are members of the workspace while they are empty. When a board
gets its HAL crate and its toolchain (Xtensa for ESP32), it moves to a
workspace of its own under `adapters/<board>/`, with its own
`rust-toolchain.toml` and lock file, and the root `exclude` lists it. The core does not change.

## 8. Versions

The bytecode format is specified upstream: `docs/vm/03-ir-and-bytecode.md`
§4 (instructions, file format) and `docs/vm/08-loader-and-cli.md` §8
(loader rules) in `agentica-lang/agentica` at the pinned tag. A fuller spec,
`docs/vm/18-bytecode-format.md`, is being written on the upstream branch
`docs/bytecode-spec`; when it merges, this repo points to it. The format
version and the pinned release are in `version.rs`.

## 9. Out of scope

- A JIT. The interpreter is the only engine.
- Threads and a multi-core scheduler. One scheduler, one thread (the multicore rules
  of the C VM do not apply).
- TLS, TCP, HTTP, processes, `extern` native calls (FFI), the environment
  and sockets. They fail with `PROFILE-UNSUPPORTED-BUILTIN`.
- A compiler. The official `agentica compile` of the pinned release makes
  every `.agcb`; a compiler here may come later, if ever.
- Session loads (`run --session`) and the REPL.
- Reading more than one format version.
