#!/usr/bin/env bash
# Builds Hexcraft for Android (arm64) and packs it into a signed APK: target/android/hexcraft.apk.
#
# Needs: the Rust target (`rustup target add aarch64-linux-android`), the Android NDK
# (ANDROID_NDK_HOME) and SDK build tools and a platform (ANDROID_HOME, build-tools 35, android-35).
# The APK is signed with a local debug key (target/android/debug.keystore, made on first run), so it
# installs by side-loading; a store release needs your own key (KEYSTORE, KEYSTORE_PASS).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
: "${ANDROID_HOME:?set ANDROID_HOME to the Android SDK}"
: "${ANDROID_NDK_HOME:?set ANDROID_NDK_HOME to the Android NDK}"
BUILD_TOOLS="${BUILD_TOOLS:-$ANDROID_HOME/build-tools/35.0.0}"
PLATFORM="${PLATFORM:-$ANDROID_HOME/platforms/android-35/android.jar}"
API=28
TARGET=aarch64-linux-android
TOOLCHAIN="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
OUT="$ROOT/target/android"
PROFILE="${PROFILE:-release}"

export CC_aarch64_linux_android="$TOOLCHAIN/${TARGET}${API}-clang"
export CXX_aarch64_linux_android="$TOOLCHAIN/${TARGET}${API}-clang++"
export AR_aarch64_linux_android="$TOOLCHAIN/llvm-ar"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$CC_aarch64_linux_android"

cd "$ROOT"
cargo build -p hexcraft-android --target "$TARGET" --profile "$PROFILE"
PROFILE_DIR="$PROFILE"; [ "$PROFILE" = dev ] && PROFILE_DIR=debug
SO="$ROOT/target/$TARGET/$PROFILE_DIR/libhexcraft.so"

rm -rf "$OUT/apk" && mkdir -p "$OUT/apk/lib/arm64-v8a"
cp "$SO" "$OUT/apk/lib/arm64-v8a/libhexcraft.so"
"$TOOLCHAIN/llvm-strip" --strip-unneeded "$OUT/apk/lib/arm64-v8a/libhexcraft.so"

# The activity class (Java): the document picker and Open with / Share hand-over.
rm -rf "$OUT/classes" "$OUT/dex" && mkdir -p "$OUT/classes" "$OUT/dex"
javac -source 8 -target 8 -nowarn -Xlint:-options -classpath "$PLATFORM" -d "$OUT/classes" \
  $(find "$ROOT/packaging/android/java" -name '*.java')
"$BUILD_TOOLS/d8" --min-api "$API" --lib "$PLATFORM" --output "$OUT/dex" $(find "$OUT/classes" -name '*.class')

"$BUILD_TOOLS/aapt2" compile --dir "$ROOT/packaging/android/res" -o "$OUT/res.zip"
"$BUILD_TOOLS/aapt2" link -o "$OUT/base.apk" -I "$PLATFORM" --manifest "$ROOT/packaging/android/AndroidManifest.xml" "$OUT/res.zip"
(cd "$OUT/apk" && zip -q -r "$OUT/base.apk" lib)
(cd "$OUT/dex" && zip -q "$OUT/base.apk" classes.dex)
"$BUILD_TOOLS/zipalign" -f -p 4 "$OUT/base.apk" "$OUT/aligned.apk"

KEYSTORE="${KEYSTORE:-$OUT/debug.keystore}"
KEYSTORE_PASS="${KEYSTORE_PASS:-android}"
if [ ! -f "$KEYSTORE" ]; then
  keytool -genkeypair -keystore "$KEYSTORE" -storepass "$KEYSTORE_PASS" -keypass "$KEYSTORE_PASS" \
    -alias hexcraft -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=Hexcraft" >/dev/null 2>&1
fi
"$BUILD_TOOLS/apksigner" sign --ks "$KEYSTORE" --ks-pass "pass:$KEYSTORE_PASS" --out "$OUT/hexcraft.apk" "$OUT/aligned.apk"
echo "$OUT/hexcraft.apk"
