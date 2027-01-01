# Design

This document explains how agentica-micro is built. It is a small virtual
machine (VM) that runs Agentica bytecode (`.agcb` files). It is aimed at WASI
(the WebAssembly System Interface), the browser, the ESP32 and the Raspberry Pi
Pico (small boards with a microcontroller).

Upstream means the official Agentica project, which this VM follows. The pinned
release is the one upstream version that this VM targets.

The plan and the reasons are in issue #1. The rules are in `AGENTS.md`. A crate
folder is created with its first code, so a listing can name a target that
has no crate yet.

## 1. Shape

The VM works like a pure function. Its inputs are a program, a host and a
budget. Its output is a series of effects, such as writes to output. The host is
the machine the VM runs on. The budget limits how much work one call does.

Everything that touches the machine is behind a trait (a Rust interface). So the
same core runs on four kinds of target. It also runs in a unit test with no I/O
(input and output).

The core is `no_std`. It uses Rust without the standard library, and only
`alloc`, the part that allows heap memory.

```text
  adapters    native  wasi  browser  esp32s3  pico  android  ios
  (outside)   board  canvas  vulkan  link
              one crate per target: a host, an entry point, the wait;
              board: the host modules that the boards share;
              canvas: the module Canvas, for each screen;
              vulkan: the renderer of Canvas and Scene;
              link: pipes, the Link host module and its loop
                          | depend inward
                          v
  core        vm --> builtins --> value --+
  (inside)     |         |                +--> diag
               +--> format ----------------+
               +--> ports (traits)
              no_std + alloc, no unsafe, no I/O, no clock, no threads
```

The design uses hexagonal architecture, also called ports and adapters. The core
talks to the machine only through ports (traits). Each target supplies an
adapter. This fits, because there are several real adapters and one more: the
fake host of the tests.

The core is also split into bounded contexts. A bounded context is a part of the
code that has its own job and changes for its own reasons. The parts here are
format, values, library and execution. The design does not use aggregates,
repositories or service layers from domain-driven design. A VM has no use for
them.

## 2. Contexts

| Crate (folder) | Owns | Depends on |
|---|---|---|
| `micro-diag` (`core/diag`) | Every stable code (`Code`, one macro list), `Diagnostic` (code, optional span). | nothing |
| `micro-format` (`core/format`) | The `.agcb` file: header, versions, sections, opcodes, loader rules, `Program`. | diag |
| `micro-ports` (`core/ports`) | Host ports: `Clock`, `Console`, `Memory`, `Files`, `Net`, `HostRegistry`. | nothing |
| `micro-value` (`core/value`) | `Rc` values, persistent `List` and `Map`, iterative drop and walks, JSON values and their parser. | diag |
| `micro-builtins` (`core/builtins`) | The `core` profile: the link table from an upstream key and arity to an entry, and the entries. The refusal of a pair outside it is made by `vm`. | value, diag, ports |
| `micro-vm` (`core/vm`) | `Vm::load`, linking, interpreter, scheduler, timers, resource table, limits, `run_to_end`. | format, value, diag, ports, builtins |
| `adapters/*` | One host per target: entry point, wait, memory region (`hosted` shares `std` code for `native`, `wasi`, `android`, `ios` and `browser`, such as the limits and the answers of `Store`, `Phone` and `Sound`). | vm, ports |
| `micro-board` (`adapters/board`) | The `Serial` and `Gpio` host modules of the boards over a `Wiring` trait, the `Screen` module's `Panel` trait and one shared function table, and `drive`, the run loop that completes their parked reads. `no_std`. | vm, ports |
| `micro-link` (`adapters/link`) | The `Pipe` of messages between two VMs, its `Twin` copies for VMs with no memory in common, the `Calls` of one VM that wait on it, the `Link` host module, and the loop that serves it. `no_std`. | vm, ports |
| `micro-android` (`adapters/android`) | The host module `AndroidCanvas` (`canvas-android/src/canvas.agc`), the surface that the VM thread and the UI thread share, which is the `Screen` of `Canvas`, and the run loop that completes the parked calls. A frame is shapes or a checked tree of Android's own widgets (`tree.rs`). It gives `micro-vulkan` the window, the frames, the log and the pen of the texts. Java keeps the bitmap of an image while a frame shows it. | canvas, hosted, link, vm, vulkan, ports |
| `micro-ios` (`adapters/ios`) | The VM as a library that an app links (`app/main.m`, a view on a `CAMetalLayer`). `run.rs` runs the one program of the bundle, each VM on its own thread, with `Canvas`, `AndroidCanvas`, `Scene`, `Store`, `Phone`, `Sound` and `Link`, and `window.rs` is what those threads share with the renderer and the touches: the `Screen` of the one and the `Frames` of the other. There is no other painter, so a text or a polygon that Vulkan cannot draw is left out, a frame that it refuses for another reason is dropped, each with a line in the log, and a program ends when the renderer does. The app writes the texts with Core Text, and `letters.rs` turns its numbers and pixels into those of `Canvas`. `pictures.rs` reads the sides of a PNG for `Canvas.load`, and the app decodes it with Image I/O. `store.rs` has the files of `Store`, and the app does what `Phone` asks with UIKit. `sound.rs` makes samples of the files of `Sound`, and `app/sound.m` plays them with `AVAudioEngine`. The app links MoltenVK, which makes Metal calls of those of Vulkan, and no other target has it. | canvas, hosted, link, vm, vorbis, vulkan, ports |
| `micro-vulkan` (`adapters/vulkan`) | The renderer that draws the frames of `Canvas` with Vulkan, on a thread of its own, with the meshes of `Scene` in the same frame, which the page of the browser draws too. It knows no Java: a `Window`, the `Frames` and `App` come from the adapter. It builds for Android and iOS, and one file for each has its surface and its extensions; elsewhere it never turns on. | canvas |
| `micro-vorbis` (`adapters/vorbis`) | Decodes an OGG file with Vorbis that is in memory, a part at a time. It knows no target and no `Sound`. The decoder is one C file of others, `stb/stb_vorbis.c`, in a `no_std` crate: it takes all its memory from one block whose size the caller says, and refuses a file that needs more. It had memory faults with files made to harm, so it is only for the files that come with an app. `build.rs` compiles it with the C compiler that links Rust, or with that of Xcode for iOS; on another machine the types for iOS are checked without it. | nothing |
| `micro-canvas` (`adapters/canvas`) | The host module `Canvas` (`canvas.rs`) over a trait, `Screen`: its size, a place for one frame, and the events, with the numbers of the fingers (`fingers.rs`). The time comes from the `Clock` that an adapter gives. A parked `Canvas.present` is over when the screen takes a frame (one waits at most; the contract is on `present` in `canvas/src/canvas.agc`), and `Canvas.wait` when there is an event (`event.rs`). A frame is the words of its shapes (`frame.rs`), or what an adapter makes in place of them. An image is a resource of the program (`image.rs`): the frames that show it hold it too, with a limit on the bytes of all of them. A sheet is a resource too, up to 1,024 at a time: the cells of an image that it holds, each one drawn with the words of a sprite. So is a layer (`layer.rs`): the words of recorded shapes, copied into the frame moved and scaled, up to 262,144 of them in all. `gpu.rs` makes of a frame the quads that a GPU draws, with its texts in one image (`letters.rs`). The host module `Scene` (`boards/android/scene.agc`) is here too, for a renderer that draws it or for none: `scene.rs` puts its meshes (`mesh.rs`) in the frame, and `space.rs` has the matrices. `android_canvas.rs` has the table of `AndroidCanvas`. | hosted, ports |
| `micro-browser` (`adapters/browser`) | The VM as a module that a page loads: `turns` runs a program for a slice of time and says when to go on, and `page/micro.js`, written by hand, makes the calls. `page/input.js` hears the touches and the keys. `window.rs` is the `Screen` of `Canvas`, `painter.rs` gives the page the quads, the images and the meshes of a frame, and `page/gpu.js` chooses at the first frame what draws them: `page/webgpu.js`, or `page/webgl.js` with `page/meshes.js` where the browser has no WebGPU. The page writes the texts and gets the pictures of `Canvas.load`, whose call is parked meanwhile. `store.rs` parks the calls of `Store` until `page/store.js` has asked the IndexedDB of the browser. `sound.rs` parks the two calls of `Sound` that read a file, and `page/sound.js` plays the clips and the music with Web Audio. `page/phone.js` does what a page can of `Phone`. `AndroidCanvas` has no widgets, and its `vulkan` turns the meshes of `Scene` on and off. `workers.rs` and `page/workers.js` start the children of `Link`, and `page/child.js` is a child. No crate or tool ties Rust to JavaScript. | canvas, hosted, link, vm, ports |
| `micro-testkit` (`testkit`) | `FakeHost`, fixture tables. Std only. | ports |
| `micro-tests` (`tests`) | The dependency rule, the conformance tier. | testkit, vm, format |

