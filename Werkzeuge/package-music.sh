#!/bin/bash
# Builds the Swiftly Music packages for Linux and Windows on Linux. Output: target/music-dist
#   Linux:   .tar.gz, .deb, .rpm      (needs dpkg-deb, rpmbuild)
#            SWIFTLY_LINUX_ONLY=1 stops after these three
#            SWIFTLY_WINDOWS_ONLY=1 skips them and builds only the Windows packages
#   Windows: Setup.exe (NSIS, per user) and a portable .zip; the exe is cross-compiled with `cargo xwin` (needs cmake and
#            ninja for libopus, makensis in $NSISDIR as in package-desktop.sh, and zip)
# The sister of package-desktop.sh, which packs the Player: the same rules, but its own name, id, icon, version and folders.
# Nothing is uploaded. The licence texts lie in LICENSES/ next to the program, where the app reads them.
# The caller says what this is, else the script stops: SWIFTLY_BETA=1 makes the deb and rpm version 1.0.0~beta1, which apt
# and dnf replace with 1.0.0 later (the file names stay); SWIFTLY_FINAL=1 is the finished version. `--name` only checks this
# and prints the name, nothing is built.
set -euo pipefail
cd "$(dirname "$0")/.."
# One source of truth for the version and the build number: project-music.yml, as for the Apple apps.
V=$(grep -m1 'MARKETING_VERSION:' project-music.yml | sed -E 's/.*MARKETING_VERSION: *"?([0-9][0-9.]*)"?.*/\1/')
CV=$(grep -m1 '^version' crates/swiftly-music-desktop/Cargo.toml | cut -d'"' -f2)
[ -n "$V" ] && [ "$V" = "$CV" ] || { echo "version mismatch: project-music.yml MARKETING_VERSION='$V', crates/swiftly-music-desktop/Cargo.toml version='$CV'" >&2; exit 1; }
B=$(grep -m1 'CURRENT_PROJECT_VERSION:' project-music.yml | sed -E 's/.*CURRENT_PROJECT_VERSION: *"?([0-9]+)"?.*/\1/')
case "$B" in ''|*[!0-9]*) echo "no build number: CURRENT_PROJECT_VERSION in project-music.yml reads '$B'" >&2; exit 1 ;; esac
export SWIFTLY_MUSIC_BUILD_NUMBER=$B
ROW="Swiftly Music $V ($B)"
BETA=${SWIFTLY_BETA:-}
case "$BETA" in *[!0-9]*) echo "SWIFTLY_BETA is a number, got '$BETA'" >&2; exit 1 ;; esac
case "$BETA:${SWIFTLY_FINAL:-}" in
  :1) PV=$V; NAME="$PV (build $B), finished version" ;;
  :*) echo "beta or finished version? Say SWIFTLY_BETA=<number> or SWIFTLY_FINAL=1" >&2; exit 1 ;;
  *:) PV="$V~beta$BETA"; NAME="$PV (build $B), beta $BETA" ;;
  *) echo "SWIFTLY_BETA='$BETA' and SWIFTLY_FINAL='$SWIFTLY_FINAL' together: only one of them" >&2; exit 1 ;;
esac
if [ "${1:-}" = --name ]; then echo "version: $NAME"; exit 0; fi
# One commit for all packages: a source with changes of its own is refused, a source without git names it in SWIFTLY_COMMIT.
if COMMIT=$(git rev-parse HEAD 2>/dev/null); then
  [ -z "$(git status --porcelain --untracked-files=no)" ] || [ -n "${SWIFTLY_DIRTY_OK:-}" ] || { echo "the source has uncommitted changes; commit them first (SWIFTLY_DIRTY_OK=1 for a trial)" >&2; exit 1; }
  [ -z "${SWIFTLY_COMMIT:-}" ] || [ "$COMMIT" = "$SWIFTLY_COMMIT" ] || { echo "the source is at $COMMIT, not at $SWIFTLY_COMMIT" >&2; exit 1; }
else
  COMMIT=${SWIFTLY_COMMIT:?no git here: name the commit of this source in SWIFTLY_COMMIT}
