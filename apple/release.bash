#!/usr/bin/env bash
# Archives the app for the App Store and uploads the build to App Store Connect, where
# TestFlight takes it. Signing is automatic, with the team of apple/team.local (one line:
# DEVELOPMENT_TEAM=<team id>; not in the repository). Xcode must be signed in to the
# Apple account of that team.
#
#   apple/release.bash            # archive and upload
#   apple/release.bash archive    # archive only, into apple/build/NotesVault.xcarchive
set -euo pipefail

cd "$(dirname "$0")"

if [[ ! -f team.local ]]; then
    echo "apple/team.local is missing: one line, DEVELOPMENT_TEAM=<your Apple developer team id>" >&2
    exit 1
fi
# shellcheck disable=SC1091
source team.local
: "${DEVELOPMENT_TEAM:?apple/team.local names no DEVELOPMENT_TEAM}"

xcodegen generate

archive="$PWD/build/NotesVault.xcarchive"
rm -rf "$archive"
xcodebuild archive \
    -project NotesVault.xcodeproj \
    -scheme NotesVault \
    -configuration Release \
    -destination 'generic/platform=iOS' \
    -derivedDataPath "$PWD/build/release" \
    -archivePath "$archive" \
    -allowProvisioningUpdates \
    DEVELOPMENT_TEAM="$DEVELOPMENT_TEAM"

if [[ "${1:-}" == "archive" ]]; then
    echo "Archived: $archive"
    exit 0
fi

options="$PWD/build/ExportOptions.plist"
cat > "$options" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>destination</key>
	<string>upload</string>
	<key>manageAppVersionAndBuildNumber</key>
	<false/>
	<key>method</key>
	<string>app-store-connect</string>
	<key>signingStyle</key>
	<string>automatic</string>
	<key>stripSwiftSymbols</key>
	<true/>
	<key>teamID</key>
	<string>$DEVELOPMENT_TEAM</string>
	<key>uploadSymbols</key>
	<true/>
</dict>
</plist>
PLIST

# (the system's tools only: with a Homebrew rsync on the PATH the export fails with
# "exportArchive Copy failed")
PATH=/usr/bin:/bin:/usr/sbin:/sbin:/Applications/Xcode.app/Contents/Developer/usr/bin \
xcodebuild -exportArchive \
    -archivePath "$archive" \
    -exportPath "$PWD/build/export" \
    -exportOptionsPlist "$options" \
    -allowProvisioningUpdates
