# Design

A small VM for Agentica bytecode (`.agcb`) on WASI, the browser, ESP32 and
Raspberry Pi Pico. Plan and reasons: issue #1. Rules: `AGENTS.md`. A crate
folder is created with its first code, so the tree in section 8 lists crates
that may not exist yet.

## 1. Shape

The VM is a pure function from a program, a host and a budget to a series of
effects. Everything that touches the machine is behind a trait, so the same
core runs on four kinds of target and in a unit test with no I/O.

```text
  adapters    native   wasi   browser   esp32   pico
  (outside)   one crate per target: a host, an entry point, the wait
                          | depend inward
                          v
  core        vm --> builtins --> value --+
  (inside)     |         |                +--> diag
               +--> format ----------------+
               +--> ports (traits)
              no_std + alloc, no unsafe, no I/O, no clock, no threads
```

Hexagonal (ports and adapters) fits because there are four real adapters and a
fifth, the fake host of the tests. Bounded contexts fit where parts change for
different reasons (format, values, library, execution). No aggregates,
repositories or service layers: a VM has no use for them.

## 2. Contexts

| Crate (folder) | Owns | Depends on |
|---|---|---|
| `micro-diag` (`core/diag`) | Every stable code (`Code`, one macro list), `Diagnostic` (code, optional span). | nothing |
| `micro-format` (`core/format`) | The `.agcb` file: header, versions, sections, opcodes, loader rules, `Program`. | diag |
| `micro-ports` (`core/ports`) | Host traits: `Clock`, `Console`, `Memory`, `Files`. No logic. | nothing |
| `micro-value` (`core/value`) | `Rc` values, persistent `List` and `Map`, iterative drop and walks. | diag |
| `micro-builtins` (`core/builtins`) | The `core` profile: the link table from an upstream key and arity to an entry, and the entries; JSON. The refusal of a pair outside it is made by `vm`. | value, diag, ports |
| `micro-vm` (`core/vm`) | `Vm::load`, linking, interpreter, scheduler, timers, resource table, limits, `run_to_end`. | format, value, diag, ports, builtins |
| `adapters/*` | One host per target: entry point, wait, memory region. | vm, ports |
| `micro-testkit` (`testkit`) | `FakeHost`, fixture tables. Std only. | ports |
| `micro-tests` (`tests`) | The dependency rule, the conformance tier. | testkit, vm, format |

The cuts, one line each:

- `format` knows no values or builtins: it checks structure before any value
  exists; `vm` links each builtin pair through the table of `builtins`.
- `builtins` never calls the interpreter. A builtin that runs user code
  (`List.map`) is a state machine returning `Done`, `Fail`, `Call` or `Wait`
  (and `Exit`, for `System.exit`), as in the C VM
  (`docs/vm/03-ir-and-bytecode.md` §4.3), so a task can block inside a callback
  with one stack.
- `diag` is a crate of its own because `builtins` and `vm` both return
  diagnostics and may not depend on each other. Per-context code constants were
  rejected: shared codes need one owner, and the goldens' codes are one list.
- `Vm::load(bytes)` wraps `format`; adapters never import it.
- Interpreter and scheduler share task state, so they stay in `vm` (modules
  `interp`, `sched`) until the crate outgrows review size.
- `testkit` and `tests` sit outside the core: they use `std`, and `tests` needs
  `vm` and `testkit`, which a dev-dependency of `vm` could not give.

The dependency rule is in `AGENTS.md`. Only `micro-builtins` uses `libm`,
which provides the exponential, logarithms and trigonometric functions in
pure Rust on targets without a system math library. The architecture test reads
`cargo tree --target all --all-features` (a dependency behind a target or a
feature counts), checks `#![no_std]` and `#![forbid(unsafe_code)]` as whole
lines, and that every crate under `crates/` is a member or excluded. CI builds
`micro-vm` for `thumbv6m-none-eabi`, which has no `std`.

## 3. Ports and waiting

