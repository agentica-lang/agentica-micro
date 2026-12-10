# Testing

The rules are in `AGENTS.md` ("Tests"). This file has the recipes. Tools that
a section names are written with the first code that needs them.

## Why the core is easy to test

The core does no I/O and owns no clock. Every outside thing is a seam where a
test puts a fake:

| Seam | In a test |
|---|---|
| the bytes of a program | a `.hex` fixture, or `testkit::agcb::Writer` |
| time, stdout, stderr, stdin | `testkit::FakeHost` (time moves only by `advance_to`) |
| waiting | the `wait` callback of `micro_vm::run_to_end` |
| memory | a counting allocator with a limit, installed in the test binary |
| the C VM | its goldens in `fixtures/conformance/` |

So a test needs no thread, socket, file outside `fixtures/`, real clock or
sleep. If a test needs one, the code is missing a port; fix the design.

`FakeHost` details: `wait_for(until_ns)` is the test's `wait` (it moves the
clock and fails the test after `max_waits` calls, so a VM that never progresses
cannot hang it); `with_stdin(bytes)` serves bytes then EOF;
`with_stdin_script(vec![Chunk, Pending, Eof, ...])` says exactly what each read
finds; `with_closed_stdout()` makes writes fail; the clock moves only through
`advance_to`.

## Tiers

| Tier | Where | Speed |
|---|---|---|
| unit: one module's rule | `#[cfg(test)]` in the file | microseconds |
| table: rows of fixtures | `crates/<x>/tests/*.rs` | milliseconds |
| architecture | `crates/tests/tests/architecture.rs` | tens of milliseconds |
| conformance | `crates/tests/tests/conformance.rs` | seconds in all |

`cargo test --workspace` runs all of them and must stay in seconds. A slow tier
(`#[ignore]` or a feature, run in CI only) is for stress and sweeps, and the PR
says so.

A `no_std` crate has no `std` in its unit tests; put a test that needs `std`
in `crates/<x>/tests/`.

## Fixtures

All fixture files are under `fixtures/` and are found from the workspace root,
so tests do not depend on the working directory.

**Format cases:** `fixtures/format/<area>/<case>.hex` and `<case>.expect`.

- `.hex`: hex bytes; `#` starts a comment; spaces and line breaks are free. A
  comment says what the bytes are. Keep each file to one reason to fail.
- `@name` in a `.hex` is a macro the test passes in: the header test defines
  `@magic`, `@format`, `@agentica` and `@header` from the constants of
  `version.rs`, so moving the pin touches no fixture that only needs a valid
  header. A row that tests a refusal of a specific value keeps the literal bytes
  (`format-5`, `format-7-garbage-after`, `agentica-other`); that duplicate is
  intended, and the row changes only if the pin moves onto its value.
  `ok-literal` holds the literal bytes of the pinned header, so a macro that
  builds the wrong header cannot hide: it is the one fixture to update when the
  pin moves.
- `.expect`: one line, the rendered result. The test decides the rendering and
  keeps it plain: `ok rest=0` or `err LOAD-TRUNCATED`.
- Name the file after the reason: `length-past-end`, `format-7-garbage-after`.

The test is a table:

```rust
check_cases(&hex_cases("format/header", &macros()), |case| render(&case.bytes));
```

`check_cases` runs every row and lists all that differ. It fails on an empty
table, and `hex_cases` fails on an `.expect` with no `.hex`. See
`crates/core/format/tests/header.rs`.

- Add a row: write the two files. No Rust changes.
- Run one row: `MICRO_CASE=format-5 cargo test -p micro-format --test header`.
- Change many results on purpose: `MICRO_BLESS=1 cargo test ...` writes the
  actual output into each `.expect` that differs (refused when `CI` is set).
  Read the `git diff` of the fixtures before you commit; a blessed diff you do
  not understand is a bug.

## Loader tests

Each rule of `docs/vm/08-loader-and-cli.md` §8 gets a row named after its
reason, as the C VM's `loader_test.c` does. Also:

- Truncation sweep: build a valid file with the writer, cut it at every byte,
  and require a `LOAD-*` error (never a panic, never `ok`).
