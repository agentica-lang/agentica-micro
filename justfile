# The parameters of a recipe are also "$@", so that `profile` can hand on the
# arguments of a program as they are.
set positional-arguments

default: verify

fmt:
    cargo fmt --all

fmt-check:
    cargo fmt --all -- --check

lint:
    cargo clippy --locked --workspace --all-targets -- -D warnings
    cargo clippy --locked -p micro-native --features profile --test profile -- -D warnings
    cargo clippy --locked -p micro-android --features profile,faults --all-targets -- -D warnings
    cargo clippy --locked -p micro-vulkan --features faults --all-targets -- -D warnings
    cargo clippy --locked -p micro-browser -p micro-canvas --target wasm32-unknown-unknown -- -D warnings

# The architecture test reads the excluded crates offline: fetch their sources.
test:
    cargo fetch --locked --manifest-path crates/adapters/qemu/Cargo.toml
    cargo fetch --locked --manifest-path crates/adapters/esp32s3/Cargo.toml
    cargo test --locked --workspace
    cargo test --locked -p micro-vm --no-default-features --test report http_and_codecs_are_refused_with_the_feature_off
    cargo test --locked -p micro-native --features profile --test profile
    cargo test --locked -p micro-android --features profile profile::

# wasm32-wasip1 has std; thumbv6m-none-eabi has none, so it proves the core is no_std + alloc.
targets:
    cargo build --locked --target wasm32-wasip1 -p micro-vm -p micro-value -p micro-wasi
    cargo build --locked --target wasm32-unknown-unknown -p micro-browser -p micro-canvas
    cargo build --locked --target thumbv6m-none-eabi -p micro-vm -p micro-value -p micro-board -p micro-link
    cargo check --locked --target thumbv6m-none-eabi -p micro-vm --features profile

# Checks the types of the iOS adapter and of its renderer on any machine: no Apple
# SDK, no link.
ios-check:
    rustup target add aarch64-apple-ios aarch64-apple-ios-sim
    cargo clippy --locked -p micro-ios -p micro-vorbis -p micro-vulkan --target aarch64-apple-ios --target aarch64-apple-ios-sim -- -D warnings

doc:
    RUSTDOCFLAGS="-D warnings" cargo doc --locked --no-deps --workspace --document-private-items

# One number each for the native binary: its size, and the time to start it and
# run a small program. Printed, not gated.
size:
    #!/usr/bin/env bash
    set -eu
    cargo build --locked --release -p micro-native
    bin=target/release/agentica-micro
    echo "size: $(stat -c %s "$bin") bytes"
    start=$(date +%s%N)
    for _ in $(seq 200); do "$bin" run -- fixtures/conformance/system-exit-zero.agcb >/dev/null; done
    end=$(date +%s%N)
    echo "start and run: $(( (end - start) / 200000 )) us per run"

# Where a program spends its work: the steps, calls, opcodes and builtins of a
# run, on stderr. FILE is .agcb, or .agc with the pinned `agentica`. FORMAT
# `folded` gives stacks for a flame graph, one each SAMPLE steps.
# ARGS are for the program.
[no-exit-message]
profile FILE FORMAT="report" SAMPLE="1000" *ARGS="":
    #!/usr/bin/env bash
    set -euo pipefail
    file=$(cd {{quote(invocation_directory())}} && realpath -- {{quote(FILE)}})
    args=("${@:4}")
    [[ -n $4 ]] || args=("${@:5}")
    if [[ $file == *.agc ]]; then
        just _agentica-pin
        mkdir -p target/profile
        {{agentica}} compile "$file" -o target/profile/program.agcb
        file=target/profile/program.agcb
    fi
    cargo build --quiet --locked --release -p micro-native --features profile --target-dir target/profile
    AGENTICA_VM_TRACE=profile AGENTICA_PROFILE_FORMAT={{quote(FORMAT)}} AGENTICA_PROFILE_SAMPLE={{quote(SAMPLE)}} \
        exec target/profile/release/agentica-micro run -- "$file" "${args[@]}"

# Build the release WASI module and run the conformance suite under wasmtime.
wasi:
    #!/usr/bin/env bash
    set -eu
    read -r ver _ < .wasmtime-version
    wasmtime=${WASMTIME:-$(command -v wasmtime || echo "$HOME/.cache/wasmtime-${ver}/wasmtime-${ver}-x86_64-linux/wasmtime")}
    if [ ! -x "$wasmtime" ] && ! command -v "$wasmtime" >/dev/null 2>&1; then
        echo "missing wasmtime ${ver}; set WASMTIME or add it to PATH" >&2
        exit 1
    fi
    cargo build --locked --release --target wasm32-wasip1 -p micro-wasi
    WASMTIME="$wasmtime" cargo test --locked -p micro-wasi --test conformance -- --include-ignored

# One number each for the WASI module: its size, and the time to start it under wasmtime.
wasi-size:
    #!/usr/bin/env bash
    set -eu
    read -r ver _ < .wasmtime-version
    wasmtime=${WASMTIME:-$(command -v wasmtime || echo "$HOME/.cache/wasmtime-${ver}/wasmtime-${ver}-x86_64-linux/wasmtime")}
    if [ ! -x "$wasmtime" ] && ! command -v "$wasmtime" >/dev/null 2>&1; then
        echo "missing wasmtime ${ver}; set WASMTIME or add it to PATH" >&2
        exit 1
    fi
    cargo build --locked --release --target wasm32-wasip1 -p micro-wasi
    wasm=target/wasm32-wasip1/release/agentica-micro-wasi.wasm
    echo "wasi size: $(stat -c %s "$wasm") bytes"
    start=$(date +%s%N)
    for _ in $(seq 200); do "$wasmtime" run --dir=. -- "$wasm" run -- fixtures/conformance/system-exit-zero.agcb >/dev/null; done
    end=$(date +%s%N)
    echo "wasi start and run: $(( (end - start) / 200000 )) us per run"

# Serves a page that runs PROGRAM (.agcb), to this machine and to the others of
# the local network. It needs python3.
browser PROGRAM PORT="8080": (_browser-page PROGRAM)
    @echo "on this network: http://$(hostname -I | cut -d ' ' -f 1):{{PORT}}/"
    python3 -m http.server -d target/browser {{PORT}}