fi
# SWIFTLY_SHARE=1: with the support window and the code for connected devices (the feature `share`), as every package for people;
# SWIFTLY_SHARE=0 leaves them out for a trial. Unsaid stops: a package once came out without the window and nobody saw it.
case "${SWIFTLY_SHARE:-}" in 0) export MUSIC_FEATURES="" ;; 1) export MUSIC_FEATURES="--features share" ;; *) echo "with the support window? Say SWIFTLY_SHARE=1, or 0 for a trial without it" >&2; exit 1 ;; esac
PKG=swiftly-music
ID=de.paulherter.swiftly.music
GLIBC_BASELINE=${SWIFTLY_MAX_GLIBC:-2.35}   # ubuntu:22.04, the container below
OUT=target/music-dist
export NSISDIR=${NSISDIR:-$HOME/.local/nsis}
A=Distribution/music
ICON_SIZES="32 48 64 128 256"
licences() { # <folder of the program>: the licence texts of the app and of what is in it, nothing of the Player's
  python3 Werkzeuge/music-licences.py "$1/LICENSES"
  chmod -R u=rwX,go=rX "$1/LICENSES"
}
clean() { rm -rf "${OUT:?}/tar" "${OUT:?}/root" "${OUT:?}/deb" "${OUT:?}/rpmbuild" "${OUT:?}/win" "${OUT:?}/$PKG"; }
build_note() { packages_check; (cd "$OUT"; { echo "commit $COMMIT"; echo "version $PV ($B)"; echo "features ${MUSIC_FEATURES:-none}"; sha256sum -- *.tar.gz *.deb *.rpm *.zip *.exe 2>/dev/null || true; } > BUILD.txt; cat BUILD.txt); }
row_check() { LC_ALL=C grep -aqF "$ROW" "$1" || { echo "the binary $1 does not carry the version row '$ROW'" >&2; exit 1; }; }
# The finished packages, read as they lie: each program in them carries the support window exactly when it was asked for.
SUPPORT_MARK=support-hint-hover   # a key of the window (crates/swiftly-music-desktop/src/view/support.rs), only there with `share`
support_check() { # <package>
  local n
  case "$1" in
    *.tar.gz) n=$(tar -xzOf "$1" | LC_ALL=C grep -acF "$SUPPORT_MARK" || true) ;;
    *.deb) n=$(dpkg-deb --fsys-tarfile "$1" | LC_ALL=C grep -acF "$SUPPORT_MARK" || true) ;;
    *.rpm) n=$(rpm2cpio "$1" | LC_ALL=C grep -acF "$SUPPORT_MARK" || true) ;;
    *.zip) n=$(unzip -p "$1" | LC_ALL=C grep -acF "$SUPPORT_MARK" || true) ;;
    *) LC_ALL=C grep -aqF "$SUPPORT_MARK" "$1" && n=1 || n=0 ;;
  esac
  if [ -n "$MUSIC_FEATURES" ]; then [ "${n:-0}" -gt 0 ] || { echo "$1: the support window is missing" >&2; exit 1; }
  else [ "${n:-0}" -eq 0 ] || { echo "$1: carries the support window, but SWIFTLY_SHARE=0" >&2; exit 1; }; fi
  echo "support window as asked: $1"
}
packages_check() { # the setup packs its program tightly; that one is checked before (`$EXE`)
  local p; for p in "$OUT"/*.tar.gz "$OUT"/*.deb "$OUT"/*.rpm "$OUT"/*.zip; do [ ! -e "$p" ] || support_check "$p"; done
}
# The folders of the build machine; the Windows program names none of them (the Linux one is built in a container, stripped and checked too).
BUILD_DIRS=("$PWD" "${CARGO_TARGET_DIR:-$PWD/target}" "${CARGO_HOME:-$HOME/.cargo}" "${RUSTUP_HOME:-$HOME/.rustup}" "$HOME")
path_check() { # <file>: as bytes and as UTF-16, the way Windows programs keep text
  python3 -I - "$1" "${BUILD_DIRS[@]}" <<'PY' || { echo "the binary $1 names folders of the build machine" >&2; exit 1; }
import re, sys
data = open(sys.argv[1], "rb").read().lower()
bad = 0
for d in sorted({d.rstrip("/") for d in sys.argv[2:]}):
    if len(d) < 4: sys.exit("no usable folder to look for: %r" % d)
    for text in {d, d.replace("/", "\\")}:
        for enc in ("utf-8", "utf-16-le"):
            n = len(re.findall(re.escape(text.lower().encode(enc)), data))
            if n: bad = 1; print("  %s (%s): %d times" % (text, enc, n), file=sys.stderr)
sys.exit(bad)
PY
}
rm -rf "${OUT:?}"; mkdir -p "${OUT:?}"

if [ -z "${SWIFTLY_WINDOWS_ONLY:-}" ]; then
echo "== Linux build"
# In a container with an old glibc, as the Player (the reasons stand in package-desktop.sh). Music also needs the ALSA
# headers for its sound output and cmake for libopus. SWIFTLY_NATIVE_LINUX_BUILD=1 builds on the host instead.
if [ -z "${SWIFTLY_NATIVE_LINUX_BUILD:-}" ] && command -v podman >/dev/null; then
  IMAGE=${SWIFTLY_BUILD_IMAGE:-docker.io/library/ubuntu:22.04}
  CACHE=${SWIFTLY_BUILD_CACHE:-$HOME/.cache/swiftly-linux-build}
  mkdir -p "$CACHE/cargo" "$CACHE/rustup" "$CACHE/target"
  flock "$CACHE/lock" podman run --rm -v "$PWD":/src -v "$CACHE":/cache -w /src \
    -e SWIFTLY_MUSIC_BUILD_NUMBER -e MUSIC_FEATURES -e CARGO_HOME=/cache/cargo -e RUSTUP_HOME=/cache/rustup -e CARGO_TARGET_DIR=/cache/target -e CARGO_INCREMENTAL=0 -e CARGO_TERM_COLOR=never \
    "$IMAGE" bash -c '
      set -e
      if ! command -v cmake >/dev/null || ! dpkg -s libfontconfig1-dev libasound2-dev >/dev/null 2>&1; then
        export DEBIAN_FRONTEND=noninteractive; apt-get update -qq >/dev/null
        apt-get install -y -qq --no-install-recommends build-essential cmake pkg-config curl ca-certificates git libfontconfig1-dev libasound2-dev >/dev/null
      fi
      [ -x "$CARGO_HOME/bin/rustup" ] || curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain none >/dev/null 2>&1
      export PATH="$CARGO_HOME/bin:$PATH"
      cargo build -q --release --locked -p swiftly-music-desktop $MUSIC_FEATURES'
  BIN=$CACHE/target/release/swiftly-music
else
  cargo build -q --release --locked -p swiftly-music-desktop $MUSIC_FEATURES
  BIN=${CARGO_TARGET_DIR:-target}/release/swiftly-music
fi
bash Werkzeuge/glibc-check.sh "$BIN" "$GLIBC_BASELINE"
row_check "$BIN"; support_check "$BIN"
STRIPPED="$OUT/$PKG"; cp "$BIN" "$STRIPPED"; strip "$STRIPPED"
path_check "$STRIPPED"

# tar.gz
DIR="swiftly-music-$V-linux-x64"; T="$OUT/tar/$DIR"; mkdir -p "$T/icons"
cp "$STRIPPED" "$T/swiftly-music"; cp "$A/$ID.desktop" "$T/"
install -m755 "$A/install.sh" "$T/install.sh"
for s in $ICON_SIZES; do cp "$A/icons/swiftly-music-$s.png" "$T/icons/"; done
echo "Swiftly Music $V. ./swiftly-music starts it from this folder; ./install.sh adds it to the app menu and the search (\"Swiftly Music\") for your user, ./install.sh --uninstall removes it." > "$T/README.txt"
licences "$T"
tar -C "$OUT/tar" -czf "$OUT/$DIR.tar.gz" "$DIR"

# root tree shared by deb and rpm: the program lies with its licence texts, /usr/bin links to it
R="$OUT/root"
install -Dm755 "$STRIPPED" "$R/usr/lib/$PKG/swiftly-music"
licences "$R/usr/lib/$PKG"
mkdir -p "$R/usr/bin"; ln -s "../lib/$PKG/swiftly-music" "$R/usr/bin/swiftly-music"
install -Dm644 "$A/$ID.desktop" "$R/usr/share/applications/$ID.desktop"
for s in $ICON_SIZES; do install -Dm644 "$A/icons/swiftly-music-$s.png" "$R/usr/share/icons/hicolor/${s}x${s}/apps/swiftly-music.png"; done

# deb
D="$OUT/deb"; mkdir -p "$D/DEBIAN"; cp -a "$R/usr" "$D/"
mkdir -p "$D/usr/share/doc/$PKG"
python3 Werkzeuge/music-licences.py --one "$D/usr/share/doc/$PKG/copyright"; chmod 644 "$D/usr/share/doc/$PKG/copyright"
SIZE=$(du -sk "$D/usr" | cut -f1)
# winit loads libX11, libX11-xcb, libXcursor and libXi while it starts, so no linker names them; without one there is no window under X11.
cat > "$D/DEBIAN/control" <<EOT
Package: $PKG
Version: $PV
Section: sound
Priority: optional
Architecture: amd64
Depends: libasound2 | libasound2t64, libc6 (>= $GLIBC_BASELINE), ca-certificates, libfontconfig1, libfreetype6, libgcc-s1, libxkbcommon0, libxkbcommon-x11-0, libx11-6, libx11-xcb1, libxcursor1, libxi6, libwayland-client0, libvulkan1 | libgl1-mesa-dri
Recommends: pipewire-alsa | libasound2-plugins
Installed-Size: $SIZE
Maintainer: Paul Herter <kontakt@paulherter.de>
Description: Swiftly Music, music player for your own server
 Plays the music of your own Jellyfin, Navidrome or Subsonic server.
EOT
dpkg-deb --root-owner-group --build "$D" "$OUT/${PKG}_${V}_amd64.deb" >/dev/null

# rpm (binary is prebuilt: no build step, no debuginfo)
RB="$PWD/$OUT/rpmbuild"; mkdir -p "$RB"/{BUILD,RPMS,SPECS,SOURCES,SRPMS}
cat > "$RB/SPECS/$PKG.spec" <<EOT
Name: $PKG
Version: $PV
Release: 1
Summary: Swiftly Music, music player for your own server
License: MPL-2.0
BuildArch: x86_64
Requires: alsa-lib
Recommends: pipewire-alsa
Requires: libxkbcommon-x11
Requires: libX11
Requires: libX11-xcb
Requires: libXcursor
Requires: libXi
Requires: libxkbcommon
Requires: libwayland-client
Requires: vulkan-loader
Requires: fontconfig
Requires: ca-certificates
Requires: freetype
AutoReqProv: no
%global debug_package %{nil}
%global _build_id_links none
%define __os_install_post %{nil}
%description
Plays the music of your own Jellyfin, Navidrome or Subsonic server.
%install
mkdir -p %{buildroot}
cp -a $PWD/$R/usr %{buildroot}/usr
%files
/usr/bin/swiftly-music
/usr/lib/$PKG
/usr/share/applications/$ID.desktop
$(for s in $ICON_SIZES; do echo "/usr/share/icons/hicolor/${s}x${s}/apps/swiftly-music.png"; done)
EOT
rpmbuild -bb --define "_topdir $RB" "$RB/SPECS/$PKG.spec" >/dev/null 2>"$OUT/rpm.log" || { tail -20 "$OUT/rpm.log"; exit 1; }
cp "$RB/RPMS/x86_64/$PKG-$PV-1.x86_64.rpm" "$OUT/$PKG-$V-1.x86_64.rpm"
rm -f "${OUT:?}/rpm.log"

if [ -n "${SWIFTLY_LINUX_ONLY:-}" ]; then
  clean; build_note; ls -la "$OUT" | tail -n +2; echo "version: $NAME"; exit 0
fi
fi
echo "== Windows build (cargo xwin)"
# The C runtime goes into the exe: a fresh Windows has no VCRUNTIME140.dll and would not start it.
REMAP="-C link-arg=/PDBALTPATH:%_PDB%"
# rustc takes the last one that fits, so the folders inside the home folder come after it.
for d in "$HOME=/home" "${RUSTUP_HOME:-$HOME/.rustup}=/rustup" "${CARGO_HOME:-$HOME/.cargo}=/cargo" "$PWD=/src" "${CARGO_TARGET_DIR:-$PWD/target}=/target"; do
  REMAP+=" --remap-path-prefix=$d"
done
# The C parts name their files too; clang-cl reads CL whoever calls it. sccache must not hand out objects made without it.
CMAP=""
for d in "$HOME=/home" "${CARGO_HOME:-$HOME/.cargo}=/cargo" "${CARGO_TARGET_DIR:-$PWD/target}=/target"; do CMAP+=" /clang:-ffile-prefix-map=$d"; done
CL="${CL:-}$CMAP" SCCACHE_C_CUSTOM_CACHE_BUSTER=paths RUSTFLAGS="${RUSTFLAGS:-} -C target-feature=+crt-static $REMAP" \
  cargo xwin build -q --release --locked --target x86_64-pc-windows-msvc -p swiftly-music-desktop $MUSIC_FEATURES
EXE=${CARGO_TARGET_DIR:-target}/x86_64-pc-windows-msvc/release/swiftly-music.exe
if LC_ALL=C grep -aqiE 'vcruntime140|msvcp140|api-ms-win-crt-' "$EXE"; then echo "the exe needs the Visual C++ runtime, which a fresh Windows does not have" >&2; exit 1; fi
row_check "$EXE"; support_check "$EXE"
path_check "$EXE"
S="$OUT/win/Swiftly Music"; mkdir -p "$S"
cp "$EXE" "$S/Swiftly Music.exe"
echo "Swiftly Music $V. Starts without installation." > "$S/README.txt"
licences "$S"
(cd "$OUT/win" && zip -q -r "../Swiftly-Music-$V-win-x64-portable.zip" "Swiftly Music")
"$NSISDIR/bin/makensis" -V1 -DVERSION="$V" -DBUILD="$B" -DSTAGE="$PWD/$S" -DOUTFILE="$PWD/$OUT/Swiftly-Music-$V-win-x64-Setup.exe" \
  -DICON="$PWD/crates/swiftly-music-desktop/assets/swiftly-music.ico" "$A/swiftly-music.nsi"
clean
build_note
ls -la "$OUT" | tail -n +2
echo "version: $NAME"
