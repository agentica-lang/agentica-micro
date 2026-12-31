#!/bin/bash
# Builds $OUT/Trial.app for the simulator. Needs $OUT/libMoltenVK.a.
set -euo pipefail
cd "$(dirname "$0")/../.."
out=${OUT:-target/ios-trial}
target=aarch64-apple-ios-sim
export IPHONEOS_DEPLOYMENT_TARGET=15.0
cargo rustc --release -p micro-android --target $target --crate-type staticlib
app=$out/Trial.app
mkdir -p "$app"
xcrun --sdk iphonesimulator clang -target arm64-apple-ios15.0-simulator -fobjc-arc -O2 \
    trial/ios/main.m target/$target/release/libmicro_android.a "$out/libMoltenVK.a" \
    -lc++ -framework UIKit -framework QuartzCore -framework Metal -framework Foundation \
    -framework CoreGraphics -framework IOSurface -Wl,-dead_strip -o "$app/Trial"
cp trial/ios/Info.plist trial/ios/shapes.agcb fixtures/android/scene.agcb "$app/"
codesign --force --sign - "$app"
size=$(stat -f %z "$app/Trial")
echo "app binary: $size bytes"
