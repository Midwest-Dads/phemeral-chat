# Production application acceptance — candidate, not a release

## Scope and present qualification boundary

Android-first application implementation, independent of deployment. No accounts/global identity; online-only messages and RAM-only relay by default; see the test-only PHO3 exception in production-protocol.md. No merge, GHCR publication, production app distribution, infrastructure change or public deployment is authorized by these changes.

`docs/production-protocol.md` is the candidate contract. PHO0/PHR0 and the Linux headless filesystem adapter remain legacy synthetic fixtures, not production fallbacks. Core mobile state is available through UniFFI with the headless feature disabled on its direct mobile dependency.

**Application-qualified requires BOTH physical two-phone acceptance and independent professional protocol/persistence review. Neither is supplied by an AI code review or a green CI run.** Do not use real sensitive conversations while those gates remain open.

## Internal review findings and implementation responses

Internal architecture/source review was performed through the existing project coordination thread. This is engineering review, not an independent cryptographic audit.

| Finding | Required code response / regression |
|---|---|
| KK completion is not current-peer readiness | Empty handshake payloads; initiator READY then responder ACK; no messages before confirmation; captured first-message/READY replay tests |
| Buffered data can simulate liveness | Only a fresh challenge's matching authenticated PONG renews the 35-second readiness deadline |
| Route ownership is not intended-person identity | Canonical self-certifying descriptor and XN possession proof; separate optical-pinned peer keys and full pairing commitment in peer prologue |
| New offer secret alone cannot authenticate the old Bob during topup | Separate previous-control-key continuity MAC on Bob's replacement identity/challenge and full new offer |
| Alice could advance while Bob still awaited the final | Durable awaiting-peer flag; redisplay exact final; further replenishment blocked until fresh peer READY/ACK is durably confirmed |
| Stale handles could expose old optical/identity material | Stable local-only storage identity; single live Rust authority per store; current snapshot checks on secret-bearing reads; no duplicate live constructor |
| Concurrent handles could allocate the same pad | Platform atomic compare-and-swap of previous plaintext SHA256 and commit under one lock; true competing-writer regression in addition to authority exclusion |
| Spent pads and historical control keys were retained | Mutable inventory zeroes spent directional slots in the committed snapshot; superseded control secrets zeroed; immutable public commitments/final-proof cache replace historical full-transcript validation |
| Old callbacks could change a replacement session | Process-unique network/scanner generations; reject stale scan before mutation; exact client/lifecycle ownership additionally required on Android |
| Disconnect could be lost during a store callback | Atomic active-network generation compare-and-clear outside the native mutex; no need to drop/retry terminal closure |
| Timeout depended on periodic tick | Inbound protocol transitions also check absolute handshake deadlines; regression without tick |
| Cipher failure and authentication flag could disagree | Failed channel destroys transport; authenticated status checks actual live cipher state |
| Recovery might retain compromised old pads | Explicit deletion/new store and completely fresh pairing, not normal replenishment |
| Encrypted storage cannot independently detect privileged valid rollback | Explicitly excluded threat; backup/transfer disabled, detected inconsistency fails closed, no fallback to old copies |

## Username acceptance (two disposable test phones)

- [ ] Before creating a chat, save a synthetic username in **Chats → Settings → Username** on one phone. Leave the other blank. Restart and confirm persistence.
- [ ] Pair privately without a username prompt. Confirm the named and **Peer** titles in the list and chat. Tap the title to rename locally, then erase the nickname and save to restore the original title. Check the other phone is unchanged.
- [ ] Change the username after creating an offer; resume and confirm the original name. Verify the next fresh pairing uses the edit. **Clear → Save** and check a new pairing shows **Peer**. Existing titles and IDs must not change.
- [ ] Use approved test-mode release builds only. Do not record names, messages or optical codes.

## Automated acceptance matrix

Run on Blacksmith with synthetic material. Final qualification must reference one exact committed candidate without lockfile or formatter mutations.

