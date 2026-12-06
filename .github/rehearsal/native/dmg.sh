#!/usr/bin/env bash
# Text-only rehearsal image; this is not the product DMG builder.
set -euo pipefail

fail() { printf '%s\n' "$*" >&2; exit 1; }

[[ $# -eq 2 && $1 == /* && $2 == /*.dmg ]] ||
    fail 'Expected an absolute payload path and an absolute .dmg output path.'
[[ $(uname -s) == Darwin && $(uname -m) == arm64 ]] ||
    fail 'The synthetic DMG requires macOS ARM64.'
[[ -f $1 && -r $1 ]] || fail 'Missing synthetic payload.'
[[ ! -e $2 && ! -L $2 ]] || fail 'The DMG output already exists.'

payload=$1
output=$2
stage=$(mktemp -d "${TMPDIR:-/tmp}/int1501-dmg.XXXXXXXX")
mountpoint="$stage/mount"
attached=0
cleanup() {
    local status=$?
    trap - EXIT
    # Check the filesystem in case attach mounted the image but then failed.
    if [[ $attached == 1 ]] ||
        [[ -d $mountpoint && $(stat -f '%d' "$mountpoint") != "$(stat -f '%d' "$stage")" ]]; then
        if ! hdiutil detach "$mountpoint" >/dev/null &&
            ! hdiutil detach -force "$mountpoint" >/dev/null; then
            fail 'Could not detach the synthetic DMG; leaving its staging directory intact.'
        fi
    fi
    rm -rf -- "$stage" || status=1
    exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

sha256() {
    shasum -a 256 < "$1" | cut -d ' ' -f 1
}

image="$stage/fixture.dmg"
mkdir "$stage/source" "$mountpoint"
payload_hash=$(sha256 "$payload")
cp -X "$payload" "$stage/source/fixture.txt"
[[ $(sha256 "$stage/source/fixture.txt") == "$payload_hash" ]] || fail 'Staged payload hash mismatch.'

hdiutil create -srcfolder "$stage/source" -volname 'INT-1501 Synthetic Eight DMG' \
    -fs HFS+ -format UDZO "$image" >/dev/null
image_hash=$(sha256 "$image")
hdiutil verify "$image"
hdiutil attach -readonly -nobrowse -noautoopen -mountpoint "$mountpoint" "$image" >/dev/null
attached=1
readback="$mountpoint/fixture.txt"
cmp -s "$stage/source/fixture.txt" "$readback" || fail 'Mounted payload content mismatch.'
mounted_hash=$(sha256 "$readback")
[[ $mounted_hash == "$payload_hash" ]] || fail 'Mounted payload hash mismatch.'
hdiutil detach "$mountpoint" >/dev/null
attached=0
[[ $(sha256 "$image") == "$image_hash" ]] || fail 'DMG bytes changed during readback.'

mkdir -p "$(dirname "$output")"
# Avoid overwriting an output that appeared after the initial check.
(set -o noclobber; cat "$image" > "$output")
[[ $(sha256 "$output") == "$image_hash" ]] || fail 'Final DMG hash mismatch.'
printf 'Synthetic DMG mounted payload SHA256=%s; DMG SHA256=%s\n' "$mounted_hash" "$image_hash"
