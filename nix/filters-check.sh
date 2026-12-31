set -euo pipefail

script="$1"
work="$(mktemp --directory)"
trap 'rm -rf -- "$work"' EXIT

bin="$work/bin"
mkdir --parents "$bin"
calls="$work/calls"
meminfo="$work/meminfo"

cat >"$bin/nix" <<'FAKE_NIX'
#!/usr/bin/env bash
set -euo pipefail
printf '%s\n' "$*" >>"$CALLS"
if [ "$1" = "${FAIL:-}" ]; then
  echo "refused: $1" >&2
  exit 1
fi
case "$1" in
  path-info)
    if [ -n "${EMPTY_PATH_INFO:-}" ]; then
      exit 0
    fi
    cat <<'DRVS'
/nix/store/aaa-quickstart-vm-tests-ignore-commit.drv
/nix/store/bbb-worker-vm-tests-ignore-commit.drv
/nix/store/ccc-one-job-per-build.drv
/nix/store/ddd-garimpo-checks-without-a-part.drv
DRVS
    ;;
  build) ;;
  *)
    echo "unexpected nix subcommand: $1" >&2
    exit 99
    ;;
esac
FAKE_NIX

cat >"$bin/nproc" <<'FAKE_NPROC'
#!/usr/bin/env bash
set -euo pipefail
if [ -n "${FAIL_NPROC:-}" ]; then
  exit 1
fi
echo "${FAKE_CPUS:-4}"
FAKE_NPROC

chmod +x "$bin/nix" "$bin/nproc"

eval_call="path-info --no-update-lock-file --derivation"
eval_call+=" .#lib.jobsIgnoreCommit.x86_64-linux.vmTests.quickstart"
eval_call+=" .#lib.jobsIgnoreCommit.x86_64-linux.vmTests.worker"
eval_call+=" .#lib.oneJobPerBuild.x86_64-linux"
eval_call+=" .#lib.filters.x86_64-linux"

build_call() {
  local jobs="$1"
  local line="build --no-link --print-build-logs --max-jobs $jobs"
  line+=" /nix/store/aaa-quickstart-vm-tests-ignore-commit.drv^out"
  line+=" /nix/store/bbb-worker-vm-tests-ignore-commit.drv^out"
  line+=" /nix/store/ccc-one-job-per-build.drv^out"
  line+=" /nix/store/ddd-garimpo-checks-without-a-part.drv^out"
  printf '%s' "$line"
}

write_meminfo() {
  local available_gib="$1" total_gib="${2:-$1}"
  : >"$meminfo"
  if [ "$total_gib" != none ]; then
    printf 'MemTotal:       %d kB\n' "$((total_gib * 1024 * 1024))" >>"$meminfo"
  fi
  if [ "$available_gib" != none ]; then
    printf 'MemAvailable:   %d kB\n' "$((available_gib * 1024 * 1024))" >>"$meminfo"
  fi
}

expect_ok() {
  local name="$1" want_jobs="$2" cpus="$3" avail_gib="$4" total_gib="$5"
  shift 5
  write_meminfo "$avail_gib" "$total_gib"
  : >"$calls"
  local status=0 want_calls
  want_calls="$eval_call"$'\n'"$(build_call "$want_jobs")"
  env -u GARIMPO_FILTERS_MAX_JOBS PATH="$bin:$PATH" CALLS="$calls" \
    FAKE_CPUS="$cpus" GARIMPO_FILTERS_MEMINFO="$meminfo" "$@" \
    bash "$script" >"$work/out" 2>"$work/err" || status=$?
  if [ "$status" -ne 0 ] || [ "$(<"$calls")" != "$want_calls" ]; then
    echo "filters.sh, $name: status $status, calls:" >&2
    cat "$calls" >&2
    echo "expected:" >&2
    printf '%s\n' "$want_calls" >&2
    cat "$work/out" "$work/err" >&2
    exit 1
  fi
  if grep --quiet -- '--cores' "$calls"; then
    echo "filters.sh, $name: unexpectedly passed --cores" >&2
    exit 1
  fi
}

expect_fail() {
  local name="$1" want_calls="$2"
  shift 2
  write_meminfo 32 32
  : >"$calls"
  local status=0
  env -u GARIMPO_FILTERS_MAX_JOBS PATH="$bin:$PATH" CALLS="$calls" \
    FAKE_CPUS=16 GARIMPO_FILTERS_MEMINFO="$meminfo" "$@" \
    bash "$script" >"$work/out" 2>"$work/err" || status=$?
  if [ "$status" -eq 0 ] || [ "$(<"$calls")" != "$want_calls" ] || [ ! -s "$work/err" ]; then
    echo "filters.sh, $name: status $status, calls:" >&2
    cat "$calls" >&2
    echo "stderr:" >&2
    cat "$work/err" >&2
    exit 1
  fi
}

expect_ok "small host clamps to 2" 2 1 4 4
expect_ok "4 cpus 8 GiB clamps to 2" 2 4 8 8
expect_ok "8 cpus 24 GiB picks 3" 3 8 24 32
expect_ok "16 cpus 32 GiB picks 4" 4 16 32 64
expect_ok "4 cpus 64 GiB capped by cpus at 4" 4 4 64 64
expect_ok "16 cpus 64 GiB picks 8" 8 16 64 64
expect_ok "32 cpus 128 GiB clamps to 8" 8 32 128 128
expect_ok "falls back to MemTotal when MemAvailable absent" 4 16 none 32
expect_ok "missing meminfo falls back to 2" 2 16 64 64 GARIMPO_FILTERS_MEMINFO="$work/no-such-file"
expect_ok "failed nproc falls back to 2" 2 16 64 64 FAIL_NPROC=1

expect_ok "override below min" 1 16 64 64 GARIMPO_FILTERS_MAX_JOBS=1
expect_ok "override mid range" 6 4 8 8 GARIMPO_FILTERS_MAX_JOBS=6
expect_ok "override above max" 12 4 8 8 GARIMPO_FILTERS_MAX_JOBS=12

for bad in "" 0 02 -1 1.5 abc "2;true" " 4"; do
  expect_fail "invalid override '$bad'" "" GARIMPO_FILTERS_MAX_JOBS="$bad"
done

expect_fail "failed path-info stops before build" "$eval_call" FAIL=path-info
expect_fail "empty path-info stops before build" "$eval_call" EMPTY_PATH_INFO=1
expect_fail "failed build propagates error" "$eval_call"$'\n'"$(build_call 4)" FAIL=build