The cuts (where the crates are split), one line each:

- `format` knows no values or builtins. It checks the structure before any value
  exists. `vm` links each builtin (its key and arity, the number of arguments)
  through the table of `builtins` and the registry in section 3.
- `builtins` never calls the interpreter. A builtin that runs user code, such as
  `List.map`, is a state machine. That is an object that keeps its own progress
  between calls. It returns `Done`, `Fail`, `Call` or `Wait`, or `Exit` for
  `System.exit`. This is as in the C VM (`docs/vm/03-ir-and-bytecode.md` §4.3).
  So a task can block inside a callback and still use one stack.
- `diag` is a crate of its own. `builtins` and `vm` both return diagnostics, and
  neither may depend on the other. Per-context code constants were rejected.
  Shared codes need one owner, and the golden tests (tests that compare output
  with a saved file) use one list of codes.
- `Vm::load(bytes)` wraps `format`. Adapters never import it.
- The interpreter and the scheduler (the part that picks which task runs next)
  share task state. So they stay in `vm`, in the modules `interp` and `sched`,
  until the crate is too large to review easily.
- `testkit` and `tests` sit outside the core. They use `std`, the full Rust
  standard library. `tests` needs `vm` and `testkit`. A dev-dependency of `vm`
  (a crate that only tests use) could not give them to it.

The dependency rule is in `AGENTS.md`. Only `micro-builtins` uses `libm`. It is
a math library written in pure Rust, for targets with no system math library. It
provides the exponential, logarithm and trigonometric functions. The
architecture test runs `cargo tree --target all --all-features`. It lists every
dependency, including ones behind a target or a feature. It reads the
excluded board crates the same way, through their manifests; their platform
crates are `EXTERNAL` rows of those crates only. An external crate for tests only
is a `DEV_EXTERNAL` row: `ash`, whose Vulkan types come from the official
registry, checks the declarations of `micro-vulkan`. It checks that
`#![no_std]` and `#![forbid(unsafe_code)]` appear as whole lines. It also checks
that every crate under `crates/` is a workspace member or excluded. CI builds
`micro-vm` for `thumbv6m-none-eabi`, a target with no `std`.

## 3. Ports and waiting

```text
Clock    now_ns() -> u64                monotonic
         coarse() -> Option<CoarseClock>   same origin, sample and tick in ms
Console  write_stdout / write_stderr -> Result<(), WriteError>
         flush_stdout() -> Result<(), WriteError>   IO.flush drains stdout
         write_notice(bytes)   worker crashes and the unobserved summary
         read_stdin(buf) -> Bytes(n >= 1) | Pending | Eof | Failed   never blocks
Memory   available() -> usize           bytes left in the region (section 5)
Files    where the target has a disk (issue #1)
Net      sockets, where the target has a network (below)
HostRegistry   board functions declared in a host module, and the
               on_cancel hook for their parked calls
```

### Host functions

An adapter can pass a `micro_ports::HostRegistry` to
`Vm::load_with_registry(bytes, registry)`. The registry borrows a slice of
`HostFunction` entries and an optional `on_cancel` hook. Each entry gives
the key, parameter types, return type and a non-blocking Rust callback.
The callback can borrow board state. Keep the entries and state alive for
the life of the VM. `Vm::load(bytes)` uses an empty registry.

The pinned C VM looks up the key and arity in fixed tables. It has no host
registration API. Micro checks every registration before loading the file.
A duplicate key and arity, or a pair already in the core or outside-profile
tables, fails with `LOAD-HOST-CONFLICT` and names the pair. This applies even
to unused entries. A missing pair is an unknown builtin (exit 2). The
interpreter reads the link directly, with no search on a call.

`NetRandom.bytes(count)` (`boards/net/random.agc`; the declaration the
`websocket-client-micro` package also ships) is registered by the hosted
adapters (`micro-hosted`, which the native, WASI and Android adapters
compose) and served where the target exposes `/dev/urandom`: there it
reads exactly `count` bytes from that source in the serving process —
no clock seed, at most 64 bytes asked, and a read that cannot give the
count refuses the call (`RUNTIME-HOST`) instead of giving fewer bytes.
Where the target exposes no such source the registration is still
there through `micro-hosted` but every call refuses the same way;
boards that compose no hosted adapter register nothing, so a program
that links the call is refused at load there.

The bytecode gives only the key and arity. The adapter must match the source
declaration. The VM checks arguments and the callback's return against the
registered types. `HostValue` carries Rust numbers, a bool, an owned String
or a vector of bytes. Void can complete a call or a Result. Narrow integers
must fit. UInt64 and Float32 can pass between host calls. The loader still
refuses Float32 constants and type records.

Nested `HostType` descriptors borrow static data. A struct descriptor gives
the type name and the types of its fields in declaration order. An enum
descriptor gives the type name and a list of variant names with their
payload types. Use non-generic structs and enums whose contents can all
cross the port. The program tables can omit module names. When linking a
host call, the VM checks each named type in its signature. Two structs with
the same name and field count, or two enums with the same name and variant
count, give `LOAD-AMBIGUOUS-HOST-TYPE` with that name. The builtin Error
record uses the loader's checked index in `Program.error`.

`HostValue::Compound` holds a `HostTree`, a flat sequence of `HostNode`
values. Each parent comes before its children, in depth-first order.
`nodes()` borrows the slice. `into_nodes()` takes its vector. Start with
`HostTree::default()` or reserve space for n nodes with
`HostTree::try_with_capacity(n)`. Append with `try_push`. It returns the
rejected node and leaves the tree unchanged if the buffer cannot grow or a
scalar would contain another tree.

- `Scalar` holds one scalar value.
- `List(n)` precedes n items. `Map(n)` precedes n key and value pairs in
  insertion order. Keys must be distinct and all of the declared kind
  (Int, String or Bytes).
- `Optional(false)` has no child. `Optional(true)` has one.
- `Result(true)` has the success value, or no child for `Result[Void]`.
  `Result(false)` has the full `Error` struct with kind, message, optional
  code, details, optional cause and location. A cause is another Error.
- `Struct(name)` precedes the fields. `Variant(name, tag)` precedes the
  payload of that variant of the named enum.

Use `HostReturn::Value(HostType::Result(...))` to return a whole Result
tree. With `HostReturn::Result(inner)`, the VM wraps a success in `ok`.
Both forms turn a callback error into an error Result with kind `host`.
For other returns, a callback error raises `RUNTIME-HOST` with its message.

The VM checks each argument and parses exactly one tree per compound
return. A shape mismatch raises `RUNTIME-HOST`. Both conversions use
explicit stacks with fallible growth. A failure to allocate in the VM is
`RUNTIME-HEAP-LIMIT`. Dropping the flat buffer takes constant stack space.
These rules belong to micro.

`HostType::Message` is a value of whatever type the program's own declaration
names: the adapter registers it with no list of fields, and the checker knows
the type. `HostValue::Message` holds the value in a flat form, for another VM
that runs the same file: for each value a tag, then a number, a length or the
index of a struct or a variant in the program. The adapter moves the bytes and
does not read them. It is not a file format and has no version. A value that
holds a resource, a Float32 or a UInt64 raises `RUNTIME-HOST`, before the
callback runs. A message can be returned on its own or as the
success value of a result, including a result supplied by the callback. Other
uses inside another type fail at load with `LOAD-HOST-NESTED-MESSAGE`.

