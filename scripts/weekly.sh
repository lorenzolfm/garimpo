#!/usr/bin/env bash
set -euo pipefail

export LC_ALL=C TZ=UTC
summary="${GARIMPO_STEP_SUMMARY:-/dev/null}"

due() {
  local id="${GARIMPO_RUN_ID:-}" started day
  if [[ "${GARIMPO_EVENT:-}" != schedule ]]; then
    return 0
  fi
  if [[ ! "$id" =~ ^([0-9a-f]{8})-([0-9a-f]{4})-7 ]]; then
    echo "The run ID '$id' has no date, so this may not be Monday's run: checking anyway"
    return 0
  fi
  started="$((16#${BASH_REMATCH[1]}${BASH_REMATCH[2]} / 1000))"
  printf -v day '%(%A)T' "$started"
  if [[ "$day" != Monday ]]; then
    echo "Not checked: this scheduled run started on a $day, and only Monday's checks this." \
      "A manual run always does." | tee -a "$summary"
    return 1
  fi
}

scan() {
  local attempt attempts=3 status
  for ((attempt = 1; attempt <= attempts; attempt++)); do
    status=0
    dev vulnix || status=$?
    case "$status" in
      0 | 2) return "$status" ;;
    esac
    echo "vulnix failed with $status (attempt $attempt/$attempts)" >&2
    if ((attempt < attempts)); then
      sleep 600
    fi
  done
  return "$status"
}

sweep() {
  local cases="${GARIMPO_INPUT_PROPTEST_CASES:-2048}" seed reproduce status=0
  if [[ ! "$cases" =~ ^[1-9][0-9]{0,9}$ ]] || ((cases < 256 || cases > 2147483647)); then
    echo "proptest_cases must be a whole number from 256 to 2147483647, not '$cases'" >&2
    return 1
  fi
  seed="$(od --address-radix=n --read-bytes=8 --format=u8 /dev/urandom | tr --delete '[:space:]')"
  if [[ ! "$seed" =~ ^[0-9]+$ ]]; then
    echo "/dev/urandom gave no seed: '$seed'" >&2
    return 1
  fi
  reproduce="PROPTEST_RNG_SEED=$seed PROPTEST_CASES=$cases dev test --profile sweep"
  echo "On seed $seed: $reproduce"
  printf 'Property tests on seed %s. To repeat them on this commit, in the dev shell:\n\n    %s\n' \
    "$seed" "$reproduce" >>"$summary"

  nix build --no-update-lock-file --no-link --print-build-logs --impure --expr "
    (builtins.getFlake \"git+file://$PWD\").checks.x86_64-linux.test.overrideAttrs {
      NEXTEST_PROFILE = \"sweep\";
      PROPTEST_CASES = \"$cases\";
      PROPTEST_RNG_SEED = \"$seed\";
    }
  " || status=$?
  if ((status != 0)); then
    echo "Property tests failed on seed $seed: $reproduce" >&2
  fi
  return "$status"
}

case "$#:${1:-}" in
  1:vulnix) check=scan ;;
  1:properties) check=sweep ;;
  *)
    echo "usage: weekly.sh vulnix|properties" >&2
    exit 2
    ;;
esac
if due; then
  "$check"
fi
