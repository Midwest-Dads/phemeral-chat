#!/usr/bin/env node
// Review CI only: this does NOT qualify signing, production use, device acceptance, or publication.
import { inspectApkContent } from './apk-content-policy.mjs';
const [apk, version, code] = process.argv.slice(2);
console.log(JSON.stringify({ ...inspectApkContent(apk, version, code),
    inspectionOnly: true, productionSigningVerified: false, sourceSha: process.env.EXPECTED_SOURCE_SHA || process.env.GITHUB_SHA }, null, 2));
