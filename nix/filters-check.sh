set -euo pipefail

script="$1"
work="$(mktemp --directory)"
trap 'rm -rf -- "$work"' EXIT

bin="$work/bin"
mkdir --parents "$bin"
calls="$work/calls"
root="$work/root"
slice=/garimpo.slice/garimpo-worker.slice
mkdir --parents "$root/proc/self"
gib=$((1024 * 1024 * 1024))

printf '#!%s\n' "$BASH" | tee "$bin/nix" >"$bin/nproc"

cat >>"$bin/nix" <<'FAKE_NIX'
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
DRVS
    if [ -z "${MISSING_DERIVATION:-}" ]; then
      echo /nix/store/ddd-garimpo-checks-without-a-part.drv
    fi
    if [ -n "${GIB_AFTER_EVALUATION:-}" ]; then
      echo "MemAvailable: $((GIB_AFTER_EVALUATION * 1024 * 1024)) kB" \
        >"$GARIMPO_FILTERS_ROOT/proc/meminfo"
    fi
    ;;
  build) ;;
  *)
    echo "unexpected nix subcommand: $1" >&2
    exit 99
    ;;
esac
FAKE_NIX

cat >>"$bin/nproc" <<'FAKE_NPROC'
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

host() {
  local available_gib="$1"
  rm -rf -- "$root/sys"
  echo "0::$slice/garimpo-worker.service" >"$root/proc/self/cgroup"
  printf 'MemTotal: %d kB\nMemAvailable: %d kB\n' \
    "$((128 * 1024 * 1024))" "$((available_gib * 1024 * 1024))" >"$root/proc/meminfo"
}

cgroup() {
  local directory="$root/sys/fs/cgroup$1" high="$2" max="$3" used_gib="$4" cached_gib="$5"
  mkdir --parents "$directory"
  echo "$high" >"$directory/memory.high"
  echo "$max" >"$directory/memory.max"
  echo "$((used_gib * gib))" >"$directory/memory.current"
  printf 'anon 1\ninactive_file %d\n' "$((cached_gib * gib))" >"$directory/memory.stat"
}

expect_ok() {
  local name="$1" want_jobs="$2" cpus="$3"
  shift 3
  : >"$calls"
  local status=0 want_calls
  want_calls="$eval_call"$'\n'"$(build_call "$want_jobs")"
  env -u GARIMPO_FILTERS_MAX_JOBS PATH="$bin:$PATH" CALLS="$calls" \
    FAKE_CPUS="$cpus" GARIMPO_FILTERS_ROOT="$root" "$@" \
    bash "$script" >"$work/out" 2>"$work/err" || status=$?
  if [ "$status" -ne 0 ] || [ "$(<"$calls")" != "$want_calls" ]; then
    echo "filters.sh, $name: status $status, calls:" >&2
    cat "$calls" >&2
    echo "expected:" >&2
    printf '%s\n' "$want_calls" >&2
    cat "$work/out" "$work/err" >&2
    exit 1
  fi
}

expect_fail() {
  local name="$1" want_calls="$2"
  shift 2
  host 32
  : >"$calls"
  local status=0
  env -u GARIMPO_FILTERS_MAX_JOBS PATH="$bin:$PATH" CALLS="$calls" \
    FAKE_CPUS=16 GARIMPO_FILTERS_ROOT="$root" "$@" \
    bash "$script" >"$work/out" 2>"$work/err" || status=$?
  if [ "$status" -eq 0 ] || [ "$(<"$calls")" != "$want_calls" ] || [ ! -s "$work/err" ]; then
    echo "filters.sh, $name: status $status, calls:" >&2
    cat "$calls" >&2
    echo "stderr:" >&2
    cat "$work/err" >&2
    exit 1
  fi
}

host 4
expect_ok "a small host gets the minimum" 2 1
host 24
expect_ok "memory limits the jobs" 3 8
host 64
expect_ok "CPUs limit the jobs" 4 4
expect_ok "as many jobs as fit" 8 16
expect_ok "a failed nproc gets the minimum" 2 16 FAIL_NPROC=1
expect_ok "memory is measured after the evaluation" 3 16 GIB_AFTER_EVALUATION=24
host 128
expect_ok "a large host gets the maximum" 8 32
host 0
expect_ok "no available memory gets the minimum" 2 16
rm "$root/proc/meminfo"
expect_ok "no meminfo gets the minimum" 2 16

host 64
cgroup "$slice/garimpo-worker.service" max max 1 0
expect_ok "a cgroup without a limit" 8 16
cgroup "$slice" "$((40 * gib))" "$((50 * gib))" 8 0
expect_ok "memory.high of a parent" 4 16
cgroup "$slice" max "$((50 * gib))" 10 0
expect_ok "memory.max of a parent" 5 16
cgroup "$slice" "$((40 * gib))" "$((50 * gib))" 40 32
expect_ok "a cgroup's page cache is available" 4 16
cgroup "$slice" "$((40 * gib))" "$((50 * gib))" 45 0
expect_ok "a cgroup over its limit gets the minimum" 2 16
rm "$root/proc/self/cgroup"
expect_ok "no cgroup" 8 16

host 8
expect_ok "an override below the minimum" 1 4 GARIMPO_FILTERS_MAX_JOBS=1
expect_ok "an override above the maximum" 12 4 GARIMPO_FILTERS_MAX_JOBS=12

for bad in "" 0 02 -1 1.5 abc "2;true" " 4"; do
  expect_fail "invalid override '$bad'" "" GARIMPO_FILTERS_MAX_JOBS="$bad"
done

expect_fail "failed path-info stops before build" "$eval_call" FAIL=path-info
expect_fail "empty path-info stops before build" "$eval_call" EMPTY_PATH_INFO=1
expect_fail "a missing derivation stops before build" "$eval_call" MISSING_DERIVATION=1
expect_fail "failed build propagates error" "$eval_call"$'\n'"$(build_call 4)" FAIL=build
