#!/bin/bash
# Temporary.
out=$PWD/target/ios/check id=org.agentica.micro.sample
mkdir -p "$out"
app=target/ios/iphonesimulator/AgenticaMicro.app
[ -d $app ] || just ios fixtures/ios/scene.agcb
xcrun simctl list runtimes; xcrun simctl list devices | grep -i booted
device=$(xcrun simctl create trials "iPhone 17")
xcrun simctl boot "$device"; xcrun simctl bootstatus "$device" > /dev/null
xcrun simctl list devices | grep -B99 trials | grep -e '^--' -e trials | tail -2
try() {
    echo "== $1"
    xcrun simctl install "$device" $app
    SIMCTL_CHILD_MICRO_TRY=$1 xcrun simctl launch --terminate-running-process --stdout="$out/try-$1.stdout" --stderr="$out/try-$1.stderr" "$device" $id
    sleep 10
    xcrun simctl io "$device" screenshot "$out/try-$1.png" 2> /dev/null
    grep -v '^[[:space:]]' "$out/try-$1.stderr" | grep -e '^ios' -e '^trial' -e panick -e Destroy -e presenting -e UIScene
    xcrun simctl spawn "$device" launchctl list | grep $id
    pid=$(xcrun simctl spawn "$device" launchctl list | grep $id | cut -f1)
    [[ $pid =~ ^[0-9]+$ ]] && sample "$pid" 1 -mayDie 2> /dev/null | grep -e agentica-vulkan
}
cp fixtures/ios/scene.agcb $app/program.agcb; codesign --force --sign - $app
for name in none again gone gone-no-reset panic; do try $name; done
python3 -I fixtures/browser/pixels.py "$out/try-again.png" fixtures/ios/scene.pixels; echo "again: pixels $?"
: > $app/program.agcb; codesign --force --sign - $app; try empty
cp fixtures/ios/scene.agcb $app/program.agcb
plutil -remove UIApplicationSceneManifest $app/Info.plist; codesign --force --sign - $app; try no-manifest
xcrun simctl spawn "$device" log show --last 5m --predicate 'process == "AgenticaMicro"' > "$out/system.log" 2>&1
grep -i 'UIScene' "$out/system.log" | cut -c1-300 | sort -u | tail -8
xcrun simctl delete "$device"
