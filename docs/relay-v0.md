# Relay v0 — historical synthetic transport contract

> Historical foundation only. The current candidate rejects this PHR0 registration.
> See [production-protocol.md](production-protocol.md) and [relay-image.md](relay-image.md)
> for the authenticated PHR1 candidate and current operational bounds.

Status: experimental, synthetic data only. This is not a production security claim. The relay implements this framing without changing core/pairing/FFI APIs. Parent/Android agreement and a separate credential provisioning design are required before integrating real clients. The existing core `can_send` indicates capacity, not presence.

## Endpoints and framing

- Internal HTTP listener: `0.0.0.0:8080`.
- `GET /up`: empty 200 while initialized/accepting, 503 during shutdown; not a cryptographic or upstream-ingress check. Other routes: 404.
- `/v0/ws`: standard WebSocket upgrade; no query tokens, cookies or authentication headers. Use TLS outside isolated tests. Eventual production address is `wss://relay.phemeralchat.com/v0/ws`; development/tests never connect there.
- First client WebSocket message, within five seconds: **one 85-byte binary registration**. Send it before any client ping/pong; other pre-registration messages close the connection:

```
PHR0 | relationship-id[16] | role:u8 | own-capability[32] | SHA256(peer-capability)[32]
```

`role=0` is original displayer/Alice, `role=1` is Bob. The relationship ID is the existing PHM0 ID. The capabilities must be independently OS-random 256-bit values, generated and privately provisioned during a future trusted pairing exchange. Each party needs its own capability and the commitment to its peer's independent capability. They are **not** derived from or equal to pads, pairing control keys, confirmation secrets or per-message authentication keys. Do not send those secrets to the relay. Current tests use deliberately synthetic repeated-byte capabilities; they are not a shipping provisioning mechanism.

The server retains only hashes and peer commitments in memory, not the raw capability. Transport TLS and trusted endpoints are prerequisites; this is a bearer-capability scheme, not a proof against a malicious relay or a cryptographic end-to-end peer-identity protocol.

The first participant claims an empty route/role and waits. The second is admitted only if both cross-commitments match. A duplicate active role is rejected, even with the same capability—there is no replacement/takeover operation. Reconnecting must wait for the previous socket's cleanup/heartbeat expiry. An unmatched connection expires after 60 seconds even if it answers heartbeats; this applies again when its peer disconnects. An incorrect capability/commitment cannot join the remaining legitimate peer. Once both peers disconnect, the route and commitments are deleted; restart has the same effect.

**Limitations:** no persistent authoritative registration exists. Someone knowing an ID can squat on an empty route and deny service, but cannot match a legitimate peer's independent secret commitment. No identity, traffic-analysis, availability or protection against a malicious server is claimed. A compromised server sees capabilities while processing registrations and can impersonate registration later. End-to-end authentication still belongs to clients. Resolve credential provisioning and review this design before public exposure.

## After registration

Client sends binary **191-byte PHM0 envelopes** from `phemeral-protocol` unchanged. The relay checks canonical header size, magic, direction and relationship ID. Alice sends `to_alice=false`; Bob sends `true`. It does not decrypt, verify MACs, deduplicate, acknowledge delivery or consume/recover pad slots. Generation/index validity and replay suppression remain client responsibilities.

Server binary messages:

| Encoding | Meaning |
|---|---|
| `80 00` / `80 01` (hex) | Registered; peer currently offline/online. Always this connection's first application response. |
| `81 00` / `81 01` | Peer disconnected/connected. Only a connection hint. |
| `82` | Message could not be forwarded because peer is absent. Not a refund or durable failure record. |
| Original `PHM0…` (191 bytes) | Opaque forwarded envelope. |

There is **no positive delivery acknowledgment**. A successful WebSocket send or relay enqueue does not mean the peer received or authenticated anything. End-to-end peer proof and authenticated receipts need a separately reviewed contract and dedicated authentication material, not reuse of text slots.

Malformed/unsupported messages, invalid registration, duplicate role, role/route mismatch, exhausted frame limits, slow writes and queue overflow close the socket without echoing user-supplied reasons or secrets. Clients must treat closure as unconfirmed delivery, not infer a specific failure from a generic close. Text messages and repeat registration are invalid. Fragmented messages remain bounded by the total message limit. WebSocket control frames follow RFC 6455; clients must answer server ping payload `00` with identical pong.

