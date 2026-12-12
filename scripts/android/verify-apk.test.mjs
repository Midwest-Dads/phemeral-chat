// Focused parser/policy tests using deliberately fake tools. Real APK verification still runs in CI.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdtempSync, mkdirSync, writeFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { spawnSync } from 'node:child_process';
const script = resolve('scripts/android/verify-apk.mjs');
const stub = `#!/usr/bin/env bash
set -eu
case "$(basename "$0")" in
apksigner)
  echo 'Verified using v2 scheme (APK Signature Scheme v2): true'
  echo "Signer #1 certificate SHA-256 digest: \${TEST_CERT:-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa}"
  ;;
zipalign) exit "\${TEST_ZIPALIGN_EXIT:-0}" ;;
aapt)
  echo "package: name='\${TEST_PACKAGE:-chat.phemeral.android}' versionCode='1' versionName='0.0.1'"
  echo "sdkVersion:'28'"
  echo "targetSdkVersion:'36'"
  echo "native-code: 'arm64-v8a'"
  if [ "\${TEST_DEBUG:-0}" = 1 ]; then echo 'application-debuggable'; fi
  if [ "\${TEST_LOCAL_PERMISSION:-0}" = 1 ]; then echo "uses-permission: name='chat.phemeral.android.DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION'"; fi
  if [ "\${TEST_NETWORK:-0}" = 1 ]; then echo "uses-permission: name='android.permission.INTERNET'"; fi
  ;;
unzip)
  if [ "$1" = '-Z1' ]; then
    printf 'lib/arm64-v8a/libphemeral_ffi.so\\nlib/arm64-v8a/libjnidispatch.so\\n'
    if [ "\${TEST_MISSING_GRAPHICS:-0}" = 0 ]; then echo 'lib/arm64-v8a/libandroidx.graphics.path.so'; fi
    if [ "\${TEST_EXTRA_LIB:-0}" = 1 ]; then echo 'lib/x86_64/unknown.so'; fi
  else printf 'synthetic-elf'; fi
  ;;
readelf) echo "  LOAD 0x000000 0x000000 0x000000 0x000100 0x000100 R E \${TEST_ALIGNMENT:-0x4000}" ;;
esac
`;
function verify(extra = {}) {
    const dir = mkdtempSync(join(tmpdir(), 'phemeral-verification-test-'));
    try {
        mkdirSync(join(dir, 'clients/android'), { recursive: true });
        writeFileSync(join(dir, 'clients/android/release-signing-cert.sha256'), 'a'.repeat(64) + '\n');
        const tools = join(dir, 'sdk/build-tools/35.0.0');
        const bin = join(dir, 'bin');
        mkdirSync(tools, { recursive: true });
        mkdirSync(bin);
        for (const name of ['apksigner', 'zipalign', 'aapt']) writeFileSync(join(tools, name), stub, { mode: 0o700 });
        for (const name of ['unzip', 'readelf']) writeFileSync(join(bin, name), stub, { mode: 0o700 });
        writeFileSync(join(dir, 'sample.apk'), 'fake APK for policy tests, not a signed binary');
        return spawnSync(process.execPath, [script, 'sample.apk', '0.0.1', '1'], {
            cwd: dir, encoding: 'utf8', env: { ...process.env, PATH: `${bin}:${process.env.PATH}`,
                ANDROID_HOME: join(dir, 'sdk'), EXPECTED_SOURCE_SHA: '1'.repeat(40), CANDIDATE_RUN_ID: '123', ...extra },
        });
    } finally { rmSync(dir, { recursive: true, force: true }); }
}
test('accept expected metadata and record provenance', () => {
    const result = verify();
    assert.equal(result.status, 0, result.stderr);
    const evidence = JSON.parse(result.stdout);
    assert.equal(evidence.applicationId, 'chat.phemeral.android');
    assert.equal(evidence.buildRunId, '123');
    assert.equal(evidence.environment, 'offline-synthetic-shell');
});
test('allow only the app-local AndroidX receiver permission', () => {
    const result = verify({ TEST_LOCAL_PERMISSION: '1' });
    assert.equal(result.status, 0, result.stderr);
});
for (const [label, options] of [
    ['wrong certificate', { TEST_CERT: 'b'.repeat(64) }],
    ['wrong identity', { TEST_PACKAGE: 'chat.phemeral.other' }],
    ['debuggable APK', { TEST_DEBUG: '1' }],
    ['network permission in offline shell', { TEST_NETWORK: '1' }],
    ['unknown native library', { TEST_EXTRA_LIB: '1' }],
    ['missing required graphics library', { TEST_MISSING_GRAPHICS: '1' }],
    ['bad ELF alignment', { TEST_ALIGNMENT: '0x1000' }],
    ['zip alignment failure', { TEST_ZIPALIGN_EXIT: '1' }],
]) test(`reject ${label}`, () => assert.notEqual(verify(options).status, 0));
