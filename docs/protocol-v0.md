# Headless prototype v0

All integers unsigned big-endian. Reject mismatched sizes, versions and directions before indexing. One relationship has a random 16-byte ID and consecutive generations starting at 1. Original displayer is Alice. Each direction independently consumes oldest available slots, never rewinding. A send commits before release (loss burns the slot). Receive verifies before recording a distinct index; commit precedes plaintext release. Reordering across all retained slots is allowed.

Wire: `PHM0 | id[16] | generation:u64 | direction:u8 (0 to Bob, 1 to Alice) | index:u16 | ciphertext[128] | tag[32]`. Provisional frame = u16 byte length, 1–126 UTF-8 bytes, zero fill. XOR with 128 OS-random bytes. HMAC-SHA256 over header and ciphertext under a separate 32-byte per-slot key. No reuse for receipt or pairing. Reject noncanonical padding, invalid UTF-8, authentication failures, spent slots and unknown routes without releasing text.

Optical exchange is private. Transfer ID, generation, directional counts, separate 32-byte confirmation secret and actual slots in directional order. Bind the entire transfer to confirmation with distinct domain labels for each role. Authenticate top-ups using the preceding generation’s control secret, never a text slot. Persist pending state before emitting control messages. Credit a generation once. Only Alice initiates. No global simultaneous commit is possible over a lossy channel; repeat the last confirmation to recover.

## Optical payloads

`PHO0 | id[16] | generation:u64 | toBob:u16 | toAlice:u16 | control[32] | slots[160 each] | auth[32]`. At least one slot each, at most 400 total per offer and 32 generations per store. Slots to Bob come first. Generation 1 uses zero auth; subsequent offers use HMAC-SHA256 over everything preceding auth, keyed by previous control. Existing generations remain available. No pad export except display of a pending offer.

Each simulated scan delivers `SHA256(offer) | offerSize:u32 | index:u16 | chunk | SHA256(preceding frame bytes)`. Zero-based 128-byte chunks except the last. Limit 65536 bytes per transfer. Checksums detect damage, not hostile substitution. Missing frames require rescan; reset_scanner discards only incomplete frame buffers.

1. Alice persists a pending offer before display. `redisplay` recovers it.
2. Bob validates the complete offer and persists a fresh 16-byte challenge. His `reply` is challenge followed by HMAC-SHA256 under the new control key over `B | challenge | offer` (ASCII role, complete offer including auth).
3. Alice verifies and commits before returning the equivalent proof with role `A`. Repeating Bob's reply for the last generation recovers the same proof. Bob commits only on matching role, challenge and MAC. An old recorded final proof cannot activate the same offer on a fresh scanner with a different challenge. This assumes no observer can read the optical secrets.
4. Until Bob receives the final proof the peers can disagree on readiness. Do not send from the UI until the physical exchange finishes. No simultaneous activation guarantee, timeout, or pending-offer cancellation in this prototype.

## Test storage

A single writer holds a file lock. Each operation reloads the SHA-256-prefixed JSON snapshot and checks structural invariants. Stage in the same directory, sync file, rename over state, sync directory, then release results. An I/O error is not proof that a change did not commit. Never rewind after failure. Tests inject errors before rename and after commit, not physical power loss. The checksum is not an anti-tampering or anti-rollback mechanism. Stores retain all pad bytes including spent material in cleartext; anyone reading one can decrypt recorded traffic. No plaintext chat history is stored. Replace this test adapter before real use.
