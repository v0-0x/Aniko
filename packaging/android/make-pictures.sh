#!/usr/bin/env bash
# Draws the app's icons and its banner for TVs anew, after sabiko.svg changed.
# Needs rsvg-convert, and the font Inter.
set -euo pipefail
cd "$(dirname "$0")/../.."

icon=packaging/icons/sabiko.svg
res=android/res
for size in mdpi:48 hdpi:72 xhdpi:96 xxhdpi:144 xxxhdpi:192; do
    mkdir -p "$res/mipmap-${size%:*}"
    rsvg-convert -w "${size#*:}" -h "${size#*:}" "$icon" -o "$res/mipmap-${size%:*}/icon.png"
done

mkdir -p "$res/drawable-xhdpi"
{
    echo '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 320 180">'
    echo '<rect width="320" height="180" fill="#100C0A"/>'
    echo '<g transform="translate(34 50) scale(1.25)">'
    sed '1d;$d' "$icon"
    echo '</g>'
    echo '<text x="130" y="106" font-family="Inter" font-weight="650" font-size="46" letter-spacing="-1" fill="#F3EAE4">Sabiko</text>'
    echo '</svg>'
} | rsvg-convert -w 320 -h 180 -o "$res/drawable-xhdpi/banner.png"
