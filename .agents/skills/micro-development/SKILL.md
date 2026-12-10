---
name: micro-development
description: >-
  Develops agentica-micro, the small Rust VM for Agentica bytecode (.agcb) on
  WASI, the browser, ESP32 and Pico: the no_std core crates, the adapters, the
  fixtures and the conformance tier against the C VM. Use when working in the
  agentica-micro repository. Not for the C VM or the compiler (the main
  repository's agentica-development) nor for writing Agentica programs.
---

# agentica-micro development

The map, rules and commands are in `AGENTS.md`; the architecture in
`docs/design.md`. Read the issue first (`gh issue view N -R
agentica-lang/agentica-micro`) and build only what it asks. Start with the
failing test row, then the code. Get one thin path running end to end (`format`,
`vm`, `FakeHost`) before widening.

## Where new code goes

| Change | Home |
|---|---|
| file field, loader rule, opcode number | `core/format` |
| value kind, persistent list or map, drop, walks | `core/value` |
| builtin, profile entry | `core/builtins` |
| instruction behavior, task, timer, limit, resource | `core/vm` |
| diagnostic code | `core/diag` (the macro list; prefix `LOAD-`, `RUNTIME-` as upstream, `PROFILE-`) |
| something the host gives | trait in `core/ports`, impl in `FakeHost` and each adapter |
| a target | `adapters/<target>` (`references/targets.md`) |

An import that points outward or sideways means the code is in the wrong crate
or a trait is missing in `ports`.

## Recipes

- **Opcode:** keep the upstream number (`docs/vm/03` §4.2 of the pinned tag).
  `format`: opcode list and the operand rules the loader checks, one fixture
  row per rule. `vm`: checked accessors (a wrong tag is `RUNTIME-INTERNAL`),
  charge steps as upstream. Rows: `references/testing.md`.
- **Builtin:** key and arity are upstream's catalog, not the written name. Add
  it to the `core` table or leave it out (it refuses). One that runs user code
  returns `Call` and is resumed. Results are built through `value`, big buffers
  with `try_reserve`, failing with `RUNTIME-HEAP-LIMIT`; no recursion on depth.
- **Value or resource:** immutable, `Rc` payloads, no interior mutability; lists
  and maps change by path copy. Anything that must change after creation is a
  table entry in `vm` with a generation id and a handle token. `Drop`, equality,
  printing and hashing use an explicit stack.
- **Port:** non-blocking, no logic. In the same PR: the in-memory version in
  `FakeHost` with a test, the impl in each adapter with the capability, a
  refusal where there is none, and the line in `docs/design.md` section 3.
- **Crate:** `micro-<domain>` in its ring, `members` and
  `[workspace.dependencies]`, its row in the architecture test, the tree in
  `AGENTS.md` and `docs/design.md`.

## Before you push

Run the commands of `AGENTS.md`; after changing a `Cargo.toml`, `cargo test
--locked` once so `Cargo.lock` is current. The CI runner image has the Rust
version of `rust-toolchain.toml` preinstalled, so a Rust bump changes both
together. The architecture test reads `--target all`; with `--offline` run
`cargo fetch --locked` once when a crate that is only for one target appears.

## References

| `references/` | When |
|---|---|
| `testing.md` | any test: fixtures, loader, opcode, memory, scheduler, conformance rows |
| `targets.md` | an adapter, a board, a build target |
| `upstream-sync.md` | moving the pin to a new Agentica release |

PRs follow the `dev-workflow` skill. One cohesive change per PR; a PR that
changes the dependency rule, the pin or the profile stands alone.
