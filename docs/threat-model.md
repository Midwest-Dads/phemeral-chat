# Synthetic data only — historical headless threat model

> This document records the earlier headless foundation. The new mobile candidate adds
> authenticated platform storage, independent relay/peer identities and peer readiness;
> it is still experimental. See [production-protocol.md](production-protocol.md) and
> [production-acceptance.md](production-acceptance.md) for current scope and open gates.

Assume trusted endpoints and a private, physically authenticated optical channel. Anyone recording frames can recover messages and impersonate peers. No protection from a malicious peer, compromised OS, local storage reader/writer, valid snapshot rollback, backup cloning, memory inspection, traffic analysis or denial of service. Never log frames or include stores in artifacts. IDs, direction, slot and timing are observable. OS randomness, hashes and HMAC require computational assumptions; this is neither a proof of perfect secrecy nor a reviewed protocol. No secure erasure claim. The headless store is not a mobile keystore. Require independent review, mobile key protection, restore controls and hardware measurements before sensitive use.

## Android implementation gate

See [Android security foundations](android-security.md). The first APK exposes no conversation
or real pad material. Android's protected synthetic marker replaces neither the headless test
store nor the pending mobile pad-state adapter; its existence must not be described as proof
that secure mobile messaging is ready.
