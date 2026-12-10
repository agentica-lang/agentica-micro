---
name: micro-development
description: >-
  Develops agentica-micro, the small Rust VM for Agentica bytecode (.agcb) on
  WASI, the browser, ESP32 and Pico: the no_std core crates, the adapters per
  target, the fixtures and the conformance tier against the C VM. Use when
  working in the agentica-micro repository. Not for the C VM or the compiler
  (agentica-development in the main repository) and not for writing Agentica
  programs.
---

# agentica-micro development

This file says how to work and which reference to read; the map, the rules and
the commands are in `AGENTS.md`, the architecture in `docs/design.md`. Load only
the reference your change needs.

- Read the GitHub issue first
  (`gh issue view N -R agentica-lang/agentica-micro`) and build only what it
  asks. The plan is issue #1.
- Start with the test. A new rule begins as a failing fixture row or table row
  (`references/testing.md`); then the code.
- Get one thin path running before widening it: a program that runs end to end
  through `format`, `vm` and `FakeHost` beats ten modules that do not meet yet.

## Where new code goes

| Change | Home |
|---|---|
| a field of the file, a loader rule, an opcode number | `crates/core/format` |
| a value kind, persistent `List` and `Map`, drop and traversal | `crates/core/value` |
| a builtin or a profile entry | `crates/core/builtins` |
| an instruction's behavior, a call, a task, a timer, a limit, a resource (channel, task) | `crates/core/vm` |
| a diagnostic code | `crates/core/diag` |
| something the host must give | a trait in `crates/core/ports`, an impl in `testkit` (`FakeHost`) and in each adapter that has it |
| a target (board, runtime) | `crates/adapters/<target>` (`references/targets.md`) |

Recipes and the checklist for each: `references/design.md`. A crate folder is
created with its first code (`AGENTS.md`).

## Before you push

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --target thumbv6m-none-eabi -p micro-vm   # a core crate changed
cargo build --target wasm32-wasip1 -p micro-vm
```

After you change a `Cargo.toml`, run `cargo test --locked` once, so the
committed `Cargo.lock` is current.

## The Rust version

`rust-toolchain.toml` pins it. The CI runner image has the same version
preinstalled, so a Rust bump changes the file and the image together. If they
differ, rustup downloads the toolchain in the job: slower, but it works.

## Pull requests

The loop (review, fixes, CI, merge) is the `dev-workflow` skill's. Here:

- One cohesive change per PR. A change to the dependency rule, the pin or the
  profile is a PR of its own.
- The PR body lists the tests added and says which seam they use. For a
  conformance change it shows the diff of the fixtures.
- Docs: change `docs/design.md` when a context, a port or a decision changes;
  `AGENTS.md` when a rule changes; the skill when how to work changes. State a
  fact in one place and point to it from the others. A claim names the test or
  command behind it, and there is no history in docs.

## When to read a reference

| `references/` | When |
|---|---|
| `design.md` | adding a crate, a port, an opcode, a builtin or a diagnostic code; the layering checklist |
| `testing.md` | writing or changing any test; fixture formats; the conformance tier |
| `targets.md` | building for WASI, the browser, ESP32 or Pico; adding a target |
| `upstream-sync.md` | moving the pin to a new Agentica release; refreshing the goldens |
