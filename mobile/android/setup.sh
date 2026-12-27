#!/bin/sh
# Run from mobile/ after `tauri android init`: apply our activity, landscape lock and icons.
set -eu
app=gen/android/app/src/main
cp android/MainActivity.kt "$app/java/io/github/phonepad/controller/MainActivity.kt"
sed -i 's/<activity$/<activity android:screenOrientation="sensorLandscape"/' "$app/AndroidManifest.xml"
grep -q sensorLandscape "$app/AndroidManifest.xml" || { echo "could not lock orientation" >&2; exit 1; }
bunx @tauri-apps/cli@2 icon ../assets/icon.svg 2>/dev/null || npx --yes @tauri-apps/cli@2 icon ../assets/icon.svg
