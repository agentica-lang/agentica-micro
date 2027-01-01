---
title: The browser
weight: 4
description: Run an Agentica program in a web page, also one that draws with Canvas.
---

A page can load the VM and one compiled program. The page shows what the
program prints, and what it draws with `Canvas`.

## Run a program

From a checkout of agentica-micro, with Rust, [just](https://just.systems) and
python3:

```sh
agentica compile prog.agc -o prog.agcb
just browser prog.agcb
```

The recipe builds the page in `target/browser` and serves it on port 8080, to
this machine and to the local network. Another port goes after the program:
`just browser prog.agcb 9000`. The files of that folder are the whole page, so
any web server can serve them.

## What works

- Tasks, channels and timers. The program has a heap of 256 MiB at most, no
  standard input and no network.
- `Canvas` draws with WebGL2: shapes, images, sheets, layers and texts. What it
  cannot draw is left out, with a warning in the console. The calls are those of
  [`canvas/src/canvas.agc`](https://github.com/agentica-lang/agentica-micro/blob/main/canvas/src/canvas.agc),
  explained in [Android](android/index.md#canvas).
- `Canvas.load` reads the pictures of the folder `assets` beside the program.
- Touches, a pen, the mouse and a keyboard give the events of `Canvas`. Escape
  is `Event.Back`.
- [`Link`](getting-started.md#using-several-cores) runs other VMs at the same
  time, each in a Web Worker with its own heap of 256 MiB. The web server needs
  no special headers.
- The last frame stays when the program ends or fails. The page keeps the last
  1 MiB of the output.

## What does not

- The keyboard of a phone does not open, and the accent of a dead key is lost
  ([#237](https://github.com/agentica-lang/agentica-micro/issues/237)).
- The wheel, the other buttons of the mouse and a mouse with no button down give
  no event.
- A program that draws stands still while its page is hidden, as an app on
  Android.
- The page has only `Canvas` and `Link`. A program that calls `AndroidCanvas`,
  the UI kit, `Store`, `Sound`, `Scene` or `Gamepad` does not start: the page
  shows `invalid bytecode: unknown builtin` and the name of the call.

## Link

The programs are those of [Android](android/index.md#link), with these
differences:

- Only the first VM starts others, up to 15 at a time. In a child, `Link.start`
  gives an error.
- A child prints in the page. It has `Link`, the clock and its heap, and a call
  of `Canvas` there fails with `RUNTIME-HOST`.
- The children go on while the page is hidden.
- Both VMs keep a copy of what waits, so a room takes four times its size in
  memory, outside of the heap of both.
