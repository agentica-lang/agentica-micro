---
title: QEMU
weight: 2
description: Try a program on QEMU's Cortex-M3 machine, with the Serial and Gpio board modules.
---

## Try a program in QEMU

The `just qemu-run` recipe builds the firmware for `thumbv6m-none-eabi` and runs it on QEMU's Cortex-M3 MPS2-AN385 machine. The `text` size below is the code that goes to flash.

Write `hello.agc`:

```agentica
def main() -> Void
  puts("hello")
end
```

Compile it with Agentica 0.49.0 or newer, then build and run the firmware
with the bytecode embedded.

```sh
agentica compile hello.agc -o hello.agcb
just qemu-run hello.agcb
```

The program prints `hello` followed by a newline, through semihosting, and QEMU exits with status 0. Standard input is at its end. The optional second argument sets the static heap size in bytes; the default is 524288:

```sh
just qemu-run hello.agcb 262144
```

A program that calls `System.exit(42)` makes QEMU exit with status 42. `just qemu-check` runs sixteen programs and compares each exit status, stdout and stderr with the files next to the program (`NAME.expected` for stdout, `NAME.stderr` and `NAME.exit` when they are not empty and 0): `hello`, an old bytecode file (exit 2), `System.exit(42)`, `fixtures/qemu/heap-growth.agcb` with a 65,536-byte heap (it prints `before`, reports `RUNTIME-HEAP-LIMIT`, and exits with status 70), and the board programs of `fixtures/board/` described below. The check is `checks/qemu_test.agc`, which the pinned Agentica release runs with `agentica test`: put that `agentica` on `PATH`, or its path in `AGENTICA`. CI runs it on every pull request; `just esp32s3-qemu-check` runs locally only.

`just qemu` builds the firmware with the sample programs of the repository in place of yours, and runs them all.

## Serial and Gpio on the QEMU board

The QEMU board ships two host modules, declared in `boards/qemu/serial.agc` and `boards/qemu/gpio.agc`. Import them by path from your program; the firmware provides their functions.

- `Serial.open(number, baud)` opens UART 0 to 4 and returns a `Serial.Port`. Port 0 is QEMU's first serial line, the terminal that runs `just qemu-run`.
- `Serial.write(port, data)` sends what the transmitter takes now and returns how many bytes.
- `Serial.read(port, max, timeout_ms)` returns 1 to `max` bytes. If none are there it parks the task, so other tasks keep running, and fails with an error when `timeout_ms` passes first. A timeout of 0 only looks. Reads waiting on one port get the bytes in the order they were made, and the bytes of a read whose task is cancelled before it takes them go to the next reads.
- `Serial.close(port)` closes the port at once. A read waiting on it fails.
- `Gpio.open(number)` returns a `Gpio.Pin`. On QEMU, pins 0 and 1 are the two user LEDs of the FPGA, so they are outputs only: `Gpio.set_output(pin, false)` fails. Call `Gpio.set_output(pin, true)` before `Gpio.write(pin, high)`; `Gpio.read(pin)` reads the level back.

A port or pin also closes at the end of the turn in which the program drops its last copy, and when the program ends; a pin goes back to low. Opening a port or pin that is already open fails. A program builds the bytes it sends with `"text".bytes`, `+` and `Bytes.from_list`, and reads the bytes it gets with `length`, `[i]`, `slice`, `index`, `to_i` and `String.from_bytes`.

This program echoes what arrives on port 0 until the line is quiet for 200 ms, then lights LED 0:

```agentica
import {Gpio} from "boards/qemu/gpio"
import {Serial} from "boards/qemu/serial"

def main() -> Void
  port = Serial.open(0, 115200).unwrap!
  echoing = true
  while echoing
    case Serial.read(port, 64, 200)
      ok(data) -> _ = Serial.write(port, data).unwrap!
      error(_) -> echoing = false
    end
  end
  led = Gpio.open(0).unwrap!
  Gpio.set_output(led, true).unwrap!
  Gpio.write(led, true).unwrap!
  puts(Gpio.read(led).unwrap!)
end
```

Save it at the root of the repository as `echo.agc` and give the firmware an input file as the third argument:

```sh
agentica compile echo.agc -o echo.agcb
printf 'ping\n' > input.txt
just qemu-run echo.agcb 524288 input.txt
```

It prints `ping` and `true`. A program that calls a module the board does not have, such as `Radio.send`, is refused before it runs, with exit status 2.

## Image and RAM sizes

For the release build targeting `thumbv6m-none-eabi`, the firmware text is about 360 KB with the hello program embedded and about 490 KB with the nine sample programs. The exact count changes by a few hundred bytes with the path of the checkout, which the panic locations of the path dependencies hold. The static heap is 512 KiB by default and can be set at build time. The image uses about 4 KiB of other static RAM. Peak heap use and stack use have not been measured.
