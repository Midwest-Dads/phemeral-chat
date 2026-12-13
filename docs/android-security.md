# Android security foundations and remaining gates

**The real-client branch is an unqualified review candidate.** Source implementation and automated
checks are not physical-device acceptance or independent security review. The published 0.0.1
APK remains the earlier offline/synthetic shell; it does not acquire these features remotely.
See [the shared acceptance matrix](production-acceptance.md).

## Authority and persistence

Rust owns optical validation/transcript confirmation, directional capacity, replay decisions,
relay-role authentication, freshness and packet generation. Kotlin transports typed inputs and
opaque snapshots; it never infers cryptographic readiness from QR completion or relay presence.
No Linux plaintext `Conversation` persistence is used by the Android client.

`ProtectedStateStore` uses Android Keystore AES-256-GCM with provider-generated random IVs.
`EncryptedStateCodec` authenticates format/context and bounds plaintext at 12,000,000 bytes.
`DurableStateFile` holds an exclusive lifetime lock and serializes reads and plaintext-SHA256 CAS
with replacement under the same monitor. Its canonical directory identity (UTF8, at most 4096
bytes) is local-only and enables Rust's process-local single-authority lease. Native objects are
destroyed before replacing a relationship client; file ownership is released afterward.

Commit order is encrypted temporary write → file sync → atomic rename → directory sync →
parent sync. No success callback precedes the durability boundary. Read/write/CAS errors poison
the live adapter. A failure after rename is ambiguous, not grounds for refund/retry/reset. Reopen
may recover the durable snapshot; it cannot restore a spent allocation. Empty initialization is
accepted only by an explicitly new native client, never as a resumable relationship.

The encrypted, locked catalog keeps its original file and alias. A canonical 36-byte legacy UUID
is upgraded only after native validation, without reserializing its relationship. The new format is
ASCII PC2: followed by zero to twelve distinct canonical 36-byte UUIDs. No downgrade reader exists.
Only explicit creation generates a UUID, new store and Keystore key. Publish after native initialization;
never discover orphan directories. Commit the native tombstone before dropping a reference and reconcile
on restart. Failed catalog writes stop all sessions. Missing or damaged listed stores stay unavailable;
never silently replace keys/state. An unreadable legacy store blocks catalog changes.

**Integration contract (persistence, UI, identity and iOS):** use the full random local UUID as the
installation-scoped conversation key, stable across renames, reconnects, top-ups and restarts. Never use
names, displayed short labels, row order, network generation or rotating route material for routing.
Never send the UUID to the peer or relay; the two phones have different local IDs. Future history and
notification routing must check current membership and reject retired IDs. PHO3 unread mail is scoped to that same store, not a separate history database.

Cloud backup and transfer rules exclude app state on legacy/API31+ paths, in addition to
`allowBackup=false` and `noBackupFilesDir`. These are mitigations, **not privileged anti-rollback**.
JVM filesystem fault injection cannot qualify actual Android Keystore, directory fsync, process
kill or in-place update behavior. Those remain device gates.

## Lifecycle, optical exchange and UI

Each relationship has a bounded 32-command actor on one serialized worker. Exact owner +
lifetime capabilities bind UI commands/confirmation dialogs, camera frames, permission results
and sockets. Scanner start/reset obtains a fresh native scan token. Native `Stale` is ignored,
not treated as permission to close a replacement socket/client. In-flight scan/offer results are
checked again before private frames are displayed, including a background/foreground roundtrip.
Activity `onStop` invalidates tickets, clears displayed state and closes every transport;
native `networkClosed` invalidates its exact owner/generation atomically without waiting for a
storage transaction. Draft/dialog state is keyed to the privacy epoch, not delayed effect cleanup.

CameraX uses preview/image analysis with a bounded luminance copy and QR-only decoding. `PH1:`
wraps canonical base64 optical frames (71–198 bytes); QR decoded **text**, not QR codeword bytes,
is passed through the lossless envelope. No photo/gallery/import/export/share feature exists.
`FLAG_SECURE` is set before content is shown except on Chats and Conversation in the 0.0.5 demo. No version can stop an external camera: anyone recording
the private optical exchange may learn the actual transferred pad. Use harmless synthetic data.

Pending optical exchange, local confirmation, authenticated peer confirmation, connectivity and
delivery are distinct. `needsPeerConfirmation` blocks another replenishment while allowing the
fresh authenticated connection needed to finish confirmation. READY/ACK here is **not a delivery
receipt**. Rust, not the UI, gates sends and top-up continuity.