The VM trusts the bytes as little as any other answer of a callback. A count is
checked against the bytes that are left before any room is asked for, no walk
recurses, and bytes that are not exactly one value raise `RUNTIME-HOST`. The VM
cannot see that a value has another type than the one declared. The program may
then fail later or read a wrong value, such as another field, but never panic:
all functions that share a pipe must declare the same message type. A value
that shares its parts is written once for each use. The heap limit bounds
allocations. A registry can also set a byte cap through `max_message`, based
on the arguments before the message. If the flat form exceeds it, the
callback receives `HostValue::MessageTooBig`.

A callback returns `Result<HostCall, &'static str>`. `HostCall::Done`
and an error complete the call as above. `HostCall::Pending(ticket)`
parks the calling task, as described below.

A `resource` type is `HostType::Resource(name)`. The name is the
adapter's; qualify it ("Board.Counter") when two modules declare the
same short name, because the bytecode has no resource type record.
`HostValue::Resource(id)` carries the host's own `u64` id for one
resource: the callback mints it, the VM echoes it back on later
calls. The VM keeps one slot per live (name, id) (section 5), stamped
with the declared name and found by a scan of the live slots; an id
returned again while live shares its slot, so the host hears one
release after the last copy of either. A host may reuse an id for a
new resource only after it has drained that id's release. One return
holds at most one resource: bare or under Optional and Result. A
resource type under a List, Map, struct or enum payload of a return
type fails at load with `LOAD-HOST-NESTED-RESOURCE`, naming the
function; a host with many resources returns plain ids or takes one
call per resource. Parameters may nest resources.
Converting an argument checks the slot, its generation and the name;
a stale handle or a different resource type is `RUNTIME-HOST`, never
a panic. The checker refuses `==`, `to_s`,
interpolation and JSON encoding of resources, so those paths never
see one from a compiled program; a resource value prints as its
type name in angle brackets, like a task or channel. Dropping the
last program copy queues the slot at the next turn boundary; the VM
frees it and queues a `HostRelease { name, id }`. The adapter drains
releases between turns with `Vm::take_releases()` and frees its own
state then. At the end of a run the VM also releases what any task,
channel, frame, register or global still holds, except a resource
returned as the program result. The table keeps room for one release
per live slot; each callback reserves one more first. If converting a returned
resource fails before it reaches the table (`RUNTIME-HOST` for a wrong
shape, or the heap limit), the VM still queues its release. Only the
resource in the declared position counts: the first resource id of a
value whose type holds one; any other id in a malformed value is never
taken. So the heap limit loses no release. A drain moves the queue
out; when the new list does not fit, it returns an empty list and the
entries wait for the next drain.

### Parked calls

A parked call uses the scheduler's park path. `Pending(ticket)`
sets the task's host wait and returns `Flow::Park`, so the call
instruction retries when the task wakes. The adapter finishes the
call with `Vm::complete_host(ticket, outcome)`; the outcome is
stored in the task slot and consumed by the retry, converted as the
callback's own answer, so the callback runs once. The park records
the call's resource type, and a resource in the outcome enters the
table when `complete_host` accepts it (sharing a live slot), held
beside the outcome until the task reads it. So it comes back as
exactly one release whatever happens to the task. An unknown or
already completed ticket, or any ticket once the run has ended,
returns `false`. When the table cannot take the resource it returns
`RUNTIME-HEAP-LIMIT`; the task stays parked and the host keeps it.
Two tasks on one ticket is a host bug and fails the second call with
`RUNTIME-HOST`, and so does a parked call when the registry has no
`on_cancel` hook: every accepted ticket is consumed or reported once,
never dropped in silence. The refusal comes after the board callback
ran, so install the hook before registering any function that can
park. A host never reuses a ticket id (it takes them from a
counter): the VM cancels a completed but unread outcome, and the host
cannot tell when that outcome was read, so a reused id would make the
cancel name the new call. Cancelling a parked task, or one whose
outcome is stored but not yet read (or the end of the run), removes
the waiter and calls the registry's `on_cancel` hook at once with a
`HostCancel`: the ticket and the stored outcome, so data such as bytes
read from a device goes back to the host. The hook runs before the
next instruction, so a later host call of the same turn finds the
data back in place. The VM allocates nothing for a cancel, so it
cannot fail at the heap limit. The hook must not panic (the unwind
leaves `Vm::run` and that cancel is lost), must not allocate without
bound (it shares the heap, so the board reserves ahead) and cannot
touch the VM (`run` holds it). Several cancels, from one `Task.cancel`
of a task tree or from the end of the run, come in no set order, so a
board puts data back by ticket or stream order. A VM dropped before
`Finished` reports nothing. A resource id in a reported outcome is
only a report: the VM still owns it, the program may still hold a
copy, and its one release always comes after the hook. A cancelled
ticket only means "abandon the work": the host never frees, reuses or
keeps a resource because of it. `Vm::host_open(ticket)` says whether a
call is still open (parked, or completed and unread); a host that keeps
data per completed ticket, such as where its bytes sit in a stream, drops
it once the ticket is closed, since a read outcome is never reported.
The never-reuse rule above matters here too: a reused id would make
`host_open` true again for the new call and keep the stale record.
It reads the task table and allocates nothing. `Wait` carries `host` when
nothing runs but host waits. `run_to_end` reports `Stuck` for
that case, because its wait closure cannot complete a ticket; an
adapter with parking calls drives `Vm::run` itself and completes
tickets from its event loop. One parked task does not block others:
the scheduler picks the next ready task as for any other wait.

### Output, diagnostics and stdin

A port can report `Gone` (the reader has gone) or `Failed` to a program write.
The core ends the run quietly with exit 141 on `Gone`. Hosted adapters drain
stdout between VM turns. A warning or notice on a separate stream leaves
stdout alone. On Linux, descriptors with the same device and inode share
the output buffer for program writes and the first failure. A notice drains
that buffer first to preserve order. The host retains failures for later
writes and settles them at exit if the program makes no further writes. See
`vm/output.c` and `vm/launch.c`.

A failed run ends with its diagnostic. A diagnostic has a span, which is the
place in the source. The JSON form has the C VM's `code`, `file`, `message` and
`range` fields. The plain form shows the message, the source line and a caret
(^). Failed worker tasks include a stack and spawn site. The prelude is the
set of built-in library functions, written in Agentica. A failure in a prelude function is
reported at the user's call. For a direct `CALL` with argument spans, it is
reported at the user's argument, if the prelude names one. The message for an
unsupported builtin names its key and arity (§18.5.1). A heap failure emits a
fixed diagnostic, with the same text every time.

`System.exit` carries the raw `Int` in `Exit::Code`, as the C VM keeps it. The
adapter maps the code at the very end. Codes from 1 to 255 stay as they are, and
any other value becomes 0. The adapter flushes standard output first, and prints
failures on standard error. A heap failure exits 70. Other failures exit 1.

On WASI preview 1, `proc_exit` accepts exit codes `0..126` only: under
`wasmtime`, codes `126..255` (including `141` for a broken pipe) trap and end
with exit status `1`.

A reader found gone at the final flush turns a plain end, or a raw code of 0,
into exit 141. So `System.exit(-1)` and `System.exit(256)` stay 0, and an
explicit 1 to 255 still wins. Another stdout or stderr write failure is a
`RUNTIME-INTERNAL` diagnostic with exit 1. A program that waits for nothing gets
the same diagnostic and exit 1.

Hosted stdout and stderr each hold 64 KiB. A warning includes its newline.
A write that fits can finish before a failure reaches the program. A tty
flush reports errors at once. A failure during a write or flush keeps the
task stack. A failure first reported at exit has no stack. Rust reopens a closed
descriptor 1 on `/dev/null` before `main` runs. The C VM exits 1 in that case.

Notices share a 64 KiB ring and a 1 MiB queue. Once the queue is full the
host drops whole notices, including the summary. All crashes still count.
Linux drains pipes through a separate nonblocking descriptor. At exit the
host gives that pipe 30 seconds to drain, then drops the rest. Without a
nonblocking descriptor, including on WASI preview 1, notices wait for a
program stderr write or exit and the host write can block. Wasmtime can
report fd 2 writable even when a one-byte write would block.

