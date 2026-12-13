# Production application protocol — review candidate 1

Status: implementation contract, **not an independent security approval**. No public deployment or publication is authorized. Legacy PHO0/PHR0 remain synthetic-only and are not production fallbacks. Android is the first application target; iOS has no implemented client.

## Demo 2 exception: foreground mailbox (test only, not reviewed for release)

The live-only contract below still applies to every PHO1/PHO2 pair and to the default relay.
For two upgraded test clients **newly** paired using PHO3, the following rules replace live DATA
and the no-storage rule. No conversion of existing pairs, push, sender-side offline queue,
background socket, global device identifier, or automatic resend. Dropped, expired or refused
sends still cost a slot. The provider sees route, direction, timing, opaque IDs and queue depth.
A malicious relay can lie about storage, discard or delay data, replay, or retain ciphertext.
Compromise of the current control key exposes outer metadata for that generation. Neither this
construction nor a green build is independent protocol review.

### Negotiation and object

A PHO3 **offer** uses the PHO2 layout with magic PHO3 (including for an empty name). Reply
and final use PHO2 encoding, with the exact PHO3 offer hashed and authenticated in their
transcripts. A changed version fails confirmation. The first offer fixes mode for the relationship;
PHO1 replenishment does not change it. After each ceremony both phones must connect for fresh
peer READY as before. Only the resulting durable epoch confirmation survives a disconnect. A
confirmed device then needs a fresh authenticated relay connection, not live peer presence, to
send/fetch. Peer DATA is rejected for mailbox pairs, including while both phones are online.

In the existing atomic storage callback, spend and erase a pad slot, produce PHM0 as before, then
wrap the **entire** PHM0 (including header) with XChaCha20-Poly1305, empty additional data.
Key = HMAC-SHA256(current independent random optical control key,
`Phemeral/mailbox/v1\0 || current confirmed-pair commitment || sender role:u8`). Commitment
binds the exact offer and reply, hence the relationship, authorization epoch and both identities.
Object = random OS nonce (24 bytes, also opaque ID) || ciphertext || 16-byte tag. The object is
231 bytes. Save the exact object with the spent ledger before releasing bytes. One upload in flight;
no retry API. A later explicit send replaces any abandoned uncertain object. Only matching STORED
clears the object as accepted; **Queued** describes relay acceptance, never peer delivery.

### Relay operations and recovery

Use the existing authenticated PHR1 transport and registration-derived route and role only.
One byte type followed by these payloads (`phemeral_protocol::mail`):

- `a0 PUT object` → `a3 STORED id` after SQLite commit or `a8 BLOCKED`. An identical object
  for the same route, sender and ID is idempotent within retention; conflicting bytes fail.
  `a5 CHANGED` is a hint to a connected recipient, not a receipt.
- `a1 FETCH` → `a4 PAGE` plus zero to four whole opposite-direction objects in insertion order.
  Authenticate the outer layer, check PHM0 and its unused slot, atomically persist unread text,
  replay ledger and slot erasure for the page. Previously spent authenticated duplicates produce
  no new text. Only then `a2 ACK_NEXT` plus one to four IDs clears those bodies and returns the
  next PAGE. Empty PAGE ends the fetch. A crash before acknowledgment just causes redelivery.
  Invalid objects or an overfull local unread inbox abort the page without acknowledgment. Open
  the conversation to display unread messages, then retry. Corrupt queued mail may block pickup
  until expiry. This is intentionally fail-closed.
- Before replenishing, the original displayer requests `a6 FREEZE`. In a transaction, require both
  directions empty and block new deposits to this route for 24 hours (`a7 FROZEN`, otherwise
  `a8 BLOCKED`). Start the new offer only on this connection after success. Finish in person
  immediately: a lost response can pause sends, and a peer left on the old route after the barrier
  expires can still spend slots sending to an abandoned route. This is not revocation.

