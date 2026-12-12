---
title: Microcontrollers
weight: 2
description: How the VM and an Agentica program run on a microcontroller.
---

A microcontroller image contains both the VM and one compiled program. The board has no file system or program loader, so changing the program means building and flashing the firmware again.

| Part | What goes into the firmware |
| --- | --- |
| VM | The `no_std` core, using `alloc` for heap memory. |
| Program | One `.agcb` file embedded at build time. |
| Memory | A static heap region, sized when the firmware is built. |
| Host | An adapter for the board's clock, console, stdin and optional host functions. |

The host adapter supplies the `Clock`, `Console` and `Memory` ports, plus non-blocking stdin, as described in the [design](design.md). The VM core supports cooperative tasks, channels and timers with one scheduler. I/O goes through the host's console. There are no files, network access or FFI on this target.

## Board functions

A board adapter can expose a function such as `Board.read` to an Agentica
`host module`. Fill a `micro_ports::HostRegistry` before loading the program.
For example, a function taking one `Int` and returning a `Bool` can read a
pin through the board's own `read_pin` function.

```rust
use micro_ports::{HostFunction, HostRegistry, HostReturn, HostType, HostValue};
use micro_vm::Vm;

let functions = [HostFunction {
    key: "Board.read",
    params: &[HostType::Int],
    returns: HostReturn::Value(HostType::Bool),
    call: &|args| match args.as_slice() {
        [HostValue::Int(pin)] => read_pin(*pin).map(HostValue::Bool),
        _ => Err("expected a pin number"),
    },
}];
let vm = Vm::load_with_registry(bytes, HostRegistry(&functions))?;
```

Here `read_pin` returns `Result<bool, &'static str>` without blocking.
Match the parameter and return types to the Agentica declaration. Register
each name and argument count once. The loader rejects duplicates and pairs
already reserved by the VM, even if the program never calls them. A missing
function or wrong argument count fails at load time. The ordinary
`Vm::load` provides no board functions.

### Passing collections and records

A board can also exchange lists, maps, optionals, results and non-generic
structs and enums. Use nested types in the signature. For example,
`HostType::List(&HostType::Int)` describes `List[Int]`. To return two
readings, build the list header followed by its values.

```rust
use micro_ports::{HostNode, HostTree, HostValue};

fn readings(a: i64, b: i64) -> Result<HostValue, &'static str> {
    let mut tree = HostTree::try_with_capacity(3).map_err(|_| "no room")?;
    for node in [
        HostNode::List(2),
        HostNode::Scalar(HostValue::Int(a)),
        HostNode::Scalar(HostValue::Int(b)),
    ] {
        tree.try_push(node).map_err(|_| "cannot buffer readings")?;
    }
    Ok(HostValue::Compound(tree))
}
```

For incoming data, match `HostValue::Compound(tree)` and walk
`tree.nodes()`. Parents come first. A map gives each key followed by its
value. A struct gives its fields in declaration order. A failed Result
includes the full Error record and its causes.

## Try a program in QEMU

The `just qemu-run` recipe builds the firmware for `thumbv6m-none-eabi` and runs it on QEMU's Cortex-M3 MPS2-AN385 machine. The `text` size below is the code that goes to flash.

Write `hello.agc`:

```agentica
def main() -> Void
  puts("hello")
end
```

Compile it with Agentica 0.44.0-beta.1, then build and run the firmware
with the bytecode embedded.

```sh
agentica compile hello.agc -o hello.agcb
just qemu-run hello.agcb
```

The program prints `hello` followed by a newline, and QEMU exits with status 0. The optional second argument sets the static heap size in bytes; the default is 524288:

```sh
just qemu-run hello.agcb 262144
```

A program that calls `System.exit(42)` makes QEMU exit with status 42. `just qemu-check` runs `fixtures/cli/heap-growth.agcb` with a 65,536-byte heap; it prints `before`, reports `RUNTIME-HEAP-LIMIT`, and exits with status 70.

## Image and RAM sizes

For the release build targeting `thumbv6m-none-eabi`, the firmware text is 321,132 bytes with the hello program embedded and 457,072 bytes with the nine sample programs. The static heap is 512 KiB by default and can be set at build time. The image uses about 4 KiB of other static RAM. Peak heap use and stack use have not been measured.

## First physical board

Phase 10 plans the first physical target as a Raspberry Pi Pico class board, with a console over USB serial or UART. Issue #6 decides the board and its RAM and flash floor.
