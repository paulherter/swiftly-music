#!/bin/bash
# Builds the Rust core for Android: libswiftly_uniffi.so for arm64-v8a, armeabi-v7a and x86_64 (16 KB page aligned),
# the Kotlin bindings, and the macOS cdylib the Gradle unit tests load through JNA.
#   Werkzeuge/rust-kern-android.sh [libs|bindings|host|all] [play|direct|both|music]
# `music`: the core of Swiftly Music (crate swiftly-music-uniffi, the same ABIs) into build/android-core/music, never part of `both`.
# Per flavor (build/android-core/<flavor>/{jniLibs,host,kotlin}): the Play core is built WITHOUT the direct-only `supporter-key`
# feature, and its Kotlin bindings are generated from a lib without it (UniFFI checks every symbol at load, so a Play binding set
# that names `legacy_support_key_status` would die with UnsatisfiedLinkError). The direct flavor has the feature everywhere.
# `pruefe-play-ohne-schluessel.sh` stays strict.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:$PATH"
source Werkzeuge/android-environment.sh >/dev/null 2>&1
python3 Werkzeuge/jna-version-guard.py   # refuses JNA < 5.18.1 (launch crash u9-c1)
CRATE=swiftly-uniffi; LIB=libswiftly_uniffi; PACKAGE=rustcore; ABIS="arm64-v8a armeabi-v7a x86_64"
[[ ${2:-} == music ]] && { CRATE=swiftly-music-uniffi; LIB=libswiftly_music_uniffi; PACKAGE=music/core; }
python3 Werkzeuge/ffi-arity-check.py "crates/$CRATE/src" >&2 || { echo "refusing: an exported core function has too many arguments, nothing built" >&2; exit 1; }
BASE=build/android-core
mode="${1:-all}"
# Host library for bindgen and JNA unit tests: .dylib on the Mac, .so on Linux.
HOSTLIB=$LIB.dylib; [[ $(uname) == Linux ]] && HOSTLIB=$LIB.so
flavors="${2:-both}"; [[ $flavors == both ]] && flavors="play direct"
# ANDROID_ABIS="x86_64" builds only the emulator ABI (default: all of the app).
ABI_ARGS=""; for a in ${ANDROID_ABIS:-$ABIS}; do ABI_ARGS="$ABI_ARGS -t $a"; done
FLAGS=(-C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,-z,common-page-size=16384)
for flavor in $flavors; do
  OUT=$BASE/$flavor
  KEYFEATURE=(--features profile-sync); [[ $flavor == direct ]] && KEYFEATURE+=(--features supporter-key)
  [[ $flavor == music ]] && KEYFEATURE=(--features pcm-bytes)   # changes the exported sound functions: the libraries and the host library need it alike
  if [[ $mode == libs || $mode == all ]]; then
    mkdir -p "$OUT/jniLibs"
    cargo ndk $ABI_ARGS -P 28 -o "$OUT/jniLibs" \
      rustc -p "$CRATE" --lib --release ${KEYFEATURE[@]+"${KEYFEATURE[@]}"} --crate-type cdylib -- "${FLAGS[@]}"
    for so in "$OUT"/jniLibs/*/"$LIB".so; do
      echo "$so: LOAD alignments $("$ANDROID_NDK_HOME"/toolchains/llvm/prebuilt/*/bin/llvm-readelf -lW "$so" | awk '$1=="LOAD"{print $NF}' | sort -u | tr '\n' ' ') (0x4000 = 16 KB)"
    done
  fi
  if [[ $mode == host || $mode == all || $mode == bindings ]]; then
    if [[ $mode != bindings || ! -f $OUT/host/$HOSTLIB ]]; then
      mkdir -p "$OUT/host"
      # Unstripped: on Linux the release strip removes the UniFFI metadata bindgen reads from the .so.
      CARGO_PROFILE_RELEASE_STRIP=none cargo rustc -p "$CRATE" --lib --release ${KEYFEATURE[@]+"${KEYFEATURE[@]}"} --crate-type cdylib
      cp "${CARGO_TARGET_DIR:-target}"/release/$HOSTLIB "$OUT/host/"
    fi
  fi
  if [[ $mode == bindings || $mode == all ]]; then
    rm -rf "${OUT:?}/kotlin"; mkdir -p "${OUT:?}/kotlin"
    cargo run -q -p xtask --bin uniffi-bindgen -- generate "$OUT/host/$HOSTLIB" --language kotlin --no-format --out-dir "$OUT/kotlin"
    # JNA on ART does not see `@JvmField internal` fields of Structure subclasses (the app died with "Structure.getFieldOrder()
    # ... do not match declared field names" on the first foreign async call); public fields work.
    perl -pi -e 's/\@JvmField internal var/\@JvmField var/g' "$OUT"/kotlin/de/paulherter/swiftly/"$PACKAGE"/*.kt
  fi
done