_browser-page PROGRAM:
    #!/usr/bin/env bash
    set -euo pipefail
    program=$(cd {{quote(invocation_directory())}} && realpath -e -- {{quote(PROGRAM)}})
    cargo build --locked --release --target wasm32-unknown-unknown -p micro-browser
    rm -rf target/browser
    mkdir -p target/browser
    cp crates/adapters/browser/page/* target/browser/
    cp target/wasm32-unknown-unknown/release/micro_browser.wasm target/browser/micro.wasm
    cp "$program" target/browser/program.agcb
    if [ -d "$(dirname "$program")/assets" ]; then cp -R "$(dirname "$program")/assets" target/browser/; fi

# What the page shows in Chrome or Chromium (CHROME names another one): a page
# with no program, a program to its end with its exit code, one that starts others
# in Workers, four where a VM is lost, one that keeps data, again and in another
# folder, one that may not, two with the calls of a phone, one with sound, also
# where the browser has none, and one that draws and fails. Then what one hears of
# the user, what one draws with meshes, with WebGL2 and with WebGPU, which of the
# two a page takes, how all VMs stand still in a page that is hidden or held, and
# what sounds of another. A slice of 0 goes back to the page after each turn.
browser-check: (_browser-page justfile_directory() + "/fixtures/browser/scene.agcb")
    #!/usr/bin/env bash
    set -euo pipefail
    chrome=${CHROME:-$(command -v google-chrome chromium | head -n 1 || true)}
    [ -n "$chrome" ] || { echo "browser-check needs Chrome or Chromium: set CHROME to its path" >&2; exit 1; }
    for page in none ticks link broken mute alone lost deaf store store-other refused phone calls scene input solid still early sound android silent; do
        mkdir target/browser/$page
        cp target/browser/{index.html,*.js,micro.wasm} target/browser/$page/
    done
    cp fixtures/browser/ticks.agcb target/browser/ticks/program.agcb
    cp fixtures/browser/link.agcb target/browser/link/program.agcb
    cp fixtures/browser/broken.agcb target/browser/broken/program.agcb
    cat fixtures/browser/broken-child.js >> target/browser/broken/child.js
    cat fixtures/browser/broken-page.js >> target/browser/broken/workers.js
    cp fixtures/browser/mute.agcb target/browser/mute/program.agcb
    cat fixtures/browser/mute-child.js >> target/browser/mute/child.js
    cp fixtures/browser/mute.agcb target/browser/alone/program.agcb
    rm target/browser/alone/child.js
    for page in lost deaf; do
        cp fixtures/browser/lost.agcb target/browser/$page/program.agcb
        cat fixtures/browser/lost-child.js >> target/browser/$page/child.js
        cat fixtures/browser/$page-page.js >> target/browser/$page/workers.js
    done
    cp fixtures/browser/still.agcb target/browser/still/program.agcb
    cp fixtures/browser/early.agcb target/browser/early/program.agcb
    for page in solid still early sound; do cat fixtures/browser/hold-page.html >> target/browser/$page/index.html; done
    for page in store store-other; do
        cp fixtures/browser/store.agcb target/browser/$page/program.agcb
        cp -R target/browser/assets target/browser/$page/
        head -c 1048576 /dev/zero > target/browser/$page/assets/large
        head -c 1048577 /dev/zero > target/browser/$page/assets/over
    done
    cp fixtures/browser/refused.agcb target/browser/refused/program.agcb
    cat fixtures/browser/refused-store.js >> target/browser/refused/store.js
    cp fixtures/browser/phone.agcb target/browser/phone/program.agcb
    cat fixtures/browser/phone-page.js >> target/browser/phone/phone.js
    cp fixtures/android/scene-calls.agcb target/browser/calls/program.agcb
    cp fixtures/browser/scene.agcb target/browser/scene/program.agcb
    cp fixtures/browser/input.agcb target/browser/input/program.agcb
    cp fixtures/browser/solid.agcb target/browser/solid/program.agcb
    cp -R target/browser/assets target/browser/scene/
    cp fixtures/browser/sound.agcb target/browser/sound/program.agcb
    cp -R target/browser/assets target/browser/sound/
    python3 -I fixtures/browser/tones.py target/browser/sound/assets/sounds
    cat fixtures/browser/sound-page.js >> target/browser/sound/sound.js
    for page in android silent; do
        cp fixtures/android/sound.agcb target/browser/$page/program.agcb
        cp -R fixtures/android/assets target/browser/$page/
        cp fixtures/browser/assets/sounds/theme.ogg target/browser/$page/assets/
    done
    echo 'globalThis.AudioContext = class { constructor() { throw new Error("no audio"); } };' >> target/browser/silent/sound.js
    cp fixtures/browser/check.html target/browser/
    coproc server { exec python3 -I fixtures/browser/server.py target/browser; }
    work=$(mktemp -d)
    trap 'kill "$server_PID" || true; rm -rf "$work" || true' EXIT
    read -r port <&"${server[0]}"
    # With a GPU of software, and no sound in the speakers of this machine.
    chrome=(timeout 60 "$chrome" --headless=new --no-sandbox --password-store=basic
        --use-angle=swiftshader --enable-unsafe-swiftshader --mute-audio --disable-audio-output)
    # opens PAGE[&lost] FLAG: what Chrome says of the page. It is the same Chrome
    # for PAGE and PAGE-OTHER.
    opens() {
        "${chrome[@]}" --user-data-dir="$work/${1%-*}" "$2" "http://127.0.0.1:$port/check.html?$1" \
            2>"$work/$1.log" || { cat "$work/$1.log" >&2; return 1; }
    }
    # shows PAGE EXIT FILE: the output in the page is that of the file.
    shows() {
        { printf '<pre id="output" data-exit="%s">' "$2"; cat "$3"; echo '</pre>'; } > "$work/$1.want"
        opens "$1" --dump-dom > "$work/$1.html"
        sed -n '/<pre id="output"/,/^<\/pre>/{s/.*<pre /<pre /;s/<\/pre>.*/<\/pre>/;p}' "$work/$1.html" | diff "$work/$1.want" -
    }
    echo "Error: program.agcb: 404 File not found" > "$work/none.txt"
    shows none failed "$work/none.txt"
    shows ticks 3 fixtures/browser/ticks.stdout
    shows link 7 fixtures/browser/link.stdout
    shows broken failed fixtures/browser/broken.stdout
    shows mute 4 fixtures/browser/mute.stdout
    shows alone 4 fixtures/browser/alone.stdout
    shows lost 6 fixtures/browser/lost.stdout
    shows deaf failed fixtures/browser/deaf.stdout
    shows store 0 fixtures/browser/store.stdout
    shows store 0 fixtures/browser/store-again.stdout
    shows store-other 0 fixtures/browser/store.stdout
    shows refused 1 fixtures/browser/refused.stdout
    shows phone 1 fixtures/browser/phone.stdout
    shows android 0 fixtures/browser/sound-android.stdout
    shows silent 1 fixtures/browser/sound-silent.stdout
    shows calls 1 fixtures/browser/scene-calls.stdout
    shows scene 1 fixtures/browser/scene.stderr
    # The last frame stays once the program has failed and the window is larger,
    # and also when the page gets another GPU.
    for page in scene 'scene&lost'; do
        opens "$page" --screenshot="$work/$page.png"
        python3 -I fixtures/browser/pixels.py "$work/$page.png" fixtures/browser/scene.pixels
    done
    python3 -I fixtures/browser/input.py "http://127.0.0.1:$port/input/" \
        "${chrome[@]}" --user-data-dir="$work/input" 2>"$work/input.log" \
        || { cat "$work/input.log" >&2; exit 1; }
    # Its WebGPU is one of software too, and goes to the screen with Vulkan.
    webgpu=("${chrome[@]}" --enable-unsafe-webgpu --enable-features=Vulkan --use-vulkan=swiftshader
        --use-webgpu-adapter=swiftshader --user-data-dir="$work/webgpu")
    python3 -I fixtures/browser/solid.py "http://127.0.0.1:$port/solid/?gpu=webgl" \
        "${chrome[@]}" --user-data-dir="$work/solid" 2>"$work/solid.log" \
        || { cat "$work/solid.log" >&2; exit 1; }
    python3 -I fixtures/browser/solid.py "http://127.0.0.1:$port/solid/?gpu=webgpu" \
        "${webgpu[@]}" 2>"$work/webgpu.log" || { cat "$work/webgpu.log" >&2; exit 1; }
    python3 -I fixtures/browser/chosen.py "http://127.0.0.1:$port/solid/" \
        "${webgpu[@]}" 2>"$work/chosen.log" || { cat "$work/chosen.log" >&2; exit 1; }
    python3 -I fixtures/browser/still.py "http://127.0.0.1:$port/still/" "http://127.0.0.1:$port/early/" \
        "${chrome[@]}" --user-data-dir="$work/still" 2>"$work/still.log" \
        || { cat "$work/still.log" >&2; exit 1; }
    python3 -I fixtures/browser/sound.py "http://127.0.0.1:$port/sound/" fixtures/browser/sound.stdout \
        "${chrome[@]}" --user-data-dir="$work/sound" 2>"$work/sound.log" \
        || { cat "$work/sound.log" >&2; exit 1; }

