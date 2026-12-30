# What the Android scripts and recipes share: they source it from the root of
# the repository, started by `just`, which exports the pinned versions.
# After it no program gets the password of the key, not even in a `pass` that the
# caller exports: a script gives it only to those that sign.
declare +x pass=${MICRO_APP_KEY_PASS:-}
unset MICRO_APP_KEY_PASS

sdk=${ANDROID_HOME:-$HOME/android/sdk}
tools=$sdk/build-tools/$android_build_tools
platform=$sdk/platforms/$android_platform/android.jar
ndk=$sdk/ndk/$android_ndk/toolchains/llvm/prebuilt/linux-x86_64/bin
glslc=$sdk/ndk/$android_ndk/shader-tools/linux-x86_64/glslc
adb=$sdk/platform-tools/adb
app=crates/adapters/android/app
out=target/android

# Signs with the debug key of the Android tools, made if there is none.
use_debug_key() {
    key=$HOME/.android/debug.keystore alias=androiddebugkey pass=android
    if [ ! -e "$key" ]; then
        mkdir -p "$(dirname "$key")"
        keytool -genkeypair -keystore "$key" -storepass "$pass" -alias "$alias" \
            -keyalg RSA -validity 10000 -dname "CN=Android Debug,O=Android,C=US"
    fi
}