```text
Clock    now_ns() -> u64                monotonic
Console  write_stdout / write_stderr -> Result<(), WriteError>
         read_stdin(buf) -> Bytes(n >= 1) | Pending | Eof | Failed   never blocks
Memory   available() -> usize           bytes left in the region (section 5)
Files    where the target has a disk (issue #1)
```

A write fails with `Gone` (the reader is gone) or `Failed`. The core ends the
run at the first `Gone`, quietly, with exit 141; an adapter's final flush must
follow `vm/launch.c`, where an explicit exit code of 1 to 255 wins over a gone
reader. A full buffer is not a promise of the port: it becomes a waiting item
with the tasks (phase 7).

A failed run ends with its diagnostic. The JSON form has the C VM's `code`,
`file`, `message` and `range` fields. The plain form shows the message,
source line and caret. Both omit the stack. A prelude failure reports the
user's call, or the user's argument for a direct `CALL` with argument spans
when the prelude names one. The unsupported-builtin message names its key
and arity (§18.5.1). Heap failure emits a fixed diagnostic.

`System.exit` carries the raw `Int` in `Exit::Code`, as the C VM keeps it, and
the adapter maps it at the very end: 1 to 255 stay, any other value is 0. The
adapter flushes standard output first and prints failures on standard error.
Heap failures exit 70 and other failures exit 1. A reader found gone at the
final flush makes a plain
end or a raw code of 0 exit 141, so `System.exit(-1)` and `System.exit(256)`
stay 0 and an explicit 1 to 255 wins. Another write failure at the end is a
`RUNTIME-INTERNAL` diagnostic, exit 1; a program that waits for nothing is the
same. The native adapter buffers standard output as the C VM does, so a reader
is found gone at the first full buffer or at the end. A closed descriptor 1
(`prog >&-`) is not seen: Rust reopens it on `/dev/null` before `main`, where
the C VM exits 1.

`Console` has no flush: `IO.flush` is a no-op and the adapter flushes at the
end. The native adapter reads stdin with a thread that starts at the first read
and reads one chunk each time the VM asks, so `read_stdin` never blocks
(`Pending` when nothing came) and a pipe is not drained for a program that does
not read it; `wait` blocks on the channel when the VM waits for input. An end
of input is one answer, not the end of the thread: asked again, it reads again
(a terminal after ^D). A read error is `Failed`, which is `RUNTIME-INTERNAL`
at span 0, as in the C VM. A closed descriptor 0 (`prog <&-`) differs: Rust's
`stdin` reads it as an empty input, where the C VM fails.

Standard input is one buffer in the VM (`Stdin` in `builtins`, held by the
interpreter and passed in `Env`), as in `vm/input.c`. `IO.gets`, `IO.gets!`, `IO.read` and `IO.eof?` read from
it and ask the host for more only when it is empty. A line
ends at `\n`, `\r` or `\r\n`; invalid UTF-8 becomes one U+FFFD for each
maximal invalid sequence; a line at the end of input needs no ending; an end of
input that `IO.eof?` saw, or that ended a line at a `\r`, is seen again by the
next reader. When the host says
`Pending`, a builtin returns `Outcome::Wait`: the interpreter keeps the
instruction, answers `Status::Waiting` with `stdin` set, and runs the same call
again, which finds the bytes that came in the buffer.

`Float.floor`, `ceil`, `round` and `Math.sqrt` work on the bits and are
exact. `Math.exp`, `log`, `log10`, `sin` and `cos` use `libm`. Their
finite results can differ in the last bit from the C VM's system math
library. Negative arguments to the logarithms fail at the argument span.
Either signed zero gives negative infinity, and `exp` overflow gives
positive infinity.

A String is valid UTF-8 (the loader refuses the rest) and is indexed by
character: `length`, `at`, `slice`, `code` and `reverse` walk the text, and
`bytesize` is its byte count. `compare` orders by bytes, which is the order of
the code points, not of UTF-16 units. A negative index or length is an error,
not a count from the end.

