#!/usr/bin/env bash
set -euo pipefail

compute_max_jobs() {
  local min_jobs=2 max_jobs=8 kib_per_job=$((8 * 1024 * 1024))
  if [[ -v GARIMPO_FILTERS_MAX_JOBS ]]; then
    if [[ ! "$GARIMPO_FILTERS_MAX_JOBS" =~ ^[1-9][0-9]*$ ]]; then
      echo "filters.sh: GARIMPO_FILTERS_MAX_JOBS must be a positive integer, got:" \
        "'$GARIMPO_FILTERS_MAX_JOBS'" >&2
      return 1
    fi
    echo "$GARIMPO_FILTERS_MAX_JOBS"
    return 0
  fi

  local cpus meminfo_path="${GARIMPO_FILTERS_MEMINFO:-/proc/meminfo}"
  local key value available_kib=0 total_kib=0 mem_jobs jobs
  cpus="$(nproc 2>/dev/null || true)"
  if [[ ! "$cpus" =~ ^[1-9][0-9]*$ ]]; then
    cpus="$min_jobs"
  fi

  if [ -r "$meminfo_path" ]; then
    while read -r key value _; do
      case "$key" in
        MemAvailable:) [[ "$value" =~ ^[0-9]+$ ]] && available_kib="$((10#$value))" ;;
        MemTotal:) [[ "$value" =~ ^[0-9]+$ ]] && total_kib="$((10#$value))" ;;
      esac
    done <"$meminfo_path"
  fi
  if ((available_kib <= 0)); then
    available_kib="$total_kib"
  fi

  mem_jobs="$((available_kib / kib_per_job))"
  jobs="$cpus"
  if ((mem_jobs < jobs)); then
    jobs="$mem_jobs"
  fi
  if ((jobs < min_jobs)); then
    jobs="$min_jobs"
  elif ((jobs > max_jobs)); then
    jobs="$max_jobs"
  fi
  echo "$jobs"
}

max_jobs="$(compute_max_jobs)"

targets=(
  .#lib.jobsIgnoreCommit.x86_64-linux.vmTests.quickstart
  .#lib.jobsIgnoreCommit.x86_64-linux.vmTests.worker
  .#lib.oneJobPerBuild.x86_64-linux
  .#lib.filters.x86_64-linux
)

derivations_output="$(nix path-info --no-update-lock-file --derivation "${targets[@]}")"
if [ -z "$derivations_output" ]; then
  echo "filters.sh: nix path-info returned no derivations" >&2
  exit 1
fi

mapfile -t derivations <<<"$derivations_output"
build_targets=()
for drv in "${derivations[@]}"; do
  if [ -n "$drv" ]; then
    build_targets+=("${drv}^out")
  fi
done
if [ "${#build_targets[@]}" -eq 0 ]; then
  echo "filters.sh: nix path-info returned no derivation paths" >&2
  exit 1
fi

nix build --no-link --print-build-logs --max-jobs "$max_jobs" "${build_targets[@]}"
