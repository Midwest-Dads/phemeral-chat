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
const permissions = [...badging.matchAll(/^uses-permission[^:]*: name='([^']+)'/gm)].map(m => m[1]);
const requiredPermissions = ['android.permission.CAMERA', 'android.permission.INTERNET'];
const allowedPermissions = [...requiredPermissions, 'chat.phemeral.android.DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION'];
assert(permissions.every(p => allowedPermissions.includes(p)) && requiredPermissions.every(p => permissions.includes(p)),
    'Unexpected or missing service/device permissions');
const manifest = run(`${tools}/aapt`, ['dump', 'xmltree', apk, 'AndroidManifest.xml']);
const nodes = [], stack = [];
for (const line of manifest.split('\n')) {
    const element = /^(\s*)E: ([^\s(]+)/.exec(line);
    if (element) {
        while (stack.length && stack.at(-1).depth >= element[1].length) stack.pop();
        const node = { name: element[2], depth: element[1].length, attributes: {}, parent: stack.at(-1) };
        nodes.push(node); stack.push(node); continue;
    }
    const attribute = /^\s*A: ([^\s(]+)(?:\([^)]*\))?=(.*)$/.exec(line);
    if (attribute && stack.length) {
        assert(!Object.hasOwn(stack.at(-1).attributes, attribute[1]), 'Duplicate manifest attribute');
        stack.at(-1).attributes[attribute[1]] = attribute[2];
    }
}
const application = nodes.filter(n => n.name === 'application');
assert(application.length === 1, 'One application required');
for (const key of ['android:allowBackup', 'android:usesCleartextTraffic']) {
    assert(application[0].attributes[key] === '(type 0x12)0x0', `${key} must be explicitly false`);
}
function metadataString(name) {
    const match = nodes.filter(n => n.name === 'meta-data' && n.parent === application[0] &&
        /^"([^"]*)"(?: \(Raw: "[^\"]*"\))?$/.exec(n.attributes['android:name'] || '')?.[1] === name);
    assert(match.length === 1, `Exactly one ${name} metadata entry required`);
    const value = /^"([^"]*)"(?: \(Raw: "[^\"]*"\))?$/.exec(match[0].attributes['android:value'] || '');
    assert(value, `Literal metadata string required: ${name}`);
    return value[1];
}
const endpoint = metadataString('chat.phemeral.RELAY_ENDPOINT');
const mode = metadataString('chat.phemeral.RELAY_MODE');
assert(['test', 'production'].includes(mode), 'Invalid relay mode');
assert(endpoint === process.env.EXPECTED_RELAY_ENDPOINT && mode === process.env.EXPECTED_RELAY_MODE, 'Relay configuration differs from approved build inputs');
assert(endpoint.length <= 255 && /^wss:\/\/[a-z0-9](?:[a-z0-9.-]*[a-z0-9])?(?::[1-9]\d{0,4})?\/v0\/ws$/.test(endpoint), 'Canonical WSS endpoint required');
const relay = new URL(endpoint);
assert(relay.href === endpoint && relay.pathname === '/v0/ws' && !relay.username && !relay.password && !relay.search && !relay.hash,
    'Noncanonical relay endpoint');
if (mode === 'test') assert(relay.hostname !== 'phemeralchat.com' && !relay.hostname.endsWith('.phemeralchat.com'), 'Test APK must not use production relay');
const entries = run('unzip', ['-Z1', apk]).trim().split('\n');
const libraries = entries.filter(x => /^lib\/.+\.so$/.test(x));
const expectedLibraries = ['lib/arm64-v8a/libphemeral_ffi.so', 'lib/arm64-v8a/libjnidispatch.so',
    'lib/arm64-v8a/libandroidx.graphics.path.so', // Locked AndroidX graphics-path 1.0.1, required by Compose.
    'lib/arm64-v8a/libimage_processing_util_jni.so', 'lib/arm64-v8a/libsurface_util_jni.so']; // Locked CameraX core 1.5.1.
assert(libraries.length === expectedLibraries.length && expectedLibraries.every(lib => libraries.includes(lib)),
    'Unexpected native libraries: ' + JSON.stringify(libraries));
const temporary = mkdtempSync(join(tmpdir(), 'phemeral-elf-'));
try {
    for (const entry of libraries) {
        const file = join(temporary, basename(entry));
        writeFileSync(file, execFileSync('unzip', ['-p', apk, entry], { maxBuffer: 32 * 1024 * 1024 }));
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
    environment: 'real-client-unqualified', relay: { endpoint, mode }, permissions,
    independentSecurityReview: false, physicalDeviceAcceptance: false,
    toolchain: { rust: '1.91.1', uniffi: '0.29.4', jdk: '17', gradle: '8.13', agp: '8.13.2', kotlin: '2.2.21', ndk: '28.2.13676358' },
};
assert(/^[a-f0-9]{40}$/.test(metadata.sourceSha) && /^\d+$/.test(metadata.buildRunId), 'Build provenance required');
console.log(JSON.stringify(metadata, null, 2));
