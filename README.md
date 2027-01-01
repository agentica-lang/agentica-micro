# agentica-micro

Write an app or a game in [Agentica][agentica], a small typed language, and run
it on a phone, in a web page or on a microcontroller. agentica-micro is the
virtual machine (VM) that makes it possible: small, written in Rust, and with
the same core on each target. It is experimental.

| Where it runs | State |
| --- | --- |
| [Android][android] | The most complete target: apps with Android's own widgets, 2D and 3D drawing with Vulkan, sound, storage, TCP and HTTPS. For arm64, Android 8.0 or later |
| [The browser](https://github.com/agentica-lang/agentica-micro/blob/main/site/content/browser.md) | 2D and simple 3D drawing with WebGPU or WebGL2, touches, mouse and keyboard, sound, data kept between runs, and several VMs with `Link`. No network, and the keyboard of a phone does not open |
| [ESP32-S3][esp32s3] | One board, the AVM badge: its screen and its keys. No network |
| [Cortex-M][qemu] | In the QEMU emulator only, with serial ports and two LEDs |
| [Linux x86_64][start] | A command in each release: tasks, TCP and plain HTTP. No files and no TLS |
| [WASI preview 1][start] | A module in each release: tasks, timers, standard input and output. No network |

Read the [documentation][docs] and the [changelog](https://github.com/agentica-lang/agentica-micro/blob/main/CHANGELOG.md).

## Case study: FuseWard TD

| The start, in 3D | A match, in 2D |
| --- | --- |
| <a href="https://www.youtube.com/watch?v=64NpLa-ongw"><img src="demo/fuseward-home.webp" width="480" alt="The start screen of FuseWard TD: a large orange salamander with a tail of fire on a rock, a castle and a cannon tower behind it at sunset, and buttons for a quick match of 15 waves and a long one of 50."></a> | <a href="https://www.youtube.com/watch?v=64NpLa-ongw"><img src="demo/fuseward-fight.webp" width="480" alt="A match of FuseWard TD seen from above: stone monsters walk along a dirt road between some thirty towers of fire, ice, light, plants and cannons, at wave 46 of 50."></a> |

[Watch the trailer](https://www.youtube.com/watch?v=64NpLa-ongw).

FuseWard TD is a tower defense game for Android, in testing on Google Play. It
is about 9,000 lines of Agentica that run on this VM:

- Two VMs run at once. One draws, and the other keeps the rules of the match.
  They share nothing and talk by messages, with `Link`.
- The start is a 3D scene (`Scene`) and the match is 2D (`Canvas`). Vulkan
  draws both on a phone that has it.
- The whole app is about 8 MB, with its art, music and sounds.
- It has no permission for the internet.

The packages and tools it is made with are public:
[game-kit](https://github.com/agentica-lang/game-kit).

The game, its name and its art are not under the license of this repository, and
neither are the two pictures above: all rights reserved.

## Demo: an ESP32-S3 badge

The hub program ([`fixtures/esp32s3/hub.agc`](fixtures/esp32s3/hub.agc)) on the
badge: a menu, the badge info, an echo test, a spin demo and a GIF, all driven
from Agentica. Click the preview for the
[full video](demo/esp32s3-hub.mp4).

<a href="demo/esp32s3-hub.mp4"><img src="demo/esp32s3-hub.webp" width="270" alt="The agentica-micro hub program running on an ESP32-S3 badge: a menu, an info page, a spinning shape and a GIF on its screen, driven from its keyboard."></a>

## Get started

The official [`agentica`][agentica] compiler, 0.49.0 or newer, turns a program
(`.agc`) into bytecode (`.agcb`). This VM loads and runs that file.

### An Android app

You need Linux x86_64, Rust, [just](https://just.systems), `agentica`, a JDK and
the Android tools: the [Android page][android] has the versions and the commands
to install them. Then clone this repository and save this in its root as
`counter.agc`:

```agentica
import Ui from "boards/android/ui"
import {Node} from "boards/android/ui"

enum Msg
  Add
end

def update(count: Int, _msg: Msg) -> Ui.Step[Int, Msg] = Ui.Step(model: count + 1)

def view(count: Int) -> Node[Msg]
  Node.Box(Node.Col([Ui.text("#{count} taps"), Ui.button("Add one", Msg.Add)]))
end

def main() -> Void
  _ = Ui.run(Ui.App(model: 0, update: &update, view: &view)).unwrap!
end
```

With a phone connected and USB debugging on, build the app and open it:

```sh
agentica install
agentica compile counter.agc -o counter.agcb
just android-run counter.agcb
```

`just android counter.agcb` only builds `target/android/agentica-micro.apk`. For
a demo of widgets and drawings, run `just android-run` with no program.

### A game

Start from [game-kit](https://github.com/agentica-lang/game-kit): packages for
the loop, camera, collisions, particles and sprites, a sample in 3D, and the
recipes that build the app of a game with this VM.

### Linux and WASI

Download the Linux archive or the WASI module, and `SHA256SUMS`, from the
[releases page][releases]. In that folder:

```sh
sha256sum --ignore-missing -c SHA256SUMS
tar -xzf agentica-micro-*-linux-x86_64.tar.gz
./agentica-micro run -- prog.agcb
```

The WASI module runs in a runtime such as Wasmtime, which must give it the
folder with the bytecode:

```sh
wasmtime run --dir=. -- agentica-micro-*-wasm32-wasip1.wasm run -- prog.agcb
```

The options and exit codes are in
[Getting started](https://github.com/agentica-lang/agentica-micro/blob/main/site/content/getting-started.md#options-and-exit-codes).

## Why it exists

The official Agentica VM is written in C, for computers and servers. This one
runs the same bytecode where that one does not fit:

- **Small.** It has no JIT (a compiler that makes machine code while the program
  runs) and no tracing garbage collector. Values are reference counted, so each
  one is freed when its last owner lets go.
- **Bounded.** A run can have a limit of memory and of steps.
- **Portable.** The core is `no_std` Rust (no standard library), so it can run
  with no operating system.

It does not have all that the C VM has: see
[Compatibility](https://www.agentica-lang.com/agentica-micro/compatibility/).
The roadmap is [#1], and the plan with its decisions [#6].

## Work on the VM

Install Rust with rustup, which takes the version and the targets from
`rust-toolchain.toml`, and [just](https://just.systems). Then `just verify` runs
the format check, clippy, the tests, the builds for each target and the docs.

[AGENTS.md](AGENTS.md) has the map of the folders, the commands, the rules and
what a PR needs: read it first, and work from an issue. The design is in
[docs/design.md](docs/design.md).

## License

Apache License 2.0, but for the pictures of FuseWard TD. See [LICENSE](LICENSE).

`crates/adapters/vorbis/stb/stb_vorbis.c`, by Sean Barrett and others, is in the
public domain.

[agentica]: https://www.agentica-lang.com/agentica/
[android]: https://www.agentica-lang.com/agentica-micro/android/
[docs]: https://www.agentica-lang.com/agentica-micro/
[esp32s3]: https://www.agentica-lang.com/agentica-micro/microcontrollers/esp32s3/
[qemu]: https://www.agentica-lang.com/agentica-micro/microcontrollers/qemu/
[start]: https://www.agentica-lang.com/agentica-micro/getting-started/
[releases]: https://github.com/agentica-lang/agentica-micro/releases
[#1]: https://github.com/agentica-lang/agentica-micro/issues/1
[#6]: https://github.com/agentica-lang/agentica-micro/issues/6
