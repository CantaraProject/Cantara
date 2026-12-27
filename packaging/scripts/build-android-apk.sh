#!/usr/bin/env bash
# Builds the Android APK: installable, signed, and for the processors phones
# actually have.
#
#   packaging/scripts/build-android-apk.sh <output.apk>
#
# Needs the Android SDK (ANDROID_HOME), the NDK (ANDROID_NDK_HOME), Java 17,
# the Rust targets aarch64-linux-android and x86_64-linux-android, and `dx`.
# Optional, for the release key (see "Signing" below):
# ANDROID_KEYSTORE_BASE64, ANDROID_KEYSTORE_PASSWORD, ANDROID_KEY_ALIAS,
# ANDROID_KEY_PASSWORD. ANDROID_BUILD_TOOLS_VERSION picks the build tools
# (default 34.0.0). ANDROID_ABIS="x86_64" builds for the emulator alone.
# ANDROID_FEATURES="test-harness" builds the app that the stress test operates.
#
# What `dx build --platform android` alone gets wrong, and this fixes:
#
# * The processor. Without `--target`, dx builds for the machine it runs on —
#   on a CI runner that is x86_64, a library no phone can load, and the app
#   closes the moment it is opened. This builds arm64-v8a, which every phone of
#   the last ten years has, and x86_64 for emulators and Chromebooks, and puts
#   both into the one APK; Android picks the right one when it installs it.
# * The signature. Gradle's `assembleRelease` without a signing configuration
#   writes `app-release-unsigned.apk`, which Android refuses to install.
# * The version. dx writes `versionCode = 1` into every build, and Android
#   orders updates by that number, not by the version name.
# * The icon, which would be Dioxus' own.
set -euo pipefail

output="$(realpath -m "${1:?usage: build-android-apk.sh <output.apk>}")"
root="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$root"

build_tools="${ANDROID_HOME:?ANDROID_HOME is not set}/build-tools/${ANDROID_BUILD_TOOLS_VERSION:-34.0.0}"
project="target/dx/cantara/release/android/app"
jnilibs="$project/app/src/main/jniLibs"

# --- The libraries, one build per processor ----------------------------------
#
# Each build writes the Gradle project anew but replaces only its own ABI's
# directory under jniLibs/. The libraries of the earlier builds are set aside
# and put back anyway, so that the result does not depend on that detail.
abis="${ANDROID_ABIS:-arm64-v8a x86_64}"
stash="$(mktemp -d)"
trap 'rm -rf "$stash"' EXIT
for abi in $abis; do
    case "$abi" in
        arm64-v8a) triple=aarch64-linux-android ;;
        x86_64) triple=x86_64-linux-android ;;
        *) echo "No build for $abi" >&2; exit 2 ;;
    esac
    echo "::group::dx build for $abi"
    dx build --platform android --release --target "$triple" --locked \
        ${ANDROID_FEATURES:+--features "$ANDROID_FEATURES"}
    echo "::endgroup::"
    if [ ! -f "$jnilibs/$abi/libdioxusmain.so" ] && ! ls "$jnilibs/$abi/"*.so > /dev/null 2>&1; then
        echo "dx build for $triple left no library in $jnilibs/$abi" >&2
        exit 1
    fi
    cp -r "$jnilibs/$abi" "$stash/"
