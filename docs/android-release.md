# Android signing and delivery

One app: **Phemeral**, `chat.phemeral.android`. One key, alias `phemeral`. One release stream.
No separate Dev app or persistent development/distribution key, no beta-to-stable promotion,
no Play Store integration. CI verifies unsigned release builds in test mode. Never build or distribute debug APKs.

## Key custody

The sole persistent copy is in **GitHub Actions repository secrets**, as explicitly requested:
`PHEMERAL_ANDROID_KEYSTORE_BASE64` and `PHEMERAL_ANDROID_STORE_PASSWORD`.
There is **no independent backup or 1Password copy**. GitHub secrets are not normally readable
through the UI/API. Deleting them or losing repository access may permanently prevent signing
compatible updates. Do not regenerate a key when credentials are missing.

JKS / RSA-4096 / SHA256withRSA; alias `phemeral`; same random password for key/store.
Certificate issued 2026-12-12 16:59:48 UTC, expires 2076-12-12 16:59:48 UTC.
The public certificate SHA-256 is in `clients/android/release-signing-cert.sha256`.
The provisioning keystore/password and temporary tooling were deleted after both secrets were set.
No recovery test is claimed: independent recovery is intentionally unavailable.

## Trust boundary

PR checks never receive signing secrets. Signing runs only through manual dispatch on trusted
`main`; never use `pull_request_target` or execute untrusted PR/artifact scripts with credentials.
Dependencies/actions are pinned, wrapper and Gradle distribution checksums are verified. Keep
write access to this repository tightly controlled: repository writers can change a
workflow to request repository-level secrets. Workflow guards are not a defense against a
malicious authorized writer. No relay deployment credential is used in Android delivery.

Temporary signing files are owner-only and removed on success/failure by an EXIT trap. No
keystore/cache/signing build directory is uploaded; only the verified APK, checksum and evidence.
GitHub's ephemeral runner deletion is the final cleanup backstop after hard cancellation.

## Manual operations

```sh
# FUTURE separately approved operation, trusted main only; signed CI artifact, not a release.
# Endpoint is public configuration, not a place for credentials/query tokens.
gh workflow run android-release.yml -R Midwest-Dads/phemeral-chat --ref main \
  -f operation=build -f version="$APPROVED_VERSION" \
  -f relay_endpoint="$APPROVED_WSS_ENDPOINT" -f relay_mode="$APPROVED_RELAY_MODE"

# After reviewing candidate results. Select the exact successful build run ID.
gh workflow run android-release.yml -R Midwest-Dads/phemeral-chat --ref main \
  -f operation=publish -f candidate_run_id=BUILD_RUN_ID
```

Version code is the Android release workflow's increasing run number (gaps are harmless).
Publishing checks it exceeds all published Android releases; never reset/delete this workflow's
run history as a way to assign codes. Rebuilding a version after publication requires a new
version name/code. Release operations are serialized. Existing tags/releases are never replaced.

The publish operation verifies successful build-run provenance, source ancestry, exact artifact
hash, signing certificate, metadata, ABI/native contents and 16 KiB alignment again. It creates
one draft, uploads verified assets and publishes it. It does not rebuild or re-sign anything.
A failed upload/finalize can leave a draft; inspect it rather than overwriting blindly.

Release assets are the APK, SHA-256 checksum and evidence JSON. Public release assets
can be downloaded without a GitHub account. Treat Actions artifacts and logs as public
when planning a release: even a signed candidate can be accessible before publication.

## Verify the demo

Version 0.0.3 (version code 6) is the recommended **demo only**. It allows screenshots
and recording of pairing codes and chats. Use disposable test profiles only and never
record or share pairing codes. Do not use this release for sensitive communication.

Download the APK and its matching .sha256 file from the
[versioned release](https://github.com/Midwest-Dads/phemeral-chat/releases/tag/android-v0.0.3).
From the download directory, using Android SDK Build Tools and GNU coreutils:

```sh
sha256sum -c phemeral-android-0.0.3.apk.sha256
apksigner verify --verbose --print-certs phemeral-android-0.0.3.apk
```

Require both checks to succeed and compare the signer certificate SHA-256 with the
[pinned fingerprint](../clients/android/release-signing-cert.sha256) from a trusted
checkout. Do not install if it differs. Use the signed APK, not a debug CI artifact.

## Current candidate and release restrictions

Version 0.0.1 (version code 2) is an offline synthetic shell. A demo release does not
authorize a new signing run, publication or deployment. Verify screen-capture protection
on the successor before recommending it.

Real-client release assembly requires an explicit canonical WSS endpoint and mode. Test mode
rejects production domains; debug rejects production mode. Unsigned content inspection runs
before loading production credentials. Production verification has NO unsigned/debug-key bypass:
it still requires the committed permanent certificate and v2 signature, exact identity/version,
16KiB ZIP/ELF alignment, all five allowed native libraries and non-debuggable output. Content
policy allows only CAMERA, INTERNET and the AndroidX app-local signature receiver permission;
it checks backup/cleartext flags and endpoint/mode metadata against the approved build inputs.
Evidence explicitly records unqualified status and missing independent/physical acceptance.

No dependency lock/checksum regeneration belongs in the final qualification/release workflow.
CI does not prove physical installation, Keystore/fsync behavior, actual cameras, isolated WSS
interoperability or update preservation. Follow `clients/android/README.md` and
`docs/production-acceptance.md`; record actual device evidence separately. Unsigned CI checks
cannot qualify the permanent-certificate update path.
