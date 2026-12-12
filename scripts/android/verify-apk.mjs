#!/usr/bin/env node
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { readFileSync, mkdtempSync, writeFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, basename } from 'node:path';

const [apk, version, code] = process.argv.slice(2);
function assert(ok, message) { if (!ok) throw new Error(message); }
assert(apk && /^\d+\.\d+\.\d+$/.test(version) && /^[1-9]\d*$/.test(code), 'Invalid APK/version/code arguments');
const sdk = process.env.ANDROID_HOME;
assert(sdk, 'ANDROID_HOME required');
const tools = `${sdk}/build-tools/35.0.0`;
const run = (program, args) => execFileSync(program, args, { encoding: 'utf8', maxBuffer: 8 * 1024 * 1024 });
const signature = run(`${tools}/apksigner`, ['verify', '--verbose', '--print-certs', apk]);
const fingerprint = readFileSync('clients/android/release-signing-cert.sha256', 'utf8').trim();
assert(/^[a-f0-9]{64}$/.test(fingerprint), 'Invalid committed certificate fingerprint');
const matches = [...signature.matchAll(/^Signer #\d+ certificate SHA-256 digest: ([a-fA-F0-9]+)$/gm)];
assert(matches.length === 1 && matches[0][1].toLowerCase() === fingerprint, 'Unexpected signing certificate(s)');
assert(signature.includes('Verified using v2 scheme (APK Signature Scheme v2): true'), 'APK v2 signature required');
run(`${tools}/zipalign`, ['-c', '-P', '16', '-v', '4', apk]);
const badging = run(`${tools}/aapt`, ['dump', 'badging', apk]);
const pkg = /^package: name='([^']+)' versionCode='(\d+)' versionName='([^']+)'/m.exec(badging);
assert(pkg && pkg[1] === 'chat.phemeral.android' && pkg[2] === code && pkg[3] === version, 'Unexpected app identity/version');
assert(!/^application-debuggable/m.test(badging), 'Release must not be debuggable');
assert(/^sdkVersion:'28'$/m.test(badging) && /^targetSdkVersion:'36'$/m.test(badging), 'Unexpected API level');
assert(/^native-code: 'arm64-v8a'\s*$/m.test(badging), 'Unexpected ABI set');
// This first shell intentionally has no service/camera access. Change this gate in a reviewed feature PR.
const permissions = [...badging.matchAll(/^uses-permission[^:]*: name='([^']+)'/gm)].map(m => m[1]);
const allowedPermission = 'chat.phemeral.android.DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION';
assert(permissions.every(p => p === allowedPermission), 'The foundation APK must not request service/device permissions');
const entries = run('unzip', ['-Z1', apk]).trim().split('\n');
const libraries = entries.filter(x => /^lib\/.+\.so$/.test(x));
const expectedLibraries = ['lib/arm64-v8a/libphemeral_ffi.so', 'lib/arm64-v8a/libjnidispatch.so',
    'lib/arm64-v8a/libandroidx.graphics.path.so']; // Locked AndroidX graphics-path 1.0.1, required by Compose.
assert(libraries.length === expectedLibraries.length && expectedLibraries.every(lib => libraries.includes(lib)),
    'Unexpected native libraries: ' + JSON.stringify(libraries));
const temporary = mkdtempSync(join(tmpdir(), 'phemeral-elf-'));
try {
    for (const entry of libraries) {
        const file = join(temporary, basename(entry));
        writeFileSync(file, execFileSync('unzip', ['-p', apk, entry]));
        const headers = run('readelf', ['-lW', file]);
        const loads = headers.split('\n').filter(line => /^\s*LOAD\s/.test(line));
        assert(loads.length > 0 && loads.every(line => Number(line.trim().split(/\s+/).at(-1)) >= 16384),
            `16 KiB ELF alignment required: ${entry}`);
    }
} finally { rmSync(temporary, { recursive: true, force: true }); }
const metadata = {
    schema: 1, file: basename(apk), sha256: createHash('sha256').update(readFileSync(apk)).digest('hex'),
    applicationId: pkg[1], versionName: version, versionCode: Number(code), certificateSha256: fingerprint,
    sourceSha: process.env.EXPECTED_SOURCE_SHA || process.env.GITHUB_SHA,
    buildRunId: process.env.CANDIDATE_RUN_ID || process.env.GITHUB_RUN_ID,
    abi: ['arm64-v8a'], nativeLibraries: libraries, minSdk: 28, targetSdk: 36, debuggable: false,
    environment: 'offline-synthetic-shell', independentSecurityReview: false,
    toolchain: { rust: '1.91.1', uniffi: '0.29.4', jdk: '17', gradle: '8.13', agp: '8.13.2', kotlin: '2.2.21', ndk: '28.2.13676358' },
};
assert(/^[a-f0-9]{40}$/.test(metadata.sourceSha) && /^\d+$/.test(metadata.buildRunId), 'Build provenance required');
console.log(JSON.stringify(metadata, null, 2));
