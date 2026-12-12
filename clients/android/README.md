# Phemeral Android

One app (`chat.phemeral.android`), one dedicated persistent signing key, one private release stream.
The first APK is an **experimental foundation check**, not a functioning messenger.

## First APK

- Kotlin/Compose UI calls the real shared Rust directional slot ledger through UniFFI.
- Read-only synthetic capacity: Alice 2, Bob 1. No usable pairing, pad generation, networking,
  camera access, persistent chat history or plaintext Linux core store is exposed.
- A synthetic marker demonstrates Android Keystore AES-256-GCM protected, app-private atomic
  storage. Its check count survives relaunch/update. This is **not yet the pad-state adapter**.
- No Internet or camera permission. Screenshots/recording blocked where Android supports it.
- arm64-v8a only; Android 9/API 28 or newer. No Play Store required.

## Build (Blacksmith, not on the shared production host)

JDK 17; Gradle 8.13 (wrapper/distribution verified); AGP 8.13.2; Kotlin/Compose compiler 2.2.21;
Compose BOM 2025.11.01; SDK 36; Build Tools 35.0.0; NDK 28.2.13676358; Rust 1.91.1;
UniFFI 0.29.4; JNA 5.17.0. Dependencies are pinned; no dynamic version selectors.

```sh
sdkmanager 'platforms;android-36' 'build-tools;35.0.0' 'ndk;28.2.13676358'
scripts/android/build-native.sh
cd clients/android
./gradlew --no-daemon --max-workers=2 lintRelease testReleaseUnitTest assembleRelease
```

`build-native.sh` must run before Gradle. It generates Kotlin and the arm64 library into ignored
build folders; it does not modify source. The package is 16 KiB-page aligned by the NDK/linker.
Secret-free checks assemble unsigned release APKs, never distribute debug-signed APKs.

## Storage behavior

`ProtectedMarkerStore` initializes only if its no-backup directory did not already exist AND
its Keystore alias is absent. An interrupted initialization, missing key/state, tampering or
an unknown format fails closed. No automatic reset exists. Operations are serialized and
file-locked. Commit order is encrypted temporary write → file sync → rename → directory sync.
Success is returned only afterward; an error after rename can mean the commit happened.

Cloud backup/device-transfer exclusions exist for credential/device-protected storage on both
legacy and API31+ paths, in addition to `allowBackup=false` and `noBackupFilesDir`. These are
mitigations, not privileged anti-rollback. A rooted/compromised endpoint is outside this boundary.

## Manual physical acceptance (not implied by CI)

1. Install the signed private release on an arm64 Android 9+ phone without uninstalling an older Phemeral.
2. Launch: Rust loads, capacity is Alice 2/Bob 1 and protected storage reports OK.
3. Tap **Check persistent storage**, record the count; close/relaunch and confirm it remains.
4. Install a later higher-version-code APK signed with the same certificate, without uninstalling.
   Confirm the same count remains and can increment. Do not clear app data.
5. Repeat on a second phone. Record model, Android version, APK hash and outcomes.

Physical pairing and chat acceptance come later, after real mobile pad persistence and the
client–relay authentication contract are reviewed. Never use production services in development.

Dependency-update suggestions and `OldTargetApi` are excluded from warnings-as-errors while the
first-device toolchain is deliberately frozen at API36. ChromeOS ABI lint is excluded because
only arm64 phones are supported. Other lint findings remain blocking; no broad lint baseline
is used. Plan a separate SDK/dependency upgrade and device compatibility review before wider use.

Rust's `Cargo.lock`, Gradle dependency locks and SHA-256 verification metadata are committed.
CI/release jobs never refresh them automatically. Wrapper JAR and distribution checksums are
checked before use. Initial dependency checksums were captured from pinned repositories on
Blacksmith (trust-on-first-resolution, not an independent dependency security audit). Deliberate
upgrades must review lockfile/checksum changes and rerun secret-free CI before release signing.

Kotlin's `kotlin-stdlib-common` metadata coordinate is excluded from lock presence validation
because JVM variant substitution can remove it after locks are written (a known Gradle/Kotlin
interaction). The actual JVM stdlib remains version-locked; common metadata checksums remain
verified if resolved. No runtime classpath or whole Kotlin group is exempted from verification.
