#!/usr/bin/env bash
set -euo pipefail
shopt -s inherit_errexit

root="${GARIMPO_FILTERS_ROOT:-}"

number_in() {
  local file="$1" wanted="${2:-}" key value
  if [ ! -r "$file" ]; then
    return 0
  fi
  while read -r key value _; do
    if [ -z "$wanted" ]; then
      value="$key"
    elif [ "$key" != "$wanted" ]; then
      continue
    fi
    if [[ "$value" =~ ^[0-9]+$ ]]; then
      echo "$value"
    fi
    return 0
  done <"$file"
}

available_kib() {
  local depth_max=32 available group="" line depth directory used cached limit file free
  available="$(number_in "$root/proc/meminfo" MemAvailable:)"
  available="${available:-0}"

  if [ -r "$root/proc/self/cgroup" ]; then
    while read -r line; do
      if [[ "$line" == 0::/* ]]; then
        group="${line#0::}"
      fi
    done <"$root/proc/self/cgroup"
  fi
  group="${group%/}"

  for ((depth = 0; depth < depth_max; depth++)); do
    directory="$root/sys/fs/cgroup$group"
    used="$(number_in "$directory/memory.current")"
    cached="$(number_in "$directory/memory.stat" inactive_file)"
    for file in memory.high memory.max; do
      limit="$(number_in "$directory/$file")"
      if [ -n "$limit" ] && [ -n "$used" ]; then
        free="$(((limit - used + ${cached:-0}) / 1024))"
        available="$((free < available ? free : available))"
      fi
    done
    if [ -z "$group" ]; then
      break
    fi
    group="${group%/*}"
  done
  echo "$available"
}

jobs_that_fit() {
  local jobs_min=2 jobs_max=8 kib_per_job=$((8 * 1024 * 1024)) cpus available jobs
  cpus="$(nproc 2>/dev/null || true)"
  if [[ ! "$cpus" =~ ^[1-9][0-9]*$ ]]; then
    cpus="$jobs_min"
  fi
  available="$(available_kib)"
  jobs="$((available / kib_per_job))"
  jobs="$((cpus < jobs ? cpus : jobs))"
  jobs="$((jobs < jobs_max ? jobs : jobs_max))"
  echo "$((jobs > jobs_min ? jobs : jobs_min))"
}

if [[ -v GARIMPO_FILTERS_MAX_JOBS && ! "$GARIMPO_FILTERS_MAX_JOBS" =~ ^[1-9][0-9]*$ ]]; then
  echo "filters.sh: GARIMPO_FILTERS_MAX_JOBS must be a positive integer, got:" \
    "'$GARIMPO_FILTERS_MAX_JOBS'" >&2
  exit 1
fi

targets=(
  .#lib.jobsIgnoreCommit.x86_64-linux.vmTests.quickstart
  .#lib.jobsIgnoreCommit.x86_64-linux.vmTests.worker
  .#lib.oneJobPerBuild.x86_64-linux
  .#lib.filters.x86_64-linux
)

output="$(nix path-info --no-update-lock-file --derivation "${targets[@]}")"
mapfile -t derivations <<<"$output"
if [ "${#derivations[@]}" -ne "${#targets[@]}" ]; then
  echo "filters.sh: ${#targets[@]} targets, but nix path-info returned: '$output'" >&2
  exit 1
fi

max_jobs="${GARIMPO_FILTERS_MAX_JOBS:-$(jobs_that_fit)}"
nix build --no-link --print-build-logs --max-jobs "$max_jobs" "${derivations[@]/%/^out}"
