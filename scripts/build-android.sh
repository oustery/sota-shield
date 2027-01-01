#!/usr/bin/env bash
# Builds Sota Shield APKs for the given ABIs and packages them with Gradle.
#
# Usage: scripts/build-android.sh [abi ...]
#   default ABIs: arm64-v8a x86_64
#
# Requirements: cargo-ndk, Android NDK (ANDROID_NDK_HOME), JDK 17, Gradle wrapper.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

ABIS=("${@:-arm64-v8a x86_64}")
read -r -a ABIS <<< "${ABIS[*]}"

if [[ -z "${ANDROID_NDK_HOME:-}" ]]; then
    echo "ANDROID_NDK_HOME is not set" >&2
    exit 1
fi

export PATH="$HOME/.cargo/bin:$PATH"

TARGETS=()
for abi in "${ABIS[@]}"; do
    case "$abi" in
        arm64-v8a) TARGETS+=("aarch64-linux-android") ;;
        x86_64) TARGETS+=("x86_64-linux-android") ;;
        armeabi-v7a) TARGETS+=("armv7-linux-androideabi") ;;
        x86) TARGETS+=("i686-linux-android") ;;
        *) echo "Unknown ABI: $abi" >&2; exit 1 ;;
    esac
done

echo "==> Building native libraries for: ${TARGETS[*]}"
cargo ndk \
    -t "${TARGETS[@]}" \
    -o android/app/src/main/jniLibs \
    build --release --locked -p sota-app --lib

echo "==> Packaging APKs"
cd android
./gradlew --no-daemon assembleRelease

cd ..
mkdir -p dist
for apk in android/app/build/outputs/apk/release/*.apk; do
    [[ -e "$apk" ]] || continue
    cp "$apk" "dist/$(basename "$apk")"
done

echo "==> APKs in dist/"
ls -lh dist/ || true