done
for abi_dir in "$stash"/*; do
    rm -rf "${jnilibs:?}/$(basename "$abi_dir")"
    cp -r "$abi_dir" "$jnilibs/"
done
echo "Native libraries in the APK:"
find "$jnilibs" -name '*.so' -exec ls -la {} \;

# --- The version code ---------------------------------------------------------
#
# major.minor.patch as MMMmmmppp: 3.1.2 → 3001002. Grows with every release,
# which is all Android asks of it.
version="$(perl -ne 'if (/^version = "([^"]*)"/) { print $1; exit }' Cargo.toml)"
core="${version%%[-+]*}"
IFS=. read -r major minor patch <<< "$core"
version_code=$(( major * 1000000 + minor * 1000 + patch ))
if [ "$version_code" -lt 1 ]; then
    version_code=1
fi
echo "versionName $version, versionCode $version_code"
perl -pi -e "s/versionCode = \\d+/versionCode = $version_code/" "$project/app/build.gradle.kts"
grep -q "versionCode = $version_code" "$project/app/build.gradle.kts"

# --- Shared storage on Android 10 ---------------------------------------------
#
# Android 10 hides every file in shared storage that is not a picture, video
# or song from an app — except an app that says it wants the old behaviour.
# Android 11 and newer ignore the attribute and go by "access to all files"
# instead (see src/logic/storage_access.rs). dx has no setting for it, so it
# goes into the manifest dx wrote.
manifest="$project/app/src/main/AndroidManifest.xml"
if ! grep -q 'requestLegacyExternalStorage' "$manifest"; then
    perl -0pi -e 's/<application\b/<application android:requestLegacyExternalStorage="true"/' "$manifest"
fi
grep -q 'android:requestLegacyExternalStorage="true"' "$manifest"
grep -q 'android.permission.MANAGE_EXTERNAL_STORAGE' "$manifest"
# The theme that lets the page follow the system's dark mode
# (`[android.application]` in Dioxus.toml); without it the page is always light.
grep -q 'Theme.AppCompat.DayNight' "$manifest"

# --- What the Gradle plugin warns about ---------------------------------------------
#
# Three things in dx's templates that are said differently now: how the native
# libraries are packed belongs into the build file and not into the manifest, the
# Kotlin options have a block of their own, and `buildConfig` is switched on in the
# build file already.
gradle="$project/app/build.gradle.kts"
perl -0pi -e 's/\s+android:extractNativeLibs="true"//' "$manifest"
perl -0pi -e 's/\n    kotlinOptions \{\s*jvmTarget = "17"\s*\}/\n    packaging {\n        jniLibs.useLegacyPackaging = true\n    }/' "$gradle"
if ! grep -q 'compilerOptions' "$gradle"; then
    printf '\nkotlin {\n    compilerOptions {\n        jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17)\n    }\n}\n' >> "$gradle"
fi
perl -ni -e 'print unless /^android\.defaults\.buildfeatures\.buildconfig=/' "$project/gradle.properties"
if grep -q 'extractNativeLibs' "$manifest"; then
    echo "extractNativeLibs is still in the manifest" >&2
    exit 1
fi
grep -q 'useLegacyPackaging = true' "$gradle"
grep -q 'buildConfig = true' "$gradle"

# --- Changes of the system while the app runs --------------------------------------
#
# Android builds the activity anew when something about the system changes that
# the activity does not say it handles. wry then makes a second web view, but
# Dioxus has sent the page to the first one and does not send it again, so the
# screen stays blank until the app is closed. Right after the phone has started
# is when such changes come. The page needs none of them, so the activity says
# that it handles them all. As a reference to a number: the one that comes with
# other colours of the system has no name that could be written into the manifest
# (packaging/android/res/values/config_changes.xml, copied with the icons below).
perl -pi -e 's/android:configChanges="[^"]*"/android:configChanges="\@integer\/cantara_config_changes"/' "$manifest"
grep -q 'android:configChanges="@integer/cantara_config_changes"' "$manifest"

# --- The share sheet -----------------------------------------------------------
#
# Exports leave a phone through the share sheet, offered by a FileProvider
# (src/logic/android_share.rs). The provider has to be declared inside
# <application>, which dx has no setting for; the folder it may hand out is in
# packaging/android/res/xml, copied with the icons below; and R8 must not
# remove the method only Rust calls (packaging/android/cantara.pro).
if ! grep -q 'androidx.core.content.FileProvider' "$manifest"; then
    perl -0pi -e 's|</application>|    <provider\n            android:name="androidx.core.content.FileProvider"\n            android:authorities="\$\{applicationId\}.fileprovider"\n            android:exported="false"\n            android:grantUriPermissions="true">\n            <meta-data\n                android:name="android.support.FILE_PROVIDER_PATHS"\n                android:resource="\@xml/cantara_shared_files" />\n        </provider>\n    </application>|' "$manifest"
fi
grep -q 'android:authorities="${applicationId}.fileprovider"' "$manifest"
cp packaging/android/cantara.pro "$project/app/cantara.pro"

# --- Sharing in the background --------------------------------------------------
#
# The service that keeps a shared presentation reachable while Cantara is not in
# front (src/logic/sharing_service.rs). A Java class of our own, declared in the
# manifest, neither of which dx has a setting for.
if ! grep -q 'SharingService' "$manifest"; then
    perl -0pi -e 's|</application>|    <service\n            android:name="app.cantara.Cantara.SharingService"\n            android:exported="false"\n            android:foregroundServiceType="connectedDevice" />\n    </application>|' "$manifest"
fi
grep -q 'android:foregroundServiceType="connectedDevice"' "$manifest"
mkdir -p "$project/app/src/main/java"
cp -r packaging/android/java/. "$project/app/src/main/java/"

# --- Starting again ---------------------------------------------------------------
#
# Should Android build the activity anew after all, for a change that a later
# version brings: packaging/android/MainActivity.kt starts Cantara again by this
# activity.
if ! grep -q 'RestartActivity' "$manifest"; then
    perl -0pi -e 's|</application>|    <activity\n            android:name="app.cantara.Cantara.RestartActivity"\n            android:exported="false"\n            android:excludeFromRecents="true"\n            android:process=":restart"\n            android:theme="\@android:style/Theme.Translucent.NoTitleBar" />\n    </application>|' "$manifest"
fi
grep -q 'android:process=":restart"' "$manifest"
grep -rq 'fun startAgain' "$project/app/src/main" --include=MainActivity.kt

# --- The icon -----------------------------------------------------------------
#
# Dioxus' launcher icon is an adaptive icon (mipmap-anydpi-v26) over WebP
# fallbacks. Both go: two files of the same resource name and different
# extensions do not build.
res="$project/app/src/main/res"
rm -rf "$res"/mipmap-*
cp -r packaging/android/res/. "$res/"

# --- The APK --------------------------------------------------------------------
echo "::group::gradle assembleRelease"
(
    cd "$project"
    chmod +x gradlew
    ./gradlew assembleRelease --no-daemon
)
echo "::endgroup::"

apk_dir="$project/app/build/outputs/apk/release"
# Whatever Gradle called it — `app-release-unsigned.apk` without a signing
# config, `app-release.apk` with one.
unsigned="$(ls "$apk_dir"/*.apk | head -n 1)"

# --- Signing ------------------------------------------------------------------
#
# The key comes from the repository secrets when they are set. Without them a
# key is made here so that the pipeline still produces something installable —
# but it is a different key on every run, and Android will not install an
# update signed by a different key than the version already on the device. Set
# the secrets before handing builds to anyone.
keystore="$stash/cantara.jks"
if [ -n "${ANDROID_KEYSTORE_BASE64:-}" ]; then
    echo "${ANDROID_KEYSTORE_BASE64}" | base64 --decode > "$keystore"
    key_alias="${ANDROID_KEY_ALIAS:?ANDROID_KEY_ALIAS must be set with ANDROID_KEYSTORE_BASE64}"
    store_password="${ANDROID_KEYSTORE_PASSWORD:?ANDROID_KEYSTORE_PASSWORD must be set with ANDROID_KEYSTORE_BASE64}"
    key_password="${ANDROID_KEY_PASSWORD:-$store_password}"
    echo "Signing with the key from the repository secrets."
else
    generated="cantara-ci-$(date +%s)-$RANDOM"
    if [ -n "${GITHUB_ACTIONS:-}" ]; then
        echo "::add-mask::${generated}"
    fi
    keytool -genkeypair \
        -keystore "$keystore" \
        -alias cantara \
        -keyalg RSA -keysize 4096 -validity 10000 \
        -storepass "$generated" -keypass "$generated" \
        -dname "CN=Cantara CI, O=CantaraProject, C=DE" > /dev/null
    key_alias="cantara"
    store_password="$generated"
    key_password="$generated"
    echo "::warning::No ANDROID_KEYSTORE_BASE64 secret is set, so this APK is signed with a throwaway key. It installs, but it cannot be installed *over* a build signed with any other key."
fi

# Alignment has to happen before signing: zipalign rewrites the archive, which
# would invalidate a signature already in it.
"$build_tools/zipalign" -p -f 4 "$unsigned" "$stash/aligned.apk"
mkdir -p "$(dirname "$output")"
"$build_tools/apksigner" sign \
    --ks "$keystore" \
    --ks-key-alias "$key_alias" \
    --ks-pass "pass:$store_password" \
    --key-pass "pass:$key_password" \
    --out "$output" \
    "$stash/aligned.apk"

# --- Checks -----------------------------------------------------------------------
#
# An APK that does not verify here is one that a phone will refuse, and one
# without an arm64 library is one that no phone can run.
"$build_tools/apksigner" verify --verbose --print-certs "$output"
contents="$(unzip -l "$output")"
for abi in $abis; do
    if ! grep -q "lib/$abi/.*\.so" <<< "$contents"; then
        echo "The APK has no native library for $abi" >&2
        exit 1
    fi
done
echo "Built $output"
