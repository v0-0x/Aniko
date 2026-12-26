#!/bin/bash
# Makes libmpv for the app, with all it needs in one file and for both kinds
# of Mac: packaging/macos/libmpv.sh FOLDER puts libmpv.2.dylib there. Needs
# Xcode's command line tools.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
to=$1
mkdir -p "$to"
to=$(cd "$to" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

while read -r name _ _ sum address; do
    case $name in '' | '#') continue ;; esac
    curl -fsSL --retry 3 -o "$work/$name.zip" "https://github.com/mpvkit/$address"
    echo "$sum  $work/$name.zip" | shasum -a 256 -c - >/dev/null || {
        echo "::error::$name isn't the one it should be"
        exit 1
    }
    # Its folder for macOS: a framework, or MoltenVK's plain library.
    unzip -q "$work/$name.zip" "$name.xcframework/macos-*" -d "$work/$name"
    rm "$work/$name.zip"
    library=$(find "$work/$name" -type f \( -path "*/Versions/A/$name" -o -name '*.a' \) | head -1)
    mv "$library" "$work/$name.a"
    rm -rf "${work:?}/$name"
done <"$here/libmpv.txt"

frameworks=(
    AppKit AudioToolbox AudioUnit AVFoundation Carbon CoreAudio CoreFoundation CoreGraphics
    CoreMedia CoreText CoreVideo DiskArbitration Foundation IOKit IOSurface MediaPlayer Metal
    OpenGL QuartzCore QuickLookThumbnailing Security VideoToolbox
)
arguments=()
for name in "${frameworks[@]}"; do
    arguments+=(-framework "$name")
done
for library in "$work"/*.a; do
    [ "$library" = "$work/Libmpv.a" ] || arguments+=("$library")
done
swift="$(dirname "$(xcrun --find swiftc)")/../lib/swift/macosx"
sdk=$(xcrun --show-sdk-path)

# Only what mpv offers can be seen from outside, and what isn't reached from
# there is left out.
if ! xcrun clang -dynamiclib -arch arm64 -arch x86_64 -mmacosx-version-min=13.0 \
    -isysroot "$sdk" -install_name @rpath/libmpv.2.dylib \
    -compatibility_version 2.0.0 -current_version 2.0.0 \
    -Wl,-force_load,"$work/Libmpv.a" "${arguments[@]}" \
    -L"$swift" -L"$sdk/usr/lib/swift" \
    -lbz2 -lc++ -lexpat -liconv -lobjc -lresolv -lxml2 -lz \
    -Wl,-dead_strip -Wl,-exported_symbol,'_mpv_*' \
    -o "$to/libmpv.2.dylib" 2>"$work/said"; then
    grep -v "warning:" "$work/said" | head -60
    echo "::error::libmpv couldn't be linked: $(grep -vE 'warning:' "$work/said" | head -8 | tr '\n' ' ' | cut -c1-900)"
    exit 1
fi
strip -x "$to/libmpv.2.dylib"

# It may only use what every macOS from 13 on has.
uses=$(otool -L "$to/libmpv.2.dylib" | grep -E '^[[:space:]]' | sort -u)
echo "$uses"
if echo "$uses" | grep -vE '^[[:space:]]+(/usr/lib/|/System/Library/|@rpath/libmpv)'; then
    echo "::error::libmpv needs a library that isn't in the app"
    exit 1
fi
newer='swift(_[a-z]\w*|sys_time|unistd|OSLog|Observation|Synchronization)\.dylib'
if echo "$uses" | grep -E "$newer" | grep -vE 'swift_(Concurrency|StringProcessing)|, weak\)'; then
    echo "::error::libmpv needs a library that macOS 13 doesn't have"
    exit 1
fi
for kind in arm64 x86_64; do
    nm -gU -arch $kind "$to/libmpv.2.dylib" >"$work/names"
    grep -q _mpv_render_context_create "$work/names"
done
ls -l "$to/libmpv.2.dylib"