# Reruns the Python peers and fails if a grid they write changes. Not part of
# verify: it needs python3, which the Rust steps do not.
peers:
    python3 -I fixtures/builtins/int_peer.py
    python3 -I fixtures/builtins/float_peer.py
    python3 -I fixtures/builtins/string_peer.py
    python3 -I fixtures/builtins/text_peer.py
    python3 -I fixtures/builtins/list_peer.py
    python3 -I fixtures/builtins/map_peer.py
    python3 -I fixtures/builtins/number_text_peer.py
    python3 -I fixtures/builtins/input_peer.py
    python3 -I fixtures/builtins/json_peer.py
    python3 -I fixtures/builtins/format_peer.py
    python3 -I fixtures/builtins/sort_peer.py
    python3 -I fixtures/builtins/bytes_peer.py
    git diff --exit-code -- fixtures/builtins

# The pinned Agentica release (crates/core/format/src/version.rs), which runs
# the checks written in Agentica.
agentica := env_var_or_default('AGENTICA', 'agentica')

qemu_command := 'qemu-system-arm -cpu cortex-m3 -machine mps2-an385 -nographic -semihosting-config enable=on,target=native -kernel "$bin"'

# Build and run the Cortex-M (thumbv6m-none-eabi) sample suite under QEMU (local only).
qemu:
    #!/usr/bin/env bash
    set -eu
    unset MICRO_QEMU_PROGRAM
    (cd crates/adapters/qemu && cargo fmt -- --check && cargo clippy --locked -- -D warnings && cargo build --locked --release)
    bin=crates/adapters/qemu/target/thumbv6m-none-eabi/release/micro-qemu
    echo "binary size (ELF): $(stat -c %s "$bin") bytes"
    size "$bin"
    timeout 120 {{qemu_command}} </dev/null

# INPUT, a file, is what QEMU's first serial line (Serial port 0) receives.
[no-exit-message]
qemu-run PROGRAM HEAP="524288" INPUT="/dev/null":
    #!/usr/bin/env bash
    set -eu
    program=$(realpath -- {{quote(PROGRAM)}})
    input=$(realpath -- {{quote(INPUT)}})
    heap={{quote(HEAP)}}
    [[ $heap =~ ^[1-9][0-9]*$ ]] || { echo "Expected heap bytes" >&2; exit 1; }
    cd crates/adapters/qemu
    MICRO_QEMU_PROGRAM="$program" MICRO_QEMU_HEAP_BYTES="$heap" cargo build --quiet --locked --release
    bin=target/thumbv6m-none-eabi/release/micro-qemu
    exec timeout 120 {{qemu_command}} <"$input"

# Fails unless `agentica` is the pinned release, as CI checks.
_agentica-pin:
    test "$({{agentica}} --version)" = "$(sed -n 's/^pub const AGENTICA_VERSION: &str = "\(.*\)";$/\1/p' crates/core/format/src/version.rs)"

# Runs each program of fixtures/qemu and fixtures/board under QEMU and
# compares it with the files next to it (checks/qemu_test.agc), locally and
# in CI. Needs the pinned Agentica release as `agentica`, or its path in
# AGENTICA.
qemu-check: _agentica-pin
    {{agentica}} test checks/qemu_test.agc --test-timeout-ms 600000

esp32s3_build := 'cargo build --locked --release --target xtensa-esp32s3-none-elf -Zbuild-std=core,alloc'
# The ELF of the build, wherever cargo puts its target directory.
esp32s3_elf := '"$(cargo metadata --locked --format-version 1 --no-deps | sed -n ' + "'" + 's/.*"target_directory":"\([^"]*\)".*/\1/p' + "'" + ')/xtensa-esp32s3-none-elf/release/micro-esp32s3"'

# The ESP32-S3 board (crates/adapters/esp32s3): format, lint, host tests and
# the badge image, with its size, which must fit the badge's 0x1e0000-byte
# factory partition. Needs espup's `esp` toolchain.
esp32s3:
    #!/usr/bin/env bash
    set -eu
    [[ -f ${ESP_EXPORT:-$HOME/export-esp.sh} ]] && . "${ESP_EXPORT:-$HOME/export-esp.sh}"
    if [[ -n ${MICRO_ESP32S3_PROGRAM:-} ]]; then
        MICRO_ESP32S3_PROGRAM=$(cd {{quote(invocation_directory())}} && realpath -- "$MICRO_ESP32S3_PROGRAM")
        export MICRO_ESP32S3_PROGRAM
    fi
    cd crates/adapters/esp32s3
    cargo fmt -- --check
    cargo clippy --locked --release --target xtensa-esp32s3-none-elf -Zbuild-std=core,alloc -- -D warnings
    cargo clippy --locked --all-targets -- -D warnings
    cargo test --locked
    {{esp32s3_build}}
    elf={{esp32s3_elf}}
    if command -v espflash >/dev/null; then
        espflash save-image --chip esp32s3 "$elf" target/app.bin
        size=$(stat -c %s target/app.bin)
        echo "app image: $size bytes"
        if (( size > 0x1e0000 )); then
            echo "the image does not fit the factory partition (0x1e0000 bytes)" >&2
            exit 1
        fi
    else
        echo "ELF: $(stat -c %s "$elf") bytes (espflash makes the app image)"
    fi

