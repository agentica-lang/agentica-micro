#!/usr/bin/env bash
# The app of `just android`: app.sh FROM PROGRAM ARCH FEATURES. The paths of the
# variables MICRO_APP_* start at the folder FROM.
set -euo pipefail
from=$1 program=$2 arch=$3 features=$4
. scripts/android/tools.sh
case "$arch" in
    aarch64) abi=arm64-v8a ;;
    x86_64) abi=x86_64 ;;
    *) printf 'Unsupported Android architecture: %s\n' "$arch" >&2; exit 1 ;;
esac
target=$arch-linux-android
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
    res=$(cd "$from" && realpath -m -- "$res")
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
    key=$(cd "$from" && realpath -m -- "$key")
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
    cargo build --locked --release --target "$target" -p micro-android --features "$features"
rm -rf "$out/build"
mkdir -p "$out/build/"{classes,dex,assets,"lib/$abi"}
if [ -e "$(dirname "$program")/assets/main.agcb" ] || [ -L "$(dirname "$program")/assets/main.agcb" ]; then
    printf 'assets/main.agcb is reserved for the program\n' >&2; exit 1
fi
cp "$program" "$out/build/assets/main.agcb"
if [ -d "$(dirname "$program")/assets" ]; then
    cp -R "$(dirname "$program")/assets/." "$out/build/assets/"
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
    use_debug_key
fi
"$tools/zipalign" -f -P 16 4 "$out/build/app.apk" "$out/build/aligned.apk"
MICRO_APP_KEY_PASS=$pass "$tools/apksigner" sign --ks "$key" --ks-key-alias "$alias" \
    --ks-pass env:MICRO_APP_KEY_PASS --key-pass env:MICRO_APP_KEY_PASS \
    --out "$out/agentica-micro.apk" "$out/build/aligned.apk"
"$tools/zipalign" -c -P 16 4 "$out/agentica-micro.apk"
"$tools/apksigner" verify --verbose "$out/agentica-micro.apk"
ls -l "$out/agentica-micro.apk"
