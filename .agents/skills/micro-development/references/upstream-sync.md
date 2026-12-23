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
   Run `python3 fixtures/builtins/outside.py TAG_CHECKOUT` and review the
   C builtin pairs outside the profile. It drops the rows of `outside.rs`
   gated by `cfg`: put them back. Check the table macros in the C sources
   against the expansions in the script.
4. Download the release and check it, then compile the goldens with its
   binary into a scratch folder (top level of the folder only, not `agc_libs/`):

   ```sh
   gh release download TAG -R agentica-lang/agentica -p 'ASSET' -p SHA256SUMS
   sha256sum -c --ignore-missing SHA256SUMS
   # unpack ASSET; TAG_CHECKOUT is the checkout of the tag
   cd TAG_CHECKOUT/tests/fixtures/vm
   for f in *.agc; do agentica compile "$f" -o "$SCRATCH/${f%.agc}.agcb"; done
   ```

   First recompile every committed `.agcb`, since the older ones no longer
   load: the goldens from the scratch folder, with their `.agc` and
   `.expected` from the tag, and every other one (`git ls-files '*.agcb'`)
   from its own folder, after `agentica install` at the root. Strip the
   upstream `@fixtures/vm/` prefix from expected paths for files compiled by
   basename. Each `.expected` change must be explained by the changelog. Keep
   `fixtures/{cli,qemu}/hello-043.agcb` at 0.43.0 for the version refusal check.
   `fixtures/android/canvas-old-event.agcb` is `canvas.agc` compiled in a
   tree of `f3fe17b^`. Then refresh `fixtures/profile/counts.profile` with
   `MICRO_BLESS=1 cargo test -p micro-native --features profile --test
   profile`: its steps, calls and pairs are those of
   `AGENTICA_VM_TRACE=profile agentica run -- counts.agcb` (`docs/design.md`,
   "The profile", has the differences). `MICRO_BLESS` does not write
   `counts.folded`: it is what the C VM prints. In `fixtures/profile`, with
   the pinned `agentica`:

   ```sh
   AGENTICA_VM_TRACE=profile AGENTICA_PROFILE_FORMAT=folded \
     AGENTICA_PROFILE_SAMPLE=1 agentica run -- counts.agcb 2>counts.folded
   ```

   Update the pin in the MANIFEST header and refresh
   `fixtures/conformance/MANIFEST` (the PROFILE changes only with the spec):

   ```sh
   MICRO_CONF_AGCB=$SCRATCH MICRO_BLESS=1 cargo test -p micro-tests --test conformance
   ```

   Read the diff of the MANIFEST; the table test then says which rows of
   `SKIP` to add or remove for a golden that became or stopped being `core`
   (a new or changed golden gets a row with its reason and phase).
5. For each `covered` row of `SKIP`, diff the `.agc` and the `.expected`
   between the two tags, of the covered golden and of each of its covers. If
   one changed, check again that the covers still run what it runs, or commit
   the golden and delete its row.
6. If `vm/unicode_data.c` changed, rerun
   `python3 fixtures/builtins/print_ranges.py TAG_CHECKOUT/vm/unicode_data.c`
   and read the diff of `crates/core/value/src/print_ranges.rs`; run the check
   of `all-code-points.agc` (testing.md).
7. `cargo test --workspace`. The PR body names both tags, what changed upstream,
   and the goldens whose status changed.
