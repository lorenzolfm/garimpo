{
  pkgs,
  buildTools,
  clippyRun,
  clippyFuzzRun,
  clippyGated,
  isolatedCrates,
  ...
}:
{
  name = "clippy";
  usage = "[args...]";
  help = "cargo clippy over every target, warnings denied";
  tools = buildTools ++ [
    pkgs.git
    pkgs.gnugrep
  ];
  text = ''
    clippy_log=""
    worker_root=""
    cleanup() {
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

    ${clippyGated ''clippy "$@"''}

    if [ "$#" -eq 0 ]; then
      ${clippyGated "clippy_fuzz"}

      crates=(${pkgs.lib.escapeShellArgs isolatedCrates})
      crate_count="''${#crates[@]}"
      cpus="$(nproc)"
      if [[ ! "$cpus" =~ ^[1-9][0-9]*$ ]]; then
        cpus=1
      fi
      workers="$cpus"
      if [ "$workers" -gt 4 ]; then
        workers=4
      fi
      if [ "$workers" -gt "$crate_count" ]; then
        workers="$crate_count"
      fi
      worker_jobs=$((cpus / workers))
      if [ "$worker_jobs" -lt 1 ]; then
        worker_jobs=1
      fi

      base_target="''${CARGO_TARGET_DIR:-target}"
      use_parallel=false
      if [ "$workers" -gt 1 ] && [ -d "$base_target" ]; then
        target_parent="$(dirname -- "$base_target")"
        worker_root="$(mktemp --directory --tmpdir="$target_parent" .clippy-isolated.XXXXXX)"
        if [ -s "$base_target/CACHEDIR.TAG" ]; then
          probe_src="$base_target/CACHEDIR.TAG"
        else
          probe_src="$worker_root/probe-src"
          printf 'x\n' > "$probe_src"
        fi
        if cp --reflink=always -- "$probe_src" "$worker_root/probe-dst" 2>/dev/null; then
          rm -f -- "$worker_root/probe-src" "$worker_root/probe-dst"
          use_parallel=true
        else
          rm -rf -- "$worker_root"
          worker_root=""
        fi
      fi

      if [ "$use_parallel" = true ]; then
        (
          ${import ../../side-by-side.nix}

          for ((i = 1; i < workers; i++)); do
            cp --archive --reflink=always -- "$base_target" "$worker_root/target-$i"
          done

          run_worker() {
            local target_dir="$1"
            shift
            local crate
            trap 'if [ -n "''${clippy_log:-}" ]; then rm -f -- "$clippy_log"; fi' EXIT
            export CARGO_TARGET_DIR="$target_dir"
            export CARGO_BUILD_JOBS="$worker_jobs"
            for crate in "$@"; do
              ${clippyGated ''clippy_isolated "$crate"''}
            done
          }

          for ((i = 0; i < workers; i++)); do
            shard=()
            for ((j = i; j < crate_count; j += workers)); do
              shard+=("''${crates[j]}")
            done
            if [ "$i" -eq 0 ]; then
              target_dir="$base_target"
            else
              target_dir="$worker_root/target-$i"
            fi
            start "worker-$i" run_worker "$target_dir" "''${shard[@]}"
          done

          finish "these clippyIsolated workers failed"
        )
      else
        for crate in "''${crates[@]}"; do
          ${clippyGated ''clippy_isolated "$crate"''}
        done
      fi
    fi
  '';
}
