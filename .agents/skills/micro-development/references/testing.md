# Testing

Rules: `AGENTS.md`. Every outside thing is a seam where a test puts a fake: the
bytes (a `.hex` fixture), time and I/O (`FakeHost`), waiting (the `wait` of
`run_to_end`), memory (a counting allocator with a limit), the C VM (its
goldens).
A test needing a thread, socket, real clock or sleep means a port is missing.

## Fixtures

Under `fixtures/`, found from the workspace root.

- `format/<area>/<case>.hex` + `<case>.expect`. `.hex`: hex bytes, `#`
  comments, free spacing, `@name` expands a macro the test passes in
  (`crates/core/format/tests/common/mod.rs`: the header, one source and span,
  the empty sections, `main`, the `ins-*` tables of the instruction rows, and
  the `from-*` tails, so a row writes only the
  section it is about). `.expect`: one plain line the test renders: `ok
  structs=[...]` or `err LOAD-INDEX-OUT-OF-RANGE struct` (the code, then the
  reason when the code has several). Name a file after its reason; one reason
  to fail per file. A few rows per section: the main valid shapes and one or
  two errors.
- Add a row: write the two files. Run one: `MICRO_CASE=name cargo test -p
  micro-format --test program <folder>`. Rewrite many on purpose:
  `MICRO_BLESS=1` (refused when `CI` is set), then read the `git diff`.
- A table: `check_cases(&hex_cases(dir, &macros), |c| render(&c.bytes))`.
- `ok-literal` holds the literal bytes of the pinned header: update it when the
  pin moves. Rows with a literal refused value (`format-5`,
  `format-7-garbage-after`, `agentica-other`) change only if the pin moves onto
  that value.
- A `no_std` crate has no `std` in unit tests: put such a test in `tests/`.

## Rows to write

- **Loader rule** (`docs/vm/08` §8): the loader trusts the pinned compiler
  (`AGENTS.md`), so a rule that keeps the VM from panicking gets a row named
  after its reason, and the main valid shapes get a row each. No row per
  constant or minimum, no order of faults, no time bound for hostile input. The
  truncation and byte-flip sweeps stay (a `LOAD-*` error or `ok`, never a
  panic). The load budget is tested once or twice, not per size.
- **Opcode:** a table in `core/vm/tests/` (`frames.rs`, `scalars.rs`,
  `builtins.rs`; `common/mod.rs` builds a whole file from constants,
  instruction tuples and builtin pairs, one span per instruction, and `run_on`
  gives the outcome line `ok VALUE steps=N`, `exit N steps=N` or `err CODE
  span=S steps=N`, with stdout and stderr): the normal result; each error code,
  with the span when it matters; the edges (`i64` min and max, empty list or
  string); a wrong tag from a hand-made file (`RUNTIME-INTERNAL`, no panic); the
  step charge.
- **Results and errors:** `core/vm/tests/results.rs` (the opcodes: `TRY` in a
  frame, in the entry and in a block; wrong tags), `core/value/tests/results.rs`
  (the print forms, equality without the location, a chain of 200,000 on a small
  stack), `core/builtins/tests/error_memory.rs` (the message is shared; a full
  heap is `RUNTIME-HEAP-LIMIT`), and `fixtures/cli/errors-lib` (the output of
  the pinned binary: `Enum.parse` errors, locations, unwrap text).
- **Text form** (`core/value/tests/text.rs`): Float rows are
  `fixtures/value/float-text.tsv` (bits, text of the C VM). Add a case by
  running `python3 fixtures/value/float_text.py` on the `float_text_test.c` of
  the pinned tag (it reads those cases, checks its port against them, and writes
  the file); never write a text by hand.
- **Scheduler and timers:** `run_to_end(&mut vm, &mut host, budget, |host, w|
  host.wait_for(w.until_ns))`. An hour of sleep ends in microseconds and the
  clock reads exactly an hour; a park with no timer or input is `Err(Stuck)`.
  Add rows where another task's turn comes between two events (a read parks,
  another task runs, then the data arrives) and where a cancel and a read fall
  in the same turn; a row that runs each event alone misses the order bugs. A
  parking host call also follows `references/host-calls.md`.
- **Memory:** the rows listed in `docs/design.md` section 5; the same program
  with a large limit must give the upstream result.