# Runs PROGRAM under Espressif's QEMU (`-machine esp32s3`, `ESP_QEMU` names
# the binary) with HEAP bytes of heap. Writes its stdout and stderr to
# target/qemu/ and exits with its code (local only).
[no-exit-message]
esp32s3-qemu-run PROGRAM HEAP="262144":
    #!/usr/bin/env bash
    set -eu
    [[ -f ${ESP_EXPORT:-$HOME/export-esp.sh} ]] && . "${ESP_EXPORT:-$HOME/export-esp.sh}"
    program=$(cd {{quote(invocation_directory())}} && realpath -- {{quote(PROGRAM)}})
    heap={{quote(HEAP)}}
    [[ $heap =~ ^[1-9][0-9]*$ ]] || { echo "Expected heap bytes" >&2; exit 1; }
    cd crates/adapters/esp32s3
    MICRO_ESP32S3_PROGRAM="$program" MICRO_ESP32S3_HEAP_BYTES="$heap" \
        {{esp32s3_build}} --quiet --features qemu
    mkdir -p target/qemu
    out=target/qemu/out.txt err=target/qemu/err.txt
    espflash save-image --chip esp32s3 --merge {{esp32s3_elf}} target/qemu/flash.bin >/dev/null 2>&1
    : >"$out"; : >"$err"
    "${ESP_QEMU:-qemu-system-xtensa}" -nographic -machine esp32s3 -monitor none \
        -drive file=target/qemu/flash.bin,if=mtd,format=raw \
        -serial "file:$out" -serial "file:$err" </dev/null >/dev/null 2>&1 &
    qemu=$!
    for _ in $(seq 600); do
        grep -q -e '^agentica-micro: exit' -e '^agentica-micro: panic' "$err" && break
        sleep 0.1
    done
    kill "$qemu" 2>/dev/null || true
    wait "$qemu" 2>/dev/null || true
    sed -i '0,/^agentica-micro: start$/d' "$out" "$err"
    status=$(sed -n 's/^agentica-micro: exit \([0-9]*\) .*/\1/p' "$err")
    report=$(grep -e '^agentica-micro: exit' -e '^agentica-micro: panic' "$err" || true)
    sed -i '/^agentica-micro: exit/,$d' "$err"
    cat "$out"; cat "$err" >&2
    echo "$report" >&2
    exit "${status:-124}"

# The goldens of issue #16 and a heap-limit program under QEMU esp32s3
# (checks/esp32s3_qemu_test.agc). Needs ESP_QEMU and the pinned Agentica
# release, as for qemu-check.
esp32s3-qemu-check: _agentica-pin
    {{agentica}} test checks/esp32s3_qemu_test.agc --test-timeout-ms 600000

site:
    make site

verify: fmt-check lint test targets doc

# The versions that scripts/android/ builds with.
export android_build_tools := "35.0.0"
export android_platform := "android-36"
export android_ndk := "27.2.12479018"
export bundletool := "1.18.3"
export bundletool_sha256 := "a099cfa1543f55593bc2ed16a70a7c67fe54b1747bb7301f37fdfd6d91028e29"

