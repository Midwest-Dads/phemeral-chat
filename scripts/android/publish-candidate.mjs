#!/usr/bin/env node
import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync, readdirSync } from 'node:fs';
import { createHash } from 'node:crypto';
const gh = args => execFileSync('gh', args, { encoding: 'utf8', maxBuffer: 16 * 1024 * 1024 });
const assert = (ok, message) => { if (!ok) throw new Error(message); };
const repo = process.env.GITHUB_REPOSITORY;
const runId = process.env.CANDIDATE_RUN_ID;
assert(repo === 'Midwest-Dads/phemeral-chat' && /^\d+$/.test(runId), 'Invalid publication target');
const run = JSON.parse(gh(['api', `repos/${repo}/actions/runs/${runId}`]));
assert(run.status === 'completed' && run.conclusion === 'success' && run.event === 'workflow_dispatch' &&
    run.head_branch === 'main' && run.path === '.github/workflows/android-release.yml', 'Not a successful trusted release build');
const manifest = JSON.parse(readFileSync('candidate/candidate-evidence.json', 'utf8'));
assert(manifest.schema === 1 && manifest.sourceSha === run.head_sha && manifest.buildRunId === runId,
    'Artifact provenance mismatch');
assert(/^\d+\.\d+\.\d+$/.test(manifest.versionName) && manifest.versionCode === run.run_number,
    'Version/provenance mismatch');
execFileSync('git', ['merge-base', '--is-ancestor', manifest.sourceSha, 'HEAD']);
const name = `phemeral-android-${manifest.versionName}.apk`;
assert(manifest.file === name && manifest.applicationId === 'chat.phemeral.android' &&
    manifest.environment === 'offline-synthetic-shell', 'Unexpected candidate identity/environment');
assert(readdirSync('candidate').sort().join(',') === ['candidate-evidence.json', name, name + '.sha256'].sort().join(','), 'Unexpected candidate files');
assert(createHash('sha256').update(readFileSync(`candidate/${name}`)).digest('hex') === manifest.sha256, 'Candidate hash mismatch');
assert(readFileSync(`candidate/${name}.sha256`, 'utf8') === `${manifest.sha256}  ${name}\n`, 'Checksum file mismatch');
const verified = JSON.parse(execFileSync('node', ['scripts/android/verify-apk.mjs', `candidate/${name}`,
    manifest.versionName, String(manifest.versionCode)], { encoding: 'utf8', env: {
        ...process.env, EXPECTED_SOURCE_SHA: manifest.sourceSha, CANDIDATE_RUN_ID: runId,
    } }));
for (const field of ['sha256', 'certificateSha256', 'applicationId', 'versionName', 'versionCode', 'sourceSha', 'buildRunId']) {
    assert(verified[field] === manifest[field], `Verification mismatch: ${field}`);
}
// Refuse duplicate versions or a versionCode older than any published Android APK.
const releases = JSON.parse(gh(['api', '--paginate', '--slurp', `repos/${repo}/releases?per_page=100`])).flat();
const tag = `android-v${manifest.versionName}`;
assert(!releases.some(r => r.tag_name === tag), 'Release already exists; never overwrite');
for (const release of releases.filter(r => r.tag_name.startsWith('android-v'))) {
    const asset = release.assets.find(a => a.name === 'candidate-evidence.json');
    assert(asset, `Missing evidence on existing release ${release.tag_name}`);
    const previous = JSON.parse(gh(['api', '-H', 'Accept: application/octet-stream', `repos/${repo}/releases/assets/${asset.id}`]));
    assert(Number.isSafeInteger(previous.versionCode) && previous.versionCode < manifest.versionCode,
        'Version code must exceed every published Android release');
}
const notes = `# Phemeral ${manifest.versionName}\n\nExperimental first Android foundation build, not yet a messenger.\n\n- One Phemeral app; persistent release certificate.\n- Shared Rust capacity fixture through UniFFI: Alice 2, Bob 1.\n- Android Keystore protected synthetic storage check; backups excluded.\n- No network/camera access, pairing, chat, or real pad material.\n- arm64 Android 9+ required. No Play Store needed.\n\n## Install\nSign into GitHub with repository access, download **${name}**, allow installation from that source, and install. Do not uninstall an existing Phemeral to update it.\n\nLaunch and check that Rust/storage report OK. Tap **Check persistent storage**, close/reopen, and confirm the count remains. Please report your phone model and Android version.\n\nNot independently security reviewed; use harmless test data only. Real pad persistence, QR pairing, relay integration, two-phone physical acceptance and update testing remain future gates.\n\nSource: ${manifest.sourceSha}\nBuild: https://github.com/${repo}/actions/runs/${runId}\nVersion code: ${manifest.versionCode}\nAPK SHA-256: ${manifest.sha256}\nCertificate SHA-256: ${manifest.certificateSha256}\n`;
writeFileSync('candidate-notes.md', notes);
// A draft prevents users seeing a partially uploaded release; one manual publish operation finalizes it.
gh(['release', 'create', tag, '--repo', repo, '--target', manifest.sourceSha, '--draft',
    '--title', `Phemeral for Android ${manifest.versionName}`, '--notes-file', 'candidate-notes.md',
    `candidate/${name}`, `candidate/${name}.sha256`, 'candidate/candidate-evidence.json']);
gh(['release', 'edit', tag, '--repo', repo, '--draft=false', '--latest']);
console.log(gh(['release', 'view', tag, '--repo', repo, '--json', 'url', '--jq', '.url']));