For an **isolated test** relay only, supply `PHEMERAL_MAILBOX_DB` as an absolute file path on a
private writable persistent volume owned by the relay UID, e.g. `/mail/queue.sqlite`. One instance,
no backups/snapshots or payload logs. Omit to retain live-only behavior. Database open errors fail
startup. SQLite DELETE journal, FULL synchronous, secure_delete, 16,384-page database limit;
provision extra room for transient journals. Maximum 100 unacknowledged per route/direction,
50,000 total rows including digest-only dedup records and freeze barriers. Deadlines use relay UTC
seconds, 24h from first acceptance, never extended by duplicate PUT. Expired rows are excluded
and purged on operation, startup and every 30s while running. Offline disks, clock rollback and
flash remnants preclude a physical deletion deadline. Local retirement does not purge the relay.

## Live-only product boundary

No accounts, directory, names on the server, global device identity, durable relay registry, offline queue or message history. Both endpoints must be online. Credentials are relationship-local and independent of pads, message authentication keys and pairing-control secrets. Device loss or suspected compromise requires physical re-pairing on trusted devices. Normal authorization rotation accompanies in-person replenishment. Old unused message allocations are preserved, never reset.

A RAM-only relay cannot remember revoked credentials across restarts. Honest clients retire old routes and keys; a stolen old key might still authenticate to an abandoned route. No anonymity against IP/timing/volume correlation, no secure erasure, no protection against compromised OS or privileged restoration of a valid old snapshot. Recording the private optical pad exchange exposes pad material. These limitations must be shown to users.

## Key and route separation

Every device generates two independent X25519 keypairs locally: relay authorization and end-to-end peer control. Private keys never cross the optical channel. A public descriptor encodes `PHR1 || suite:u8=1 || nonce[32] || epoch:u64be || Alice-relay-public[32] || Bob-relay-public[32]`. Epoch starts at 1. Nonce is freshly OS-random per physical exchange. Public key encodings must be canonical and not low order; ordered role keys must differ. Route = SHA256(`Phemeral/route/v1\0` || descriptor). The server never accepts a caller-selected route ID in place of this computation.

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

Android initiates **PHO2** for new relationships, including when the local username
is blank. PHO2 uses PHO1's packet layout with the four-byte magic replaced by PHO2
on all three packets. The offer adds 0–48 UTF-8 bytes between the counted pad material
and the final 32-byte tag; the reply adds 0–48 bytes between the peer public key and
the trailing 64 bytes of continuity and authentication tags. No length prefix: the
bounded reassembled packet size minus the known fields determines the exact length.
The maximum offer is 64,273 bytes (400 slots), below the 65,536-byte scanner limit.
Reject invalid UTF-8, surrounding whitespace, controls, line separators and bidi
formatting controls. The reply and final proofs cover the complete versioned packets,
including both names. No new round trip, slot consumption or relay metadata.

A pending packet retains its exact original name, even across restarts. Display only
a locally committed first epoch's peer name (empty means Peer), overridden by a local
nickname in that relationship's encrypted state. The nickname never enters a transcript.
Retirement clears it. The installation username lives in a separate encrypted Android
profile and survives retirement. Keep names out of logs; they are unverified and can
link separate relationships. Existing PHO1 snapshots and pending packets remain readable;
a PHO1 offer still receives a nameless PHO1 reply. Replenishment always uses PHO1,
including after PHO2. Use upgraded clients on both sides for new named exchanges;
older clients cannot read PHO2. Unknown versions are rejected without resetting state.

PHO1 is a separate versioned, bounded binary exchange carried by the existing bounded optical splitter/scanner. Each packet has an explicit offer/reply/final type. The offer contains actual independently OS-random pad bytes and a fresh control key; it includes Alice's relay and peer public keys. Bob generates his private keys locally, then replies with public keys and a fresh challenge. HMAC-SHA256 with the new control key authenticates domain-separated reply/final transcripts covering the entire offer and Bob's public keys/challenge. This confirms the privately observed exchange, not a public-channel identity. Initial trust is physical, not a self-signed certificate or a relay statement.

Topups carry the next consecutive generation and previous-control-key authentication of the full new offer. Bob's reply additionally carries previous-control-key authentication under a separate transition domain, binding the previous manifest, full new offer, Bob's replacement public keys and challenge. Knowledge of the new optical offer alone cannot authenticate a replenishment reply. Both identities and route nonce rotate. Wrong relationship/generation, duplicate topups and conflicting pending exchanges fail closed. A completed reply/final may be redisplayed idempotently without adding capacity. Existing committed generations remain available for accounting and decryption.

