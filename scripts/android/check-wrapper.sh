#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
printf '%s  %s\n' \
  81a82aaea5abcc8ff68b3dfcb58b3c3c429378efd98e7433460610fecd7ae45f \
  clients/android/gradle/wrapper/gradle-wrapper.jar | sha256sum --check --strict
