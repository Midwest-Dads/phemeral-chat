# Android signing and delivery

One app: **Phemeral**, `chat.phemeral.android`. One key, alias `phemeral`. One release stream.
No separate Dev app/key, no beta-to-stable promotion, no Play Store integration.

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
write access to this private repository tightly controlled: repository writers can change a
workflow to request repository-level secrets. Workflow guards are not a defense against a
malicious authorized writer. No relay deployment credential is used in Android delivery.

Temporary signing files are owner-only and removed on success/failure by an EXIT trap. No
keystore/cache/signing build directory is uploaded; only the verified APK, checksum and evidence.
GitHub's ephemeral runner deletion is the final cleanup backstop after hard cancellation.

## Manual operations

```sh
# Trusted main revision only; private candidate, no publication.
gh workflow run android-release.yml -R Midwest-Dads/phemeral-chat --ref main \
  -f operation=build -f version=0.0.1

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

GitHub Releases remain private because the repository is private. The recipient needs repository
access and a GitHub login to download. Release assets are APK + SHA-256 + evidence JSON.

## Current release restrictions

The first foundation build is offline/synthetic-only, arm64 Android 9+. No production service is
contacted. No real pad storage, QR pairing or chat exists. The verification script explicitly
rejects service/device permissions (apart from AndroidX's app-local signature receiver permission) until a reviewed feature changes that gate.

CI does not prove physical installation, Keystore behavior, optical performance or update
preservation. Follow `clients/android/README.md` and record actual device evidence separately.