The native adapter reads stdin in a thread. The thread starts at the first read,
and it reads one chunk each time the VM asks. So `read_stdin` never blocks. It
returns `Pending` when nothing has come yet. A pipe is not drained for a program
that does not read it. `wait` blocks on the channel when the VM waits for input.
An end of input is one answer, not the end of the thread. When asked again, the
thread reads again, as a terminal does after ^D (Ctrl+D, the end of input). A
read error is `Failed`. That is `RUNTIME-INTERNAL` at span 0, as in the C VM. A
closed descriptor 0 (`prog <&-`) differs. Rust's `stdin` reads it as an empty
input. The C VM fails instead.

Standard input is one buffer in the VM. The buffer is `Stdin` in `builtins`. The
interpreter holds it and passes it in `Env`, as in `vm/input.c`. `IO.gets`,
`IO.gets!`, `IO.read` and `IO.eof?` read from it. They ask the host for more
only when it is empty.

A line ends at `\n`, `\r` or `\r\n`. Invalid UTF-8 becomes one U+FFFD (the
replacement character) for each maximal invalid sequence. A line at the end of
input needs no ending. An end of input that `IO.eof?` saw, or that ended a line
at a `\r`, is seen again by the next reader.

### Waiting

When the host says `Pending`, a builtin returns `Outcome::Wait`. The interpreter
keeps the instruction and parks the task. The scheduler checks for input
between turns and puts woken readers at the back of the ready queue. It
returns `Status::Waiting` with `stdin` set when no task is ready. A woken task
retries the call.

### Numbers and strings

`Float.floor`, `ceil` and `round` work directly on the bit pattern of the
number, and their results are exact. `Math.sqrt`, `exp`, `log`, `log10`, `sin`
and `cos` use `libm`. Its `sqrt` is correctly rounded, so it is equal to that of
the C VM. For a finite result of the others, the last bit can differ from the C
VM's system math library. A negative argument to a logarithm fails at the
argument's span. For a logarithm, either signed zero gives negative infinity. An
`exp` overflow gives positive infinity.

A String is valid UTF-8 (a text encoding). The loader refuses any other bytes. A
String is indexed by character, not by byte. A String keeps its length in
characters beside its pointer, counted once when it is made (a slice or a
concatenation adds up the counts it has), so `length` does not walk the text.
`at` and `slice` index an ASCII String by byte. Any other String walks from its
start, its end or the last index found, whichever is nearest. The C VM keeps
that last index per task; micro keeps one per VM, held weakly. Either way a loop
over a String in order walks each character once. `code` and `reverse` walk the text. `bytesize` is its
byte count. `compare` orders strings
by bytes. That is the order of the code points (the numbers of the characters),
not the order of UTF-16 units. A negative index or length is an error. It is not
a count from the end.

`upcase` and `downcase` use the `char` and `str` case mappings of the pinned
toolchain (the fixed Rust version in `rust-toolchain.toml`). Those mappings
agree with the C VM's tables for every scalar value. The tables are Unicode 17.
They include final sigma and the mappings that give several characters.
`text.tsv` and the local check of `all-code-points.agc` guard this when the
toolchain moves. `trim` removes only these ASCII characters: space, tab,
newline, form feed and carriage return.

A debug String prints the graphic characters of Unicode 17 as they are. Graphic
characters are the ones that show on screen. The ranges are 6 KiB. They come
from the C VM's table, generated by `print_ranges.py`. The other characters are
escaped as `\uXXXX` or `\UXXXXXXXX`. A joiner (a zero-width joiner,
non-joiner or tag character) prints raw after a raw character that is not blank.

`to_int!` reads `[+-]digits`. `to_float!` reads
`[+-]digits[.digits][e[+-]digits]`, or one of the three texts that a Float
prints for infinity and NaN (not a number). Both accept ASCII only, with no
space and no underscore. A text that is an integer but outside the Int range
gives `RUNTIME-INTEGER-OVERFLOW`. Any other bad text gives
`RUNTIME-INVALID-NUMBER`. Both errors are reported at the call. A Float is read
with `str::parse`, which rounds correctly, as the C VM does.

`multiply` refuses a result over 256 MiB (`RUNTIME-INVALID-COUNT` at the count).
`replace` replaces matches that do not overlap. An empty pattern matches before
every character and at the end. A result is sized first, then reserved with
`try_reserve_exact`. A heap that cannot hold it gives `RUNTIME-HEAP-LIMIT`.

`Format.int`, `float` and `text` are the calls that `format("%5.2f", x)`
compiles to. They check their numbers again, because the bytecode may come from
any source. A width over 1000, a precision over 50, flags over 7, or a negative
number gives `RUNTIME-INVALID-COUNT` at that argument, the width before the
flags (the precision first for a Float). A Float is written by `core::fmt` into
a fixed buffer. It rounds from the exact binary value, as C's `%.*f` does. The
zero flag does not apply to NaN, `Inf` and `-Inf`. `String.split` and `join`
size their result (a List or a text) first, like the other builtins.

### The turn loop

`Memory` and `Files` are added with their first user. The core never waits, so
there is no `sleep` or `poll` port. `Vm::run(host, budget)` runs at most one
turn. The scheduler uses one FIFO. New, yielded, and woken tasks join at the
back. Each turn has 2,000 units. A merged `STEP` charges its full count
before yielding. Variable work in an opcode or builtin charges turn units
without spending `--max-steps`. A task yields after the instruction or
native callback boundary that spends its turn. A smaller caller budget can
split a turn into slices. Stdout has no backpressure: C parks a task when its
64 KiB stdout buffer fills, so a task printing over 64 KiB in one turn can
interleave differently.

```text
Status::Yielded            the turn or slice ended; call run again
Status::Waiting(Wait)      nothing runs before until_ns or input
Status::Finished(Exit)     main returned, or a diagnostic ended it
```

A board with parking host calls runs `micro_board::drive` instead. The board
hears cancelled reads through its `on_cancel` hook, at once, and puts their
bytes back by stream position. After each turn `drive` takes the releases, then
completes the calls that can complete; when it ends a run early (`Stuck` or a
failure to complete a call) it calls `Board::close_all` first, and after a
normal end a port or pin still open is a leak.

`run_to_end(vm, host, budget, wait)` is the one loop over `Vm::run`. `wait` is
the one place that waits. It uses `poll_oneoff` on WASI (a call that waits for
an event or a time), a light sleep on a board, and `thread::sleep` on a desktop.
The browser cannot block. So its adapter runs turns for 8 ms at most and gives
control back to the page, which goes on with a message to itself, with
`setTimeout` when the program waits, after it painted a frame, or when a
picture, an answer for `Store` or `Sound`, or an input came. A program that
draws gets no turn while its page is hidden, and no program gets one while the
page around it holds it (`hold` of `page/micro.js`). Then the children of `Link`
get none either, and time goes on, as on Android. A test's `wait` is
`FakeHost::wait_for(until_ns)`. It moves the clock, and it fails the test after
too many waits. In a test, a program that sleeps for an hour runs in
microseconds, because `wait_for` moves the clock. Waiting for nothing (no
deadline and no input) gives `Err(Stuck)`. The VM rounds `Clock::now_ns` down to
milliseconds for sleep and wait deadlines. On Linux a deferred channel wait of
at least 1000 ms starts at the coarse sample plus two ticks and 2 ms when
available. WASI and QEMU use exact time. It returns deadlines in nanoseconds.
Equal deadlines fire in insertion order. The scheduler checks timers after a
turn and when it runs out of ready tasks. A channel timeout starts at the end of
the next turn, at the next channel wait, or when the scheduler goes idle.

`Task.cancel` ends descendants before their parent. It removes parked tasks
from their wait queues and disarms their timers. Ready and stdin queues use
links in the task slots for direct removal. A channel gives a cancelled
task's reservation back in send order. A cancelled stdin reader leaves the
VM queue. The hosted reader can still have a read in flight, whose input is
available to the next reader.

A worker failure emits one record on stderr. In JSON, it adds `task`,
`spawned_at`, and the worker's `stack` to the diagnostic. Stack entries include
the function and location, a repeat count or tail-call marker when applicable,
and `stack_omitted` when the trace is cut to the first 15 and last 5 entries.
Native and prelude frames are skipped so the trace points to user code. The
plain form prints the same worker stack below the caret. Worker reports use
the live frames before the VM frees them. A runtime diagnostic includes the
running task’s stack when at least two frames are visible in main, or when
a worker has any visible frames. A fatal worker diagnostic includes its
spawn site.

