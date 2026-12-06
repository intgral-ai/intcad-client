#!/usr/bin/env bash
# Private synthetic rehearsal only; readback is not installation or runtime proof.
set -euo pipefail
export LC_ALL=C TZ=UTC SOURCE_DATE_EPOCH=1700000000

die() { printf '%s\n' "$*" >&2; exit 1; }
[[ $# == 3 ]] || die 'Usage: build.sh {deb|rpm|appimage|tar|arch|flatpak} ABS_INPUT ABS_OUTPUT'
format=$1 input=$2 out=$3
case "$format" in
  deb|rpm|flatpak) name=fixture.$format ;;
  appimage) name=fixture.AppImage ;;
  tar) name=fixture.tar.gz ;;
  arch) name=fixture.pkg.tar.zst ;;
  *) die "Unknown format: $format" ;;
esac
[[ "$input" == /* && "$out" == /* && "${out##*/}" == "$name" ]] ||
  die "Use absolute paths and output filename $name"
[[ ! -e "$out" && ! -L "$out" ]] || die "Output already exists: $out"

work=$(mktemp -d)
trap 'rm -r -- "$work"' EXIT
payload=$work/payload.txt
artifact=$work/$name
package=int1501-synthetic-fixture
shared=usr/share/$package/payload.txt

case "$format" in
  arch|flatpak)
    # The caller binds the archive SHA. Here validate inventory/type and copy bytes only.
    [[ -f "$input" && ! -L "$input" ]] || die 'Expected a regular tar file'
    python3 - "$input" "$payload" <<'PY'
import shutil
import sys
import tarfile

with tarfile.open(sys.argv[1], "r:*") as archive:
    members = archive.getmembers()
    if (len(members) != 1 or members[0].name != "payload.txt"
            or members[0].type not in (tarfile.REGTYPE, tarfile.AREGTYPE)
            or members[0].issparse()):
        sys.exit("Expected exactly one regular payload.txt tar member")
    with archive.extractfile(members[0]) as source, open(sys.argv[2], "wb") as target:
        shutil.copyfileobj(source, target)
    archive.fileobj.seek(archive.offset)
    # Do not accept a second archive or other non-padding data after the member.
    if any(chunk.strip(b"\0") for chunk in iter(lambda: archive.fileobj.read(65536), b"")):
        sys.exit("Unexpected data after payload.txt in tar")
