# agentica-micro

A small Rust VM for Agentica bytecode (`.agcb`) on WASI, the browser, ESP32 and
Pico. The official `agentica` compiles; this VM loads and runs. Plan: issue #1.
Architecture: `docs/design.md`.

## Map

```text
crates/core/      no_std + alloc, pure: diag, format, ports, value, builtins, vm
crates/adapters/  hosted (shared std), board and link (no_std host modules and
                  the loop that serves them), canvas (the module `Canvas`
                  on any screen), vulkan (the renderer of `Canvas` and
                  `Scene`), vorbis (decodes OGG), plus one crate per target
                  under its name; list targets with `ls crates/adapters/`
canvas/, canvas-android/
                  packages: the host modules `Canvas` (any screen) and
                  `AndroidCanvas`; the root agentica.toml is their workspace
boards/           host module declarations (.agc) a target ships, incl. the
                  Android side of the UI kit (`android/ui.agc`) and `link/`.
                  The libraries for games (`pkg/game-loop/*` and friends) are
                  packages of https://github.com/agentica-lang/game-kit, not
                  boards; agentica.toml pins tags of agentica-lang/packages.
scripts/android/  the build of the Android app and of its bundle, for `just`
checks/           the QEMU checks as Agentica tests, run by the pinned agentica
crates/testkit/   dev only: fixture tables, FakeHost; crates/tests/: cross-crate
                  tests (architecture rule, conformance)
fixtures/         test programs and rows by area: format, value, builtins, cli,
                  board, browser, android, net, link, profile, bench and
                  conformance (the goldens, manifest and skip list)
.agents/skills/   micro-development: recipes in references/
                  micro-release: version PR, binaries and release checks
```

A crate folder exists only when it has code.

## Commands

```sh
just verify    # fmt-check lint test targets doc, in order (`just fmt` formats);
               # the recipes in the justfile are the command list
```

`MICRO_SLOW=1 just test` runs the full `--max-steps` sweep of the conformance
goldens (run weekly and on `workflow_dispatch` in CI, not on PRs).

`just peers` reruns the Python peers of `fixtures/builtins/` and fails if a grid
changes (it needs python3; not part of `just verify`).

`just size` prints the size of the native binary and the time to start it and
run a small program (CI runs it; no gate).

`just profile FILE` shows where a program (`.agc` or `.agcb`) spends its steps,
calls, opcodes and builtins (`docs/design.md`, "The profile"); `fixtures/bench/`
has programs for it. `just profile FILE folded` gives stacks for a flame graph.

`just android-build-test` tests the rules of the build of the Android app, an
Agentica program in `scripts/android/`. It needs the pinned `agentica`, but no
Android tools; CI runs it, and it is not part of `just verify`.

`just ios-check` checks the types of `micro-ios`, `micro-vorbis` and
`micro-vulkan` for iOS and its simulator. It needs no Apple SDK, as it links
nothing; CI runs it, and it is not part of `just verify`. On a Mac,
`just ios PROGRAM` builds the app and `just ios-simulator-check` compares what
it shows in the simulator; the workflow `ios.yml` runs both by hand and weekly,
not on PRs.

`just` is needed for `just verify` and for the pre-commit hook, which runs it.
Enable the hook once per clone: `git config core.hooksPath .githooks`.

CI runs the justfile recipes with `just` 1.21.0 on GitHub-hosted runners.

## Rules

- Pure core: `crates/core/` has no `std`, `unsafe`, clock, files, stdio, threads
  or sleeps (`#![no_std]`, `#![forbid(unsafe_code)]`). The machine comes in
  through `micro-ports` traits. The core never waits: it returns a status.
- Dependencies point inward: adapters use `vm` and `ports` (`qemu` and `hosted`
  also `micro-board`, `android`, `ios` and `browser` also `micro-canvas`, which
  uses `hosted` and `ports`, `android` and `ios` also `micro-vulkan`, which
  uses only `canvas`, and `ios` also `micro-vorbis`); `vm` the other core
  crates; `diag`, `ports` and `vorbis` nothing; dev: `micro-testkit`, and `ash`
  in `vulkan` (`DEV_EXTERNAL`). The architecture test enforces it; a new crate
  or edge changes it and the design.
- The loader trusts bytecode from the pinned compiler: a malformed or hostile
  `.agcb` is the problem of whoever made it. It checks only what keeps the VM
  from panicking or misbehaving, and returns a `LOAD-` error for it; any
  `LOAD-` code for a bad file is fine, with no order of faults to match the C
  loader. The load budget stays. Core lints deny `unwrap`, `expect`, `panic`,
  indexing, unchecked arithmetic and narrowing casts.
- Memory: `docs/design.md` section 5. `RUNTIME-HEAP-LIMIT`, never a crash.
- Errors are stable codes in `micro-diag`: `LOAD-` (only here), `RUNTIME-` (as
  the upstream goldens). Tests assert codes, not text.
- A builtin outside the `core` profile fails with `RUNTIME-UNSUPPORTED-BUILTIN`
  when called (as the upstream spec, 18.5.1); it never gives a different
  result from the C VM.
- One bytecode format and one upstream release, pinned in
  `crates/core/format/src/version.rs` only; files from that release or newer,
  with the same format, are accepted and older ones are refused. Moving the
  pin is its own PR. Spec: upstream `docs/vm/18-bytecode-format.md`.
- Dependencies: `core` and `alloc` first. A crate needs a reason, an exact
  version, a `[workspace.dependencies]` entry and an `EXTERNAL` row in the
  architecture test. The core takes no external crate except the approved
  `libm` in `micro-builtins`, and no build script or proc macro. An adapter may
  take its platform's crate; the app of `ios`, and nothing else, links MoltenVK,
  pinned in the justfile. The one C file is `stb_vorbis.c` in `vorbis`, pinned
  beside it and never edited. `Cargo.lock` is committed. Ask first.

## Tests

- Fast, in memory, fixture-driven: no sleep, real clock, network or path outside
  `fixtures/`. Time moves by `FakeHost::wait_for`. Only the TCP tests of the
  native binary use a network: localhost on port 0, with no tight times.
  `cargo test --workspace` must stay under about 30 s on the runner; the full
  `--max-steps` sweep runs only under `MICRO_SLOW=1`.
- Tables, not one function per case. An empty table or an orphan `.expect`
  fails. `MICRO_CASE=name` runs one row; `MICRO_BLESS=1` rewrites `.expect`
  files and the conformance MANIFEST (read the diff). A reader and a writer of
  one shape get a round trip.
- A new opcode, builtin or loader rule ships with a few rows: the main valid
  shapes and one or two errors, not a row per constant or per order of faults.
  A bug fix starts with the failing row (skill: `references/testing.md`).

Conventions: Rust 2024, `cargo fmt` defaults, few comments, modules named after
the domain (no `utils`). Open work is in issues. Docs: simple words,
80 columns, no history words, one home per fact; no new `docs/` files without
approval. A PR body says what, why, how checked, and `Closes #N`. A PR is
about 200 to 900 changed lines, fixtures counted.