An await of a failed task with a non-Result return type raises
`RUNTIME-TASK-CRASHED` or `RUNTIME-TASK-CANCELLED`. An await of a failed task
returning a Result returns an error with kind `task.crashed` or
`task.cancelled`. A timed await wraps a settled result in `Await.Done`. A
crash becomes observed when an await reads it. If main returns with crashes
still unobserved, the VM reports the count and the first crash, then exits 1.
Hosted adapters write this summary after flushing stdout.
For dropped tasks, the VM keeps the count and the earliest unobserved crash
text.

### The instructions

The code of a function stays as the bytes of the file, so it takes no heap. An
instruction is one read of 8 bytes and one jump. `interp/local.rs` has the loop
for the instructions that stay in their frame: moves, constants, steps, jumps,
scalars and the parts of a value. It holds the code, the registers and the pc
of the top frame, and writes the pc back when it ends. Any other instruction
ends the loop, which starts again on the frame that is then on top. `advance`
does a call, and a return to a frame with instructions, by itself; the rest
runs in `exec`.

The register file of a task stays at its longest. A frame that ends lets go of
the values in its registers that hold a count, and leaves the plain ones there:
the compiler never reads a register before it writes it.

A span is read only for an error, from the pc. A write of an Int, a Float or a
Bool over one of its kind is one store, because there is nothing to let go.

### The profile

The feature `profile` of `micro-vm` (off by default, and not tied to debug or
release) counts what a run does. Without it there is no code and no field.
With it, `turn` calls `before` and `count` (`interp/profile.rs`) around each
instruction, and `local` runs one instruction at a time while a profile counts.
No other place knows of it, except the clone and the drop of `Value`, which
count themselves.

`Vm::start_profile(clock, sample)` starts it, and `Vm::write_profile` writes
the rows as text into any `fmt::Write`, so every adapter gives the same
report. The core reads the time only from the `Clock` port, around each
builtin. Its tables use the heap of the run. In `micro-hosted` the
environment variables of the C VM turn it on (`AGENTICA_VM_TRACE=profile`,
`AGENTICA_VM_TRACE_FILE`); the native binary has the feature. `just profile
FILE` does it all.

The Android adapter has no end of the run to wait for: a system property opens
and closes a window, and each VM writes its own report of it
(`src/profile.rs`, `references/targets.md`). `Vm::stop_profile` ends the
counting.

`Vm::write_folded` writes the stacks for a flame graph instead, in the format
of the C VM: one sample of the running task's frames every `sample` steps,
weighted by those steps (`AGENTICA_PROFILE_FORMAT=folded` and
`AGENTICA_PROFILE_SAMPLE`, 1000 if not given). A stack deeper than 512 frames
keeps its two ends around a `...` frame. After 8192 distinct stacks, or when
one more would leave the program less free heap than the stacks hold, the weight
of new ones goes to the line `[truncated]`. With a small `--max-heap` the
profile can still make a run fail that would pass without it.

The rows `total`, `fn`, `file`, `builtin`, `op` and `pair` have the names and
the meaning of the C VM's (`docs/vm/08-loader-and-cli.md` §9). The steps and
calls of each function, the opcodes and their pairs are equal. The differences:

- `clones` and `drops` are only here: the values cloned and let go, numbers
  too. The numbers, Bools and nils that a frame leaves in its registers when it
  ends are not let go, so they do not count. VMs that run at once in one process
  share this count.
- A builtin that waits runs again when it wakes. It counts once here, and once
  for each run in the C VM. So does its `call-builtin`. One that never wakes has
  time and no call.
- A task cancelled before its first turn has made no call here.
- A builtin that runs a block has the time to its first call of the block, and
  shows with no time too. The C VM shows no builtin without time.
- `{pid}` in `AGENTICA_VM_TRACE_FILE` stays as it is written.
- There are no `section` rows, no garbage collector to report, and `events` has
  only the instructions.

### Net

`Vm::set_net(&net)` gives the VM a network. It is optional, like the host
registry, and not a part of `Host`: a target without one needs no code, and its
`TCP` calls fail with `RUNTIME-UNSUPPORTED-BUILTIN`. The native and Android adapters have one,
and the tests also use `FakeNet`, a network in memory.

The VM picks a number for each socket and listener, and the port keeps what the
number means. A call never blocks: it gives its result, an error, or `None` when
it is not done. The VM then parks the task, and runs the call again when
`Net::ready` names the socket. `Wait::net` is true while a task waits on a
socket, a cancelled send has bytes left or a write buffer holds some, so the
adapter's wait ends when there is news. `Net::tls` provides optional client TLS
(`Tls::check_client`, `Tls::connect`, `Tls::alpn`, `Tls::clean_eof`); targets
without it refuse `TLS` and `HttpWire.connect_context` calls with
`RUNTIME-UNSUPPORTED-BUILTIN`. After a TLS handshake, the socket uses the same
`read`, `write`, `close` and limits as plain TCP. `Net::close_write` closes the
write half of a socket after its buffered writes finish. `Net::probe` checks
whether input is idle and keeps any bytes it finds. An idle check on an
outstanding read answers from what has arrived. A slow probe releases its
turn at the deadline, returns `false` and leaves the socket open.
Response-head reads
advance a scan across waits and take at most 4 KiB per read, within the space
left for a line and the header block.

The `http` feature of `micro-builtins` and `micro-vm` (off by default; on for
native, Android and tests) enables the `std/http` client builtins
(`HttpWire.encode_request`, `read_response`, `chunked`, `chunk.bytes`,
`chunk_read`, `clean_eof?`, `close_write`, `connect_context`, `idle?`, plus
`Bytes.decode` and `String.encode`). Targets with `http` off refuse them with
`RUNTIME-UNSUPPORTED-BUILTIN`.

An adapter with threads keeps to these rules:

- Only the thread of the VM calls the port. The other threads never call the VM:
  they store a result, then let `ready` name the socket, then end the wait.
- News that comes before the wait starts ends it at once: the wait checks for it
  under its lock. News ends a wait only when `Wait::net` is true.
- News of a socket repeats its read and its write. A `write` whose copy still
  goes out answers `None` again.
- The id that `accept` gets counts only when it answers with a connection. Its
  error closes the listener, so the adapter tries again after one that passes.
- `close` ends the operation under way, whose result nobody asks for. What
  `write` has counted still goes out. A close that can block runs elsewhere. The
  close of a listener also closes the connections that no `accept` took.
- `close` also gets what the write buffer held. The adapter sends it after the
  close for at most 30 seconds, and drops the rest. They start with the copy of a
  `write` that has not answered yet, which is not sent again. If the process ends
  with the run, it waits for these bytes first and tells how many it dropped.
- The adapter bounds the bytes it holds: a fixed amount read ahead, and one write
  under way for each socket. After a close it holds all that the write buffer
  had. An idle connection should hold little, as these bytes may count for the
  memory limit (section 5).
- A dropped adapter closes what is open, as a run that stops early leaves it.

The VM owns the rules, which are the ones of the C VM:

- One task reads a socket at a time and one writes; the others wait in order.
  The time limit of a call covers this wait too.
- `read_line` keeps at most 1 MiB with no line end. Input is read in parts of 4
  to 64 KiB, so memory grows with what came and not with what was asked.
- A timeout closes the socket if its operation was under way, as the peer may
  have a part of it. The rest of a cancelled send goes on for the same reason. A
  task that only waited for its turn leaves the socket open.
- A socket closes once: on `TCP.close`, when the task that opened it ends (also
  by a crash or a cancel), or at the end of the run.
- `TCP.write` copies into a buffer, and waits when it holds more than
  `TCP.write_limit` (64 KiB at first) until half of that is left. A send behind
  bytes of the buffer goes through it too. The first error of the buffer stays
  for each later write, send and flush.
- A wait for the buffer ends when its bytes are out or fail, and keeps that
  result: what other tasks then write or close does not change it.
- `TCP.close`, the end of the owner and the end of the run let the buffer go
  out. A timeout drops it. A flush under way at the close goes on, so the VM
  keeps the socket, closed for the program, until the last such flush ends. The
  30 seconds of the adapter start then.

The native adapter (Linux) uses blocking `std` sockets with threads:

- One thread looks up the host and connects or listens, and ends with that. A
  cancelled one goes on until the system gives up, which is about two minutes for
  each address that does not answer, and then closes what it opened. The exit of
  the program waits for no thread.
