#!/usr/bin/env bash
set -euo pipefail

build() {
  nix build --no-update-lock-file --no-link --print-build-logs --max-jobs 2 \
    ".#lib.$1.x86_64-linux${2:+.$2}"
}

build jobsIgnoreCommit vmTests.quickstart
build jobsIgnoreCommit vmTests.worker
build oneJobPerBuild
build filters
