#!/bin/sh
# Builds from WSL with the Android SDK and Java that are installed on Windows.
# Gradle is slow on \\wsl paths, so the project is copied to a Windows folder.
#   ./build.sh                 release APK and unit tests
#   ./build.sh <gradle tasks>
set -e
here=$(cd "$(dirname "$0")" && pwd)
win_home=$(wslpath "$(cmd.exe /c 'echo %USERPROFILE%' 2>/dev/null | tr -d '\r')")
work="$win_home/AppData/Local/Temp/keyboard-plus-build"
java_home=${JAVA_HOME_WIN:-$(ls -d "$win_home"/.jdks/*17* | tail -1)}
sdk="$win_home/AppData/Local/Android/Sdk"

mkdir -p "$work"
# Replace the sources but keep Gradle's caches.
rm -rf "$work/app/src"
(cd "$here" && tar --exclude=build --exclude=.gradle --exclude=local.properties -cf - .) | (cd "$work" && tar -xf -)
printf 'sdk.dir=%s\n' "$(wslpath -m "$sdk")" > "$work/local.properties"

[ $# -gt 0 ] || set -- testReleaseUnitTest assembleRelease
cd "$work"
JAVA_HOME=$(wslpath -w "$java_home") WSLENV=JAVA_HOME/w cmd.exe /c '.\gradlew.bat' --console=plain "$@"

apk="$work/app/build/outputs/apk/release/app-release.apk"
if [ -f "$apk" ]; then
    mkdir -p "$here/app/build"
    cp "$apk" "$here/app/build/keyboard-plus.apk"
    echo "Built $here/app/build/keyboard-plus.apk"
fi