`upcase` and `downcase` use the `char` and `str` mappings of the pinned
toolchain, which agree with the C VM's tables (Unicode 17, final sigma and the
multi-character mappings included) for every scalar value; `text.tsv` and the
local check of `all-code-points.agc` guard it when the toolchain moves. `trim`
removes ASCII space, tab, newline, form feed and return only. A debug String
prints raw the graphic characters of Unicode 17 (6 KiB of ranges, generated
from the C VM's table by `print_ranges.py`) and escapes the rest as `\uXXXX`
or `\UXXXXXXXX`; a joiner prints raw after a raw character that is not blank.

`to_int!` reads `[+-]digits` and `to_float!` `[+-]digits[.digits][e[+-]digits]`
(or the three texts a Float prints for infinity and NaN), ASCII only, with no
space or underscore; a text of an Int outside the range is
`RUNTIME-INTEGER-OVERFLOW`, any other bad text `RUNTIME-INVALID-NUMBER`, both
at the call. A Float is read with `str::parse`, which rounds correctly as the C
VM does. `multiply` refuses a result over 256 MiB (`RUNTIME-INVALID-COUNT` at
the count) and `replace` replaces non-overlapping matches, an empty pattern
matching before every character and at the end. A result is sized first and
reserved with `try_reserve_exact`: a heap that cannot hold it is
`RUNTIME-HEAP-LIMIT`.

`Format.int`, `float` and `text` (what `format("%5.2f", x)` lowers to) check
their numbers again, because bytecode may come from anywhere: a width over
1000, a precision over 50, flags over 7 or a negative number is
`RUNTIME-INVALID-COUNT` at that argument, the width before the flags (the
precision first for a Float). A Float is written by `core::fmt` into a fixed
buffer, which rounds from the exact binary value as C's `%.*f`; the zero flag
does not apply to NaN, `Inf` and `-Inf`. `String.split` and `join` size their
List or text first, like the rest.

`Memory` and `Files` are added with their first user. The core never waits, so
there is no `sleep` or `poll` port. `Vm::run(host, budget)` (`Vm` implements the
`Run` trait with its first interpreter step) runs until the turn budget ends,
the program ends, or every task is parked:

```text
Status::Yielded            the budget is used; call run again
Status::Waiting(Wait)      nothing runs before until_ns or input
Status::Finished(Exit)     main returned, or a diagnostic ended it
```

`run_to_end(vm, host, budget, wait)` is the one loop over it, and `wait` is the
one place that waits: `poll_oneoff` on WASI, a light sleep on a board,
`thread::sleep` on a desktop. The browser cannot block, so its adapter runs one
turn and schedules the next with `setTimeout`. A test's `wait` is
`FakeHost::wait_for(until_ns)`: it moves the clock, and fails the test after too
many waits. A program that sleeps an hour runs in microseconds; waiting for
nothing (no deadline, no input) is `Err(Stuck)`. Timers are VM state compared
with `Clock::now_ns`.

## 4. Data flow

```text
bytes (.agcb)
  -> Vm::load: format (bounds-checked Reader, header and versions, sections,
       structural rules -> Program | LoadError); vm links each (builtin key,
       arity) to an entry or a refusal, builds constants, globals, the entry
  -> run_to_end(vm, host, budget, wait), or the adapter's own loop:
       scheduler picks a task; interpreter runs a turn:
         STEP charges the budget (RUNTIME-STEP-LIMIT, ends the turn)
         CALL_BUILTIN -> builtins(args, host) -> Done | Fail | Exit | Call | Wait
         a big allocation asks Memory first (RUNTIME-HEAP-LIMIT)
       -> Status; Waiting -> the adapter waits, then runs again
  -> Console writes and the exit code
```

The loader follows `docs/vm/08-loader-and-cli.md` §8 and trusts bytecode from
the pinned compiler: a malformed or hostile file is the problem of whoever made
it. It checks what keeps the VM from panicking or misbehaving and returns a
`LOAD-` error for it (safe Rust already rules out memory errors). Any `LOAD-`
code for a bad file is fine: the first fault need not be the C loader's, and
there are no time or size bounds for hostile input beyond the rules below. A
file is at most 256 MiB, counts are checked against the bytes left before
anything is allocated, and the load has a budget of 4 times the file plus 1
MiB. Each table, string and byte constant is charged before it is allocated,
by the size the C loader allocates for it (`format/src/cost.rs`, fixed per
entry and not `size_of`), so a file loads or fails on the budget the same on
any target. This holds although the strings here borrow from the file. The
budget stays with the reader through all the sections. The charge is the C
model, not the Rust footprint (a `Vec<Update>` entry is 32 bytes here and 16 in
C, a `Vec<Builtin>` entry 24 and 8, a name table slot 16 and 8 on a 64-bit
host), so the accepted files do not depend on the target. Every reservation is fallible (`try_reserve_exact`). A load that
runs out fails with `LOAD-TOO-MUCH-MEMORY`; `RUNTIME-HEAP-LIMIT` is for the
run. After a load, a wrong tag or bound is `RUNTIME-INTERNAL`, not a panic.

A builtin that calls a function value for each item (`List.map`, `filter`,
`each`, `any?`, `all?`, `reduce`, `sort_by`, `Range.each`, `Int.times`, `upto`
and `downto`) returns `Outcome::Start(machine)`. The interpreter pushes
a native frame (no instructions, not counted toward the 10,000 frames) and the
machine on its own stack; the machine says which call to make, the callback is
an ordinary frame above the native one, and its `RETURN` resumes the machine
with the result. A failure of the machine is reported at the span of the
`CALL_BUILTIN`, whatever instruction runs when it happens. The counting
loops (`Int.times`, `upto`, `downto`, `Range.each`) charge a step for each
call and the list builtins none, as the C VM does (it charges a turn cost for
each callback, which comes with the scheduler, phase 7). The counts are
program values, 64 bits, so a loop up to `Int.MAX` runs on a board as on the
host. `map` and `filter` keep their results in a vector reserved for the whole
list and build the list from it, so their peak is about twice the result.
`sort_by` asks for the keys of all the items in order, then sorts the item
numbers by key with the stable merge sort of the C VM (an iterative one, in
rounds; keys of one kind, from the first: Int, Float with `-0` equal to `0` and
every `NaN` last, or String by bytes), on vectors reserved before the sort;
a list already in order, or each key below the one before, skips the sort. The
C VM also charges the turn cost `n * rounds` for the sort, which comes with
the scheduler (phase 7). Nothing
recurses, so a block that maps again uses the frame stack and a task can wait
inside a block (phase 7).

A `Result` is a value of its own (`ok`, `error`, `Result.*`, and the
instructions `IS_OK`, `RESULT_VALUE` and `TRY`). `TRY a b` puts the value of an
ok into `R[a]`; on an error it returns `R[b]` from the frame as `RETURN` does,
and in the entry function (one frame) it is `RUNTIME-INTERNAL` at its span.
`error(text)` makes the program's `Error` record, which the loader finds by its
name, six fields and field types (`Program.error`): kind `error`, no code, no
details, no cause, and the location `file:line:column` of the first frame that
is neither native nor a prelude function (at most 16 are passed over, else the
location is empty). An `Error` is kept as it is, given a location only if it
has none. An `Error` prints as `error("message", kind: ..., code: ...)` (what
is still the default is left out), a failed Result that holds one prints as the
`Error` alone, its text is the message, and `==` leaves the location out.
`Enum.parse` and `__fail_arg` need the program's tables and the stack, so the
interpreter answers them (`interp/enums.rs`); a failure in a prelude function is
reported at the call the user wrote (`interp/place.rs`). `__fail_arg` raises a
code that `Code` names (the prelude of the pin raises `RUNTIME-INVALID-COUNT`
and `RUNTIME-UNWRAP-NONE`); a well-formed code that it does not name is
`RUNTIME-INTERNAL`, where the C VM raises the code as written. A location
drops the `./` that the front end puts before a user file under `std/`. The
text of `RUNTIME-UNWRAP-ERROR` is the message of the error, with its kind in
parentheses unless it is `error`. No walk of these values recurses: printing,
equality and the drop of a chain of errors use the explicit stacks of
`value/walk.rs` and `value/drop.rs`.

## 5. Memory

There is no tracing collector. This section is the run; the loader has its own
budget (section 4).

- **Values are immutable, so they cannot form a cycle.** Payloads are
  `alloc::rc::Rc` (not `Arc`: one thread). Counting frees a value when its last
  owner goes: no roots, no safe points, no pause.
- **`List` and `Map` are persistent**, like the C VM's 32-way trie
  (`docs/vm/17-lists.md`): an update copies the path to the changed leaf and
  shares the rest, O(log n) bytes. The VM cannot rely on a sole owner:
  `kept = kept.push(x)` copies `kept` into a call window, so the count is 2 and
  a flat vector would copy everything each time (O(n²)). `Rc::make_mut` on a
  node held alone is an optimization only. The `Map` is a 32-way hash trie
  whose entries carry their insertion number; its keys come in the order of
  first insertion (a repeated key keeps its place, a key deleted and put again
  goes last), found by sorting the numbers (n log n, where the C VM walks a key list in
  n: the table stays a plain trie with no list to compact), so a walk of the
  keys reserves one pointer per entry first. Keys are Ints, Strings and Bytes,
  hashed on `u64` with a fixed key (the C VM draws one per run). Strings and
  Bytes use distinct SipHash domains.
- **A function value is a function number and a snapshot of its captures**
  in one vector reserved exactly (`CLOSURE`, 18.4.5). It prints `<Fn>`, has no
  equality, and drops with the iterative drop of lists, so a chain of closures
  that capture closures is no recursion. `CALL_VALUE` copies the captures after
  the parameters; a value that is not a function is `RUNTIME-INTERNAL` at span
  0, a call that does not match its function the same code at the call.
- **Mutable runtime resources are not values.** Channels, tasks and ATS tables
  live in a resource table in `vm`. An id is an index plus a generation, so a
  stale id never reaches a reused slot (the lookup fails with a diagnostic). A
  value holds an `Rc` handle token; when the last copy drops, the token queues
  its id and the VM frees the entry at the next turn boundary. A closed
  resource is freed at once. A task is owned by the scheduler until it ends; its
  result stays in the entry while a handle lives (awaited or not) and is dropped
  at once if none does. The one leak, a channel whose buffer holds its own
  handle, is bounded by the heap limit.
- **The allocator is the counter.** Each target reserves one fixed region; its
  allocator knows the live bytes. On a board: a global allocator over a static
  array (first-fit to start; size-class pools only if fragmentation shows). On a
  hosted target: the system allocator in a counting wrapper with a limit. Both
  live in the adapter, where `unsafe` is allowed. Drops free by `dealloc`;
  nothing is credited by hand. On native, the binary's allocator counts live
  bytes across threads. `--max-heap` is the exact post-load budget, added to
  the live bytes after the VM and its arguments are ready. Tiny budgets can
  fail where the C VM's GC heap floor lets the run finish. The Memory port
  reports the bytes left for allocations on the VM thread. Host I/O bypasses the
  cap because Rust's I/O and channel allocations can abort on refusal. These
  allocations still count toward the VM's budget.
- **Ask before a big allocation.** Big buffers grow with `try_reserve`, which
  asks the real allocator (fragmentation included) and fails softly: the run
  ends with `RUNTIME-HEAP-LIMIT` (code and exit 70 of the C VM, `docs/vm/05`
  §6.3). The VM reads `Memory::available()` at each `STEP` and native
  callback turn. The 4096-byte margin leaves slack for allocator probes and
  frame growth. The heap-limit report uses static text in both formats.
  Map edits reserve their slot and collision buffers as they copy each path.
  Bulk list builders check each trie node as they build it. Text already
  built into a String buffer can be shared without copying its bytes.
- **Deep values never recurse.** Drop, equality, printing, hashing and JSON
  encoding use an explicit stack; JSON decoding and any walk that cannot be
  iterative stop at a depth limit with a diagnostic. Drop links uniquely
  owned values through a slot in each existing allocation. It removes the
  link before draining that value's children, so shared values are visited
  only when their last owner drops. The list and map trie walks are bounded
  by their index and hash widths. Value nesting needs no extra heap or stack.
- **Text and equality are not charged.** The C VM charges them to the turn
  cost, which only ends a turn: `--max-steps` does not stop them there either.
  Here the turn cost comes with the scheduler (phase 7), and the size of a text
  is bounded by the heap limit (#12). Equality skips a repeated sibling pair of
  shared lists, so `x = [x, x]` repeated is linear where the C VM walks every
  path; it keeps no table, so no general bound is promised.
- **No raw mutable buffer** reaches a program; that would be a language change.
- **The boundary differs from the C VM's:** it counts its own bytes, this VM
  counts the allocator's. Conformance checks only gross cases (the code, exit
  70, stdout a prefix of the unlimited run's); the exact byte is tested here.

Known gap (#12). Clippy catches named allocation APIs such as slice
`to_vec`, `Vec::push`, and `Extend::extend`. The path rules cannot pick
allocating implementations of `From` and `Clone` by receiver type. They
also cannot see clones through generic code or prove that a reserved vector
stays within its reservation.

Tests: `testkit` has a counting allocator (live and total bytes, limit,
`available()`), installed with `#[global_allocator]`; `FakeHost` reports
`Memory` from it. Rows: growth and doubling loops end with the limit and exit
code, output before it intact; the exact size runs, one byte less fails; live
bytes return to the start after the error; n and 2n pushes allocate under 2.5
times (a flat vector gives about 4), the same for `Map.put`; a million channels
created and dropped are reclaimed and a stale id is refused; a million-deep
list drops, compares and prints on a small-stack thread.

The heap sweep runs every committed golden in its own process with its
arguments and stdin. The counting allocator measures the exact budget
needed by allocation requests and step checks. Both tiers include zero,
the step margin and its neighbors, the allocation peak, the measured
budget and one byte less. The fast tier adds a midpoint and
`MICRO_SLOW=1` adds up to 31 evenly spaced limits. The outcome must match
the golden at and above the measured budget. Below it, exit 70 must come
with the exact heap diagnostic and prefixes of golden stdout and program
stderr. The VM drops with a zero limit and live bytes must return to the
baseline.

## 6. Decisions

- Rust, `no_std` + alloc, no `unsafe` in the core. If the spike shows speed or
  size needs it, one module of `value` takes it, with a recorded decision.
- Limits are set by the adapter: `max_steps` and the region. A board gives a
  small region; running out is a diagnostic, not an abort.
- A profile, not an accidental subset: `core` is a table in `builtins` (Int,
  Float, String, List, Map, JSON, tasks, timers, stdio, files where the target
  has them). An unlisted builtin links to a refusal, so a program that never
  calls it still runs.
- One bytecode version, no code for older files (as in the C VM).
- Pull model for waiting (section 3): it makes the browser possible and the
  tests instant.

## 7. Versions

The format is specified upstream in `docs/vm/18-bytecode-format.md`.
Its §18.1 says when each version changes and that a reader accepts a file
only when both versions match.

## 8. Folder tree

```text
crates/core/{diag,format,ports,value,builtins,vm}/   micro-<name>
crates/adapters/{native,wasi,browser,esp32,pico}/
crates/{testkit,tests}/
fixtures/format/<area>/<case>.hex + .expect      hand built
fixtures/conformance/MANIFEST, PROFILE, SKIP; <name>.agcb + .agc + .expected
                                                 upstream goldens, per phase
```

A board with a HAL crate or its own toolchain (Xtensa for ESP32) becomes a
workspace of its own under `adapters/<board>/` (own `rust-toolchain.toml` and
lock file), listed in the root `exclude`. The core does not change.

## 9. Out of scope

A JIT; threads and a multi-core scheduler; TLS, TCP, HTTP, processes, `extern`
(FFI), the environment, sockets (they fail with `RUNTIME-UNSUPPORTED-BUILTIN`);
a compiler (the pinned `agentica compile` makes every `.agcb`); session loads
and the REPL; reading more than one format version.
