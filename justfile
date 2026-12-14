default: verify

fmt:
    cargo fmt --all

fmt-check:
    cargo fmt --all -- --check

lint:
    cargo clippy --locked --workspace --all-targets -- -D warnings

test:
    cargo test --locked --workspace

# wasm32-wasip1 has std; thumbv6m-none-eabi has none, so it proves the core is no_std + alloc.
targets:
    cargo build --locked --target wasm32-wasip1 -p micro-vm -p micro-value -p micro-wasi
    cargo build --locked --target thumbv6m-none-eabi -p micro-vm -p micro-value -p micro-board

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

qemu-check:
    #!/usr/bin/env bash
    set -eu
    check() {
        local output status=0
        output=$(timeout 120 just qemu-run "${@:3}" 2>&1) || status=$?
        printf '%s\n' "$output"
        [[ $status == "$1" && $output == $2 ]]
    }
    check 0 hello fixtures/qemu/hello.agcb
    check 2 'agentica-micro run: invalid bytecode: built for another Agentica version' fixtures/cli/hello-043.agcb
    check 42 '' fixtures/qemu/exit.agcb
    check 70 $'before\n*RUNTIME-HEAP-LIMIT*' fixtures/cli/heap-growth.agcb 65536
    check 0 ping fixtures/board/echo.agcb 524288 fixtures/board/echo.input
    check 0 $'false\nfalse\nfalse\nfalse\nfalse\nfalse\nfalse' fixtures/board/timeout.agcb
    check 0 $'false\nfalse\nfalse\ntrue\ntrue\nfalse\ntrue\nfalse\nfalse\nfalse' fixtures/board/gpio.agcb
    check 0 $'true\nfalse' fixtures/board/pins.agcb
    check 0 $'false\ntrue' fixtures/board/pinids.agcb
    check 0 $'true\ntrue\ntrue\ntrue\ntrue\n\[true\]\ntrue\n\[true\]\ntrue\n12' fixtures/board/release.agcb
    check 0 $'3\ntrue\ntrue\ntrue\ntrue' fixtures/board/releasecap.agcb
    check 0 $'true\ntrue\n8' fixtures/board/releasetop.agcb
    check 0 $'4\n12' fixtures/board/releasetail.agcb
    check 0 $'hi 2\nok\n8' fixtures/board/hello.agcb
    check 3 '' fixtures/board/exit.agcb
    check 2 'agentica-micro run: invalid bytecode: unknown builtin: Radio.send/1' fixtures/board/radio.agcb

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

# The goldens of issue #16 and a heap-limit program under QEMU esp32s3.
esp32s3-qemu-check:
    #!/usr/bin/env bash
    set -eu
    fail=0
    for name in arithmetic strings lists maps closures results task-basic channel-fifo json-round-trip; do
        status=0
        report=$(just esp32s3-qemu-run fixtures/conformance/$name.agcb 2>&1 >/dev/null) || status=$?
        echo "${report##*$'\n'}"
        python3 -I - "fixtures/conformance/$name.expected" "$status" \
            crates/adapters/esp32s3/target/qemu/out.txt crates/adapters/esp32s3/target/qemu/err.txt <<'PY' || fail=1
    import json, sys
    want = json.load(open(sys.argv[1]))
    got = (int(sys.argv[2]), open(sys.argv[3]).read(), open(sys.argv[4]).read())
    expected = (want["exit"], "\n".join(want["stdout"]), "\n".join(want["stderr"]))
    print(("PASS " if got == expected else "FAIL ") + sys.argv[1])
    sys.exit(got != expected)
    PY
    done
    status=0
    just esp32s3-qemu-run fixtures/cli/heap-growth.agcb 65536 >/dev/null 2>&1 || status=$?
    err=crates/adapters/esp32s3/target/qemu/err.txt
    if [[ $status == 70 ]] && grep -q RUNTIME-HEAP-LIMIT "$err"; then
        echo "PASS heap-growth (65536 bytes)"
    else
        echo "FAIL heap-growth: exit $status"; fail=1
    fi
    exit "$fail"

site:
    make site

verify: fmt-check lint test targets doc
