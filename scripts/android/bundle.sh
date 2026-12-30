#!/usr/bin/env bash
# The bundle of `just android-bundle`, from what app.sh built: bundle.sh FROM,
# with the FROM of app.sh.
set -euo pipefail
from=$1
. scripts/android/tools.sh
tool=$out/bundletool-$bundletool.jar
if [ ! -f "$tool" ] || ! sha256sum --status -c <<< "$bundletool_sha256  $tool"; then
    curl -fsSL -o "$tool" "https://github.com/google/bundletool/releases/download/$bundletool/bundletool-all-$bundletool.jar"
    sha256sum -c <<< "$bundletool_sha256  $tool"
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
    key=$(cd "$from" && realpath -m -- "$MICRO_APP_KEY")
    alias=$MICRO_APP_KEY_ALIAS
else
    use_debug_key
    echo 'Signed with the debug key, which a store refuses: set MICRO_APP_KEY' >&2
fi
MICRO_APP_KEY_PASS=$pass jarsigner -keystore "$key" -storepass:env MICRO_APP_KEY_PASS \
    -signedjar "$out/agentica-micro.aab" "$out/build/app.aab" "$alias" > /dev/null
ls -l "$out/agentica-micro.aab"
