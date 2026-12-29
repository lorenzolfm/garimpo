{
  pkgs,
  buildTools,
  clippyRun,
  clippyFuzzRun,
  clippyGated,
  clippyIsolatedWorkersMax,
  parallelIsolatedCrates,
  sharedIsolatedCrates,
  ...
}:
assert pkgs.lib.assertMsg (
  builtins.isInt clippyIsolatedWorkersMax && clippyIsolatedWorkersMax >= 1
) "clippyIsolatedWorkersMax must be a positive integer";
{
  name = "clippy";
  usage = "[args...]";
  help = "cargo clippy over every target, warnings denied";
  tools = buildTools ++ [
    pkgs.git
    pkgs.gnugrep
    pkgs.jq
  ];
  text = ''
    clippy_log=""
    worker_root=""
    worker_jobs=""

    ${import ../../side-by-side.nix}

    cleanup() {
      local pid
      stop_the_rest
      for pid in "''${pids[@]}"; do
        wait "$pid" 2>/dev/null || true
      done
      if [ -n "$clippy_log" ]; then
        rm -f -- "$clippy_log"
      fi
      if [ -n "$worker_root" ]; then
        rm -rf -- "$worker_root"
      fi
    }
    trap cleanup EXIT

    diagnostic_width=()
    if [ -t 2 ]; then
      if [ -z "''${NO_COLOR:-}" ]; then
        export CARGO_TERM_COLOR="''${CARGO_TERM_COLOR:-always}"
      fi
      columns="$(stty size <&2 | cut --delimiter=' ' --fields=2)" || columns=""
      case "$columns" in
        "" | 0 | *[!0-9]*) ;;
        *)
          export CARGO_TERM_PROGRESS_WHEN="''${CARGO_TERM_PROGRESS_WHEN:-always}"
          export CARGO_TERM_PROGRESS_WIDTH="''${CARGO_TERM_PROGRESS_WIDTH:-$columns}"
          diagnostic_width=(--diagnostic-width="$columns")
          ;;
      esac
    fi

    clippy() {
      cargo clippy --locked --release ${clippyRun} "$@" -- -D warnings "''${diagnostic_width[@]}"
    }

    clippy_isolated() {
      cargo clippy --locked --release -p "$1" --lib -- -D warnings "''${diagnostic_width[@]}"
    }

    clippy_fuzz() {
      cargo clippy --locked --release ${clippyFuzzRun} -- -D warnings "''${diagnostic_width[@]}"
    }

    clone_target() {
      if [ "$#" -ne 2 ]; then
        echo "clone_target requires source and target directories" >&2
        exit 1
      fi
      local source_dir="$1"
      local target_dir="$2"
      if [ ! -d "$source_dir" ]; then
        echo "clone_target source_dir '$source_dir' is not a directory" >&2
        exit 1
      fi
      local entry name
      mkdir -- "$target_dir"
      shopt -s dotglob nullglob
      for entry in "$source_dir"/*; do
        name="$(basename -- "$entry")"
        case "$name" in
          .clippy-isolated.*) continue ;;
        esac
        cp --archive --reflink=always -- "$entry" "$target_dir/"
      done
      shopt -u dotglob nullglob
    }

    run_worker() {
      if [ "$#" -lt 2 ]; then
        echo "run_worker requires a target_dir and at least one crate" >&2
        exit 1
      fi
      local target_dir="$1"
      shift
      if [ ! -d "$target_dir" ]; then
        echo "run_worker target_dir '$target_dir' is not a directory" >&2
        exit 1
      fi
      if [[ ! "$worker_jobs" =~ ^[1-9][0-9]*$ ]]; then
        echo "run_worker worker_jobs is not a positive integer: '$worker_jobs'" >&2
        exit 1
      fi
      local crate
      clippy_log=""
      trap 'if [ -n "''${clippy_log:-}" ]; then rm -f -- "$clippy_log"; fi' EXIT
      export CARGO_TARGET_DIR="$target_dir"
      export CARGO_BUILD_JOBS="$worker_jobs"
      export CARGO_TERM_PROGRESS_WHEN=never
      for crate in "$@"; do
        ${clippyGated ''clippy_isolated "$crate"''}
      done
    }

    ${clippyGated ''clippy "$@"''}

    if [ "$#" -eq 0 ]; then
      ${clippyGated "clippy_fuzz"}

      shared_crates=(${pkgs.lib.escapeShellArgs sharedIsolatedCrates})
      parallel_crates=(${pkgs.lib.escapeShellArgs parallelIsolatedCrates})
      shared_count="''${#shared_crates[@]}"
      parallel_count="''${#parallel_crates[@]}"
      total_count=$((shared_count + parallel_count))
      if [ "$total_count" -lt 1 ]; then
        echo "dev clippy has no isolated crates to check" >&2
        exit 1
      fi

      cpus="$(nproc)"
      if [[ ! "$cpus" =~ ^[1-9][0-9]*$ ]]; then
        echo "nproc returned a non-positive CPU count: '$cpus'" >&2
        exit 1
      fi

      job_budget="$cpus"
      if [ -n "''${CARGO_BUILD_JOBS:-}" ]; then
        if [[ ! "$CARGO_BUILD_JOBS" =~ ^[1-9][0-9]*$ ]]; then
          echo "CARGO_BUILD_JOBS is not a positive integer: '$CARGO_BUILD_JOBS'" >&2
          exit 1
        fi
        job_budget="$CARGO_BUILD_JOBS"
      fi

      export CARGO_BUILD_JOBS="$job_budget"
      if [ "$shared_count" -gt 0 ]; then
        for crate in "''${shared_crates[@]}"; do
          ${clippyGated ''clippy_isolated "$crate"''}
        done
      fi

      if [ "$parallel_count" -gt 0 ]; then
        workers_max=${toString clippyIsolatedWorkersMax}
        worker_count="$job_budget"
        if [ "$worker_count" -gt "$workers_max" ]; then
          worker_count="$workers_max"
        fi
        if [ "$worker_count" -gt "$parallel_count" ]; then
          worker_count="$parallel_count"
        fi
        worker_jobs=$((job_budget / worker_count))

        if [ "$worker_count" -lt 1 ]; then
          echo "worker_count ($worker_count) must be at least 1" >&2
          exit 1
        fi
        if [ "$worker_count" -gt "$workers_max" ]; then
          echo "worker_count ($worker_count) exceeds workers_max ($workers_max)" >&2
          exit 1
        fi
        if [ "$worker_count" -gt "$parallel_count" ]; then
          echo "worker_count ($worker_count) exceeds parallel_count ($parallel_count)" >&2
          exit 1
        fi
        if [ "$worker_count" -gt "$job_budget" ]; then
          echo "worker_count ($worker_count) exceeds job_budget ($job_budget)" >&2
          exit 1
        fi
        if [ "$worker_jobs" -lt 1 ]; then
          echo "worker_jobs ($worker_jobs) must be at least 1" >&2
          exit 1
        fi
        if [ $((worker_count * worker_jobs)) -gt "$job_budget" ]; then
          echo "worker_count * worker_jobs exceeds job_budget ($job_budget)" >&2
          exit 1
        fi

        raw_target="$(
          cargo metadata --locked --no-deps --format-version 1 |
            jq --raw-output '.target_directory // ""'
        )"
        base_target=""
        if [ -n "$raw_target" ] && [ -d "$raw_target" ]; then
          base_target="$(realpath --canonicalize-existing -- "$raw_target")"
        fi

        if [ "$worker_count" -gt 1 ] && [ -n "$base_target" ]; then
          if worker_root="$(
            mktemp --directory --tmpdir="$base_target" .clippy-isolated.XXXXXX 2>/dev/null
          )"; then
            if [ -s "$base_target/CACHEDIR.TAG" ]; then
              probe_source="$base_target/CACHEDIR.TAG"
            else
              probe_source="$worker_root/probe-source"
              printf 'x\n' > "$probe_source"
            fi
            if cp --reflink=always -- "$probe_source" "$worker_root/probe-target" 2>/dev/null; then
              rm -f -- "$worker_root/probe-source" "$worker_root/probe-target"
            else
              rm -rf -- "$worker_root"
              worker_root=""
            fi
          else
            worker_root=""
          fi
        fi

        if [ -n "$worker_root" ]; then
          for ((worker_index = 1; worker_index < worker_count; worker_index++)); do
            clone_target "$base_target" "$worker_root/target-$worker_index"
          done

          dispatched_crate_count=0
          for ((worker_index = 0; worker_index < worker_count; worker_index++)); do
            shard=()
            crate_index="$worker_index"
            while [ "$crate_index" -lt "$parallel_count" ]; do
              shard+=("''${parallel_crates[crate_index]}")
              crate_index=$((crate_index + worker_count))
            done
            if [ "''${#shard[@]}" -lt 1 ]; then
              echo "worker-$worker_index received an empty crate shard" >&2
              exit 1
            fi
            dispatched_crate_count=$((dispatched_crate_count + ''${#shard[@]}))
            if [ "$worker_index" -eq 0 ]; then
              target_dir="$base_target"
            else
              target_dir="$worker_root/target-$worker_index"
            fi
            start "worker-$worker_index" run_worker "$target_dir" "''${shard[@]}"
          done

          if [ "$dispatched_crate_count" -ne "$parallel_count" ]; then
            echo "dispatched $dispatched_crate_count crates, expected $parallel_count" >&2
            exit 1
          fi

          finish "these clippyIsolated workers failed"
        else
          for crate in "''${parallel_crates[@]}"; do
            ${clippyGated ''clippy_isolated "$crate"''}
          done
        fi
      fi
    fi
  '';
}
