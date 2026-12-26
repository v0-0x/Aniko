#!/usr/bin/env bash
# Makes the key your Sabiko for Android is signed with: run it once, on your
# own computer. Android only takes updates that have the same signature, so
# keep a copy of the folder it makes. Without it, everyone would have to
# uninstall Sabiko to get a new version.
#
# The release workflow finds the key in the repository's secrets. With the
# GitHub CLI logged in (gh auth login) this puts it there; otherwise it says
# what to paste where. Needs openssl.
set -euo pipefail

repo=${SABIKO_REPO:-v0-0x/anikorust}
dir=${XDG_DATA_HOME:-$HOME/.local/share}/sabiko-android-key
key=$dir/sabiko.p12

umask 077
if [ -e "$key" ]; then
    echo "The key was made before: $key"
else
    mkdir -p "$dir"
    openssl rand -hex 24 > "$dir/password"
    openssl req -x509 -newkey rsa:4096 -sha256 -days 36500 -nodes -subj "/CN=Sabiko for Android" \
        -keyout "$dir/key.pem" -out "$dir/certificate.pem" 2> /dev/null
    openssl pkcs12 -export -name sabiko -inkey "$dir/key.pem" -in "$dir/certificate.pem" \
        -out "$key" -passout "file:$dir/password"
    rm "$dir/key.pem"
    echo "Made the key: $key"
fi

secrets=(
    "ANDROID_KEYSTORE_BASE64 $(base64 < "$key" | tr -d '\n')"
    "ANDROID_KEYSTORE_PASSWORD $(cat "$dir/password")"
    "ANDROID_KEY_ALIAS sabiko"
    "ANDROID_KEY_PASSWORD $(cat "$dir/password")"
)
if command -v gh > /dev/null && gh auth status > /dev/null 2>&1; then
    for secret in "${secrets[@]}"; do
        printf '%s' "${secret#* }" | gh secret set "${secret%% *}" --repo "$repo"
    done
    echo "$repo has it now: the next release is signed with it."
else
    echo "Add these four at https://github.com/$repo/settings/secrets/actions/new,"
    echo "then clear this window, as it shows the key."
    printf '\n%s\n' "${secrets[@]/ /$'\n'}"
fi
