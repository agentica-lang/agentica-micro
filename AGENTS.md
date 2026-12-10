# agentica-micro

A small Rust VM for Agentica bytecode (`.agcb`) on WASI, the browser, ESP32 and
Raspberry Pi Pico. The official `agentica` binary compiles; this VM only loads
and runs. Plan: issue #1. Architecture: `docs/design.md`.

## Map

```text
Cargo.toml, Cargo.lock, rust-toolchain.toml   one workspace, one pinned compiler
crates/core/        no_std + alloc, pure: the VM
  diag/               the stable codes and the Diagnostic type
  format/             .agcb bytes -> checked Program (LOAD-* codes)
  ports/              traits the host implements: Clock, Console (later Files)
  value/              values (Rc), the heap budget; no tracing GC
  builtins/           the `core` profile; what is outside it refuses
  vm/                 Vm::load, interpreter, scheduler, limits, run_to_end
crates/adapters/    one crate per target: a host, an entry point, the wait
  native/ wasi/ browser/ esp32/ pico/
crates/testkit/     dev only: fixture tables, FakeHost, an .agcb writer
crates/tests/       tests that cross crates: architecture rules, conformance
fixtures/           format/ (hand-built .hex + .expect), conformance/
                    (upstream goldens, compiled with the pinned binary)
docs/design.md      contexts, ports, memory, data flow, decisions, out of scope
.agents/skills/     micro-development (how to work, with references/)
```

A crate folder exists only when it has code. `value`, `builtins` and the
adapters are created with their first code, in the place the tree shows.

## Commands

- `cargo test --workspace`: everything; the unit suite takes seconds.
- `cargo test -p micro-format`: one crate. Add a test name to run one test.
- `cargo fmt --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo build --target wasm32-wasip1 -p micro-vm`
- `cargo build --target thumbv6m-none-eabi -p micro-vm`: proves the core has
  no `std`.
- CI (`.github/workflows/ci.yml`) runs exactly these with `--locked`. It runs
  on the self-hosted runner. Before the repository goes public, pull request
  jobs need an ephemeral runner or an approval gate: a fork must not run code
  on a persistent runner.
- `rustup` reads `rust-toolchain.toml`; do not override the toolchain.

## Rules

- Pure core: no crate of `crates/core/` touches the machine. No `std`, no
  `unsafe` (`#![no_std]`, `#![forbid(unsafe_code)]` in every `lib.rs`), no
  clock, files, stdio, threads or sleeps. The machine comes in through a
  trait of `micro-ports`; an adapter implements it.
- Dependencies point inward. Adapters use `micro-vm` and `micro-ports` only;
  `vm` uses the other core crates; `diag` and `ports` use no crate of the
  workspace. Core crates and adapters may dev-depend on `micro-testkit` and on
  nothing else. `crates/tests/tests/architecture.rs` reads the real graph with
  `cargo tree` and enforces this, the two attributes, the workspace lints, no
  build script or proc macro in the core, and the dependency policy. A new
  crate or edge changes that test and `docs/design.md` in the same PR.
- The core never waits. It returns a status and the adapter (or the test)
  waits, through the one loop `run_to_end`.
- Memory: values are immutable and counted with `Rc`; there is no tracing
  collector. Mutable runtime resources (channels, tasks) live in a table of
  `vm` by id. Each target reserves one fixed region and sets the heap limit
  from it; every value is charged before it is allocated, and a full region
  ends with `RUNTIME-HEAP-LIMIT`, never a crash. Drops of deep values are
  iterative. Programs get no raw mutable buffer.
- A `.agcb` is untrusted input. Check it where it enters (`format`). The core
  crates deny `unwrap`, `expect`, `panic` and indexing in non-test code
  (workspace lints); a bad file ends in an error value, never a panic.
- Errors are values with stable codes, all in `micro-diag`: `LOAD-` (the
  file), `RUNTIME-` (same code and meaning as the upstream goldens),
  `PROFILE-` (outside the `core` profile, only here). A message may change; a
  code may not. A new code is added to the table of the test in `diag`.
- Anything outside the `core` profile fails with `PROFILE-UNSUPPORTED-BUILTIN`
  when called. It never gives a different result from the C VM.
- Name modules after the domain. No `utils`, `common` or `helpers`.
- One home per fact: the format version and the pinned release are in
  `crates/core/format/src/version.rs`, nowhere else.

## Versions

The VM reads one bytecode format at a time, `FORMAT_VERSION`, from one upstream
release, `AGENTICA_VERSION`. Both are pinned to a tag of
`agentica-lang/agentica`. A file with another value is refused
(`LOAD-FORMAT-VERSION`, `LOAD-AGENTICA-VERSION`). No code reads old formats.
The format is specified upstream in `docs/vm/18-bytecode-format.md`.
Moving the pin is a PR of its own (`references/upstream-sync.md` of the skill):
new constants, new goldens, the conformance tier green.

## Tests

Many, fast, in memory, driven by fixtures. Details and recipes:
`.agents/skills/micro-development/references/testing.md`.

| What | Where | Needs |
|---|---|---|
| a rule of one module | `#[cfg(test)]` in the file, or `crates/<x>/tests/*.rs` | nothing |
| the file format | `fixtures/format/<area>/<case>.hex` + `.expect`, table in `crates/core/format/tests/` | testkit |
| an opcode or a builtin | a table in `crates/core/vm/tests/` or `builtins/tests/`, programs built with the testkit writer | `FakeHost` |
| the heap limit | the same tables with a tiny region (`references/testing.md`) | `FakeHost` |
| the dependency rule | `crates/tests/tests/architecture.rs` | nothing |
| conformance with the C VM | `crates/tests/tests/` over `fixtures/conformance/` | `FakeHost` |

- A test never sleeps, reads a clock, opens a socket or touches a path outside
  `fixtures/`. Time is `FakeHost::advance_to`.
- Prefer a table of cases over one function per case. A table with no rows
  fails, and so does an `.expect` with no `.hex`. `CASE=name` runs one row;
  `BLESS=1` rewrites the `.expect` files that differ, and the author reads the
  diff before committing.
- Assert codes (and spans when they matter), not message text.
- A function that reads a shape and one that writes it get a round-trip test.
- A new opcode, builtin or loader rule ships with its fixtures or table rows in
  the same PR. A bug fix starts with the failing row.
- The whole unit suite must stay in seconds. A slow test is a bug in the test
  or in the seam.

## Dependencies

The standard library (`core`, `alloc`) first. A crate needs a reason, an exact
version (`=x.y.z`), an entry in `[workspace.dependencies]`, and a row in the
`EXTERNAL` list of `architecture.rs`. The core takes none. An adapter may
take the crate of its platform (a HAL, `wasm-bindgen`, an allocator). No build
scripts or proc macros in the core. `Cargo.lock` is committed and CI uses
`--locked`. Ask before adding one.

## Conventions

- Rust 2024; `cargo fmt` defaults. Comments are rare: explain a hard algorithm,
  not what a line does.
- Simple words in docs and messages. Docs wrap at 80 columns; no history in
  them ("now", "previously"); a claim names the test or command that proves it.
- A PR body says what changed, why, and how it was checked; a PR that finishes
  an issue says `Closes #N`.
- Do not add files under `docs/` without a reason the owner accepts. Planned
  work lives in GitHub issues.
