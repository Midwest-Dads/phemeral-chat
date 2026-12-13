# Phemeral Android

One app (`chat.phemeral.android`), one permanent release certificate, one private release stream.
The previously published **0.0.1 / versionCode 2 remains an offline synthetic shell**. This branch
adds a real-client **review candidate**, not a security-qualified release. No sensitive data.

## Candidate implementation

- Kotlin/Compose delegates pairing, pad allocation, replay checks, relay authentication and
  authenticated peer readiness to the shared Rust mobile authority through generated UniFFI.
- Android Keystore AES-256-GCM encrypts bounded opaque Rust snapshots in `noBackupFilesDir`.
  Exclusive file locks, plaintext-hash compare-and-swap, synchronized durable replacement and
  Rust's process-local store lease prevent simultaneous cached authorities. A store's canonical
  directory identity stays local; it is not a relay/pairing identifier.
- CameraX preview/analysis and ZXing exchange `PH1:` QR text locally. No gallery, capture/export,
  upload or microphone feature. A private exchange is essential: recording QR frames can expose
  the actual pad. Android screen-capture protection cannot stop an external camera.
- WSS transports Rust packets only. No configured test endpoint means **networking disabled**.
  Live-only pairs require fresh authenticated peer readiness, not relay presence. Local confirmation,
  peer confirmation, connectivity and delivery are separate facts.
- A send consumes capacity durably before ciphertext is returned. Every attempted send is labelled
  **delivery unconfirmed** until mailbox acceptance (if enabled). No automatic resend or spent-slot refund.
- At most 100 displayed messages in memory. Activity `onStop` clears displayed history/draft/QRs,
  invalidates callback tickets and closes transport. No saved-state/plaintext history or payload logs.
  This is not a guarantee that all JVM/native/IME memory is scrubbed.
- Retirement writes a tombstone. Only a second explicit action creates a new UUID-named store and
  fresh keys. Missing, corrupt, mismatched or ambiguously committed state never triggers a reset.
- Android 9/API 28+, arm64-v8a. Camera is optional for installation; real pairing needs a camera.

## Build on Blacksmith, not the shared production host

Frozen toolchain: JDK17, Gradle8.13, AGP8.13.2, Kotlin2.2.21, Compose BOM2025.11.01,
SDK36, Build Tools35.0.0, NDK28.2.13676358, Rust1.91.1, UniFFI0.29.4, JNA5.17.0.

```sh
sdkmanager 'platforms;android-36' 'build-tools;35.0.0' 'ndk;28.2.13676358'
scripts/android/build-native.sh
cd clients/android
# Placeholder used only for compile/test inspection; no connection is attempted by these tasks.
./gradlew --no-daemon --max-workers=2 \
  -PrelayEndpoint=wss://relay-test.invalid/v0/ws -PrelayMode=test \
  lintRelease testReleaseUnitTest assembleRelease
```

`build-native.sh` generates bindings and the arm64 native library into ignored build folders.
Release assembly requires explicit canonical WSS endpoint and mode. Test mode rejects the
production domain and subdomains; debug tasks reject production mode. Development must use
an independently authorized isolated test relay, never production services.

CI verifies the unsigned release variant and uploads reports only. Do not build or
share debug APKs. Only a separately approved release candidate signed with the permanent
certificate can qualify update preservation. Never clear a real relationship for testing.

## Multiple conversations

Use **Chats → + New chat** to pair in person. Open each confirmed chat and tap Connect on both phones.
Back returns to Chats without disconnecting. Each row shows a local disambiguator, readiness, remaining
outgoing capacity and unread activity (no text preview). Tap an unfinished row to resume its exchange.
Details manages one chat; retirement is local and irreversible, not remote revocation. The limit of 12
listed chats includes incomplete and unavailable entries to bound resources. No group messaging.

Existing single-store installations (including 0.0.4) upgrade in place on first successful open.
Older clients cannot read the new catalog. Do not downgrade, uninstall or clear data. Displayed history and drafts are volatile; pairing and slot consumption remain durable.

## Demo 2 · test relay only

New test-mode offers select [PHO3](../../docs/production-protocol.md). Use matching builds and a
single isolated SQLite-enabled test relay. Complete the first live handshake on both phones. The
app checks enabled mailboxes in the foreground and on opening a chat. Pull down above the oldest
message to check again. Explicit Disconnect pauses checks until Connect. No background socket or
notification. **Queued** means accepted by the relay, not read or delivered. Mail expires after
24 hours. Up to 100 unread messages per chat survive in encrypted storage until displayed; viewing
removes them from durable unread storage, not from the current screen. This is not chat history.
Before replenishing, check both phones to drain the relay, then finish the exchange promptly.

