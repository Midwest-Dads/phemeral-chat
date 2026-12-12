# Phemeral — headless prototype

Two independent Rust clients exchange synthetic optical frames and opaque messages. No relay, mobile SDK, credentials or production data. Use modern stable Rust on Linux. **Not for sensitive communications.**

```sh
cargo test -p phemeral-core --test conversation
cargo test --workspace --locked
cargo fmt --all --check
cargo clippy --workspace --locked --all-targets -- -D warnings
```

Start with [`first_conversation`](crates/phemeral-core/tests/conversation.rs). Each instance owns a new directory in a temporary parent; `resume` never creates a missing store. All I/O is synchronous. Never log transfer bytes, proofs or stores. Do not put stores in the repository.

- `phemeral-core`: one local relationship per store. `start` → `scan` → `confirm` → `finish` pairs or replenishes. `name_contact` and `status` are local. `prepare` spends one send even if delivery fails; `open` authenticates and suppresses replays. `can_send` means capacity, not network presence.
- `phemeral-crypto`: slot ledger, masking and authentication. `phemeral-protocol`: canonical header and text framing. `phemeral-optical`: simulated decoder payloads only, not QR rendering or camera input.
- `clients/`: native placeholders. Next: Kotlin bindings, isolated test storage and one Android screen. Keep pairing, accounting and message rules in Rust for Swift reuse. No production data or services in development.

Read the [wire contract](docs/protocol-v0.md) and [limitations](docs/threat-model.md) before changing the protocol.
