#!/usr/bin/env bash
set -euo pipefail

if [[ ! -v GARIMPO_BASE_SHA ]]; then
  echo "No base commit for protocol and migration comparisons"
  exit 0
fi
base="$(git merge-base HEAD "${GARIMPO_BASE_SHA:?empty comparison base}")"

head="$(git rev-parse HEAD)"
pack="$(mktemp)"
trap 'rm -f -- "$pack"' EXIT
git rev-list --objects --no-walk "$head" "$base" | git pack-objects --stdout > "$pack"

nix build --no-update-lock-file --no-link --print-build-logs --file nix/ci-lint.nix \
  --argstr head "$head" --argstr base "$base" --argstr pack "$pack"
