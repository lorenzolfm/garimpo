{ pkgs, toolchain, ... }:
{
  name = "deny";
  usage = "[args...]";
  help = "check Cargo.lock against RustSec's advisories, the banned crates and the allowed sources";
  tools = [
    toolchain
    pkgs.cargo-deny
    pkgs.coreutils
    pkgs.git
  ];
  text = ''
    for arg in "$@"; do
      case "$arg" in
        --) break ;;
        -h | --help)
          exec cargo deny --locked --workspace check advisories bans sources "$@"
          ;;
      esac
    done

    if [ -n "''${CARGO_HOME:-}" ]; then
      cargo_home="$CARGO_HOME"
    elif [ -n "''${HOME:-}" ]; then
      cargo_home="$HOME/.cargo"
    else
      cargo_home=""
    fi

    clean_broken_advisory_dbs() {
      [ -n "$cargo_home" ] || return 0
      local advisory_dbs="$cargo_home/advisory-dbs"
      [ -d "$advisory_dbs" ] || return 0
      local db
      shopt -s nullglob
      for db in "$advisory_dbs"/*; do
        [ -d "$db" ] || continue
        if ! git -C "$db" rev-parse --verify HEAD >/dev/null 2>&1; then
          rm -rf -- "$db"
        fi
      done
      shopt -u nullglob
    }

    fetch_attempts_max=4
    fetch_timeout_seconds=60
    fetch_backoff_seconds=2
    fetched=0
    for ((attempt = 1; attempt <= fetch_attempts_max; attempt++)); do
      clean_broken_advisory_dbs
      status=0
      timeout --kill-after=5 "$fetch_timeout_seconds" \
        cargo deny --locked --workspace fetch db index || status=$?
      if [ "$status" -eq 0 ]; then
        fetched=1
        break
      fi
      if [ "$status" -eq 130 ] || [ "$status" -eq 143 ]; then
        exit "$status"
      fi
      if [ "$status" -eq 124 ]; then
        printf 'error: fetching the advisory database timed out after %d seconds\n' \
          "$fetch_timeout_seconds" >&2
      fi
      if [ "$attempt" -lt "$fetch_attempts_max" ]; then
        printf 'dev deny: fetch attempt %d/%d failed (exit %d); retrying in %ds\n' \
          "$attempt" "$fetch_attempts_max" "$status" "$fetch_backoff_seconds" >&2
        sleep "$fetch_backoff_seconds"
        fetch_backoff_seconds=$((fetch_backoff_seconds * 2))
      fi
    done

    if [ "$fetched" -ne 1 ]; then
      printf 'dev deny: failed to fetch advisory database and crate index after %d attempts\n' \
        "$fetch_attempts_max" >&2
      exit 1
    fi

    exec cargo deny --locked --workspace --offline check advisories bans sources "$@"
  '';
}
