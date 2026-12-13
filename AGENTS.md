# Phemeral Chat contributor instructions

- **No debug builds.** Do not build, upload, distribute or recommend debug APKs. For Android verification use Blacksmith/GitHub Actions with `lintRelease`, `testReleaseUnitTest`, unsigned `assembleRelease` and APK inspection in test mode. Never use production services for development or test runs.
- Run Rust and Android checks in CI, not on the shared production host. Test the changed behavior and add regression coverage. Keep secrets, optical frames, names and message contents out of logs and artifacts.
- **Merge tested, working changes into `main`** via pull request once the latest revision passes relevant checks and required reviews. Do not leave a passing change in draft by default. Respect explicit scope limits, branch protections and review requirements. If checks fail or behavior is uncertain, investigate and report blockers rather than bypassing checks.
- A merge is not release approval. Signing, publishing, deploying and physical-device qualification remain separate steps. Report what was actually tested and any outstanding acceptance checks.
