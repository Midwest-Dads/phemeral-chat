# Production application protocol — review candidate 1

Status: implementation contract, **not an independent security approval**. No public deployment or publication is authorized. Legacy PHO0/PHR0 remain synthetic-only and are not production fallbacks. Android is the first application target; iOS has no implemented client.

## Approved product boundary

No accounts, directory, names on the server, global device identity, durable relay registry, offline queue or message history. Both endpoints must be online. Credentials are relationship-local and independent of pads, message authentication keys and pairing-control secrets. Device loss or suspected compromise requires physical re-pairing on trusted devices. Normal authorization rotation accompanies in-person replenishment. Old unused message allocations are preserved, never reset.

A RAM-only relay cannot remember revoked credentials across restarts. Honest clients retire old routes and keys; a stolen old key might still authenticate to an abandoned route. No anonymity against IP/timing/volume correlation, no secure erasure, no protection against compromised OS or privileged restoration of a valid old snapshot. Recording the private optical pad exchange exposes pad material. These limitations must be shown to users.

## Key and route separation

Every device generates two independent X25519 keypairs locally: relay authorization and end-to-end peer control. Private keys never cross the optical channel. A public descriptor encodes `PHR1 || nonce[32] || epoch:u64be || Alice-relay-public[32] || Bob-relay-public[32]`. Epoch starts at 1. Nonce is freshly OS-random per physical exchange. Public key encodings must be canonical and not low order; ordered role keys must differ. Route = SHA256(`Phemeral/route/v1\0` || descriptor). The server never accepts a caller-selected route ID in place of this computation.

Peer public keys travel only in the private optical exchange, not the relay descriptor. The complete descriptor and both peer public keys are bound to optical confirmation. Route IDs and relay-public keys are linkable within an authorization epoch. Rotating them does not promise traffic-analysis resistance.

## Transport authentication

Maintained `snow` is pinned to 0.10.3 (earlier known handshake rollback/key-length advisories excluded), using only standard X25519, ChaCha20-Poly1305 and SHA-256 suites. Final implementation requires internal design critique and external independent review. Any handshake or cipher error destroys the session; never retry a failed Noise state.

The endpoint remains `/v0/ws`, with explicit PHR1 binary framing. No query tokens, bearer registration or downgrade negotiation. TLS with normal certificate/hostname validation is mandatory outside isolated tests; the infrastructure TLS terminator is trusted for server authentication and sees authorization metadata.

Client -> relay: `Noise_XN_25519_ChaChaPoly_SHA256`. Prologue binds a domain/version, length-prefixed canonical origin, complete descriptor and role. The client hello carries descriptor, role and Noise's first ephemeral message. The server supplies fresh ephemeral state, receives the final client proof and checks the authenticated remote static key against the descriptor's role key **before reserving that role**. Empty handshake payloads only; no early application data. The server retains no static application key. Every connection has fresh ephemeral keys and Noise transport counters; captured transcripts do not authorize reconnection.

After authentication, all relay events and forwarded packets are Noise transport ciphertext. Registered/presence/offline are operational hints, not end-to-end proof. Forwarded packets contain only bounded peer handshake/transport bytes, not exposed PHM0 identifiers. A new unauthenticated connection cannot evict an existing role. Unauthenticated work is separately bounded and never allocates route entries.

Origin configuration is part of the application contract, not a deployment mechanism: production requires an explicit `wss://` origin with no userinfo, query or fragment. Development targets only test services. Proxy-derived headers are not implicitly trusted to choose the authentication origin or bypass admission limits.

## End-to-end readiness

Devices use **separate** optical-pinned static keys with `Noise_KK_25519_ChaChaPoly_SHA256`; the prologue binds a separate domain/version and the current descriptor. Alice always initiates. No identity or application data in handshake payloads. No early data is acted upon.

