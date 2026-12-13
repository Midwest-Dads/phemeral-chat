# Phemeral

Two people exchange finite encryption material in person, then spend it on one-to-one messages.
**Experimental application candidate; not for sensitive communications.** No accounts, global
usernames or automatic encryption fallback. Independent physical-phone acceptance and professional
security review are still release gates.

## Android demo · 0.0.4

**Experimental demo only.** Keep both phones private, including
during pairing and while reading chats. Use two disposable test profiles with harmless data.
Never record or share pairing codes: a recording can expose messages. Do not install
this demo over an installation containing sensitive conversations.

On two arm64 phones running Android 9 or newer, open the
[0.0.4 release](https://github.com/Midwest-Dads/phemeral-chat/releases/tag/android-v0.0.4)
and download **phemeral-android-0.0.4.apk** on each phone. [Verify the APK](docs/android-release.md#verify-the-demo)
before installing it. Pair in person and keep both phones online to exchange messages.
No Play Store installation is required.

## Android names

In the current source, open **Chats → Settings → Username**. Enter a name and tap
**Save**, or **Clear → Save** to leave it blank. (The 0.0.4 APK above uses **Edit**
beside **My username** instead.) No setup is required before pairing.

Matching upgraded phones automatically exchange optional names in the initial private
QR flow, never through a directory or the relay. The other phone shows your name or
**Peer**. Tap a chat title to rename that person on this phone only; empty the nickname
and save to restore the original title. Names aren't verified or unique and reusing one
can identify you across pairings. Changes in Settings affect only future pairings.

## Production application candidate

This branch implements the Android-first application contract separately from deployment:

- Shared Rust mobile authority: bounded optical offer/reply/final ceremonies; per-relationship
  relay/peer keys; durable pad consumption and replay suppression; authenticated replenishment
  preserving unused slots; no silent storage recreation or uncertain-delivery resend.
- Native networking: Noise authorization to the relay, a separate pinned-key peer session,
  fresh READY/ACK confirmation and challenge-response liveness before sending.
- RAM-only relay by default. [Demo 2 foreground mail](docs/production-protocol.md#demo-2-exception-foreground-mailbox-test-only-not-reviewed-for-release) requires an isolated SQLite-enabled relay and a new test pairing; it is not part of the published APK.
- Android integration is being completed independently; the existence of the Rust implementation
  does **not** yet establish a working or qualified Android messenger at this revision.
- iOS is deferred. Shared Rust/UniFFI is architectural preparation, not a tested iOS app.

Read the [candidate protocol](docs/production-protocol.md) and the
[acceptance matrix / external gates](docs/production-acceptance.md). The implementation is a
review candidate, not an independently audited protocol or an approved production release.

### Build and review

Compilation, dependency resolution, formatting and tests run on **Blacksmith**; the shared Love
host is not a build machine. CI uses the pinned Rust toolchain and, among other checks, runs:

```sh
cargo fmt --all --check
cargo clippy --workspace --locked --all-targets --all-features -- -D warnings
cargo test --workspace --locked --all-features -- --test-threads=1
```

Development CI can emit a formatting/lock patch before testing. Final qualification requires the
exact committed tree, matching Android and relay artifacts, and separate container/dependency
checks. Green development CI alone is not exact-tree qualification. Candidate artifacts are for
review/test only, not production app distribution or GHCR publication.

- [Android build and physical install checks](clients/android/README.md)
- [Android security foundation](docs/android-security.md)
- [Signing and delivery policy](docs/android-release.md) — release operations need separate approval
- [Relay image contract](docs/relay-image.md) — no deployment or host changes implied

## Legacy synthetic fixtures

The original Linux headless conversation prototype and read-only mobile smoke API remain useful
regressions. They are **not** fallbacks for the real mobile authority. The headless store is plaintext,
test-only and excluded from the direct mobile dependency graph. The older documents
[protocol-v0](docs/protocol-v0.md), [relay-v0](docs/relay-v0.md) and
[threat model](docs/threat-model.md) describe that earlier foundation unless explicitly updated.

Start with [`first_conversation`](crates/phemeral-core/tests/conversation.rs) for the legacy fixture.
The current actual native-client/relay contract is in
[`relay.rs`](crates/phemeral-relay/tests/relay.rs), including fresh authorization, messaging,
reconnect and replenishment. Its synthetic material must never be replaced with production data.
Never log optical frames, proofs, private keys, pads, protected stores or message bodies.
