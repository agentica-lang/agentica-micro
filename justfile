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
# with no program, a program to its end with its exit code, and one that draws and
# fails. A slice of 0 goes back to the page after each turn.
browser-check: (_browser-page justfile_directory() + "/fixtures/browser/scene.agcb")
    #!/usr/bin/env bash
    set -euo pipefail
    chrome=${CHROME:-$(command -v google-chrome chromium | head -n 1 || true)}
    [ -n "$chrome" ] || { echo "browser-check needs Chrome or Chromium: set CHROME to its path" >&2; exit 1; }
    for page in none ticks scene input; do
        mkdir target/browser/$page
        cp target/browser/{index.html,*.js,micro.wasm} target/browser/$page/
    done
    cp fixtures/browser/ticks.agcb target/browser/ticks/program.agcb
    cp fixtures/browser/scene.agcb target/browser/scene/program.agcb
    cp fixtures/browser/input.agcb target/browser/input/program.agcb
    cp -R target/browser/assets target/browser/scene/
    cp fixtures/browser/check.html target/browser/
    coproc server { exec python3 -I fixtures/browser/server.py target/browser; }
    work=$(mktemp -d)
    trap 'kill "$server_PID" || true; rm -rf "$work" || true' EXIT
    read -r port <&"${server[0]}"
    # With a GPU of software.
    chrome=(timeout 60 "$chrome" --headless=new --no-sandbox --password-store=basic
        --use-angle=swiftshader --enable-unsafe-swiftshader)
    # opens PAGE[&lost] FLAG: what Chrome says of the page.
    opens() {
        "${chrome[@]}" --user-data-dir="$work/$1" "$2" "http://127.0.0.1:$port/check.html?$1" \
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

android_build_tools := "35.0.0"
android_platform := "android-36"
android_ndk := "27.2.12479018"
bundletool := "1.18.3"
bundletool_sha256 := "a099cfa1543f55593bc2ed16a70a7c67fe54b1747bb7301f37fdfd6d91028e29"

# Type-checks the modules and programs of the Android app. Installs the packages
# of agentica.toml, as the UI kit uses `ui` and `elm-loop`. CI runs it.
android-check: _agentica-pin
    #!/usr/bin/env bash
    set -euo pipefail
    {{agentica}} install
    for file in canvas*/src/*.agc boards/android/*.agc fixtures/android/*.agc; do
        {{agentica}} check "$file"
    done

# Builds the Android app around PROGRAM as target/android/agentica-micro.apk,
# signed with the debug key of the Android tools, made if there is none. Needs
# a JDK and, under ANDROID_HOME (default ~/android/sdk), the versions above.
# FEATURES are Cargo features of micro-android. The variables MICRO_APP_* give
# the app its id, name, icon, version and key: site/content/android/index.md
# has them all. The checks of its Java are `android-java-check`.
android PROGRAM="fixtures/android/hub.agcb" ARCH="aarch64" FEATURES="":
    #!/usr/bin/env bash
    set -euo pipefail
    sdk=${ANDROID_HOME:-$HOME/android/sdk}
    tools=$sdk/build-tools/{{android_build_tools}}
    platform=$sdk/platforms/{{android_platform}}/android.jar
    ndk=$sdk/ndk/{{android_ndk}}/toolchains/llvm/prebuilt/linux-x86_64/bin
    app=crates/adapters/android/app
    out=target/android
    # No program that runs here gets the password but the ones that sign.
    pass=${MICRO_APP_KEY_PASS:-}
    unset MICRO_APP_KEY_PASS
    case "{{ARCH}}" in
        aarch64) abi=arm64-v8a ;;
        x86_64) abi=x86_64 ;;
        *) printf 'Unsupported Android architecture: %s\n' "{{ARCH}}" >&2; exit 1 ;;
    esac
    target={{ARCH}}-linux-android
    id=${MICRO_APP_ID:-}
    if [ -n "$id" ] && ! (LC_ALL=C; [[ $id =~ ^[A-Za-z][A-Za-z0-9_]*(\.[A-Za-z][A-Za-z0-9_]*)+$ ]]); then
        printf 'MICRO_APP_ID is not an app id: %s\nUse two or more parts joined by dots, each a letter and then letters, digits or _\n' "$id" >&2
        exit 2
    fi
    label=${MICRO_APP_LABEL:-}
    # aapt2 reads such a value as the name of a resource.
    if [[ $label =~ ^[[:space:]]*[@?] ]]; then
        printf 'MICRO_APP_LABEL cannot start with @ or ?: %s\n' "$label" >&2
        exit 2
    fi
    res=${MICRO_APP_RES:-}
    if [ -n "$res" ]; then
        res=$(cd {{quote(invocation_directory())}} && realpath -m -- "$res")
        [ -d "$res" ] || { printf 'MICRO_APP_RES is not a folder: %s\n' "$res" >&2; exit 2; }
        # The manifest names this one. Only one with no qualifier takes the
        # place of the icon here on every screen.
        [ -f "$res/drawable/icon.xml" ] || [ -f "$res/drawable/icon.png" ] ||
            { printf 'MICRO_APP_RES has no drawable/icon.xml or drawable/icon.png: %s\n' "$res" >&2; exit 2; }
    fi
    code=${MICRO_APP_VERSION_CODE:-1}
    if ! [[ $code =~ ^[1-9][0-9]{0,9}$ ]] || [ "$code" -gt 2100000000 ]; then
        printf 'MICRO_APP_VERSION_CODE is not a number from 1 to 2100000000: %s\n' "$code" >&2
        exit 2
    fi
    version=${MICRO_APP_VERSION:-$(cargo pkgid -p micro-android | sed 's/.*[#@]//')}
    if [[ $version =~ ^[[:space:]]*[@?] ]]; then
        printf 'MICRO_APP_VERSION cannot start with @ or ?: %s\n' "$version" >&2
        exit 2
    fi
    internet=${MICRO_APP_INTERNET:-yes}
    [[ $internet =~ ^(yes|no)$ ]] ||
        { printf 'MICRO_APP_INTERNET is not yes or no: %s\n' "$internet" >&2; exit 2; }
    orientation=${MICRO_APP_ORIENTATION:-any}
    [[ $orientation =~ ^(any|landscape|portrait)$ ]] ||
        { printf 'MICRO_APP_ORIENTATION is not any, landscape or portrait: %s\n' "$orientation" >&2; exit 2; }
    category=${MICRO_APP_CATEGORY:-}
    [[ $category =~ ^(game)?$ ]] ||
        { printf 'MICRO_APP_CATEGORY is not game: %s\n' "$category" >&2; exit 2; }
    key=${MICRO_APP_KEY:-}
    if [ -n "$key" ]; then
        key=$(cd {{quote(invocation_directory())}} && realpath -m -- "$key")
        alias=${MICRO_APP_KEY_ALIAS:-}
        [ -n "$alias" ] && [ -n "$pass" ] ||
            { echo 'MICRO_APP_KEY needs MICRO_APP_KEY_ALIAS and MICRO_APP_KEY_PASS' >&2; exit 2; }
        MICRO_APP_KEY_PASS=$pass keytool -list -keystore "$key" -alias "$alias" \
            -storepass:env MICRO_APP_KEY_PASS > /dev/null ||
            { printf 'MICRO_APP_KEY does not open, or has no such alias: %s\n' "$key" >&2; exit 2; }
    elif [ -n "${MICRO_APP_KEY_ALIAS:-}$pass" ]; then
        echo 'MICRO_APP_KEY_ALIAS and MICRO_APP_KEY_PASS need MICRO_APP_KEY' >&2
        exit 2
    fi
    # The shaders: rebuilt with the pinned NDK glslc (the checked-in
    # SPIR-V is what a plain cargo build of the android target includes).
    glslc=$sdk/ndk/{{android_ndk}}/shader-tools/linux-x86_64/glslc
    for shader in canvas scene; do
        for stage in vert frag; do
            "$glslc" -fshader-stage=$stage "$app/../shaders/$shader.$stage" -o "$app/../shaders/${shader}_$stage.spv"
        done
    done
    "$glslc" "$app/../shaders/large.vert" -o "$app/../shaders/large_vert.spv"
    "$glslc" "$app/../shaders/plain.frag" -o "$app/../shaders/plain_frag.spv"
    rustup target add "$target"
    linker="CARGO_TARGET_${target^^}_LINKER"
    env "${linker//-/_}=$ndk/${target}26-clang" \
        RUSTFLAGS="${RUSTFLAGS:-} -C link-arg=-Wl,-z,max-page-size=16384,--build-id=sha1" \
        cargo build --locked --release --target "$target" -p micro-android --features "{{FEATURES}}"
    rm -rf "$out/build"
    mkdir -p "$out/build/"{classes,dex,assets,"lib/$abi"}
    if [ -e "$(dirname "{{PROGRAM}}")/assets/main.agcb" ] || [ -L "$(dirname "{{PROGRAM}}")/assets/main.agcb" ]; then
        printf 'assets/main.agcb is reserved for the program\n' >&2; exit 1
    fi
    cp "{{PROGRAM}}" "$out/build/assets/main.agcb"
    if [ -d "$(dirname "{{PROGRAM}}")/assets" ]; then
        cp -R "$(dirname "{{PROGRAM}}")/assets/." "$out/build/assets/"
    fi
    "$ndk/llvm-strip" -o "$out/build/lib/$abi/libmicro_android.so" \
        "target/$target/release/libmicro_android.so"
    # At least one LOAD segment, each aligned to a power of two of at
    # least 16 KB, for phones with 16 KB memory pages as well as 4 KB.
    loads=0
    while IFS= read -r line; do
        [ -n "$line" ] || continue
        set -- $line
        [ "$1" = LOAD ] || continue
        loads=$((loads + 1))
        align=
        for word in $line; do align=$word; done
        if [[ ! $align =~ ^0x[0-9a-fA-F]+$ ]]; then
            printf 'LOAD alignment is not hex: %s\n' "$line" >&2
            exit 1
        fi
        align=$((align))
        if [ $((align & (align - 1))) -ne 0 ] || [ "$align" -lt 16384 ]; then
            printf 'LOAD alignment below 16 KB or not a power of two: %s\n' \
                "$line" >&2
            exit 1
        fi
    done <<< "$("$ndk/llvm-readelf" -lW "$out/build/lib/$abi/libmicro_android.so")"
    if [ "$loads" -lt 1 ]; then
        printf 'no LOAD segment in libmicro_android.so\n' >&2
        exit 1
    fi
    "$tools/aapt2" compile --dir "$app/res" -o "$out/build/res.zip"
    overlay=()
    if [ -n "$res" ]; then
        "$tools/aapt2" compile --dir "$res" -o "$out/build/app-res.zip"
        overlay=(--auto-add-overlay -R "$out/build/app-res.zip")
    fi
    manifest=$out/build/AndroidManifest.xml
    text=$(<"$app/AndroidManifest.xml")
    # Puts $2 in the place of $1 in the manifest.
    edit() {
        [[ $text == *"$1"* ]] || { printf 'no %s in the manifest\n' "$1" >&2; exit 1; }
        text=${text/"$1"/"$2"}
    }
    if [ -n "$label" ]; then
        edit 'android:label="Agentica Micro"' \
            "android:label=\"$(sed 's/\\/\\\\/g; s/&/\&amp;/g; s/</\&lt;/g; s/"/\&quot;/g' <<< "$label")\""
    fi
    if [ "$internet" = no ]; then
        edit '<uses-permission android:name="android.permission.INTERNET" />' ''
    fi
    if [ "$orientation" != any ]; then
        # `sensor`: either way up, as the phone is held.
        edit 'android:screenOrientation="unspecified"' \
            "android:screenOrientation=\"sensor${orientation^}\""
    fi
    if [ -n "$category" ]; then
        edit '<application' "<application android:appCategory=\"$category\""
    fi
    printf '%s\n' "$text" > "$manifest"
    "$tools/aapt2" link -I "$platform" --manifest "$manifest" \
        ${MICRO_APP_ID:+--rename-manifest-package "$MICRO_APP_ID"} \
        --version-code "$code" --version-name "$version" \
        -A "$out/build/assets" -o "$out/build/app.apk" "${overlay[@]}" "$out/build/res.zip"
    javac --release 17 -Xlint:-options -classpath "$platform" -d "$out/build/classes" \
        $(find "$app/java" -name '*.java')
    "$tools/d8" --release --min-api 26 --lib "$platform" --output "$out/build/dex" \
        $(find "$out/build/classes" -name '*.class')
    (cd "$out/build" && jar --update --file app.apk -C dex classes.dex lib)
    if [ -z "$key" ]; then
        key=$HOME/.android/debug.keystore alias=androiddebugkey pass=android
        if [ ! -e "$key" ]; then
            mkdir -p "$(dirname "$key")"
            keytool -genkeypair -keystore "$key" -storepass android -alias androiddebugkey \
                -keyalg RSA -validity 10000 -dname "CN=Android Debug,O=Android,C=US"
        fi
    fi
    "$tools/zipalign" -f -P 16 4 "$out/build/app.apk" "$out/build/aligned.apk"
    MICRO_APP_KEY_PASS=$pass "$tools/apksigner" sign --ks "$key" --ks-key-alias "$alias" \
        --ks-pass env:MICRO_APP_KEY_PASS --key-pass env:MICRO_APP_KEY_PASS \
        --out "$out/agentica-micro.apk" "$out/build/aligned.apk"
    "$tools/zipalign" -c -P 16 4 "$out/agentica-micro.apk"
    "$tools/apksigner" verify --verbose "$out/agentica-micro.apk"
    ls -l "$out/agentica-micro.apk"

# Checks the Java of the Android app on this machine: it compiles the sources of
# `android` and runs the programs of app/test, one of them with the VM. Run it
# after a change of the Java or of the words of a frame; CI runs it. Needs a JDK
# and the platform above, but not the other tools.
android-java-check:
    #!/usr/bin/env bash
    set -euo pipefail
    platform=${ANDROID_HOME:-$HOME/android/sdk}/platforms/{{android_platform}}/android.jar
    app=crates/adapters/android/app
    out=target/android/java-check
    # Only the programs that sign get the password.
    unset MICRO_APP_KEY_PASS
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
    pass=${MICRO_APP_KEY_PASS:-}
    unset MICRO_APP_KEY_PASS
    sdk=${ANDROID_HOME:-$HOME/android/sdk}
    tools=$sdk/build-tools/{{android_build_tools}}
    ndk=$sdk/ndk/{{android_ndk}}/toolchains/llvm/prebuilt/linux-x86_64/bin
    out=target/android
    tool=$out/bundletool-{{bundletool}}.jar
    if [ ! -f "$tool" ] || ! sha256sum --status -c <<< "{{bundletool_sha256}}  $tool"; then
        curl -fsSL -o "$tool" "https://github.com/google/bundletool/releases/download/{{bundletool}}/bundletool-all-{{bundletool}}.jar"
        sha256sum -c <<< "{{bundletool_sha256}}  $tool"
    fi
    module=$out/build/module
    rm -f "$out/agentica-micro.aab"
    "$tools/aapt2" convert --output-format proto -o "$out/build/proto.apk" "$out/build/app.apk"
    mkdir -p "$module/manifest" "$module/dex"
    (cd "$module" && jar --extract --file ../proto.apk)
    mv "$module/AndroidManifest.xml" "$module/manifest/"
    mv "$module/classes.dex" "$module/dex/"
    rm -rf "$module/META-INF"
    jar --create --no-manifest --file "$out/build/base.zip" -C "$module" .
    # Sounds are played from inside the APK, so they cannot be compressed there.
    printf '%s\n' '{"compression": {"uncompressedGlob": ["assets/**"]},
        "optimizations": {"uncompressNativeLibraries": {"enabled": true, "alignment": "PAGE_ALIGNMENT_16K"}}}' \
        > "$out/build/bundle.json"
    # The names of the functions, for the crash reports of the store. A phone
    # does not get them, and a store finds them by the build id.
    lib=arm64-v8a/libmicro_android.so
    symbols=$out/build/libmicro_android.so.sym
    "$ndk/llvm-objcopy" --strip-debug \
        target/aarch64-linux-android/release/libmicro_android.so "$symbols"
    build_id() { "$ndk/llvm-readelf" -n "$1" | sed -n 's/^ *Build ID: //p'; }
    build=$(build_id "$module/lib/$lib")
    if [ -z "$build" ] || [ "$build" != "$(build_id "$symbols")" ]; then
        echo 'libmicro_android.so and its symbols do not have the same build id' >&2
        exit 1
    fi
    java -jar "$tool" build-bundle --modules="$out/build/base.zip" \
        --metadata-file="com.android.tools.build.debugsymbols/$lib.sym:$symbols" \
        --config="$out/build/bundle.json" --output="$out/build/app.aab"
    java -jar "$tool" validate --bundle="$out/build/app.aab" > /dev/null
    if [ -n "${MICRO_APP_KEY:-}" ]; then
        key=$(cd {{quote(invocation_directory())}} && realpath -m -- "$MICRO_APP_KEY")
        alias=$MICRO_APP_KEY_ALIAS
    else
        key=$HOME/.android/debug.keystore alias=androiddebugkey pass=android
        echo 'Signed with the debug key, which a store refuses: set MICRO_APP_KEY' >&2
    fi
    MICRO_APP_KEY_PASS=$pass jarsigner -keystore "$key" -storepass:env MICRO_APP_KEY_PASS \
        -signedjar "$out/agentica-micro.aab" "$out/build/app.aab" "$alias" > /dev/null
    ls -l "$out/agentica-micro.aab"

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
    # An adb server that starts here would keep it.
    unset MICRO_APP_KEY_PASS
    adb=${ANDROID_HOME:-$HOME/android/sdk}/platform-tools/adb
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
    # An adb server that starts here would keep it.
    unset MICRO_APP_KEY_PASS
    adb=${ANDROID_HOME:-$HOME/android/sdk}/platform-tools/adb
    "$adb" install --no-incremental -r target/android/agentica-micro.apk
    "$adb" shell am start -S -n "${MICRO_APP_ID:-com.agenticalang.micro}/com.agenticalang.micro.MainActivity"
