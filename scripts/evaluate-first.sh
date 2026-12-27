#!/usr/bin/env bash
set -euo pipefail

if [ "$#" -ne 2 ] || [[ "$1" != @(build|run) ]]; then
  echo "usage: evaluate-first.sh build|run <installable>" >&2
  exit 2
fi

derivation="$(nix path-info --no-update-lock-file --derivation "$2")"
package="$(nix build --no-link --print-build-logs --print-out-paths "$derivation^out")"
if [ "$1" = build ]; then
  exit 0
fi

programs=("$package"/bin/*)
if [ "${#programs[@]}" -ne 1 ] || [ ! -x "${programs[0]}" ]; then
  echo "$2 has not one program but: ${programs[*]}" >&2
  exit 1
fi
exec "${programs[0]}"
