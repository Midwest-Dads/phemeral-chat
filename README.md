# Phemeral

One Android app and a shared Rust protocol core. Two people exchange finite encryption material
in person, then spend it on one-to-one messages. **Experimental; not for sensitive communications.**

## Android foundation

The first Android build is an offline shell: Kotlin/Compose, a read-only shared Rust ledger call
through UniFFI, and an Android Keystore-protected synthetic storage check. **No real pad material,
pairing or messaging is enabled yet.** It cannot contact production services (no network permission).

- [Android build and physical install checks](clients/android/README.md)
- [Signing and private APK delivery](docs/android-release.md)
- [Security foundations and remaining gates](docs/android-security.md)

One app ID (`chat.phemeral.android`), one persistent signing key stored only in GitHub Secrets,
and manual build/publish operations through Blacksmith and private GitHub Releases.

## Headless conversation prototype

Two independent Rust clients exchange synthetic optical frames and opaque messages, without a
relay, mobile SDK, credentials or production data. Use the pinned Rust toolchain on Linux.

```sh
cargo test -p phemeral-core --test conversation --locked
cargo test --workspace --locked --all-features
cargo fmt --all --check
cargo clippy --workspace --locked --all-targets --all-features -- -D warnings
```

Start with [`first_conversation`](crates/phemeral-core/tests/conversation.rs). Each instance owns a
new directory in a temporary parent; `resume` never creates a missing store. All I/O is synchronous.
Never log transfer bytes, proofs or stores. Do not put stores in the repository.

- `phemeral-core`: one local relationship per store. `start` → `scan` → `confirm` → `finish` pairs or
  replenishes. `name_contact` and `status` are local. `prepare` spends one send even if delivery fails;
  `open` authenticates and suppresses replays. `can_send` means capacity, not network presence.
- `phemeral-crypto`: slot ledger, masking and authentication.
- `phemeral-protocol`: canonical header and text framing.
- `phemeral-optical`: simulated decoder payloads, not QR rendering or camera input.
- `phemeral-ffi`: deliberately read-only synthetic mobile smoke API, with no headless store dependency.

The Linux headless store is test-only plaintext storage, not the future mobile pad-state adapter.
Read the [wire contract](docs/protocol-v0.md) and [limitations](docs/threat-model.md) before changing
protocol code. Shared rules remain in Rust for future Swift reuse; iOS implementation is deferred.
