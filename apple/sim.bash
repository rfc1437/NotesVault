#!/usr/bin/env bash
# Builds the app and runs its tests in an iPhone and an iPad simulator. Exits non-zero when
# the build or a test fails. Nothing is installed on a device and nothing is tapped by hand.
#
#   apple/sim.bash
#   IPHONE_SIM="iPhone 17" IPAD_SIM="iPad (A16)" apple/sim.bash    # other simulators, by name
#   TEST_RUNNER_NOTESVAULT_SHOTS="$PWD/docs/images" apple/sim.bash # and take the pictures of docs/advanced/iphone.md
set -euo pipefail

cd "$(dirname "$0")"

# The identifier of the simulator to test in: of the family `$1` (iPhone, iPad), on iOS 17 or
# later (what the app runs on), named `$2` where a name is asked for. One that runs already
# before one that does not, then the newest system. (python3 is Xcode's: no tool is added.)
simulator() {
    xcrun simctl list devices available --json | /usr/bin/python3 -c '
import json, re, sys

family, name = sys.argv[1], sys.argv[2]
found = []
for runtime, devices in json.load(sys.stdin)["devices"].items():
    version = re.search(r"SimRuntime\.iOS-(\d+)((?:-\d+)*)$", runtime)
    if not version or int(version.group(1)) < 17:
        continue
    system = [int(n) for n in (version.group(1) + version.group(2)).split("-")]
    for device in devices:
        if not device.get("isAvailable", True):
            continue
        if ".SimDeviceType." + family + "-" not in device.get("deviceTypeIdentifier", ""):
            continue
        if name and device["name"] != name:
            continue
        found.append((device["state"] == "Booted", system, device["udid"]))
if found:
    print(max(found, key=lambda f: f[:2])[2])
' "$1" "$2"
}

iphone="$(simulator iPhone "${IPHONE_SIM:-}")"
ipad="$(simulator iPad "${IPAD_SIM:-}")"
if [[ -z "$iphone" || -z "$ipad" ]]; then
    echo "No iPhone or no iPad simulator with iOS 17 or later is available${IPHONE_SIM:+ (IPHONE_SIM=$IPHONE_SIM)}${IPAD_SIM:+ (IPAD_SIM=$IPAD_SIM)}: xcrun simctl list devices available" >&2
    exit 1
fi

xcodegen generate

# A simulator that does not run is started, and shut down again at the end.
booted=()
shutdown() {
    for id in ${booted[@]+"${booted[@]}"}; do
        xcrun simctl shutdown "$id" || true
    done
}
trap shutdown EXIT
for id in "$iphone" "$ipad"; do
    if ! xcrun simctl list devices booted | grep -q "$id"; then
        booted+=("$id")
    fi
    xcrun simctl bootstatus "$id" -b > /dev/null
done

derived="$PWD/build"
xcodebuild test \
    -project NotesVault.xcodeproj \
    -scheme NotesVault \
    -derivedDataPath "$derived" \
    -destination "platform=iOS Simulator,id=$iphone" \
    -destination "platform=iOS Simulator,id=$ipad"

app="$derived/Build/Products/Debug-iphonesimulator/NotesVault.app"
echo "Sizes (debug, simulator):"
find "$derived/Build/Intermediates.noindex" -path '*Debug-iphonesimulator*/rust/libnotes_ios.a' -exec du -h {} +
du -sh "$app"
if [[ -f "$app/NotesVault.debug.dylib" ]]; then
    du -h "$app/NotesVault.debug.dylib"
else
    du -h "$app/NotesVault"
fi