- A connection has a reader from its first read to close, and a
  writer from its first send. A listener has one thread for each address. The
  close of the socket ends them.
- A closed connection with bytes of the write buffer keeps its writer, and has
  one thread that ends it at the limit. The run waits for them at its end.
- A connection holds at most one part of 64 KiB of input and one of 256 KiB of
  output, and nothing of them when idle. A closed one holds what its write buffer
  had until that is out. VM write buffers count for `--max-heap` until close.
  A listener address holds at most two connections that no `accept`
  took. The stack of a reader has another 64 KiB in use, which does not count, as
  no thread stack does.
- Each VM waits on one queue for socket, standard input and Link news, up to
  its next timer. Only the first VM reads standard input.

On Android, Java's `Socket` and `ServerSocket` do blocking work on threads
for opening, reading (or accepting) and writing. Each read or write holds
up to 16 KiB, and each listener holds at most one accepted socket for the
VM. Only the VM thread calls the port; Java publishes completions before
notifying the same Rust wait that serves Canvas input. A closing writer
has up to 30 seconds to send the remaining buffer. A recreated activity
shows the same run, and its sockets live until that run ends. A DNS lookup
may return after cancellation, in which case its result is discarded.

For client TLS, Android connects a plain `Socket` first and wraps it in an
`SSLSocket` with system trust, `HTTPS` hostname verification, SNI for hostnames
(none for IP literals), TLSv1.2 and TLSv1.3 only, and ALPN on API 29 or higher.
The transport records TCP EOF so a TLS read that ends on a bare FIN can
report truncation. Because `SSLSocket.close` sends `close_notify` and can
block or write, closing
an `SSLSocket` (including one still handshaking) runs on a background thread
instead of the VM thread.

### The pipe between two VMs

`Link.start(args, room)` (`boards/link/link.agc`) runs the same program in
another VM, with its own heap and tasks. Linux, Android and iOS run each VM on a
thread, and a page runs each child in a Web Worker. WASI refuses bytecode that
calls Link.
Each pair shares a `Pipe` with a ring of bytes each way. The room is 1 byte
to 16 MiB per ring. `Link` uses that room to cap the flat form of a message
and returns `link.too_big` if it exceeds the cap.

`Calls` queues sends that wait for room and receives that wait for a message.
Other tasks can run while a call waits. A message taken by a cancelled receive
goes back to its place if the task had yet to read it. Two VMs that only send
with no time limit can wait for ever once both rings are full.

`Machine` starts a VM and gives it a pipe. `Line` locks the pipe and wakes the
other side after releasing the lock. The wait takes back the news flag before
`drive` serves calls, so news during service ends the next wait. `drive` runs
each turn without holding the module state, so VM hooks can use it. It gives
`Links` the time before each turn, and a turn that first waits for a hidden app
gives it again, or a call would start with its time over. Linux coalesces Link
news in the VM's event queue. A poisoned mutex still gives access to the pipe:
only a complete message is published.

The first VM supplies the process exit code. On Android, the first VM alone has
the screen (`Canvas`, `Scene`, `Ui`) and the network (`TCP`, `TLS`), and wakes
`Surface::wait` on Link news; a child VM has `Link`, the clock, the log and its
own heap, fails with a runtime error on `Canvas` and `Scene` and with
`RUNTIME-UNSUPPORTED-BUILTIN` on `TCP`/`TLS`, pauses when hidden and stops on
exit. A child failure goes to the log and sends `link.crashed` without showing
on the screen. When a VM ends it wakes, stops and joins its children, which do
the same for theirs. Each flushes its output and prints its own crash
diagnostic. iOS does as Android, with `Window` in place of `Surface`: its first
VM has `Canvas`, `Scene`, `Store` and `Phone`, and when the renderer is gone it
ends, and the children with it. A program has 256 slots for VMs on Linux and 16
on Android and iOS, including the first. A child uses its slot until its thread
and both pipe ends are gone, so retaining an ended peer also retains its slot.

Two VMs with no memory in common each have a `Twin`, their own copy of the pipe.
The target carries what a VM did to its copy to the other one, in order: a
message, a `Took`, a close or an end. A message keeps its room in the copy of
the sender until the `Took` comes back, so what is on its way stays within the
room.

In a page each VM has such a copy, and `postMessage` carries what it did: shared
memory needs headers that many web servers do not send. The page gives each
Worker the compiled module and the bytes of the program. `child.js` runs it in
slices, as the page does. Only the first VM starts others, 15 at a time, and a
child uses its slot until its Worker and the peer are gone. When the first VM
ends, the page asks the children to stop, each after two slices at most, waits
for their last output and then gives the exit code. It ends a Worker only after
the Worker said that nothing more comes. An error of JavaScript or of the module
ends the VM of its thread, and JavaScript tells `link.crashed` for it, after all
that the VM told. A child that prints waits until the page has shown it. Each
Worker holds a Web Lock, which the browser frees when the Worker is gone with no
event: once it runs, the page waits for it, and tells `link.crashed`. Only HTTPS
and `localhost` have these locks, so at the end the page also stops waiting for
a Worker after 10 seconds.

The peer guard in `Links` leaves the pipe on every exit. Keep `Links`
outside loading and running the VM so a load failure or panic tells the
other VM that it crashed. A normal finish records its outcome before the
guard drops. Queued messages still arrive, then calls receive the end as a
result, with a reason for `link.crashed`.

## 4. Data flow

```text
bytes (.agcb)
  -> Vm::load: format (bounds-checked Reader, header and versions, sections,
       structural rules -> Program | LoadError); vm links each (builtin key,
       arity) to a core or host entry or a refusal, builds constants and globals
  -> run_to_end(vm, host, budget, wait), or the adapter's own loop:
       scheduler picks a task; interpreter runs a turn:
         STEP charges the budget (RUNTIME-STEP-LIMIT, ends the turn)
         CALL_BUILTIN -> builtins(args, host) -> Done | Fail | Exit | Call | Wait
         a big allocation asks Memory first (RUNTIME-HEAP-LIMIT)
       -> Status; Waiting -> the adapter waits, then runs again
  -> Console writes and the exit code
```

The loader follows `docs/vm/08-loader-and-cli.md` §8. It trusts bytecode from
the pinned compiler. A malformed or hostile file is the problem of whoever made
it. The loader checks only what keeps the VM from panicking or misbehaving. For
any other fault, it returns a `LOAD-` error. Safe Rust already rules out memory
errors. Any `LOAD-` code for a bad file is fine. The first fault found need not
be the one that the C loader finds. There are no time or size bounds for hostile
input, beyond the rules below.

A file is at most 256 MiB. Counts are checked against the bytes left before
anything is allocated. The load has a budget of 4 times the file plus 1 MiB.
Each table, string and byte constant is charged before it is allocated. The
charge is the size that the C loader allocates for it (`format/src/cost.rs`, a
fixed amount per entry, not `size_of`). So a file loads or fails on the same
budget on any target. This holds although the strings here borrow from the file.
The budget stays with the reader through all the sections.

The charge follows the C model, not the Rust size of each value. For example, a
`Vec<Update>` entry is 32 bytes here and 16 in C. A `Vec<Builtin>` entry is 24
here and 8 in C. A name table slot is 16 here and 8 in C, on a 64-bit host. So
the accepted files do not depend on the target.

Every reservation is fallible (`try_reserve_exact`). A load that runs out fails
with `LOAD-TOO-MUCH-MEMORY`. `RUNTIME-HEAP-LIMIT` is only for the run. After a
load, a wrong tag or bound is `RUNTIME-INTERNAL`, not a panic.

A builtin that calls a function value for each item returns
`Outcome::Start(machine)`. The builtins that do this are `List.map`, `filter`,
`each`, `any?`, `all?`, `reduce`, `sort_by`, `Range.each`, `Int.times`, `upto`
and `downto`. The interpreter pushes a native frame, which has no instructions
and does not count toward the limit of 10,000 frames. It also pushes the machine
on its own stack. The machine says which call to make. The callback is an
ordinary frame above the native one. Its `RETURN` resumes the machine with the
result. A failure of the machine is reported at the span of the `CALL_BUILTIN`,
whatever instruction runs when it happens.