- Mutation sweep: flip bytes of a valid file with a fixed-seed generator (a few
  lines in the testkit, no crate) and require `ok` or a `LOAD-*` error.
- Hostile counts: a length or count of `u32::MAX` must fail before it
  allocates.
- Round trip: what the writer writes, the reader reads back unchanged
  (`header_written_by_the_testkit_reads_back`).

## Opcode tests

A new opcode ships with rows in a table in `crates/core/vm/tests/`. A row is a
program built with the testkit (`Writer`, and the `Program` builder written with
the first opcode), a `FakeHost`, and the expected result: exit code,
diagnostic code, stdout. Required rows:

1. the normal result;
2. each error code the opcode can give (`RUNTIME-INTEGER-OVERFLOW`, index out of
   range, ...), with the span when it matters;
3. the edges: `i64` minimum and maximum, empty list, empty string;
4. a wrong tag, from a hand-made file: `RUNTIME-INTERNAL`, not a panic;
5. the step charge, where the opcode has one.

## Scheduler and timer tests

Use `run_to_end` with a `wait` that moves the fake clock:

```rust
run_to_end(&mut vm, &mut host, budget, |host, w| host.wait_for(w.until_ns))
```

A program that sleeps 3,600 s then prints finishes in microseconds, and the
test can assert that the clock reads exactly 3,600 s. `Err(Stuck)` is a wait for
nothing: assert it for a program that parks with no timer and no input.
`crates/core/vm/tests/run_to_end.rs` plays a scripted VM through it.

## Memory tests

`testkit` has a counting allocator (live bytes, total bytes ever allocated, an
optional limit, `available()`). A test binary installs it with
`#[global_allocator]`, and `FakeHost` reports `Memory` from it. The allocator
is written with the first code of `value`. Required rows for `value` and for
each new builtin that allocates:

1. a loop that grows a list, and one that doubles a string, in a tiny region (a
   few KiB), end with `RUNTIME-HEAP-LIMIT` and its exit code, the output before
   it intact;
2. the boundary: the exact size runs, one byte less fails;
3. after the error and the drop of the VM, live bytes are back to the start;
4. persistence is linear: run n and 2n iterations of `kept = kept.push(x)` and
   require that the total bytes allocated for 2n is under 2.5 times the total
   for n (a flat vector gives about 4). The same for `Map.put`. The counter is
   deterministic: no timing;
5. a million channels created and dropped are reclaimed (the table is empty,
   live bytes are back to the start), and a stale id after close and reuse is
   refused;
6. a list nested a million deep drops, compares and prints on a thread with a
   small stack (64 KiB); JSON nested past the depth limit gives its diagnostic.

The same program with a large limit must give the upstream result: the limit
changes whether a run ends, never its answer. The exact byte of the boundary
differs from the C VM's, so conformance checks only gross cases (the code, exit
70, and stdout a prefix of the unlimited run's).

## Conformance tier

The C VM's goldens are the contract. `fixtures/conformance/` holds, for each
fixture of the `core` profile of the pinned release:

- `<name>.agc` (the source, for reading),
- `<name>.agcb` (compiled by the pinned `agentica`),
- `<name>.expected` (the C VM's golden: `exit`, `code`, `steps`, `stdout`,
  `stderr`),
- `PROFILE`: the names that run, and for each skipped upstream fixture the
  reason (the builtin outside the profile).

`conformance.rs` runs every listed `.agcb` through `Vm` and `FakeHost` and
compares the five fields. A difference prints the fixture name and the field.
This is the differential tier: the golden is what the C VM printed, so a
difference is a bug here, or a bug there to report upstream. It needs no
`agentica` binary at test time, since the `.agcb` files are checked in.
Refreshing them is `references/upstream-sync.md`.

A fixture that reads stdin or sleeps uses `FakeHost` with the fixture's own
input and a `wait` that moves the clock.

## Do not

- Test private functions through `pub(crate)` holes; test through the public
  API of the crate so internals can change.
- Assert message text; assert the code.
- Add a test per input when a table row does it.
- Use `sleep`, `Instant::now`, the network or a path outside `fixtures/`.
- Edit a `.expect` or `.expected` to make a test pass without understanding the
  difference.
