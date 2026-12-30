# What the Android recipes share: they source it from the root of the
# repository, started by `just`, which exports the pinned versions.
# After it no program gets the password of the key, not even in a `pass` that the
# caller exports: `android` and `android-bundle` give it to the build by its
# standard input.
declare +x pass=${MICRO_APP_KEY_PASS:-}
unset MICRO_APP_KEY_PASS

# Exported for the build too (sdk.agc).
export sdk=${ANDROID_HOME:-$HOME/android/sdk}
export platform=$sdk/platforms/$android_platform/android.jar
export app=crates/adapters/android/app
export out=target/android
adb=$sdk/platform-tools/adb