When a callback parks, the task keeps its frames and the stack of machines.
A wake resumes the callback with the result of the wait. For pending input
it retries the read. Even in nested calls, each machine keeps its place and
any results it has built. Cancelling the task drops the whole stack.

The counting loops (`Int.times`, `upto`, `downto`, `Range.each`) charge one step
for each call. List builtins charge one turn unit per callback.
The counts are program values of 64 bits. So a loop up to `Int.MAX` runs on a
board as it does on the host.

`map` and `filter` keep their results in a vector reserved for the whole list.
Then they build the list from it. So their peak is about twice the result.

`sort_by` asks for the keys of all the items, in order. Then it sorts the item
numbers by key. It uses the stable merge sort of the C VM: an iterative one, in
rounds. Keys are of one kind, from the first: Int, Float (with `-0` equal to
`0`, and every `NaN` last), or String (by bytes). The vectors are reserved
before the sort. A list already in order, or each key below the one before,
skips the sort. The sort charges `n * rounds` turn units even when it skips
the merge.

Nothing recurses. So a block that maps again uses the frame stack. A task can
wait inside a block.

A `Result` is a value of its own. The related names are `ok`, `error`,
`Result.*`, and the instructions `IS_OK`, `RESULT_VALUE` and `TRY`. `TRY a b`
puts the value of an ok into `R[a]`. On an error, it returns `R[b]` from the
frame, as `RETURN` does. In the entry function, which has one frame, `TRY` on an
error is `RUNTIME-INTERNAL` at its span.

`error(text)` makes the program's `Error` record. The loader finds it by its
name, its six fields and their types (`Program.error`). Its kind is `error`. It
has no code, no details and no cause. Its location is `file:line:column` of the
first frame that is neither native nor a prelude function. At most 16 frames are
passed over. If there are more, the location is empty. An `Error` is kept as it
is. It gets a location only if it has none.

An `Error` prints as `error("message", kind: ..., code: ...)`. Fields still at
their default are left out. A failed Result that holds an `Error` prints as the
`Error` alone. Its text is the message. `==` ignores the location.

`Enum.parse` and `__fail_arg` need the program's tables and the stack. So the
interpreter answers them (`interp/enums.rs`). A failure in a prelude function is
reported at the call that the user wrote (`interp/place.rs`). `__fail_arg`
raises a code that `Code` names. The prelude of the pinned release raises
`RUNTIME-INVALID-COUNT` and `RUNTIME-UNWRAP-NONE`. A well-formed code that
`Code` does not name is `RUNTIME-INTERNAL`. The C VM raises the code as written.

The location text drops the `./` that the front end puts before a user file
under `std/`. The text of `RUNTIME-UNWRAP-ERROR` is the message of the error.
Its kind is added in parentheses, unless the kind is `error`. No walk of these
values recurses. Printing, equality and the drop of a chain of errors use the
explicit stacks of `value/walk.rs` and `value/drop.rs`.

## 5. Memory

There is no tracing garbage collector (a pass that finds and frees unused
values). This section covers the run. The loader has its own budget (section 4).

- **Values are immutable, so they cannot form a cycle.** Their contents are
  `alloc::rc::Rc`, a reference-counted pointer. It is not `Arc`, because there
  is one thread. Counting frees a value when its last owner goes. So there are
  no roots, no safe points and no pauses. (A root is a starting point that a
  tracing collector scans. A safe point is a place where it may run.)
- **`List` and `Map` are persistent.** A persistent value is not changed in
  place. An update makes a new value that shares the parts it did not change.
  The design follows the C VM's 32-way trie (`docs/vm/17-lists.md`). A trie is a
  tree that splits keys into parts. 32-way means 32 branches per node. An update
  copies the path to the changed leaf (the last node) and shares the rest. So it
  costs O(log n) bytes, where n is the number of items. O(log n) means the cost
  grows slowly as n grows. The VM cannot rely on a sole owner, which is the only
  holder of a value. For example, `kept = kept.push(x)` copies `kept` into a
  call window, so the count is 2. A flat vector would then copy everything each
  time, which is O(n²). `Rc::make_mut` on a node held alone is only an
  optimization.

  The `Map` is a 32-way hash trie, which is a trie that uses a hash of each key.
  Each entry carries its insertion number. Its keys come in the order of first
  insertion. A repeated key keeps its place. A key that is deleted and put again
  goes last. The order is found by sorting the numbers. That costs n log n. The
  C VM walks a key list in n instead. This table stays a plain trie, with no
  list to compact. So a walk of the keys reserves one pointer per entry first.
  Keys are Ints, Strings and Bytes, hashed on `u64` with a fixed key. (The C VM
  draws one key per run.) Ints use the MurmurHash3 finalizer;
  Strings and Bytes use SipHash-1-3, each in its own domain.
- **A function value is a function number and a snapshot of its captures.** A
  function value is also called a closure. A capture is a value taken from the
  code around the function. Both sit in one vector, reserved at its exact size
  (`CLOSURE`, 18.4.5). It prints `<Fn>`, has no equality, and drops with the
  iterative drop of lists. So a chain of closures that capture closures causes
  no recursion. `CALL_VALUE` copies the captures after the parameters. A value
  that is not a function is `RUNTIME-INTERNAL` at span 0. A call that does not
  match its function gives the same code, reported at the call.
- **Mutable runtime resources are not values.** Channels, tasks, ATS tables
  and host resources (section 3) live in resource tables in `vm`. An id is an
  index plus a generation number.
  So a stale id never reaches a slot that has been reused. The lookup then fails
  with a diagnostic. A value holds an `Rc` handle token. When the last copy
  drops, the token queues its id. The VM frees the entry at the next turn
  boundary, the point where one turn ends and the next begins. A closed resource
  is freed at once. The scheduler owns a task until it ends. Its result stays in
  the entry while an awaitable `Task[R]` handle lives, whether or not anyone
  awaited it. The entry and its result are freed at a turn boundary after the
  task finishes and its last awaitable handle drops. A `TaskRef` keeps the
  task's identity and settled state without keeping the result, so returning
  `Task.current` cannot retain the entry. A task that directly returns its own
  `Task[R]` stores no result token. Await returns the handle used for the call.
  A result that contains its own handle inside another value, results that
  hold each other's handles, and channels whose buffers hold their own
  handles can keep their entries alive. Reference counting cannot collect
  these cycles. The `--max-heap` limit bounds them, and VM exit frees them.
- **The allocator is the counter.** Each target reserves one fixed region.
  (The ESP32-S3 badge is the exception: large allocations (>= 32 KiB, the
  panel canvas and the GIF buffers) route to a second allocator over
  PSRAM, counted separately; the VM's reported free bytes stay the
  internal heap's, so the heap limit keeps guarding what most
  allocations use.) Its
  allocator knows the live bytes, which are the bytes in use now. On a board,
  the allocator is a global allocator over a static array. It uses first fit
  (the first free block that is big enough) to start. Size-class pools
  (fixed-size groups of blocks) are added only if fragmentation (free memory
  split into unusable pieces) shows up. On a hosted target, it is the system
  allocator in a counting wrapper with a limit. Both live in the adapter, where
  `unsafe` is allowed. Drops free memory by `dealloc`. Nothing is credited by
  hand. On native and Android, each VM has its own budget after load (on native
  `--max-heap`; on Android 256 MiB per VM, up to 16 VMs = 4 GiB total). The
  allocator records the charge on each block. A probe and the allocation
  after it see the same room because another thread cannot spend it. WASI
  keeps a count of the whole process.
  Tiny budgets can fail where the C VM's GC heap floor lets the run finish.
  Native host I/O and cross-thread data are outside VM budgets. Pipes use
  twice the requested room per slot plus fixed metadata. Arguments are
  copied for thread startup and dropped after VM setup. Standard input
  transfers one 64 KiB chunk at a time. The socket bounds are in section 3.
- **Ask before a big allocation.** Big buffers grow with `try_reserve`. It asks
  the real allocator, fragmentation included, and it fails softly. The run then
  ends with `RUNTIME-HEAP-LIMIT`. That is the code, and exit 70, of the C VM
  (`docs/vm/05` §6.3). The VM reads `Memory::available()` at each `STEP` and at
  each native callback turn. The 4096-byte margin leaves room for allocator
  probes and frame growth. The heap-limit report uses static text in both
  formats. Map edits reserve their slot and collision buffers as they copy each
  path. (A collision buffer holds keys whose hashes are equal.) Bulk list
  builders check each trie node as they build it. Text already in a String
  buffer can be shared without copying its bytes.
