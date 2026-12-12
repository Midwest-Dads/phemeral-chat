# Candidate dependency review

This records engineering review and CI evidence, not an independent supply-chain or protocol audit. Final qualification must rerun the locked source and retain fresh inventory/audit artifacts. No advisory ignore list is added.

## First qualification pass

Source `62cc0cd`, Blacksmith run [49011806011](https://github.com/Midwest-Dads/phemeral-chat/actions/runs/49011806011):

- Exact committed formatting/lockfile, Clippy and Rust tests passed.
- Actual native-client/relay container checks passed; image artifact retained for review, not published to GHCR.
- RustSec database commit `9af89d8dc6de67777f9d58b78106c8add835ea2b` (database timestamp 2026-12-11) reported one vulnerability and one informational unmaintained warning. This qualification pass **failed** the dependency gate; its image is not an approved release.

### RUSTSEC-2026-0620 — curve25519-dalek

[Advisory](https://rustsec.org/advisories/RUSTSEC-2026-0620.html): AVX-512 Edwards/Ristretto scalar multiplication defect; fixed in 5.1.0. The advisory explicitly excludes x-only X25519 multiplication; our pinned stable toolchain/default target and Android arm64 path do not select the affected backend. Nevertheless, the candidate removes the direct 4.1.3 dependency instead of accepting an audit exception.

The direct public-key validation dependency is pinned to **5.1.0**, with default features disabled, matching the patched version already resolved through Snow. Montgomery operations and Noise interoperability must pass again after Blacksmith resolves the lockfile. No broad package update, backend-specific waiver or audit suppression is intended. A fresh passing audit is still required; editing Cargo.toml is not evidence it passed.

### RUSTSEC-2026-0374 — basic-toml unmaintained

The locked chain is `uniffi_bindgen 0.29.4 -> askama 0.13.1 -> askama_derive 0.13.1 (proc-macro) -> basic-toml 0.1.10`. This is host-side code generation/procedural macro tooling, not the relay's parser or a mobile network/storage parser. The report is informational unmaintained status, not a reported exploitable vulnerability. The existing UniFFI ABI/tooling is deliberately kept at 0.29.4 rather than silently upgrading the entire binding generator during protocol work.

Record the warning in the handoff. An eventual UniFFI/tooling upgrade should replace this dependency, regenerate bindings, rebuild both host/Android artifacts and rerun the full matrix. Do not suppress future actual vulnerabilities merely because this current warning is build-time.

## Crypto and platform inventory

- Snow 0.10.3 is pinned with default features disabled. Explicit features select std, OS RNG, X25519, ChaCha20-Poly1305 and SHA-2. Other algorithms present as optional lockfile packages are not permission to switch suites or provide fallback.
- Descriptor/public-key canonicalization and OS-random independent per-relationship identity generation are application responsibilities; use of Snow does not independently audit the composition.
- Mobile packaging selects the UniFFI crate without the core's Linux plaintext `headless` feature. An isolated mobile feature-tree check accompanies qualification.
- RustSec does not cover the Android/Maven dependency graph or prove that an APK is safe. Android dependency locks, checksums, licenses, parser bounds and TLS configuration need their own review. The Android Java-WebSocket fragmentation workaround, if retained, must be explicitly documented and regression-tested against its advisory rather than described as an unconditionally vulnerability-free library.
- Physical Keystore/durability behavior, update behavior and independent specialist review remain separate gates.

The CI dependency artifact includes complete package metadata (including declared license fields), resolved feature trees and advisory database revision. That is an inventory, not a claim of complete legal attribution or supply-chain assurance; production distribution must also review required third-party notices.