# Type-checks the modules and programs of the apps. Installs the packages
# of agentica.toml, as the UI kit uses `ui` and `elm-loop`. CI runs it.
android-check: _agentica-pin
    #!/usr/bin/env bash
    set -euo pipefail
    {{agentica}} install
    for file in canvas*/src/*.agc boards/android/*.agc fixtures/{android,ios}/*.agc; do
        {{agentica}} check "$file"
    done

# Tests the rules of the build of the Android app, with no Android tools.
android-build-test: _agentica-pin
    {{agentica}} test scripts/android/build_test.agc

# Builds the Android app around PROGRAM as target/android/agentica-micro.apk,
# signed with the debug key of the Android tools, made if there is none. Needs
# `agentica`, the pinned release or a newer one (or its path in AGENTICA), a JDK
# and, under ANDROID_HOME (default ~/android/sdk), the versions above.
# FEATURES are Cargo features of micro-android. The variables MICRO_APP_* give
# the app its id, name, icon, version and key: site/content/android/index.md
# has them all. The checks of its Java are `android-java-check`.
android PROGRAM="fixtures/android/hub.agcb" ARCH="aarch64" FEATURES="":
    #!/usr/bin/env bash
    set -euo pipefail
    . scripts/android/tools.sh
    printf %s "$pass" | {{agentica}} scripts/android/app.agc {{quote(invocation_directory())}} "$@"

# Checks the Java of the Android app on this machine: it compiles the sources of
# `android` and runs the programs of app/test, one of them with the VM. Run it
# after a change of the Java or of the words of a frame; CI runs it. Needs a JDK
# and the platform above, but not the other tools.
android-java-check:
    #!/usr/bin/env bash
    set -euo pipefail
    . scripts/android/tools.sh
    out=$out/java-check
    rm -rf "$out"
    javac --release 17 -Xlint:-options -classpath "$platform" -d "$out/classes" \
        $(find "$app/java" -name '*.java')
    # The round trip of a frame: cargo test checks that Rust writes the words
    # of the .frame files, and this that Java reads them.
    javac --release 17 -classpath "$out/classes:$platform" -d "$out/test" \
        $(find "$app/test" -name '*.java')
    java -cp "$out/classes:$out/test" com.agenticalang.micro.FrameCheck \
        < fixtures/android/canvas.frame | diff fixtures/android/canvas.shapes -
    java -cp "$out/classes:$out/test" com.agenticalang.micro.FrameCheck \
        < fixtures/android/sprite-rot.frame | diff fixtures/android/sprite-rot.shapes -
    for tree in widgets values; do
        java -cp "$out/classes:$out/test" com.agenticalang.micro.TreeCheck \
            < fixtures/android/$tree.frame | diff fixtures/android/$tree.tree -
    done
    java -cp "$out/classes:$out/test" com.agenticalang.micro.EchoCheck
    java -cp "$out/classes:$out/test" com.agenticalang.micro.PressCheck
    java -cp "$out/classes:$out/test" com.agenticalang.micro.PainterCheck
    java -cp "$out/classes:$out/test" com.agenticalang.micro.TouchCheck
    java -cp "$out/classes:$out/test" com.agenticalang.micro.TypedCheck
    java -cp "$out/classes:$out/test:$platform" com.agenticalang.micro.StoreCheck
    java -cp "$out/classes:$out/test:$platform" com.agenticalang.micro.ExtrasCheck
    java -cp "$out/classes:$out/test:$platform" com.agenticalang.micro.SoundCheck
    java -cp "$out/classes:$out/test:$platform" com.agenticalang.micro.PicturesCheck
    cargo build --locked -p micro-android
    timeout 25 java --enable-native-access=ALL-UNNAMED -Djava.library.path=target/debug \
        -cp "$out/classes:$out/test:$platform" com.agenticalang.micro.TcpCheck \
        fixtures/android/tcp.agcb | diff fixtures/android/tcp.stdout -

# Builds the app of `android`, and from it the app bundle that a store takes, as
# target/android/agentica-micro.aab. The first run downloads bundletool.
android-bundle PROGRAM="fixtures/android/hub.agcb": (android PROGRAM)
    #!/usr/bin/env bash
    set -euo pipefail
    . scripts/android/tools.sh
    printf %s "$pass" | {{agentica}} scripts/android/bundle.agc {{quote(invocation_directory())}}

# Opens PROGRAM (.agcb) on the connected phone and prints what each of its VMs
# did in SECONDS, or their stacks with the FORMAT `folded` or `folded:STEPS`.
# The files stay in target/android/profile. MICRO_APP_ID as for `android`.
profile-android PROGRAM FORMAT="report" SECONDS="10":
    #!/usr/bin/env bash
    set -euo pipefail
    [[ $2 =~ ^(report|folded(:[1-9][0-9]*)?)$ ]] ||
        { echo "unknown format $2: report, folded or folded:STEPS" >&2; exit 2; }
    [[ $3 =~ ^[1-9][0-9]*$ ]] || { echo "bad number of seconds: $3" >&2; exit 2; }
    # The other `just` starts here, and not where this one did.
    for name in MICRO_APP_RES MICRO_APP_KEY; do
        if [ -n "${!name:-}" ]; then
            export "$name=$(cd {{quote(invocation_directory())}} && realpath -m -- "${!name}")"
        fi
    done
    just android "$1" aarch64 profile
    # An adb server that starts here would keep the password: this takes it out.
    . scripts/android/tools.sh
    app=${MICRO_APP_ID:-com.agenticalang.micro}
    folder=/sdcard/Android/data/$app/files/profile
    close() { "$adb" shell setprop debug.agentica.profile off; }
    # A run that is cut must not leave the window open on the phone.
    trap close EXIT
    close
    "$adb" install --no-incremental -r target/android/agentica-micro.apk
    "$adb" shell "rm -rf $folder && mkdir -p $folder"
    "$adb" shell am start -S -n "$app/com.agenticalang.micro.MainActivity"
    sleep 2
    "$adb" shell setprop debug.agentica.profile "$2"
    sleep "$3"
    close
    sleep 1
    rm -rf target/android/profile
    "$adb" pull "$folder" target/android/profile
    if ! compgen -G 'target/android/profile/vm-*' >/dev/null; then
        echo "the app wrote no profile: look at adb logcat -s agentica" >&2
        exit 1
    fi
    cat target/android/profile/vm-*

# The phone's half of the features of a test build, which no other check compiles.
android-profile-check:
    cargo check --locked --target aarch64-linux-android -p micro-android --features profile,faults

# Builds the app and opens it on the connected phone.
android-run PROGRAM="fixtures/android/hub.agcb": (android PROGRAM)
    #!/usr/bin/env bash
    set -euo pipefail
    # An adb server that starts here would keep the password: this takes it out.
    . scripts/android/tools.sh
    "$adb" install --no-incremental -r target/android/agentica-micro.apk
    "$adb" shell am start -S -n "${MICRO_APP_ID:-com.agenticalang.micro}/com.agenticalang.micro.MainActivity"

# Vulkan for the iOS app, which is the only one that has it. A new version
# changes both.
moltenvk := "1.4.2"
moltenvk_sha256 := "562a15a29bc358446a56a4091c5f7e08f604184187c1d34f712148b61ef17276"

# Builds the iOS app around PROGRAM as target/ios/SDK/AgenticaMicro.app, for the
# simulator, or with the SDK `iphoneos` for a phone: that one is not signed, so
# no phone takes it. Needs a Mac with Xcode. The first run downloads MoltenVK.
ios PROGRAM SDK="iphonesimulator":
    #!/usr/bin/env bash
    set -euo pipefail
    program=$(cd {{quote(invocation_directory())}} && realpath {{quote(PROGRAM)}})
    test -f "$program"
    # As `scripts/android/settings.agc` has it.
    way=${MICRO_APP_ORIENTATION:-any}
    case $way in
        any) sides='Portrait LandscapeLeft LandscapeRight' ;;
        landscape) sides='LandscapeLeft LandscapeRight' ;;
        portrait) sides=Portrait ;;
        *) echo "MICRO_APP_ORIENTATION is not any, landscape or portrait: $way" >&2; exit 2 ;;
    esac
    sdk={{quote(SDK)}}
    case $sdk in
        iphonesimulator) target=aarch64-apple-ios-sim suffix=-simulator slice=ios-arm64_x86_64-simulator ;;
        iphoneos) target=aarch64-apple-ios suffix= slice=ios-arm64 ;;
        *) echo "unknown SDK $sdk: iphonesimulator or iphoneos" >&2; exit 2 ;;
    esac
    # The oldest one that MoltenVK runs on; Info.plist has it too.
    export IPHONEOS_DEPLOYMENT_TARGET=15.0
    vulkan=target/ios/moltenvk-{{moltenvk}}
    if [ ! -d "$vulkan" ]; then
        rm -rf target/ios/download
        mkdir -p target/ios/download
        curl -fsSL -o target/ios/download/all.tar \
            https://github.com/KhronosGroup/MoltenVK/releases/download/v{{moltenvk}}/MoltenVK-all.tar
        echo "{{moltenvk_sha256}}  target/ios/download/all.tar" | shasum -a 256 -c -
        tar -xf target/ios/download/all.tar -C target/ios/download \
            MoltenVK/LICENSE MoltenVK/MoltenVK/static/MoltenVK.xcframework
        mv target/ios/download/MoltenVK "$vulkan"
        rm -rf target/ios/download
    fi
    rustup target add $target
    cargo build --locked --release -p micro-ios --target $target
    app=target/ios/$sdk/AgenticaMicro.app
    rm -rf "$app"
    mkdir -p "$app"
    xcrun --sdk $sdk clang -target arm64-apple-ios$IPHONEOS_DEPLOYMENT_TARGET$suffix \
        -fobjc-arc -fobjc-arc-exceptions -O2 -Wall -Werror crates/adapters/ios/app/{main,sound}.m \
        target/$target/release/libmicro_ios.a \
        "$vulkan/MoltenVK/static/MoltenVK.xcframework/$slice/libMoltenVK.a" \
        -lc++ -framework UIKit -framework QuartzCore -framework Metal -framework Foundation \
        -framework CoreGraphics -framework CoreText -framework AVFoundation -framework AudioToolbox -framework ImageIO -framework IOSurface \
        -Wl,-dead_strip -o "$app/AgenticaMicro"
    xcrun strip -x "$app/AgenticaMicro"
    cp crates/adapters/ios/app/Info.plist "$app/"
    plutil -replace UISupportedInterfaceOrientations \
        -json "[$(printf '"UIInterfaceOrientation%s",' $sides | sed 's/,$//')]" "$app/Info.plist"
    cp "$program" "$app/program.agcb"
    # Without the attributes of the Finder, which `codesign` refuses.
    if [ -d "$(dirname "$program")/assets" ]; then cp -RX "$(dirname "$program")/assets" "$app/"; fi
    cp "$vulkan/LICENSE" "$app/MoltenVK-LICENSE.txt"
    if [ $sdk = iphonesimulator ]; then codesign --force --sign - "$app"; fi
    echo "$app: $(stat -f %z "$app/AgenticaMicro") bytes of code"

# What the iOS app shows in a simulator of its own, which goes at the end: the
# pixels of `shapes`, `letters`, `still`, `scene`, `pictures` and `link` of
# fixtures/ios, or of PROGRAMS alone, and that they go on after the background and
# a turn. And what `kept` finds when it starts again after it was killed, what
# `phone` asks of iOS, the signal of `sound`, and the memory of `clips`. The
# pictures and the logs stay in target/ios/check. Needs a Mac with Xcode; before
# Xcode 27 the terminal must be allowed to control the Simulator (System Settings,
# Accessibility). CI runs it by hand and weekly.
ios-simulator-check *PROGRAMS:
    #!/usr/bin/env bash
    set -euo pipefail
    id=org.agentica.micro.sample
    out=$PWD/target/ios/check
    rm -rf "$out"
    mkdir -p "$out"
    device=$(xcrun simctl create agentica-micro-check "iPhone 17")
    trap 'xcrun simctl delete "$device"' EXIT
    # It starts while the app builds.
    xcrun simctl boot "$device"
    # turn Left|Right: no `simctl` turns it. Xcode 27 has a command that does, and
    # before it the menu of the Simulator. It does not wait for the turn to end.
    turn() {
        if [ -d "$(xcode-select -p)/Applications/Simulator.app" ]; then
            open -a Simulator --args -CurrentDeviceUDID "$device"
            # The app needs its time to have the phone in a window, and a menu.
            osascript -e 'tell application "Simulator" to activate' \
                -e "set itemName to \"Rotate $1\"" \
                -e 'tell application "System Events"' \
                -e 'repeat 60 times' \
                -e 'try' \
                -e 'tell process "Simulator"' \
                -e 'set isReady to (exists window 1) and (exists menu item itemName of menu "Device" of menu bar 1)' \
                -e 'end tell' \
                -e 'on error' \
                -e 'set isReady to false' \
                -e 'end try' \
                -e 'if isReady then exit repeat' \
                -e 'delay 1' \
                -e 'end repeat' \
                -e 'tell process "Simulator" to click menu item itemName of menu "Device" of menu bar 1' \
                -e 'end tell'
        elif [ $1 = Left ]; then
            xcrun devicectl device orientation rotate --device "$device" left
        else
            xcrun devicectl device orientation rotate --device "$device" right
        fi
    }
    # check NAME [SIDE]: runs the program until it says `shown` and compares a
    # picture. The files have the SIDE in their name.
    check() {
        just ios "fixtures/ios/$1.agcb"
        set -- "$1${2-}"
        xcrun simctl bootstatus "$device"
        xcrun simctl install "$device" target/ios/iphonesimulator/AgenticaMicro.app
        # The number of the process.
        app=$(xcrun simctl launch --terminate-running-process \
            --stdout="$out/$1.stdout" --stderr="$out/$1.stderr" "$device" $id)
        says shown "$out/$1.stdout" 1
        picture "$1" "$1"
        cat "$out/$1.stdout"
        grep -v '^[[:space:]]' "$out/$1.stderr"
        grep -qxF 'vulkan: presenting Canvas (FIFO)' "$out/$1.stderr"
        # One that crashed has no number of a process.
        xcrun simctl spawn "$device" launchctl list > "$out/$1.apps"
        grep -E "^[0-9]+[[:space:]].*$id" "$out/$1.apps"
    }
    # picture FILE PIXELS: takes it again until it matches, for 60 seconds, as a
    # slow machine may still be in the middle of a turn. The last one stays. It
    # proves nothing where the picture before matches too: wait for a sign first.
    picture() {
        local from=$SECONDS try=1
        until matches "$1" "$2" 2> "$out/$1.wrong"; do
            if [ $((SECONDS - from)) -ge 60 ]; then
                cat "$out/$1.wrong" >&2
                echo "$1.png is not as $2 in $try tries, $((SECONDS - from)) seconds" >&2
                return 1
            fi
            try=$((try + 1))
            sleep 1
        done
        rm "$out/$1.wrong"
        echo "$1.png is as $2, try $try"
    }
    # No `set -e` in here, as `until` calls it.
    matches() {
        xcrun simctl io "$device" screenshot "$out/$1.png" || return 1
        # Before Xcode 27 the picture of a phone on its side is on its side too.
        if [[ $2 = *-side ]] && sips -g pixelHeight "$out/$1.png" | grep -q ': 2622$'; then
            sips --rotate 270 "$out/$1.png" > /dev/null || return 1
        fi
        if [ -f "fixtures/ios/$2.light" ]; then
            sips -s format bmp "$out/$1.png" --out "$out/$1.bmp" > /dev/null || return 1
            python3 -I fixtures/ios/light.py "$out/$1.bmp" "fixtures/ios/$2.light"
            return
        fi
        python3 -I fixtures/browser/pixels.py "$out/$1.png" "fixtures/ios/$2.pixels"
    }
    # lines TEXT FILE
    lines() {
        grep -cxF "$1" "$2" || true
    }
    # says TEXT FILE COUNT: waits until it has the line so many times.
    says() {
        for _ in $(seq 180); do
            ! test "$(lines "$1" "$2")" -ge "$3" || return 0
            sleep 1
        done
        echo "$2 does not have '$1' $3 times" >&2
        return 1
    }
    # launch ARGUMENT...: tries again twice, as `simctl` fails now and then with
    # "No such process" (NSPOSIXErrorDomain 3).
    launch() {
        for _ in 1 2; do
            ! xcrun simctl launch "$@" || return 0
            sleep 2
        done
        xcrun simctl launch "$@"
    }
    # hide NAME TIME and show NAME TIME: another app comes to the front, and then
    # this one, the same process.
    hide() {
        launch "$device" com.apple.Preferences
        says 'ios: hidden' "$out/$1.stderr" $2 || { not_hidden "$1" >&2; return 1; }
    }
    # not_hidden NAME: what is in front, with a picture, and what the system said.
    not_hidden() {
        if matches "$1-front" "$1"; then
            echo "in front: $1, so the other app did not come yet"
        else
            echo "in front: not $1, see $1-front.png"
        fi
        xcrun simctl spawn "$device" launchctl list | grep UIKitApplication || true
        xcrun simctl spawn "$device" log show --last 3m --style compact --predicate \
            "process == 'AgenticaMicro' OR eventMessage CONTAINS '$id' OR eventMessage CONTAINS 'com.apple.Preferences'" \
            > "$out/$1-front.log" || true
        echo "$1 says 'ios: hidden' $(lines 'ios: hidden' "$out/$1.stderr") times by now"
    }
    show() {
        test "$(launch "$device" $id)" = "$app"
        says 'ios: visible again' "$out/$1.stderr" $2
        # On the way iOS shows its own picture of the app, which would match too, and
        # nothing tells when it is gone. This is not for a slow machine: without it
        # no good app fails.
        sleep 2
    }
    # other NAME TIME: an app that may turn comes to the front, over NAME. It says
    # its size, so it tells when the phone has turned, which NAME cannot.
    other() {
        local app=target/ios/iphonesimulator/AgenticaMicro.app
        MICRO_APP_ORIENTATION=any just ios fixtures/ios/still.agcb
        plutil -replace CFBundleIdentifier -string $id.other $app/Info.plist
        codesign --force --sign - $app
        xcrun simctl install "$device" $app
        launch --stdout="$out/other-$1.stdout" "$device" $id.other
        says shown "$out/other-$1.stdout" 1
        says 'ios: hidden' "$out/$1.stderr" $2
    }
    # kept NAME: the renderer lost nothing.
    kept() {
        if grep -E '^vulkan: (Canvas fallback|[A-Z][a-z]+ again)' "$out/$1.stderr"; then exit 1; fi
    }
    # away NAME goes_on|over: twice. While it is hidden it draws nothing and says
    # nothing.
    away() {
        local log=$out/$1.stderr said=$out/$1.stdout drawn=1 before
        for time in 1 2; do
            hide "$1" $time
            # The turn that was on its way may end, so it has three tries.
            for _ in 1 2 3; do
                before=$(lines shown "$said")
                sleep 4
                test "$(lines shown "$said")" != "$before" || break
            done
            test "$(lines shown "$said")" = "$before"
            test "$(lines 'vulkan: presenting Canvas (FIFO)' "$log")" = $drawn
            show "$1" $time
            if [ $2 = goes_on ]; then
                drawn=$((drawn + 1))
                says 'vulkan: presenting Canvas (FIFO)' "$log" $drawn
                says shown "$said" $((before + 2))
            fi
            picture "$1-back-$time" "$1"
        done
        kept "$1"
    }
    # goes_on NAME: a program that has no end, also after the background.
    goes_on() {
        check $1
        if grep '^ios: ' "$out/$1.stderr"; then exit 1; fi
        away $1 goes_on
    }
    # start NAME: the program of the app that is there starts over.
    start() {
        app=$(xcrun simctl launch --terminate-running-process \
            --stdout="$out/$1.stdout" --stderr="$out/$1.stderr" "$device" $id)
    }
    # again NAME: as `start`, and it says what its file has.
    again() {
        start "$1"
        says shown "$out/$1.stdout" 1
        diff "$out/$1.stdout" "fixtures/ios/$1.stdout"
        picture "$1" kept
        if grep '^ios: ' "$out/$1.stderr"; then exit 1; fi
    }
    # with_sounds NAME: the app of the program, with the sounds of the page and those
    # that `tones.py` makes.
    with_sounds() {
        local folder=target/ios/sounds
        rm -rf $folder
        mkdir -p $folder/assets/sounds
        cp "fixtures/ios/$1.agcb" $folder/
        cp fixtures/browser/assets/sounds/* fixtures/vorbis/two-tones.ogg $folder/assets/sounds/
        python3 -I fixtures/browser/tones.py $folder/assets/sounds
        just ios "$folder/$1.agcb"
        xcrun simctl bootstatus "$device"
        xcrun simctl install "$device" target/ios/iphonesimulator/AgenticaMicro.app
    }
    # within LIMIT PATTERN FILE COUNT: so many lines match, and say at most LIMIT ms.
    within() {
        awk -v limit="$1" -v pattern="$2" -v count="$4" '
            $0 ~ pattern { found++; if ($(NF - 1) > limit) { print "past " limit " ms: " $0; bad = 1 } }
            END { exit bad || found != count }' "$3"
    }
    # sounds NAME FAULT...: what `sound` gives, with an interruption and the background
    # in its last step. It loses nothing but for the faults.
    sounds() {
        local name=$1 log=$out/$1.stderr
        shift
        SIMCTL_CHILD_MICRO_SOUND_TAP=$out/$name.f32 start "$name"
        says steps "$out/$name.stdout" 1
        xcrun simctl spawn "$device" notifyutil -p org.agentica.micro.interruption
        says 'ios: the sound starts' "$log" 2
        hide "$name" 1
        silent "$out/$name.f32"
        show "$name" 1
        says 'ios: the program ended with code 0' "$log" 1
        silent "$out/$name.f32"
        python3 -I fixtures/ios/sound.py "$out/$name.f32" "$log"
        cat "$out/$name.stdout"
        grep -E '^ios: (a sound is lost|the music came late|many clips)' "$log" > "$out/$name.lost" || true
        for fault; do echo "ios: a sound is lost: $fault, for the check"; done | sort > "$out/$name.faults"
        sort "$out/$name.lost" | diff - "$out/$name.faults"
        quick "$name"
    }
    # quick NAME: the engine takes longer than this to start, and nobody waits for it.
    quick() {
        within 300 '^(load|play) ' "$out/$1.stdout" 3
        within 500 '^a frame ' "$out/$1.stdout" 3
    }
    # silent FILE: nothing comes to it any more.
    silent() {
        local before
        for _ in $(seq 30); do
            before=$(stat -f %z "$1")
            sleep 4
            test "$(stat -f %z "$1")" != "$before" || return 0
        done
        echo "$1 still grows" >&2
        return 1
    }
    # language TAG: of the phone, for the programs that start after it.
    language() {
        xcrun simctl spawn "$device" defaults write -g AppleLanguages -array "$1"
    }
    # press AT: the mouse in the middle of the phone, at a part of the height of the
    # window of the Simulator, which Xcode 27 has not.
    presses=$([ -d "$(xcode-select -p)/Applications/Simulator.app" ] && echo yes || true)
    press() {
        open -a Simulator --args -CurrentDeviceUDID "$device"
        osascript -e 'tell application "Simulator" to activate' -e 'delay 1'
        osascript -l JavaScript \
            -e 'ObjC.import("CoreGraphics")' \
            -e 'const all = Application("System Events").processes["Simulator"].windows' \
            -e 'for (let i = 0; i < 60 && all.length === 0; i++) delay(1)' \
            -e 'const [x, y] = all[0].position(), [w, h] = all[0].size()' \
            -e "const at = $.CGPointMake(x + w / 2, y + h * $1)" \
            -e 'for (const kind of [5, 1, 2]) {' \
            -e '$.CGEventPost(0, $.CGEventCreateMouseEvent($(), kind, at, 0)); delay(0.05) }'
        sleep 1
        screencapture -x "$out/window-$SECONDS.png"
    }
    # asked COUNT: waits until iOS says that it asks for a paste so many times.
    asked() {
        local times=0
        for _ in $(seq 30); do
            times=$(xcrun simctl spawn "$device" log show --last 10m --style compact --predicate \
                "process == 'pasted' AND eventMessage CONTAINS 'Prompting'" | grep -c 'Prompting\.' || true)
            test "$times" -lt "$1" || break
            sleep 1
        done
        echo "iOS asked $times times"
        test "$times" = "$1"
    }
    # goes_on_saying NAME: the program is not stuck.
    goes_on_saying() {
        says shown "$out/$1.stdout" $(($(lines shown "$out/$1.stdout") + 4))
        if grep -E '^ios: the ' "$out/$1.stderr"; then exit 1; fi
    }
    # left_out NAME WHY...: the log has one line for each, and no frame is lost.
    left_out() {
        local log=$out/$1.stderr
        says 'ios: the program ended with code 3' "$log" 1
        shift
        for why; do
            test "$(grep -cxF "vulkan: Canvas leaves out what it cannot draw ($why)" "$log")" = 1
        done
        test "$(grep -c 'leaves out' "$log")" = $#
        if grep '^ios: a frame is not shown' "$log"; then exit 1; fi
    }
    programs={{quote(PROGRAMS)}}
    for name in ${programs:-shapes letters still scene pictures kept link phone sound clips}; do
        case $name in
            shapes)
                check shapes
                left_out shapes Texts Text Polygon
                away shapes over
                # Nobody draws it again: it is whole, with black around.
                turn Left
                picture shapes-side shapes-side
                turn Right
                picture shapes-upright shapes ;;
            letters)
                MICRO_APP_ORIENTATION=portrait check letters
                left_out letters
                turn Left
                # Its picture is the same before and after the turn.
                other letters 1
                says '874.0 x 402.0' "$out/other-letters.stdout" 1
                show letters 1
                picture letters-kept letters
                launch "$device" $id.other
                upright=$(lines '402.0 x 874.0' "$out/other-letters.stdout")
                turn Right
                says '402.0 x 874.0' "$out/other-letters.stdout" $((upright + 1))
                xcrun simctl uninstall "$device" $id.other ;;
            still)
                MICRO_APP_ORIENTATION=landscape check still -side
                test "$(head -1 "$out/still-side.stdout")" = '874.0 x 402.0'
                goes_on still
                turn Left
                says '874.0 x 402.0' "$out/still.stdout" 1
                picture still-turned still-side
                turn Right
                says '402.0 x 874.0' "$out/still.stdout" 2
                # And in the background.
                other still 3
                turn Left
                says '874.0 x 402.0' "$out/other-still.stdout" 1
                show still 3
                xcrun simctl uninstall "$device" $id.other
                says '874.0 x 402.0' "$out/still.stdout" 2
                picture still-turned-hidden still-side
                turn Right
                picture still-upright still
                kept still ;;
            scene)
                goes_on scene
                turn Left
                picture scene-side scene-side
                turn Right
                picture scene-upright scene
                kept scene ;;
            pictures)
                # Memory that nobody wrote is then not clear by luck.
                SIMCTL_CHILD_MallocPreScribble=1 goes_on pictures
                grep -vxF shown "$out/pictures.stdout" | diff - fixtures/ios/pictures.stdout ;;
            kept)
                just ios fixtures/ios/kept.agcb
                xcrun simctl bootstatus "$device"
                xcrun simctl install "$device" target/ios/iphonesimulator/AgenticaMicro.app
                again kept
                # With no word to the app, which is writing.
                kill -9 "${app##* }"
                again kept-again ;;
            link)
                check link
                for why in 'error[RUNTIME-INDEX-OUT-OF-RANGE]' '1 task crash was not observed' RUNTIME-HEAP-LIMIT; do
                    grep -qF "$why" "$out/link.stderr"
                done
                # The children say `shown` too. iOS soon stops the whole app, also one
                # whose children do not stand still: only the tests on the PC see those.
                away link goes_on
                # Each VM writes whole lines.
                grep -vxE 'shown|a child goes on' "$out/link.stdout" | diff - fixtures/ios/link.stdout
                says 'a child goes on' "$out/link.stdout" $(($(lines 'a child goes on' "$out/link.stdout") + 2))
                turn Left
                # Its children are over then.
                says 'ios: the program ended with code 0' "$out/link.stderr" 1
                turn Right ;;
            phone)
                just ios fixtures/ios/phone.agcb
                xcrun simctl bootstatus "$device"
                xcrun simctl install "$device" target/ios/iphonesimulator/AgenticaMicro.app
                language tr-TR
                start phone
                says shown "$out/phone.stdout" 1
                head -3 "$out/phone.stdout" | diff - fixtures/ios/phone.stdout
                # No link opens, so it is not hidden meanwhile.
                goes_on_saying phone
                if grep '^ios: ' "$out/phone.stderr"; then exit 1; fi
                language zh-Hans-CN
                start phone-shares
                says 'step 2 in zh-Hans-CN' "$out/phone-shares.stdout" 1
                picture phone-shares phone-sheet
                goes_on_saying phone-shares
                start phone-leaves
                says 'ios: a link opens' "$out/phone-leaves.stderr" 1
                says 'ios: hidden' "$out/phone-leaves.stderr" 1
                show phone-leaves 1
                goes_on_saying phone-leaves
                # No app is there for the first two.
                for link in market-no mail-no none-a; do
                    start phone-$link
                    case $link in
                        *-no) says 'ios: no app opens the link' "$out/phone-$link.stderr" 1
                            goes_on_saying phone-$link ;;
                        *-a) says 'ios: a link opens' "$out/phone-$link.stderr" 1
                            says 'ios: hidden' "$out/phone-$link.stderr" 1 ;;
                    esac
                done
                # What the browser asks of a server.
                python3 -u -I -m http.server -b 127.0.0.1 -d fixtures/ios/assets 8276 > /dev/null 2> "$out/phone-page.server" &
                server=$!
                start phone-page
                for _ in $(seq 180); do
                    ! grep -qF '"GET /a%20b?a=1%20b&q=%C3%B1 HTTP' "$out/phone-page.server" || break
                    sleep 1
                done
                kill $server
                cat "$out/phone-page.server"
                grep -qF '"GET /a%20b?a=1%20b&q=%C3%B1 HTTP' "$out/phone-page.server"
                printf 'of another app' | xcrun simctl pbcopy "$device"
                start phone-pastes
                if [ "$presses" ]; then
                    picture phone-pastes phone-question
                    # Only the program waits for the answer: the app is hidden as ever,
                    # and the question is still there after.
                    hide phone-pastes 1
                    test "$(launch "$device" $id)" = "$app"
                    picture phone-pastes-back phone-question
                    press 0.656
                    says 'clipboard some("of another app")' "$out/phone-pastes.stdout" 1
                    printf 'another one' | xcrun simctl pbcopy "$device"
                    picture phone-pastes-more phone-question
                    press 0.603
                    says 'clipboard none' "$out/phone-pastes.stdout" 1
                    # It asks for that text no more.
                    goes_on_saying phone-pastes
                    picture phone-pastes-no phone
                else
                    # Here iOS says that it asks, shows nothing and gives no text. It is
                    # asked at the start, for another text, and after the background.
                    says 'clipboard none' "$out/phone-pastes.stdout" 1
                    asked 1
                    printf 'another one' | xcrun simctl pbcopy "$device"
                    asked 2
                    hide phone-pastes 1
                    show phone-pastes 1
                    asked 3
                    goes_on_saying phone-pastes
                    asked 3
                fi ;;
            sound)
                with_sounds sound
                sounds sound
                # And as if AVFAudio threw when it makes the engine for the first clip,
                # ends the one of the interruption, and takes the first music away.
                SIMCTL_CHILD_MICRO_SOUND_FAULTS=build,stop,detach sounds sound-faults \
                    build stop detach
                # And as if the phone had no output: it is tried again now and then, and
                # the program does not wait for that.
                SIMCTL_CHILD_MICRO_SOUND_NONE=1 start sound-silent
                says steps "$out/sound-silent.stdout" 1
                says 'ios: no sound for now: there is no output' "$out/sound-silent.stderr" 4
                cat "$out/sound-silent.stdout"
                quick sound-silent ;;
            clips)
                with_sounds clips
                start clips
                says loaded "$out/clips.stdout" 1
                before=$(ps -o rss= -p "${app##* }")
                most=0 from=$SECONDS
                until [ "$(lines made "$out/clips.stdout")" = 1 ]; do
                    if [ $((SECONDS - from)) -ge 180 ]; then
                        echo "200 clips take more than 180 seconds" >&2
                        exit 1
                    fi
                    now=$(ps -o rss= -p "${app##* }")
                    most=$((now > most ? now : most))
                done
                says shown "$out/clips.stdout" 1
                after=$(ps -o rss= -p "${app##* }")
                grep -vxF shown "$out/clips.stdout" | diff - fixtures/ios/clips.stdout
                # Each of the 200 has 2 MiB of samples. 16 of them may wait for the queue
                # of the sounds, and 8 sound.
                echo "$before KiB with 20 clips made and dropped, then $most at most, and $after with 220"
                test "$most" -gt 0
                test $((most - before)) -lt 64000
                test $((after - before)) -lt 20000 ;;
            *) echo "no check for $name" >&2; exit 2 ;;
        esac
    done