- **Deep values never recurse.** Drop, equality, printing, hashing and JSON
  encoding use an explicit stack, which is a list the code manages itself.
  JSON parsing uses a heap work stack with no fixed depth limit, like the C
  VM. If the stack or tree cannot grow, the run ends with
  `RUNTIME-HEAP-LIMIT`. Drop links uniquely owned values through a slot in each
  existing allocation. It removes the link before it drains that value's
  children. So shared values are visited only when their last owner drops. The
  list and map trie walks are bounded by their index and hash widths. Value
  nesting needs no extra heap or stack.
- **Text and equality charge turn units.** The charge leaves `--max-steps`
  untouched. The heap limit bounds the size of a text. Equality reuses the
  result and cost of a repeated sibling pair of shared lists. So
  `x = [x, x]` repeated takes one walk per level. Equality keeps no table,
  so no general bound is promised.
- **No raw mutable buffer** reaches a program. That would be a language change.
- **The boundary differs from the C VM's.** The C VM counts its own bytes. This
  VM counts the bytes that the allocator reports. Conformance tests (which
  compare with the C VM's outputs) check only gross cases: the code, exit 70,
  and stdout that is a prefix of the unlimited run's stdout. The exact byte is
  tested here.

Known gap (#12). Clippy catches named allocation APIs, such as slice `to_vec`,
`Vec::push` and `Extend::extend`. The path rules (the lint rules that match code
paths) cannot pick out allocating `From` and `Clone` implementations by the type
of the receiver. They also cannot see clones made through generic code. Nor can
they prove that a reserved vector stays within its reservation.

Tests: `testkit` has a counting allocator. It tracks live and total bytes, a
limit, and `available()`. It is installed with `#[global_allocator]`, a Rust
attribute that makes it the program's allocator. `FakeHost` reports `Memory`
from it. The rows check these things:

- growth and doubling loops end at the limit, with the exit code and the output
  before it intact;
- the exact size runs, and one byte less fails;
- live bytes return to the start after the error;
- n and 2n pushes allocate under 2.5 times (a flat vector gives about 4), and
  the same holds for `Map.put`;
- 100,000 tasks that return their own references are reclaimed, a stale task
  id is refused, and 100,000 channels created and dropped are reclaimed;
- a 100,000-deep list drops, compares and prints on a small-stack thread.

The heap sweep runs every committed golden in its own process, with its
arguments and stdin. (A golden is a saved expected output.) The counting
allocator measures the exact budget that the allocation requests and step checks
need. Both tiers test these limits: a limit of zero, the step margin and its
neighbors, the allocation peak, the measured budget, and one byte less. The fast
tier adds a midpoint. `MICRO_SLOW=1` adds up to 31 evenly spaced limits. At the
measured budget and above, the outcome must match the golden. Below it, exit 70
must come with the exact heap diagnostic. Its stdout must be a prefix of the
golden stdout, and its stderr a prefix of the program's stderr. The VM drops
with a zero limit, and live bytes must return to the baseline (the count before
the run).

## 6. Decisions

- Rust, `no_std` with `alloc`, and no `unsafe` in the core. (`unsafe` is Rust
  code that the compiler does not check for memory safety.) If a spike (a short
  test build) shows that speed or size needs it, one module of `value` may use
  it, with a recorded decision.
- The adapter sets the limits: `max_steps` and the region. A board gives a small
  region. Running out is a diagnostic, not an abort.
- A profile, not an accidental subset. The `core` profile is a table in
  `builtins`. It lists Int, Float, String, List, Map, JSON, tasks, timers,
  stdio, and files where the target has them. It is the profile of the upstream
  spec (18.5.1) plus Bytes and TCP (`fixtures/conformance/PROFILE`). A
  profile is a fixed set of builtins. A known C builtin outside the profile
  fails only when called.
  The loader rejects an unknown key and arity, including an unresolved host
  module call. An unused host declaration adds no builtin to the file.
- One bytecode version. There is no code for older files, as in the C VM.
- Pull model for waiting (section 3). The host asks the VM to run, and the host
  does the waiting. This makes the browser possible and the tests instant.

## 7. Versions

The format is specified upstream in `docs/vm/18-bytecode-format.md`. Its §18.1
says when each version changes. It also says that a reader accepts a file only
when both versions match.

## 8. Folder tree

Crates live under `crates/core/` (`micro-<name>`), `crates/adapters/<target>/`,
`crates/testkit/` (dev only) and `crates/tests/`; list them with `ls` rather
than from this page. The conventions a listing cannot show:

- `boards/<board>/*.agc` are the host module declarations programs import.
- `canvas/` and `canvas-android/` are packages, as a UI kit for another
  platform takes them too: `Canvas` is what any screen has, `AndroidCanvas`
  what only Android has. The root manifest is their workspace, so a program
  here reads them from their folder. Outside, `micro` brings the ones of the
  tags in that manifest: a change of one is a new tag there.
  `boards/android/canvas.agc` re-exports both.
- The libraries for games are packages of
  https://github.com/agentica-lang/game-kit. Six of them (game-loop, camera-2d,
  collision-2d, animation, particles-2d, tilemap) are pinned in the root
  `agentica.toml`, by tags of agentica-lang/packages, and imported as
  `pkg/<domain>/<module>`: they import no host module and no board type, so any
  target's glue can sit under them. `pathfinding-2d` is pinned here when a
  fixture uses it. `boards/` keeps only the Canvas glue fixtures.
- `fixtures/format/<area>/<case>.hex` + `.expect` are hand-built loader rows.
- Board, android, net and link programs ship as `.agc` + compiled `.agcb`
  (net and link also `.stdout`); android also has `canvas.frame` + `.shapes`,
  `widgets.frame` + `.tree`, `values.frame` + `.tree` (words in, Java reading
  out) and `storybook.agc`, one page per widget, played to its end by a test.
- `fixtures/browser/` has the programs that run in a real page, with what the
  page shows (`.stdout`, `.stderr`, and `.pixels` for a picture), `input`, with
  its touches and keys in `input.py`, `still` and `early`, whose VMs `still.py`
  stops, `sound`, whose signal `sound.py` listens to, and `bench`, which shows
  its own numbers.
- `fixtures/ios/` has the programs that the app shows in the simulator, with the
  `.pixels` of each picture (`-side` for a phone on its side), the files that
  `pictures` loads in `assets/`, `parked`, for the tests of the run, and what
  `kept` says in its first run and when it starts again (`-again.stdout`),
  `phone` in its first step, and the VMs of `link` before they draw. What iOS
  shows over the app, a share sheet or a question, has no fixed colors: its
  `.light` says which points are light or dark, and `light.py` checks them.
  `sound.py` finds the tones of `sound` in the signal that the app gave, and
  `clips` says what `Sound` refuses and makes many clips.
- `fixtures/profile/` is what the test of the profile runs; `counts.folded` is
  what the pinned C VM writes.
- `fixtures/bench/` holds the benchmark programs: short, each with one kind of
  work, and `world` and `app`, which mix it as real programs do. Each argument
  of the program adds a round.
- `fixtures/conformance/` holds the upstream goldens: MANIFEST,
  PROFILE, SKIP and `<name>.agcb` + `.agc` + `.expected`.

A board that needs a HAL crate (a hardware abstraction layer) or its own
toolchain, such as Xtensa for the ESP32, becomes a workspace of its own. It
lives under `adapters/<board>/`, with its own `rust-toolchain.toml` and lock
file. The root `exclude` lists it. The core does not change.

## 9. Out of scope

- A JIT (a compiler that makes machine code while the program runs).
- Running the tasks of one VM across multiple cores.
- UDP, HTTP server, TLS server, processes, `extern` (FFI, the foreign function
  interface, for calls into other languages) and the environment. They fail
  with `RUNTIME-UNSUPPORTED-BUILTIN`.
- A compiler. The pinned `agentica compile` makes every `.agcb`.
- Session loads and the REPL (an interactive prompt).
- Reading more than one format version.
