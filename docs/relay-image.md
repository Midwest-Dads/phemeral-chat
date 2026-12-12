# Relay image: build, verify and hand off

Application repository: `Midwest-Dads/phemeral-chat`. Image: `ghcr.io/midwest-dads/phemeral-relay`. **Synthetic data only; no deployment occurs in these workflows.**

## Runtime contract

- Linux amd64; non-root UID/GID `65532:65532`.
- Listen `0.0.0.0:8080`; readiness `GET /up`; WebSocket `/v0/ws`.
- Future externally managed URL: `wss://relay.phemeralchat.com/v0/ws`.
- Graceful SIGTERM, six-second application deadline. Supervisor stop allowance must exceed this (at least eight seconds recommended).
- No persistent storage, credentials, mounted pads, TLS keys, privileged mode or Docker socket.
- Runs with read-only root filesystem, dropped capabilities and `no-new-privileges`; CI verifies these restrictions.
- No permanent staging. All CI endpoints are loopback-published isolated containers using synthetic material.
- Candidate authorization/transport contract: [production-protocol.md](production-protocol.md). The historical [relay-v0.md](relay-v0.md) registration is rejected, not supported as fallback.
- Defaults: 256 admitted WebSocket connections, 32 per direct socket IP, 1,024 IP buckets, 120 upgrades/minute/IP, 16 concurrent unauthenticated handshakes, 32 frames/second/connection, 16 queued frames/peer. Behind a proxy, all clients can share its direct socket-IP budget; forwarded headers are not trusted automatically.
- Overall registration deadline five seconds, unmatched-peer deadline 60 seconds, WebSocket heartbeat 15 seconds/pong deadline 45 seconds, writes two seconds. These socket liveness checks do not replace native end-to-end peer readiness.
- Outer packet limit 1,024 bytes, read buffer 512 bytes, maximum WebSocket write buffer 2,048 bytes. Unknown, text, malformed or replayed application frames fail closed.

Application admission limits apply after HTTP upgrade parsing, not to all raw TCP or slow HTTP connections. Future ingress must bound those separately, and the runtime needs effective memory/CPU/PID/file-descriptor limits. The smoke harness's limits are test evidence, not a production configuration or denial-of-service guarantee. Public exposure remains an infrastructure acceptance gate.

No application secret provisioning is needed to start the relay. Native clients physically provision independent per-device/per-relationship relay and peer identities. Registration sends a public descriptor and a fresh Noise possession proof, never reusable private credentials, pads or pairing-control material. `PHEMERAL_RELAY_ORIGIN` sets the expected canonical origin (default `wss://relay.phemeralchat.com`); smoke tests override it to a synthetic origin. Log only lifecycle/version, never payloads, IDs, tokens or request URLs. Agent-space ingress/access logs need their own redaction review.

## Build and verification

Pinned Rust **1.91.1**, matching the shared workspace/Android toolchain (crate MSRV 1.91.1), locked dependencies, digest-pinned Rust/Debian base images, reviewed commit-pinned Actions. Shared Rust CI still verifies the workspace; relay checks add focused Clippy/integration and container coverage without rerunning every workspace check unnecessarily.

On Blacksmith (`blacksmith-2vcpu-ubuntu-2404`):

1. `cargo fmt --all --check`
2. `cargo clippy --locked -p phemeral-relay --all-targets -- -D warnings`
3. `cargo test --locked -p phemeral-relay -- --test-threads=1`
4. Build the amd64 image with its exact source revision label.
5. Run `scripts/ci/relay-smoke.sh` against those exact bytes.

The smoke script is **CI verification only**, not a deployment helper; do not run it on Love. It creates/removes only its named test container/network and enforces 128MiB RAM/no swap, one CPU, 64 PIDs, 256 file descriptors, non-root and read-only rootfs. The dedicated bridge publishes a random host port on loopback only; it is not a network-denial sandbox. All client test URLs are asserted to be loopback, and the relay has no outbound service calls. It verifies HTTP/WS/core interoperability, observes a bounded four-pair synthetic load, sends actual SIGTERM with an active socket, requires socket closure and zero exit within eight seconds, and restarts the same image with no data volume. Unit tests deterministically fill the application queue to exercise the slow-consumer cancellation path; that is not a claim to benchmark OS TCP-buffer exhaustion.

Sanitized `relay-container.log` and `relay-resources.txt` are retained as `relay-verification`. CPU/memory observations describe a small synthetic smoke load, **not a production capacity benchmark or recommended guaranteed capacity**. The Agent space chooses deployment limits with headroom and independently verifies ingress/production behavior.

## Candidate workflow and publication approval

`relay-check.yml` runs PR/main verification through `relay-build.yml`, with `contents: read`, no push and no deployment/signing credentials.

`relay-release.yml` is manually dispatched with:

- `operation=build` (default): test an exact full source SHA reachable from main; retain tested image tar/build metadata for seven days. No registry publication.
- `operation=publish`: **separate explicit owner approval required**. Must run the reviewed workflow from main; source must be reachable from main. Main must be protected and a `relay-publication` GitHub environment with required human reviewers must already exist. Preflight fails if those safeguards are missing rather than silently creating an unprotected environment. A repository administrator owns those nonsecret settings; this implementation does not silently alter repository policy.

The publish job additionally waits for the environment review, uses only built-in `GITHUB_TOKEN` (`packages: write`, `contents: read`), loads the already-tested image artifact and verifies image ID/source/platform before pushing. It never rebuilds the image, touches Android signing, or accesses Love. Publication is serialized and an existing full-SHA tag is rejected. There is no `latest` tag. Package must remain private and linked to the repository via its OCI source label.

After push, pull by digest and compare image ID/platform to the tested artifact; verify package visibility. `relay-publication-record` (90-day retention) and the workflow summary record:

- Exact source commit.
- Workflow run URL and ID (only accept a candidate from a successful complete run).
- Image reference `ghcr.io/midwest-dads/phemeral-relay@sha256:…`.
- Platform and experimental transport version.

The full-SHA tag is convenient, **not immutable**. Handoff/deployment uses the recorded digest. If a push succeeds but subsequent verification/recording fails, report a partially published, **unaccepted** candidate and investigate; do not silently overwrite/retry the same candidate tag.

If registry/organization permissions reject `GITHUB_TOKEN`, retain the sanitized error and report the exact permission/policy blocker. **Do not request a personal token or add a credential workaround.** No additional deployment credentials are needed by these workflows.

## Security and release gates

Before publication: obtain parent/Android review of the transport boundary, verify registration/hijacking and resource-bound tests, review logs/artifacts and inspect the candidate. A functioning relay does not make the prototype cryptography or mobile storage production-safe. Capability provisioning is not implemented; public exposure is not approved by passing CI.

Before accepting a handoff: require reviewed source, successful Blacksmith run, exact digest, documented compatibility/limits and separate publication approval. Unpublished build artifacts are review candidates, not GHCR releases.

## Agent-space handoff boundary

The Agent space owns **syurf-kamal** and all Kamal configuration, deployment credentials, SSH/Love access, host Docker privileges, DNS/Cloudflare, TLS/ingress, live deployments and rollback infrastructure. This repository change adds none of those and does not wait for them to be implemented.

Provide the Agent space the accepted candidate source SHA/run/digest and this runtime contract. It separately approves and performs deployment and verifies production TLS, WebSocket ingress, coexistence/resource headroom and rollback. Restart drops presence and can lose in-flight traffic; no persistent queue needs migration or recovery. Application behavior and compatibility are documented here; production rollback machinery is not implemented here.
