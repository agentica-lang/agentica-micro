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
    git diff --exit-code -- fixtures/builtins

qemu_command := 'qemu-system-arm -cpu cortex-m3 -machine mps2-an385 -nographic -semihosting-config enable=on,target=native -kernel "$bin" </dev/null'

# Build and run the Cortex-M (thumbv6m-none-eabi) sample suite under QEMU (local only).
qemu:
    #!/usr/bin/env bash
    set -eu
    unset MICRO_QEMU_PROGRAM
    (cd crates/adapters/qemu && cargo fmt -- --check && cargo clippy --locked -- -D warnings && cargo build --locked --release)
    bin=crates/adapters/qemu/target/thumbv6m-none-eabi/release/micro-qemu
    echo "binary size (ELF): $(stat -c %s "$bin") bytes"
    size "$bin"
    timeout 120 {{qemu_command}}

[no-exit-message]
qemu-run PROGRAM HEAP="524288":
    #!/usr/bin/env bash
    set -eu
    program=$(realpath -- {{quote(PROGRAM)}})
    heap={{quote(HEAP)}}
    [[ $heap =~ ^[1-9][0-9]*$ ]] || { echo "Expected heap bytes" >&2; exit 1; }
    cd crates/adapters/qemu
    MICRO_QEMU_PROGRAM="$program" MICRO_QEMU_HEAP_BYTES="$heap" cargo build --quiet --locked --release
    bin=target/thumbv6m-none-eabi/release/micro-qemu
    exec timeout 120 {{qemu_command}}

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

site:
    make site

verify: fmt-check lint test targets doc