- [ ] Workspace formatting, Clippy, tests and feature-isolated mobile graph.
- [ ] Optical/private-key provisioning, complete confirmation and interrupted resumption.
- [ ] Wrong-role/key/descriptor/origin, malformed/aliased/low-order public keys, legacy downgrade and replay rejection.
- [ ] No route installation before complete authorization; no unauthorized takeover.
- [ ] Actual UniFFI client state machines authenticate through the actual relay and exchange messages both ways.
- [ ] Reconnect uses fresh authorization/readiness; stale callbacks cannot close replacement sessions.
- [ ] No send before confirmation/readiness, after exhaustion or after disconnect; no automatic refund/new-slot resend.
- [ ] Pending/conflicting/stale replenishment and old-Bob continuity checks.
- [ ] Durable consumption/replay barriers, pre/postcommit faults, ambiguity poisoning, CAS race and duplicate authority rejection.
- [ ] Consumed slot pruning, old-control pruning and preserved unused allocations across rotation.
- [ ] Android Kotlin/lint/unit/native/packaging checks and installable **test** APK artifact.
- [ ] Bounded relay load/resource observations, malformed traffic, slow queues and shutdown/restart.
- [ ] Exact non-root/read-only amd64 container tested, including actual native client contract.
- [ ] Fresh RustSec audit, resolved dependency/license inventory and minimal enabled crypto features recorded.
- [ ] Application logs, camera/QR buffers, backup rules and test artifacts reviewed for secret retention.

The ignored image SIGTERM/load tests are executed explicitly by the container smoke harness; their being ignored in ordinary workspace tests is not a passed container acceptance result.

## External gates — intentionally open

### Physical Android phones

Two physical phones, real cameras and supported Keystore implementations:

1. Private offer/reply/final transfer; repeated, incomplete and out-of-order camera frames; app restart at every durable boundary.
2. Messaging both ways, UTF-8 limits, exhausted capacity and uncertain delivery.
3. Disconnect/background/process death; reconnect and stale callback handling.
4. In-person replenishment with credential rotation and unused old allocations; restart after each leg; attempt another replenishment before mutual confirmation.
5. App update with consumed-slot preservation; corrupt/missing/invalidated keys; backup/transfer behavior.
6. Deletion, explicit new relationship and compromise recovery without old material reuse.
7. Maximum supported state size: durable write latency, memory and optical usability measured, not inferred from desktop tests.

Cloud/emulated camera tests do not replace this gate. No production service is required: use only an explicitly configured temporary test endpoint and synthetic conversations, with separate authorization for any service setup beyond existing test tooling.

### Independent specialist review

Review the custom pad/message construction, optical assumptions, transcript/state-machine integration, selected Noise patterns and implementation, Keystore persistence/durability, restore exclusions and supported-device behavior. Resolve/retest all blocking findings. No claim of perfect secrecy, secure erasure, device-compromise resistance, anonymous networking or durable server revocation.

## Handoff requirements

Record final source commit, CI run URLs, Android test artifact, relay image artifact/image ID, protocol versions and residual limitations. Image tar is retained for review only: it is not a GHCR digest/release or deployment approval. Repository publication protections/GHCR permissions, production signing/distribution, TLS/ingress/DNS/host rollout and live operational acceptance are separate tasks.

## Android multiple-conversation gate (outstanding)

Use three disposable phones A/B/C and a test relay only. Never record QR frames, names, messages or secrets.

- [ ] Pair A/B on a signing-compatible 0.0.4 test baseline, spend a slot, then update A in place. Verify the exact balance and pairing. Repeat for unfinished, unpaired and retired states. A clean install is not an upgrade test.
- [ ] With A/B connected, add C via + New chat. Connect A/C. Use equal display names; check local labels. While viewing C receive from B, check B’s unread badge, reply, switch back and check drafts, messages and balances did not cross.
- [ ] Exhaust, reconnect and replenish A/B while A/C stays usable. Interleave stale camera results and socket callbacks. Background/rotate: verify all sockets close on stop and volatile UI clears. Inspect resource use at the 12-row limit.
- [ ] Retire B locally, restart A, verify C still works, B is absent and no transcript returns. Interrupt each catalog write boundary and verify no replacement, resurrection or refund.

## Demo 2 test-only foreground mail · outstanding physical checks

- [ ] Privately pair two disposable test profiles on the isolated mailbox relay. Complete initial READY. No optical recordings.
- [ ] Close Bob, enable airplane mode. Alice sends two harmless messages; confirm two spent slots and two Queued labels. Close Alice and restart the test relay on its original volume.
- [ ] Open Bob offline. Confirm failure clears spinner. Restore connectivity and pull down from the top. Two messages exactly once, even if reconnect won the race. Repeat pulls; verify no additional pad cost and zero outstanding bodies using aggregate counts only.
- [ ] Repeat via automatic online reopen, check drafts, scroll anchors, timeout, disconnect, process death before viewing, and isolation across two simultaneous conversations. Confirm no background connection or retained viewed history.
- [ ] Check both sides of a blocked and successful replenishment, expiration, storage limits and independent protocol/privacy review before release.