PY
    chmod 0644 "$payload"
    ;;
  *)
    [[ -d "$input" && ! -L "$input" ]] || die 'Expected an input directory'
    shopt -s dotglob nullglob
    entries=("$input"/*)
    [[ ${#entries[@]} == 1 && -f "$input/payload.txt" && ! -L "$input/payload.txt" ]] ||
      die 'Expected exactly one regular payload.txt input'
    install -m 0644 "$input/payload.txt" "$payload"
    ;;
esac

# Install only published producer/readback tools on the disposable Ubuntu runner.
apt_tools() {
  sudo -n apt-get update
  sudo -n apt-get install -y --no-install-recommends "$@"
}

# Public immutable asset IDs, checked against the reviewed SHA-256 before use.
github_asset() {
  local asset=$1 hash=$2 dest=$3
  curl --disable --fail --silent --show-error --location --retry 3 --max-time 120 \
    --header 'Accept: application/octet-stream' \
    "https://api.github.com/repos/$asset" --output "$dest"
  printf '%s  %s\n' "$hash" "$dest" | sha256sum --check --strict
}

case "$format" in
  tar)
    tar --format=ustar --mtime="@$SOURCE_DATE_EPOCH" --owner=0 --group=0 --numeric-owner \
      -C "$work" -cf - payload.txt | gzip -n > "$artifact"
    [[ "$(tar -tzf "$artifact")" == payload.txt ]]
    tar -xOzf "$artifact" payload.txt | cmp "$payload" -
    ;;

  deb|rpm)
    if [[ "$format" == deb ]]; then
      command -v dpkg-deb >/dev/null || apt_tools dpkg
    elif ! command -v rpm >/dev/null || ! command -v bsdtar >/dev/null; then
      apt_tools rpm libarchive-tools
    fi
    github_asset goreleaser/nfpm/releases/assets/453316748 \
      0660ca602b2d2d2ae4781a06c692b3eeb9d437ffea05b831d76e41f4a3188783 "$work/nfpm.tar.gz"
    tar -xzf "$work/nfpm.tar.gz" -C "$work" nfpm
    cat > "$work/nfpm.yaml" <<EOF
name: $package
arch: amd64
platform: linux
version: 1.0.0
release: 1
maintainer: Synthetic Fixture <fixture@example.invalid>
description: Synthetic rehearsal fixture (not product)
contents:
  - src: payload.txt
    dst: /$shared
EOF
    (cd "$work" && ./nfpm package --config nfpm.yaml --packager "$format" --target "$artifact")
    if [[ "$format" == deb ]]; then
      [[ "$(dpkg-deb -f "$artifact" Package)" == "$package" ]]
      dpkg-deb --fsys-tarfile "$artifact" | tar -xOf - "./$shared" | cmp "$payload" -
    else
      mkdir "$work/rpmdb"
      [[ "$(rpm --dbpath "$work/rpmdb" -qp --qf '%{NAME}' "$artifact")" == "$package" ]]
      # Noble's rpm2cpio returns 1 even for this digest-valid fixture.
      # Use libarchive to read the one exact member without writing any files.
      member=$(bsdtar -tf "$artifact")
      [[ "$member" == "/$shared" || "$member" == "./$shared" ]]
      bsdtar -xOf "$artifact" "$member" | cmp "$payload" -
    fi
    ;;

  appimage)
    command -v file >/dev/null || apt_tools file
    file --version
    github_asset AppImage/appimagetool/releases/assets/715388534 \
      e8c1169c4af66c3184d7ee110713d4be04befe671fa358e2c1591ee840553b03 "$work/appimagetool"
    github_asset AppImage/type2-runtime/releases/assets/657374641 \
      617aa77314d57c8b8e4fae9c3f0b35af7b30d5529cb69e98f64f92510ed98a46 "$work/runtime"
    appdir=$work/fixture.AppDir
    install -D "$payload" "$appdir/$shared"
    cat > "$appdir/AppRun" <<'EOF'
#!/bin/sh
exec cat "$(dirname "$0")/usr/share/int1501-synthetic-fixture/payload.txt"
EOF
    cat > "$appdir/fixture.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=INT1501 Synthetic Fixture
Exec=AppRun
Icon=fixture
Categories=Utility;
Terminal=true
EOF
    # A plain 32x32 blue PNG, generated for this synthetic AppDir.
    base64 -d > "$appdir/fixture.png" <<'EOF'
iVBORw0KGgoAAAANSUhEUgAAACAAAAAgCAIAAAD8GO2jAAAAJklEQVR4nO3NsQkAAAjAsP7/tF7hIASyp5pjAoFAIBAIBAKB4EmwOkv8Lm7+zY4AAAAASUVORK5CYII=
EOF
    ln -s fixture.png "$appdir/.DirIcon"
    chmod 0755 "$work/appimagetool" "$appdir/AppRun"
    ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "$work/appimagetool" \
      --no-appstream --runtime-file "$work/runtime" \
      --mksquashfs-opt=-processors --mksquashfs-opt=2 "$appdir" "$artifact"
    (cd "$work" && "$artifact" --appimage-extract)
    cmp "$payload" "$work/squashfs-root/$shared"
    cmp "$appdir/AppRun" "$work/squashfs-root/AppRun"
    cmp "$appdir/fixture.png" "$work/squashfs-root/.DirIcon"
    ;;

  arch)
    image=docker.io/library/archlinux@sha256:a1d4b509c51fc68dcc7ee1f88342fe26b1f65e6775c3aff26f196141e6c76a6f
    cat > "$work/PKGBUILD" <<EOF
pkgname=$package
pkgver=1.0.0
pkgrel=1
pkgdesc='Synthetic rehearsal fixture (not product)'
arch=('x86_64')
license=('0BSD')
options=('!strip' '!debug')
source=('payload.txt')
sha256sums=('$(sha256sum < "$payload" | cut -d ' ' -f 1)')
package() {
  install -Dm0644 "\$srcdir/payload.txt" "\$pkgdir/$shared"
}
EOF
    docker pull --platform linux/amd64 "$image"
    # Stream only the fixture into the networkless container; no host mounts or UID mapping.
    tar -C "$work" -cf - PKGBUILD payload.txt |
      docker run --rm -i --pull=never --platform linux/amd64 --network none \
      --user 65534:65534 --env HOME=/tmp --env SOURCE_DATE_EPOCH \
      "$image" bash -euo pipefail -c '
        cd "$(mktemp -d)"
        tar -xf -
        makepkg --config /etc/makepkg.conf --noconfirm --nosign >&2
        built=$1-1.0.0-1-x86_64.pkg.tar.zst
        bsdtar -xOf "$built" .PKGINFO | grep -Fx "pkgname = $1" >&2
        bsdtar -xOf "$built" "$2" | cmp payload.txt -
        cat "$built"
      ' _ "$package" "$shared" > "$artifact"
    ;;

  flatpak)
    if ! command -v flatpak >/dev/null || ! command -v ostree >/dev/null; then
      apt_tools flatpak ostree
    fi
    id=ai.intgral.SyntheticFixture
    branch=synthetic
    ref=app/$id/x86_64/$branch
    stage=$work/flatpak-stage
    mkdir -p "$stage/export" "$stage/files/bin"
    install -D "$payload" "$stage/files/share/$package/payload.txt"
    cat > "$stage/files/bin/fixture" <<'EOF'
#!/bin/sh
exec cat /app/share/int1501-synthetic-fixture/payload.txt
EOF
    chmod 0755 "$stage/files/bin/fixture"
    cat > "$stage/metadata" <<EOF
[Application]
name=$id
runtime=org.gnome.Platform/x86_64/51
sdk=org.gnome.Sdk/x86_64/51
command=fixture
EOF
    # Export already-staged files; no builder sandbox, runtime/SDK, or remote.
    flatpak build-export --arch=x86_64 "$work/repo" "$stage" "$branch"
    flatpak build-bundle --arch=x86_64 "$work/repo" "$artifact" "$id" "$branch"
    ostree --repo="$work/readback" init --mode=archive
    flatpak build-import-bundle "$work/readback" "$artifact"
    [[ "$(ostree --repo="$work/readback" refs)" == "$ref" ]]
    ostree --repo="$work/readback" cat "$ref" "/files/share/$package/payload.txt" | cmp "$payload" -
    printf '%s\n' 'Flatpak bundle ref and payload read back; runtime not installed or tested.'
    ;;
esac

[[ -s "$artifact" ]] || die 'Builder produced no artifact'
mkdir -p -- "$(dirname -- "$out")"
mv -T -- "$artifact" "$out"
printf 'PASS: synthetic %s format and payload readback: %s\n' "$format" "$out"
