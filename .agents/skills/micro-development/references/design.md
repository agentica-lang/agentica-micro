# Design recipes

The contexts, the ports and the reasons are in `docs/design.md`. This file is
the checklist for the usual changes.

## Layer check

Before you add an import, ask which way it points. An adapter may use `vm` and
`ports`. `vm` may use `format`, `value`, `builtins`, `diag`, `ports`. `builtins`
may use `value`, `diag` and `ports`. `format` and `value` use `diag`; `diag` and
`ports` use nothing of the workspace. If the import you want points outward or
sideways, the code is in the wrong crate, or a trait is missing in `ports`.
`architecture.rs` fails on a bad edge, a transitive one too. It reads
`cargo tree --target all --all-features`, so a dependency behind a target or a
feature counts. With `--offline`, the sources of every target's crates must be
in the cargo home: run `cargo fetch --locked` once when the first crate that is
only for one target (a HAL, `wasm-bindgen`) is added, and in CI before the test.

## A new opcode

1. Find it in the upstream list (`docs/vm/03-ir-and-bytecode.md` §4.2 of the
   pinned tag); keep its number.
2. `format`: add it to the opcode list, with the operand shapes the loader
   checks (registers below the count, indexes in range). Add a fixture row for
   each new loader rule, and a truncation case if it has a window.
3. `vm`: implement it in the interpreter. Read values through checked accessors;
   a wrong tag is `RUNTIME-INTERNAL`, never a panic. Charge steps as upstream
   does.
4. Tests: a table row per behavior and per error code
   (`references/testing.md`, "Opcode tests"). Then a conformance fixture that
   uses it, if upstream has one.

## A new builtin

1. The key and arity are upstream's (`compiler/catalog/builtins_<module>.agc` of
   the pinned tag), not the written name.
2. Add it to the `core` profile table in `builtins`, or leave it out: an
   unlisted key already refuses with `PROFILE-UNSUPPORTED-BUILTIN`.
3. A builtin that runs user code returns `Call` and is resumed; it never calls
   the interpreter.
4. A builtin builds its results through `value`, grows big buffers with
   `try_reserve`, and returns `RUNTIME-HEAP-LIMIT` when that fails, never a
   panic. It never keeps a raw buffer, and its walks over nested values do not
   recurse on depth.
5. Table rows: normal results, each error code, and the edges (empty, largest
   Int, invalid UTF-8 where it applies).

## A new value kind or resource

- A value is immutable and holds `Rc` payloads. `List` and `Map` change by path
  copy; `Rc::make_mut` may update a node this owner holds alone, as an
  optimization only. No interior mutability, so a cycle cannot form.
- A thing that must change after it is made (a channel, a task) is a resource:
  an entry in the table of `vm`, addressed by id, freed on close or end. A value
  may name it by id only.
- A `Drop` that can hold children of its own kind moves them out with
  `Option::take` or `mem::take` onto a work list; equality, printing and
  hashing use an explicit stack too.
- A resource is an entry of the table in `vm`, with a generation in its id; the
  value holds an `Rc` handle token whose drop frees the entry.
- Tests: the memory rows of `references/testing.md`.

## A new port

A port is a trait in `micro-ports` with no logic. Add one only when the core
needs something from the host and a test has to replace it. In the same PR:

- the method on the trait (non-blocking; if it can have no data now, it returns
  a `Pending` value and the VM reports `Waiting`);
- the in-memory version in `FakeHost`, with a test;
- the impl in each adapter that has the capability, and a refusal where it has
  none (a board without a disk gives no `Files`);
- a line in `docs/design.md`, section 3.

## A new diagnostic code

Add it to `Code` in `micro-diag`: the variant, `ALL`, `as_str`, and the table of
the test there. Prefix by area: `LOAD-` (the file), `RUNTIME-` (the same as
upstream; check the goldens for the exact code), `PROFILE-` (only here). A code
is stable once it is merged.

## A new crate

Name it `micro-<domain>`. Put it in the folder of its ring (`core/`,
`adapters/`), add it to the workspace `members` and `[workspace.dependencies]`,
and to the tables in `crates/tests/tests/architecture.rs` with its allowed
edges. Update the tree in `AGENTS.md` and `docs/design.md`.
