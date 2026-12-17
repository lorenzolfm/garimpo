#!/usr/bin/env bash
set -euo pipefail

base=""
case "$1" in
  pull_request)
    base="$(git merge-base HEAD "${GARIMPO_BASE_SHA:?missing pull request target}")"
    ;;
  branch)
    if [[ -v GARIMPO_BASE_SHA ]]; then
      base="$(git rev-parse --verify "${GARIMPO_BASE_SHA:?empty comparison base}^{commit}")"
    fi
    ;;
  *) exit 2 ;;
esac

head="$(git rev-parse HEAD)"
pack="$(mktemp)"
trap 'rm -f -- "$pack"' EXIT
git rev-list --objects --no-walk "$head" ${base:+"$base"} | git pack-objects --stdout > "$pack"

nix build --no-update-lock-file --no-link --print-build-logs --file nix/ci-lint.nix \
  --argstr head "$head" --argstr base "$base" --argstr pack "$pack"