- **Builtins:** a table per module in `core/builtins/tests/` (the edges of the
  kind: `i64::MIN`, counts of 64 and more) and a grid from a Python peer in
  `fixtures/builtins/` (`just peers` reruns the peers and fails if a grid changes; it is not part of
  `just verify`): the peer
  uses Python's big integers, not the arithmetic of the VM. An error row names
  the code and the offset of its span from the call.
  `math-exact.tsv` records exact results and error offsets for the five
  `libm` builtins from the pinned C VM. `float_peer.py` generates
  `math-peer.tsv` with Python's `math`. The finite results in that grid
  allow a difference of one ULP.
  `list.tsv` and `range.tsv` (`list_peer.py`) check `List.*` against Python
  lists (lists of 0 to 65 items, counts and indexes from `i64::MIN` to
  `i64::MAX`) and `Range.*` against Python integers (ends around 2^20 and the
  ends of Int). `hash.tsv`, `map.tsv` and `set.tsv` (`map_peer.py`) check the hash of Int
  and String keys (written again in Python from the definitions), the entries
  of a `Map` in order after scripts of puts and deletes (a Python dict), and
  `Set.*` on lists of keys with repeats.
  `text.tsv` (`text_peer.py`) checks case mapping, `trim` and the quoted form
  of a String against Python's `str` and `unicodedata` (Unicode 15.1): named
  rows, and a digest per plane of the results for every code point that Python
  assigns. The characters added since are checked locally, once per pin or
  toolchain move: run `fixtures/builtins/all-code-points.agc` with the pinned
  `agentica run`, then `MICRO_ALL_CODE_POINTS=THE_OUTPUT cargo test -p
  micro-builtins --test text -- --ignored`.
  `number_text.tsv` (`number_text_peer.py`) does the same for `to_int!`,
  `to_float!` (Python's correctly rounded `float`), `multiply` and `replace`,
  against Python only: there is no pinned-binary step. Its error rows carry the
  offset of the span (`E:count@2`); the 256 MiB repeat is an `--ignored` test.
  `input.tsv` (`input_peer.py`) does it for `IO.gets!` and `IO.read` over
  inputs with every line ending and invalid UTF-8 (`splitlines`, `decode`);
  the test feeds each input in pieces of 1, 2, 3 and 4096 bytes, with and
  without `Pending` between them, and the result must not change.
  `format.tsv` (`format_peer.py`) is one row per input with the FNV-1a of the
  results for every width, precision and flag of its lists (Python's `str` and
  `%` for the digits, the padding rules written again), and single calls for
  the errors; the `string.tsv` rows also hold `split` and `join`. A
  `format(...)` conversion that the checker refuses is tested by changing a
  constant of the bytecode (`cli.rs`, `format-limits`), and compared with the
  pinned binary the same way. `sort.tsv` (`sort_peer.py`) is the order that
  `List.sort_by` gives for keys of each kind, ties and `NaN` included, from
  Python's stable `sorted`; `sort_memory.rs` counts the bytes of the sort.
  `bytes.tsv` (`bytes_peer.py`) checks `Bytes.to_i` (sign, width, the ends of
  Int, ranges), `Bytes.index` (a negative `from`) and `String.from_bytes`
  (strict UTF-8) against Python's integers, `bytes.find` and its codec. A
  Bytes charge is a turn unit, so its row is a `bytes-charges` turn count
  from the pinned binary, not a step count.
- **Command line:** a row of `adapters/native/tests/cli.rs` is the arguments,
  the exit code and a text of stderr; its files are the `.hex` rows of
  `fixtures/cli/`, or the `.agcb` of `fixtures/conformance/` for a run. Exit 2
  is a refusal or a bad command line, 1 a failure, 141 a reader that left (an
  explicit exit of 1 to 255 wins; the raw code decides, so `System.exit(-1)`
  stays 0). A `--json` line is compared byte for byte with what the pinned
  `agentica run --json` printed, with that run named in the row; this holds for
  a failure in one frame only until the `stack` member (phase 5); a row that
  compares more than one frame cuts the line after the range. The plain form
  is pinned by its first line only. `fixtures/cli/flood.agc`,
  `lists-text.agc`, `lists-lib.agc`, `ranges-lib.agc`, `maps-lib.agc`, the
  five `blocks-*.agc` (native builtins: output, step limits, a failing block,
  the frame limit through `map`, the ends of the integers) and the five
  `bytes-*.agc` (entries, steps, turns, a range failure, the heap limit) are
  the programs of the rows that are not goldens (compiled by the same recipe; the `.expected` files are what the
  pinned `agentica run` prints).

## Conformance tier

`fixtures/conformance/MANIFEST` has one row per golden of the pinned release
(`name`, a status, a reason). The status is computed from the compiled file by
the rule of §18.7: `core` (every `(key, arity)` is in `PROFILE`, no narrow
integer type), `outside` (the first pair or type that is not) or `refused` (the
loader refuses UInt64, Float32 or Lazy). A phase adds, in its own PR, the
`<name>.agcb` (compiled by the pinned `agentica`), `<name>.agc` and
`<name>.expected` (the C VM's golden: `exit`, `code`, `steps`, `stdout`,
`stderr`) of the goldens it makes pass, with the sidecars, and no others. The
table test checks that each committed `.agcb` has the status of its row. A
`core` row that is not committed has a row in `fixtures/conformance/SKIP`
(`name`, `pending: phase N`, why), so nothing waits without a reason, or
(`name`, `covered`, `covered by a, b: why`) when other goldens cover it.
Such a golden meets two rules:

- other goldens run its lines, and it exits 0 with no diagnostic;
- its point is not one of micro's: its input (size, depth, turns, heap), or
  front-end or `std/` code that upstream tests.

Each cover must be a committed `core` golden that exits 0 with no diagnostic.

Two runners take every committed golden: `crates/tests/tests/golden.rs` in
process and `adapters/native/tests/conformance.rs` through the binary with
`--json`. Both compare exit, diagnostic code, stdout and stderr (the in-process
one also the steps, with the allowance of §18.7). The in-process one runs the
`--max-steps` sweep of `micro_testkit::golden::check_sweep`: each limit gives
the golden outcome or `RUNTIME-STEP-LIMIT` with a prefix of its output, from the
step allowance on it must give the outcome (so a VM that over-charges, or a
golden with the wrong `steps`, fails), and once a limit finishes the larger ones
do. By default, the in-process runner runs the fast sweep (`fast_limits`: `1`,
log-spaced steps, the turn edges, `steps - 1`, `steps`, the allowance and the
last limit), and the native one runs each golden once, with no step limit; with
`MICRO_SLOW=1` (weekly and `workflow_dispatch` in CI) both run the full
`sweep_limits` (every limit up to 200 steps, then every `steps / 50`). `cargo
test --workspace` must stay under about 30 s on the runner. The golden is what
the C VM printed, so a difference is a bug here or one to report upstream. No
`agentica` binary is needed at test time. A golden with a sidecar (`.args`,
`.stdin`, `.env`) is committed with the runner support for it (`.args` and
`.stdin` are supported; `.args` is a list of quoted strings in parentheses, with
the escapes `\\`, `\"`, `\t`, `\n` and `\r` only, and no interpolation). The
table test also wants `<name>.agc`, `.expected` and `.agcb` together, and no
file whose `.agcb` is not committed. A SKIP reason is `builtin <pair of
PROFILE>`, `opcode <name>`, `runs now; ...`, `known gap: ...` or `covered by a,
b: why`. To choose the goldens of a phase, compile the pin as in
`upstream-sync.md`, copy the `.expected` of the tag next to the `.agcb` (`cp
TAG_CHECKOUT/tests/fixtures/vm/*.expected $SCRATCH/`) and run
`MICRO_GOLDEN_DIR=$SCRATCH cargo test -p micro-tests --test golden --
--nocapture` (an absolute path; not in CI): it prints `pass` or `FAIL` per
golden; move the passing ones in, delete their SKIP rows, and give the others a
phase. Heap-limit goldens: gross cases only.

## Mutants

Every new row has a mutant that kills it. The repo has no mutation tool: do it
by hand. Break the behavior the row guards (drop the fix, swap the order, skip
the reserve), run the row alone (`cargo test -p CRATE --test NAME ROW`, or
`MICRO_CASE=name` for a table) and see it fail for the reason you expect, then
restore the code. A row that stays green is not testing the change: fix the row
or delete it. The PR body names the mutant of each new row.

Do not test private functions, assert message text, add a test per input where a
row does it, or edit an `.expect` without understanding the difference.
