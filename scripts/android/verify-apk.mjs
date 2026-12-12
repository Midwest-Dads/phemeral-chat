#!/usr/bin/env node
// Production candidate verification: there is deliberately NO unsigned/debug-key bypass.
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { inspectApkContent } from './apk-content-policy.mjs';
const [apk, version, code] = process.argv.slice(2);
function assert(ok, message) { if (!ok) throw new Error(message); }
assert(apk && /^\d+\.\d+\.\d+$/.test(version) && /^[1-9]\d*$/.test(code), 'Invalid APK/version/code arguments');
const sdk = process.env.ANDROID_HOME;
assert(sdk, 'ANDROID_HOME required');
const signature = execFileSync(`${sdk}/build-tools/35.0.0/apksigner`, ['verify', '--verbose', '--print-certs', apk], { encoding: 'utf8', maxBuffer: 1024 * 1024 });
const fingerprint = readFileSync('clients/android/release-signing-cert.sha256', 'utf8').trim();
assert(/^[a-f0-9]{64}$/.test(fingerprint), 'Invalid committed certificate fingerprint');
const matches = [...signature.matchAll(/^Signer #\d+ certificate SHA-256 digest: ([a-fA-F0-9]+)$/gm)];
assert(matches.length === 1 && matches[0][1].toLowerCase() === fingerprint, 'Unexpected signing certificate(s)');
assert(signature.includes('Verified using v2 scheme (APK Signature Scheme v2): true'), 'APK v2 signature required');
const metadata = {
    schema: 1, ...inspectApkContent(apk, version, code), certificateSha256: fingerprint,
    sourceSha: process.env.EXPECTED_SOURCE_SHA || process.env.GITHUB_SHA,
    buildRunId: process.env.CANDIDATE_RUN_ID || process.env.GITHUB_RUN_ID,
    toolchain: { rust: '1.91.1', uniffi: '0.29.4', jdk: '17', gradle: '8.13', agp: '8.13.2', kotlin: '2.2.21', ndk: '28.2.13676358' },
};
assert(/^[a-f0-9]{40}$/.test(metadata.sourceSha) && /^\d+$/.test(metadata.buildRunId), 'Build provenance required');
console.log(JSON.stringify(metadata, null, 2));
