#!/bin/bash
# Makes Aniko.app, and with --release its disk image and zip too:
#   packaging/macos/app.sh VERSION LIBMPV FOLDER [--release] PROGRAM...
# LIBMPV is what libmpv.sh made, PROGRAM a build of aniko for each kind of
# Mac.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
version=$1 libmpv=$2 to=$3
shift 3
is_release=false
if [ "$1" = --release ]; then
    is_release=true
    shift
fi

app="$to/Aniko.app"
contents="$app/Contents"
rm -rf "$app"
mkdir -p "$contents/MacOS" "$contents/Frameworks" "$contents/Resources"
lipo -create "$@" -output "$contents/MacOS/aniko"
cp "$libmpv" "$contents/Frameworks/libmpv.2.dylib"
sed "s/@VERSION@/$version/" "$here/Info.plist" >"$contents/Info.plist"
plutil -lint -s "$contents/Info.plist"
cp "$here/../../LICENSE" "$contents/Resources/LICENSE.txt"
# The Aniko of before 3.0.70 takes an update only with its server in there.
install -m 755 "$here/server.sh" "$contents/Resources/aniko"
cp "$here/libmpv.txt" "$contents/Resources/Libraries.txt"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
icons="$work/aniko.iconset"
mkdir "$icons"
for size in 16 32 128 256 512; do
    twice=$((size * 2))
    sips -z $size $size "$here/icon.png" --out "$icons/icon_${size}x$size.png" >/dev/null
    sips -z $twice $twice "$here/icon.png" --out "$icons/icon_${size}x$size@2x.png" >/dev/null
done
iconutil -c icns "$icons" -o "$contents/Resources/aniko.icns"

# Signed by nobody in particular ("-"): Macs with Apple silicon run nothing
# without a signature. What's inside comes first.
codesign --force --sign - "$contents/Frameworks/libmpv.2.dylib"
codesign --force --sign - "$app"
codesign --verify --deep --strict "$app"

if $is_release; then
    name="Aniko-$version-macos-universal"
    # An update from inside Aniko unpacks this one.
    (cd "$to" && rm -f "$name.zip" && zip -qry "$name.zip" Aniko.app)
    mkdir "$work/image"
    cp -R "$app" "$work/image/"
    ln -s /Applications "$work/image/Applications"
    # It fails now and then, when the disk is still in use.
    for _ in 1 2 3; do
        hdiutil create -quiet -ov -volname "Aniko $version" -srcfolder "$work/image" \
            -format ULFO "$to/$name.dmg" && break
        sleep 5
    done
    test -f "$to/$name.dmg"
fi