Online-only forwarding uses a bounded transient queue, never durable or offline storage. On queue overflow, cancel the slow recipient and close the sender; queued/in-flight delivery is uncertain. Disconnect unregisters before close I/O, then tells the remaining peer it is offline. Presence events may be stale by the time a client acts.

## Bounds and shutdown

Production binary uses fixed defaults (not remotely tunable):

| Bound | Default |
|---|---:|
| Active upgraded/upgrading connections | 256 globally, 32 per direct TCP source IP |
| Source-IP rate buckets | 1024; inactive buckets expire after 60s |
| Successful upgrade admissions per source | 120 per fixed 60s window, including failed registrations |
| Complete inbound WebSocket messages/control events after registration | 32 per fixed one-second window |
| WebSocket frame / reassembled message | 191 bytes maximum |
| Per-connection application output queue | 16 messages |
| WebSocket read buffer / write buffer maximum | 512 / 1024 bytes (kernel buffers are separate) |
| Registration / unmatched-peer timeout | 5s / 60s |
| Ping interval / pong expiry | 15s / 45s |
| Each write/close timeout | 2s |
| Overall process shutdown deadline | 6s |

The IP key is the direct TCP source. Ignore `X-Forwarded-For` and other client-controlled headers. Behind a shared proxy all clients may count as one IP; its default allowance is consequently **32 active sockets total through that source**, not 256 real-user sockets. Agent-space ingress policy and future trusted-proxy design must account for this; do not trust arbitrary headers to bypass admission. The rate limit counts reassembled messages/control events, not individual wire fragments; frame/message size bounds still apply. Application bounds do not limit fragment-rate abuse, idle HTTP/TLS connections before WebSocket admission, distributed denial of service, or ingress buffers; upstream protections belong to the Agent space.

SIGTERM/interrupt: atomically withdraw readiness, stop registration, wake sockets, unregister them and send bounded closes. Allow 250ms for observing HTTP non-readiness before ending HTTP accepts. The process exits within six seconds or returns an error. Connections/in-flight envelopes can be lost. No queue is recovered after restart. Clients reconnect with bounded exponential backoff plus jitter, never replay a send as a new slot allocation, never refund spent slots, and keep unacknowledged delivery unconfirmed. Tests exercise accounting without automatically resending.

## Versioning and integration gate

`PHR0`, `/v0/ws` and the listed events define this experimental transport version. Unrecognized versions fail closed. PHM0 is the shared message version; this change does not alter it. A future incompatible registration/authentication change requires explicit coordination and a versioned transition, not silent reinterpretation.

The parent and Android tasks have accepted this boundary for **synthetic testing only**. Existing protocol, optical pairing, core storage and FFI source remain unchanged by this relay implementation. Android currently has no networking or real pairing and does not depend on this relay.

### Requirements before real-client integration

- Review a versioned, domain-separated capability commitment bound to the relationship route and the capability owner's role. **Current PHR0 uses raw SHA256 and does not provide that commitment binding.** Agree a new/versioned registration contract rather than silently changing PHR0 semantics or treating the synthetic format as production-ready.
- Preserve strict role/length checks and fail-closed cross-matching. A new connection must authenticate again; do not transfer readiness/authentication from a previous socket merely because the route ID is unchanged.
- On disconnect or peer-offline notification, withdraw the client's chat/send readiness immediately. `/up` is process readiness, not a relationship's readiness; a peer disconnect must not make the whole relay unhealthy.
- Generate and independently provision relay capabilities through the trusted optical exchange; never derive them from pad, message-authentication or pairing-control material. Credentials must never enter logs, URLs, diagnostics or persisted test artifacts.
- **Do not enable real-client forwarding before optical confirmation is complete.** Relay registration/presence alone cannot establish pairing readiness or prove the intended peer's identity. Pending optical credentials must not activate a conversation.

The parent and Android tasks must agree the provisioning, confirmation/readiness state machine and version transition before those shared APIs are implemented. These are explicit integration gates, not features added by this relay-only rebase.
