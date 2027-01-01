#!/usr/bin/env bash
# Makes the app from Aniko's program, which is built before:
#
#   build-apk.sh PROGRAMS VERSION CODE OUT.apk
#
# PROGRAMS has a folder per kind of processor (arm64-v8a, armeabi-v7a, x86_64)
# with libaniko.so in it. Needs a JDK and the Android SDK (ANDROID_HOME).
# KEYSTORE, KEYSTORE_PASSWORD, KEY_ALIAS and KEY_PASSWORD are what it's signed
# with. The app is small enough to do without Gradle.
#
# Aniko's first key, kumo.jks, is public. It signs too, for Android 8 and older,
# and says that the other took its place (the "lineage"), so that the oldest
# Anikos can still be updated. Nothing signed with only the first replaces this.
set -euo pipefail

[ $# = 4 ] || { sed -n '2,10s/^# \{0,1\}//p' "$0" >&2; exit 1; }
programs=$(realpath "$1") version=$2 code=$3 out=$(realpath -m "$4")
root=$(realpath "$(dirname "$0")/../..")

MIN_SDK=22
TARGET_SDK=34
tools=$(ls -d "$ANDROID_HOME"/build-tools/* | sort -V | tail -1)
platform=$(ls -d "$ANDROID_HOME"/platforms/android-* | sort -V | tail -1)/android.jar

# mpv for Android, and what little of Kotlin its class needs.
maven=https://repo1.maven.org/maven2
libraries=(
    "dev/jdtech/mpv/libmpv/1.1.0/libmpv-1.1.0.aar 20fd972e70d8e73bf8900d911f3ae0eeae354606baeb0fe58caa1a6380e196aa"
    "org/jetbrains/kotlin/kotlin-stdlib/2.0.21/kotlin-stdlib-2.0.21.jar f31cc53f105a7e48c093683bbd5437561d1233920513774b470805641bedbc09"
)
cache=${XDG_CACHE_HOME:-$HOME/.cache}/aniko-android
mkdir -p "$cache"
for library in "${libraries[@]}"; do
    read -r path sum <<< "$library"
    file=$cache/${path##*/}
    [ -f "$file" ] || curl -fsSL --retry 5 --retry-all-errors -o "$file" "$maven/$path"
    echo "$sum  $file" | sha256sum --quiet -c - || { rm -f "$file"; exit 1; }
done

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work"/{mpv,gen,classes,dex,apk/lib,assets}
cp "$root/assets/fonts/Subtitles.ttf" "$work/assets"
unzip -q "$cache/libmpv-1.1.0.aar" -d "$work/mpv"

echo "Compiling"
"$tools/aapt2" compile --dir "$root/android/res" -o "$work/res.zip"
"$tools/aapt2" link -o "$work/bare.apk" --manifest "$root/android/AndroidManifest.xml" -I "$platform" \
    --java "$work/gen" -A "$work/assets" --min-sdk-version $MIN_SDK --target-sdk-version $TARGET_SDK \
    --version-name "$version" --version-code "$code" "$work/res.zip"
javac -nowarn -Xlint:-options -encoding UTF-8 -source 8 -target 8 -bootclasspath "$platform:$tools/core-lambda-stubs.jar" \
    -classpath "$work/mpv/classes.jar:$cache/kotlin-stdlib-2.0.21.jar" -d "$work/classes" \
    "$work"/gen/app/kumo/R.java "$root"/android/java/app/kumo/*.java
(cd "$work/classes" && jar cf "$work/app.jar" .)
cat > "$work/keep" <<'KEEP'
-keep class app.kumo.MainActivity
-keep class dev.jdtech.mpv.MPVLib { *; }
-keepclassmembers class * { @android.webkit.JavascriptInterface <methods>; }
# The WebView looks for the annotation when a page calls the app.
-keepattributes SourceFile,LineNumberTable,RuntimeVisibleAnnotations
-dontobfuscate
-dontwarn **
KEEP
java -cp "$tools/lib/d8.jar" com.android.tools.r8.R8 --release --min-api $MIN_SDK --lib "$platform" \
    --pg-conf "$work/keep" --output "$work/dex" \
    "$work/app.jar" "$work/mpv/classes.jar" "$cache/kotlin-stdlib-2.0.21.jar"

echo "Packing"
cp "$work/dex/classes.dex" "$work/apk/"
for program in "$programs"/*/libaniko.so; do
    abi=$(basename "$(dirname "$program")")
    mkdir -p "$work/apk/lib/$abi"
    cp "$program" "$work"/mpv/jni/"$abi"/*.so "$work/apk/lib/$abi/"
done
cp "$work/bare.apk" "$work/full.apk"
(cd "$work/apk" && zip -qr9 "$work/full.apk" .)
"$tools/zipalign" -f 4 "$work/full.apk" "$work/aligned.apk"
export KEYSTORE_PASSWORD KEY_PASSWORD
first=(--ks "$root/packaging/android/kumo.jks" --ks-key-alias kumo --ks-pass pass:kumo-android --key-pass pass:kumo-android)
own=(--ks "$KEYSTORE" --ks-key-alias "$KEY_ALIAS" --ks-pass env:KEYSTORE_PASSWORD --key-pass env:KEY_PASSWORD)
"$tools/apksigner" rotate --out "$work/lineage" --old-signer "${first[@]}" \
    --set-installed-data true --set-shared-uid false --set-permission false --set-rollback false --set-auth false \
    --new-signer "${own[@]}"
"$tools/apksigner" sign --min-sdk-version $MIN_SDK --lineage "$work/lineage" --rotation-min-sdk-version 28 \
    "${first[@]}" --next-signer "${own[@]}" --out "$out" "$work/aligned.apk"
rm -f "$out.idsig"
echo "$out: $(($(stat -c %s "$out") >> 20)) MB"
