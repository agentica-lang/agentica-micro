# Testing

The rules are in `AGENTS.md` ("Tests"). This file has the recipes. A section
marked (planned) describes a tool that lands with the code it tests.

## Why the core is easy to test

The core does no I/O and owns no clock. Every outside thing is a seam where a
test puts a fake:

| Seam | In a test |
|---|---|
| the bytes of a program | a `.hex` fixture, or `testkit::agcb::Writer` |
| time, stdout, stderr, stdin | `testkit::FakeHost` (time moves only by `advance_to`) |
| waiting | the test's own loop over the `Status` of `Vm::run` (planned) |
| memory pressure | a heap budget set by the test (planned) |
| the C VM | its goldens in `fixtures/conformance/` (planned) |

So a test needs no thread, socket, file outside `fixtures/`, real clock or
sleep. If a test needs one, the code is missing a port; fix the design.

## Tiers

| Tier | Where | Speed |
|---|---|---|
| unit: one module's rule | `#[cfg(test)]` in the file | microseconds |
| table: rows of fixtures | `crates/<x>/tests/*.rs` | milliseconds |
| architecture | `crates/tests/tests/architecture.rs` | milliseconds |
| conformance (planned) | `crates/tests/tests/conformance.rs` | seconds in all |

`cargo test --workspace` runs all of them and must stay in seconds. Add a slow
tier (an `#[ignore]` or a feature, run in CI only) only for stress and
sweeps, and say so in the PR.

## Fixtures

All fixture files are under `fixtures/` and are found from the workspace root,
so tests do not depend on the working directory.

**Format cases:** `fixtures/format/<area>/<case>.hex` and `<case>.expect`.

- `.hex`: hex bytes; `#` starts a comment; spaces and line breaks are free. A
  comment says what the bytes are. Keep each file to one reason to fail.
- `.expect`: one line, the rendered result. The test decides the rendering and
  keeps it plain, for example `ok format=6 agentica=0.43.0-beta.1` or
  `err LOAD-TRUNCATED`.
- Name the file after the reason: `length-past-end`, `format-7-garbage-after`.

The test is a table:

```rust
check_cases(&hex_cases("format/header"), |case| render(&case.bytes));
```

`check_cases` runs every row, lists all that differ, and fails on an empty
table. See `crates/core/format/tests/header.rs`.

To add a row: write the two files. No Rust changes.

## Loader tests

Each rule of `docs/vm/08-loader-and-cli.md` §8 gets a row named after its
reason, as the C VM's `loader_test.c` does. Also:

- Truncation sweep: build a valid file with the writer, cut it at every byte,
  and require an error that is a `LOAD-*` code (never a panic, never `ok`).
- Hostile counts: a length or count of `u32::MAX` must fail before it allocates.
- Round trip: what the writer writes, the reader reads back unchanged
  (`header_written_by_the_testkit_reads_back`).

## Opcode tests (planned)

A new opcode ships with rows in a table in `crates/core/vm/tests/`. A row is a
program built with the testkit (`Writer`, and the `Program` builder that lands
with the first opcode), a `FakeHost`, and the expected result:
exit code, diagnostic code, stdout. Required rows:

1. the normal result;
2. each error code the opcode can give (`RUNTIME-INTEGER-OVERFLOW`, index out of
   range, ...), with the span when it matters;
3. the edges: `i64` minimum and maximum, empty list, empty string;
4. a wrong tag, from a hand-made file: `RUNTIME-INTERNAL`, not a panic;
5. the step charge, where the opcode has one.

The same table runs a second time with the collector in stress mode (collect at
every safe point) once the collector exists, so a missing root fails at once.

## Scheduler and timer tests (planned)

Use the test loop, not the clock:

```text
loop: match vm.run(&mut host, budget)
        Yielded                 -> continue
        Waiting { until_ns, .. } -> host.advance_to(until_ns)
        Finished(exit)          -> stop
```

A program that sleeps 3,600 s then prints finishes in microseconds, and the
test can assert the clock read exactly 3,600 s. A `Waiting` with no deadline and
no stdin to wait for is a deadlock: assert the diagnostic.

## Conformance tier (planned)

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

Stdout of a fixture that reads stdin, or that sleeps, uses `FakeHost` with the
fixture's own input and the clock loop above.

## Do not

- Test private functions through `pub(crate)` holes; test through the crate's
  public API so internals can change.
- Assert message text; assert the code.
- Add a test per input when a table row does it.
- Use `sleep`, `Instant::now`, the network or a path outside `fixtures/`.
- Edit a `.expect` or `.expected` to make a test pass without understanding the
  difference.
