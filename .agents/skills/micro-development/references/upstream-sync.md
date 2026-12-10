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
4. Refresh `fixtures/conformance/MANIFEST` (the PROFILE changes only with the
   spec): download the release tarball and check it against the `SHA256SUMS` of
   the release; take `tests/fixtures/vm/` of the tag; compile every `.agc` with
   that binary (`agentica compile NAME.agc -o NAME.agcb`) into a scratch
   folder; run `MICRO_CONF_AGCB=<folder> MICRO_BLESS=1 cargo test -p
   micro-tests --test conformance`, and read the diff. Then recompile the
   `.agcb` that are committed, and refresh their `.agc` and `.expected` from
   the tag. Each `.expected` change must be explained by the changelog; never
   edit one by hand.
5. `cargo test --workspace`. The PR body names both tags, what changed upstream,
   and the goldens whose status changed.