```
Alice: empty/confirmed -> durable pending offer -> display offer
Bob:   empty/confirmed -> scan -> durable pending reply -> display reply
Alice: scan reply -> durable new confirmed epoch -> display final
Bob:   scan final -> durable new confirmed epoch
Both:  new relay authorization -> fresh end-to-end READY -> send allowed
```

There is no finite-message guarantee of simultaneous two-device commitment. Alice committing before Bob receives the final does not enable chat: Bob cannot emit READY until his confirmed state is durable. An interrupted transition stays explicit and resumes via the saved exchange; it never resets pad counters. Partial camera reassembly is volatile and can be cleared without deleting pending durable state. A durable `awaiting_peer` flag prevents Alice starting another replenishment until fresh end-to-end READY/ACK proves Bob has committed the current epoch. The exact final proof remains redisplayable after restart. Network readiness itself is never persisted.

Android owns a single-writer encrypted-storage adapter. Rust validates a versioned state snapshot loaded through an in-process callback. A successful commit callback means an atomic compare-and-swap against SHA256 of the previous plaintext snapshot, authenticated encryption, file fsync, atomic replacement and directory fsync have completed. Comparison and write occur under the same exclusive platform lock. An installation-local store identity (never transmitted) enforces one live Rust authority per store; duplicate handles are rejected. Asynchronous network and camera callbacks carry process-unique generation tokens and are rejected before changing state if stale. Disconnect invalidation is atomic and cannot be lost to native mutex contention. Missing/corrupt/mismatched keys, migration failure or ambiguous writes fail closed. Any persistence error poisons the live client until explicit reopening; no output from the failed transaction is released. Backups and transfer are excluded. Explicit deletion commits a tombstone and destroys live network state; a new relationship requires a new explicit storage lifecycle, never automatic recreation after an error.

## Resource and qualification boundaries

Fixed upper bounds apply before decoding/cryptographic work: connection admission, pending handshakes, frame/reassembly sizes, per-client queues, scanner sizes, durable snapshot size, stored generations and pad counts. Slow writes and deadlines close sessions. Real-source edge limits and idle-HTTP/TLS abuse controls belong to trusted ingress; application caps do not guarantee distributed-DoS availability.

Build/test on Blacksmith. Physical two-phone optical acceptance and independent protocol/persistence review remain required. Existing custom pad construction is computational and unreviewed; do not claim perfect secrecy or call a functioning prototype application-qualified. No deployment, registry publication, production distribution or merge is included in implementation authorization.

## Consumed secret inventory and authority

Committed epochs separate immutable ceremony commitments/final-proof bytes from their mutable secret inventory. Outbound slots are zeroed in the next committed snapshot when reserved; inbound slots are zeroed when authenticated receipt is committed. Superseded control secrets are zeroed after the replacement epoch commits. Unused slots and replay/consumption ledgers survive rotation. Historical MACs are not recomputed from retained spent secrets: the platform AEAD authenticates the complete state, and structural validation checks bounded inventories, public commitments and monotonic generation metadata. This is not a new cryptographic storage checksum or a claim of hardware anti-rollback.

Offer buffers and private identity keys use best-effort Rust zeroization on drop. Serialization, FFI/JVM/camera buffers and flash wear-leveling preclude a secure-erasure guarantee. A lost message's unused receive slot can remain on the other phone; deletion/rotation cannot remotely erase another endpoint. Suspected compromise uses deletion plus a fresh store/relationship and entirely fresh pads, never normal replenishment retaining old material.

The Android adapter must serialize all native operations through one owning execution context. Native reentrancy/ordinary contention returns a distinct busy error, stale callbacks a stale error; neither is permission to reset state. Terminal socket closure uses a separate atomic active-generation compare-and-clear, including while a durable write is in progress. Every inbound transition checks authentication/peer-handshake deadlines even without maintenance polling. A fresh nonce response, not arbitrary buffered DATA, renews authenticated peer liveness. Its proof time is conservatively the challenge's issue time, not the PONG's arrival time; buffering a valid response cannot purchase a fresh full readiness window.
