set -euo pipefail

script="$1"
work="$(mktemp --directory)"
export CALLS="$work/calls" PACKAGE="$work/package"
mkdir --parents "$PACKAGE/bin"
cat >"$PACKAGE/bin/deploy" <<PROGRAM
#!$BASH
echo "ran with \$# arguments and \$SECRET"
PROGRAM
chmod +x "$PACKAGE/bin/deploy"

evaluates="path-info --no-update-lock-file --derivation .#deploy"
builds="build --no-link --print-build-logs --print-out-paths /nix/store/fake.drv^out"

expect() {
  local current="$1" want_status="$2" want_output="$3" want_calls="$4" status=0 output
  shift 4
  : >"$CALLS"
  output="$(env SECRET=secret "$@" 2>"$work/errors")" || status=$?
  if [ "$status" != "$want_status" ] || [ "$output" != "$want_output" ] ||
    [ "$(<"$CALLS")" != "$want_calls" ]; then
    echo "evaluate-first.sh, $current: status $status, output '$output', and these calls:" >&2
    cat "$CALLS" "$work/errors" >&2
    exit 1
  fi
}

both="$evaluates"$'\n'"$builds"
expect "a build runs nothing" 0 "" "$both" bash "$script" build .#deploy
expect "a run" 0 "ran with 0 arguments and secret" "$both" bash "$script" run .#deploy
expect "a failed evaluation" 1 "" "$evaluates" FAIL=path-info bash "$script" run .#deploy
expect "a failed build" 1 "" "$both" FAIL=build bash "$script" run .#deploy
expect "no installable" 2 "" "" bash "$script" run
expect "an unknown mode" 2 "" "" bash "$script" develop .#deploy
expect "nix flags" 2 "" "" bash "$script" run --cores .#deploy

cp "$PACKAGE/bin/deploy" "$PACKAGE/bin/other"
expect "two programs" 1 "" "$both" bash "$script" run .#deploy