```
Alice                                  Bob
  fresh peer handshake 1 -------------->
                         <-------------- fresh handshake 2
  encrypted READY ---------------------> (only if confirmed state is durable)
                         <-------------- encrypted READY
  pad-backed encrypted DATA <----------> pad-backed encrypted DATA
```

Bob does not become ready until receiving Alice's fresh transport READY. Alice does not become ready until receiving Bob's transport READY. READY is a fixed typed control value, not arbitrary text. Ordered forwarding places READY before DATA. Relay disconnect/offline immediately destroys peer readiness; reconnection starts both handshakes again. A malicious relay can suppress or delay traffic, but cannot forge an authenticated peer session.

DATA contains exactly a PHM0 envelope under the peer Noise transport. The existing 128-byte padded payload and independent HMAC key are retained. No Noise-only message path exists after pad exhaustion. Invalid messages cannot consume receive slots. Outbound pad reservation commits before ciphertext escapes the storage transaction; receive replay state commits before plaintext is returned.

Successful socket writes are not positive delivery acknowledgments. Uncertain delivery is never automatically reallocated or refunded. Initial implementation exposes no positive delivery receipt.

## Private optical exchange and persistence

PHO1 is a separate versioned, bounded binary exchange carried by the existing bounded optical splitter/scanner. Each packet has an explicit offer/reply/final type. The offer contains actual independently OS-random pad bytes and a fresh control key; it includes Alice's relay and peer public keys. Bob generates his private keys locally, then replies with public keys and a fresh challenge. HMAC-SHA256 with the new control key authenticates domain-separated reply/final transcripts covering the entire offer and Bob's public keys/challenge. This confirms the privately observed exchange, not a public-channel identity. Initial trust is physical, not a self-signed certificate or a relay statement.

Topups carry the next consecutive generation and previous-control-key authentication of the full new offer. Both identities and route nonce rotate. Wrong relationship/generation, duplicate topups and conflicting pending exchanges fail closed. A completed reply/final may be redisplayed idempotently without adding capacity. Existing committed generations remain available for accounting and decryption.

```
Alice: empty/confirmed -> durable pending offer -> display offer
Bob:   empty/confirmed -> scan -> durable pending reply -> display reply
Alice: scan reply -> durable new confirmed epoch -> display final
Bob:   scan final -> durable new confirmed epoch
Both:  new relay authorization -> fresh end-to-end READY -> send allowed
```

There is no finite-message guarantee of simultaneous two-device commitment. Alice committing before Bob receives the final does not enable chat: Bob cannot emit READY until his confirmed state is durable. An interrupted transition stays explicit and resumes via the saved exchange; it never resets pad counters. Partial camera reassembly is volatile and can be cleared without deleting pending durable state.

Android owns a single-writer encrypted-storage adapter. Rust validates a versioned state snapshot loaded through an in-process callback. A successful commit callback means authenticated encryption, file fsync, atomic replacement and directory fsync have completed. Missing/corrupt/mismatched keys, migration failure or ambiguous writes fail closed. Any persistence error poisons the live client until explicit reopening; no output from the failed transaction is released. Backups and transfer are excluded. Explicit deletion commits a tombstone and destroys live network state; a new relationship requires a new explicit storage lifecycle, never automatic recreation after an error.

## Resource and qualification boundaries

Fixed upper bounds apply before decoding/cryptographic work: connection admission, pending handshakes, frame/reassembly sizes, per-client queues, scanner sizes, durable snapshot size, stored generations and pad counts. Slow writes and deadlines close sessions. Real-source edge limits and idle-HTTP/TLS abuse controls belong to trusted ingress; application caps do not guarantee distributed-DoS availability.

Build/test on Blacksmith. Physical two-phone optical acceptance and independent protocol/persistence review remain required. Existing custom pad construction is computational and unreviewed; do not claim perfect secrecy or call a functioning prototype application-qualified. No deployment, registry publication, production distribution or merge is included in implementation authorization.