## Persistence and callback boundaries

Order: encrypt → temporary file write → file sync → atomic rename → directory sync → parent
sync. Successful callback return means these operations finished. Any failure poisons that live
adapter. A crash after rename may have committed; reopening reads durable state without refund.
The catalog publishes an additional relationship only after new native initialization committed. Old stores
remain tombstones; ambiguous catalog publication closes the new handle and fails closed.

Native operations run on one shared worker with a bounded mailbox per chat. The nonblocking native `networkClosed`
exception invalidates the exact owner/generation immediately from transport/lifecycle callbacks.
Sockets, camera scans, permission results and user confirmations carry exact-client/lifetime
capabilities. Stale camera results are checked before native work and again before showing QR
material. A new scan requires a new native scanner token; `Stale` never closes a current session.

Backup/device-transfer exclusions cover legacy and API31+ paths; `allowBackup=false` and
`noBackupFilesDir` are additional protections. These do **not** prevent privileged restoration of
an earlier valid snapshot. Keystore use is not a claim of StrongBox/hardware backing or protection
against a compromised phone. There is no cloud recovery or guaranteed flash erasure.

## Qualification still required

Follow [the acceptance matrix](../../docs/production-acceptance.md) and
[Android security notes](../../docs/android-security.md). In particular:

1. Record exact combined SHA, APK hash, model/Android version and isolated relay configuration.
2. On two physical phones, exchange private offer/reply/final QR sequences, including repeated,
   reordered, stale, interrupted and resumed scans. Never record real QR/pad material as evidence.
3. Check distinct pending/local/peer-ready states. Sending/replenishment must stay blocked where
   required; test disconnect, delayed handshakes, reconnect and no automatic resend/refund.
4. Kill/restart at persistence boundaries; verify spent slots, replay rejection, pending exchanges
   and tombstones. JVM fake-filesystem fault tests do not prove actual Android Keystore/fsync.
5. Using separately approved higher-code APKs signed with the same permanent certificate, qualify
   in-place updates without uninstall/data clearing. The old shell had no real pad state to migrate.
6. Check camera permission denial/backgrounding/rotation, privacy clearing, keyboard behavior,
   screenshot/recording/recents behavior and compromised-state failure screens.
7. Obtain independent professional protocol, persistence and platform review and resolve blockers.

No physical two-phone, real-camera, real-device update or independent security acceptance is
implied by compilation, unit tests, a cloud smoke test or an unsigned APK inspection. iOS has
not been tested by this Android work.

## Dependency discipline

Pinned dependencies, Gradle strict configuration locks, SHA256 verification metadata and wrapper
checksums are reviewed in source. CI must not refresh locks/checksums automatically once review
bootstrapping is finished. Initial checksums are trust-on-first-resolution from pinned repositories,
not an independent supply-chain audit. Actual JVM stdlib is locked; only Kotlin's substituted
`kotlin-stdlib-common` metadata coordinate is excluded from lock-presence checking, not hashing.

CameraX1.5.1, ZXing3.5.4, Java-WebSocket1.6.0 and SLF4J-nop2.0.16 are deliberately pinned.
See the security notes for the known fragmentation advisory, contextual TLS/blocklist policy and
limits of advisory scans. Frozen-toolchain lint exclusions are restricted to dependency-update
suggestions, `OldTargetApi` and unsupported ChromeOS/x86; there is no broad lint baseline.

### Native Chats UI rehearsal (two test phones)

Use harmless synthetic data and a test relay only. Never record codes, names or chat contents.

- Check system light/dark mode, large text, keyboard insets and Back. Chats lists independent relationships, not saved message history. Settings → About & safety shows review limits and relay mode.
- Pair in person. Check allocation limits, camera denial/retry, stopping a partial scan and recovering the saved offer/reply after backgrounding. Exercise manual and cycling frames. Open chat after the final scan; verify backing out and rotating does not redisplay a dismissed code.
- Connect both phones. Check waiting, offline, ready, 126-byte UTF-8 input, unconfirmed sends, and clearing messages and drafts on background. Check local renaming under Details.
- Exhaust one direction; verify incoming messages still work. Use Details → Manage in-person exchange for final-code recovery and replenishment. Verify only the original displayer starts replenishment and unused sends survive. Check cancel/confirm retirement and separate fresh setup.
