# Moving the pin to a new Agentica release

The pin is `FORMAT_VERSION` and `AGENTICA_VERSION` in
`crates/core/format/src/version.rs`. Moving it is a PR of its own.

1. Read the upstream `CHANGELOG.md` between the tags; list what touches the
   bytecode (opcodes, layout, `AGC_FORMAT_VERSION`) or a `core` builtin.
2. Read `docs/vm/18-bytecode-format.md` (§18.1) and `docs/vm/08` §8 of the new
   tag against `format`.
3. Change the constants. Update `fixtures/format/header/ok-literal.hex` and
   check that the rows with a literal refused value are still refused; add a row
   for the old release.
4. Refresh `fixtures/conformance/`: build `dist/agentica` of the new tag, copy
   the `core`-profile `.agc` and `.expected` from `tests/fixtures/vm/`, compile
   each with `agentica compile prog.agc -o prog.agcb`, update `PROFILE`. Each
   `.expected` change must be explained by the changelog; never edit one by
   hand.
5. `cargo test --workspace`. The PR body names both tags, what changed upstream,
   and the fixtures run and skipped.
