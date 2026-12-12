# Android security foundations and remaining gates

> Historical foundation checks below do not qualify the new application candidate.
> The Rust mobile authority now implements real bounded pairing/pad state; Android integration
> is being completed and must pass the [current acceptance matrix](production-acceptance.md),
> including physical-device tests and independent professional review.

## First APK is a shell, not a messenger

No real pad or pairing material is created. The mobile FFI exposes only a read-only synthetic
capacity fixture and a version string. It depends on the shared Rust ledger; the Linux plaintext
`Conversation` store is not part of the mobile dependency graph. This prevents accidental use
of test storage while we implement/review mobile persistence. A Keystore-protected synthetic
marker is a storage foundation check, not proof that full pad persistence has been completed.

## Engineering requirements before real pairing/messaging

- Mobile storage abstraction for core state: authenticated encryption using an Android Keystore
  protected key, format versions, exclusive ownership and atomic durable commits.
- Do not release envelopes until consumption is committed; do not release plaintext until replay
  state is committed. Treat an error after a possible commit as ambiguous. Never refund or reset.
- Exclude pad/key state from cloud backups and device transfer. Missing/corrupt/mismatched keys,
  invalid state and failed migrations must fail closed. No silent relationship recreation.
- Fault injection before/after persistence boundaries; process death, restart and migration tests;
  physical update acceptance preserving spent slots and pending exchanges.
- Specify separate relay role credentials/proofs. Never reveal pad/control secrets to the relay.
- Distinguish capacity from authenticated peer presence and mutual pairing readiness. Offer → Bob
  reply → Alice final proof must finish before the UI permits sending. Existing headless Alice
  activation alone is not proof Bob received the final message.
- Bound and authenticate inputs before changing state. Reject replay/tampering/duplicate top-up.
- Do not log plaintext, pads, proofs, optical frames or state. No plaintext history in v0.

## Inherent or unresolved limitations

Keystore encryption and backup exclusions do not defeat a privileged attacker restoring a valid
old snapshot. No secure-erasure or compromised-device guarantee. A private optical exchange is
required: anyone recording QR frames can learn the actual transferred pad. FLAG_SECURE does
not block an external camera. Warn users explicitly before future optical transfer.

The protocol is custom, uses OS randomness and HMAC, and is **not independently reviewed**.
Do not claim information-theoretic security or use it for sensitive communications. Independent
protocol/persistence review and resolution of blocking findings remain gates for sensitive use.