Sending commits consumption before returning ciphertext; receiving commits replay state before
returning plaintext. Attempted sends are unconfirmed until an optional mailbox acceptance (not a delivery receipt). No automatic resend,
refund or offline message retry. At most 100 displayed messages per relationship are kept in memory, not saved
state/history. Test PHO3 pairs also store bounded encrypted unread text until displayed, plus one sealed outgoing object. Foreground pickup authenticates the relay; opening, resuming and pulling share a per-session fetch gate. Password-style, non-autocorrect input is a mitigation, not trust in a compromised
keyboard. Neither JVM/native heap scrubbing nor prevention of screenshots on every OEM is claimed.

## Transport and dependency risk

Networking is disabled without an explicit endpoint. Build and runtime checks require canonical
`wss://host[:port]/v0/ws`, no credentials/query/fragment. Debug/test builds reject the production
domain and subdomains; debug tasks reject production mode. Tests must use an authorized isolated
relay, never production services.

Java-WebSocket is pinned at 1.6.0. `BoundedWebSocketDraft` retains its subclass in `copyInstance`,
limits each frame/message to 1024 bytes, counts intermediate fragments **before** library
aggregation, permits at most 64 fragments, bounds upgrade headers at 8192 bytes and limits input
frame events to 128/second. No compression extension or text application messages. The transport
bounds its consumer/output queues, connect deadlines and heartbeat checks. SLF4J-nop prevents
library TRACE payload/header logging. Exceptions and remote close reasons are not logged.

**Known advisory:** [CVE-2026-90584](https://www.cve.org/CVERecord?id=CVE-2026-90584) affects the
pinned upstream fragmentation path (also reported through 1.6.1). The local pre-aggregation
byte/fragment guard and regression tests are a mitigation, not an upstream fix or independent
security clearance. Reassess replacement/upstream fixes before sensitive use.

TLS keeps platform PKIX and contextual HTTPS hostname validation, permits TLS1.2/1.3 and fails
closed without peer context. Additional checks reject eight known compromised SPKI hashes from
[OkHttp4.12.1's blocklist](https://github.com/lysine-dev/okhttp/blob/parent-4.12.1/okhttp/src/main/kotlin/okhttp3/internal/tls/CertificateBlocklist.kt),
including the Android validated/built chain with cached intermediates. This addresses the known
[CVE-2026-111943 certificate incident](https://publicobject.com/2026/10/20/mitigating-bad-roots-in-okhttp/)
in addition to OS updates; it does not replace platform validation or protect against every future
CA compromise. A narrow custom-trust-manager lint suppression is justified only by mandatory
platform delegation; tests cover rejection, delegation and cached-chain policy. Real Android TLS
and isolated end-to-end transport still need device qualification.

On 2026-12-12 OSV batch queries of 39 newly observed Maven components and all 114 locked
release/debug runtime coordinates returned no matches. That is **not** a clean security bill:
the known fragmentation advisory above was not matched by those package queries. The lockfile
also freezes dormant AGP/UTP/Kotlin host-tool configurations; it is not an APK-only SBOM or a
complete host-tool vulnerability assessment. Original actual module versions and all 914 recorded
artifact checksum sets were retained during final lock review. Only the already-ignored virtual
`kotlin-stdlib-common:2.2.21` lock coordinate disappeared; actual JVM stdlib remains pinned and
common metadata remains checksum-verified if resolved. Dependencies/checksums remain
trust-on-first-resolution, not audited source.
CameraX's two added arm64 native libraries were checked from the official 1.5.1 AAR for 16KiB
ELF alignment; actual APK policy separately checks all five allowed native libraries and alignment.

## Non-claims and remaining gates

No independent cryptographic review, information-theoretic security claim, compromised-phone
protection, StrongBox guarantee, privileged snapshot rollback prevention, guaranteed flash erasure,
external-camera protection, durable relay revocation, tested iOS support or delivery ACK.
Replenishment preserves existing unused allocations; suspected compromise requires explicit
retirement and a new private relationship on trusted phones, not routine top-up.

Physical two-phone cameras, actual protected-storage faults/restarts, real update preservation,
privacy behavior, isolated WSS interoperability and independent professional review remain gates.
Do not use the candidate for sensitive communications or describe it as production-ready.
