# Moving the pin to a new Agentica release

The VM reads one release of the format and the language. The pin is
`FORMAT_VERSION` and `AGENTICA_VERSION` in `crates/core/format/src/version.rs`.
Moving it is a PR of its own.

1. Read the upstream `CHANGELOG.md` between the old and the new tag. List what
   touches the bytecode (opcodes, file layout, `AGC_FORMAT_VERSION`) or the
   semantics of a builtin in the `core` profile. The upstream issues carry a
   label for these.
2. Read `docs/vm/18-bytecode-format.md` (§18.1 says when each version changes)
   and `docs/vm/08-loader-and-cli.md` §8 of the new tag against `format`.
3. Change the constants. The header fixtures take the pinned values from
   macros, so update only `fixtures/format/header/ok-literal.hex` (the literal
   bytes of the pinned header). Check the rows with a literal refused value
   (`format-5`, `format-7-garbage-after`, `agentica-other`): each must still be
   refused. Add a row for the old release, which must now be refused.
4. Refresh `fixtures/conformance/`: build `dist/agentica` of the new tag, copy
   the `.agc` and `.expected` of the `core` profile from
   `tests/fixtures/vm/`, compile each with `agentica compile prog.agc -o
   prog.agcb`, and update `PROFILE`. Review the diff of the `.expected` files:
   each change must be explained by the changelog.
5. Run `cargo test --workspace`. A conformance failure is a bug here or a
   change to follow; do not edit an `.expected` by hand.
6. The PR body says the two tags, what changed upstream that matters, and the
   count of fixtures run and skipped.
