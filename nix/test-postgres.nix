{ pkgs, postgres }:
{
  directory ? null,
  worktreeBase ? null,
  idleTimeoutSeconds ? 0,
}:
assert pkgs.lib.assertMsg (
  (directory == null) != (worktreeBase == null)
) "testPostgres: set exactly one of directory or worktreeBase";
assert pkgs.lib.assertMsg (
  directory == null || (builtins.isString directory && directory != "")
) "testPostgres: directory must be a non-empty string";
assert pkgs.lib.assertMsg (
  worktreeBase == null || (builtins.isString worktreeBase && worktreeBase != "")
) "testPostgres: worktreeBase must be a non-empty string";
assert pkgs.lib.assertMsg (
  builtins.isInt idleTimeoutSeconds && idleTimeoutSeconds >= 0 && idleTimeoutSeconds <= 999999999
) "testPostgres: idleTimeoutSeconds must be an integer from 0 to 999999999";
pkgs.writeShellApplication {
  name = "test-postgres";
  runtimeInputs = [
    (postgres.cluster {
      directory = ''"$TEST_PG_DIRECTORY"'';
      reach = postgres.socket;
      database = "postgres";
      settings = {
        fsync = "off";
        synchronous_commit = "off";
        full_page_writes = "off";

        max_connections = "8000";

        dynamic_shared_memory_type = "mmap";
      };
    })
    postgres.postgresql
    pkgs.coreutils
    pkgs.diesel-cli
    pkgs.findutils
    pkgs.flock
  ];
  inheritPath = false;
  text = ''
    umask 077

    lock_wait_seconds_max=120

    template_count_max=8

    backend_wait_tenths_max=10

    export PGREQUIREAUTH=none

    export TEST_PG_DIRECTORY
    ${
      if worktreeBase == null then
        "TEST_PG_DIRECTORY=${directory}"
      else
        ''
          prefix="${worktreeBase}/garimpo-test-$(id -u)-"
          worktree_directory() {
            printf '%s%s\n' "$prefix" "$(printf '%s' "$1" | cksum | cut --delimiter=' ' --fields=1)"
          }
          TEST_PG_DIRECTORY="$(worktree_directory "$PWD")"
        ''
    }

    if [[ "$TEST_PG_DIRECTORY" != /* ]]; then
      echo "TEST_PG_DIRECTORY must be an absolute path: $TEST_PG_DIRECTORY" >&2
      exit 2
    fi

    take_lock() {
      local identity attempt attempts_max=8
      for ((attempt = 0; attempt < attempts_max; attempt++)); do
        if ! directory="$(postgres-cluster directory)"; then
          if [ ! -e "$TEST_PG_DIRECTORY" ] && [ ! -L "$TEST_PG_DIRECTORY" ]; then
            continue
          fi
          exit 1
        fi
        identity="$(stat --format='%F %u %a %d:%i' "$directory" 2>/dev/null)" || continue
        [[ "$identity" = "directory $(id -u) 700 "* ]] || continue
        if ! { exec 9>> "$directory/lock"; } 2>/dev/null; then
          if [ ! -d "$directory" ]; then
            continue
          fi
          echo "could not open $directory/lock" >&2
          exit 1
        fi
        if ! flock --timeout "$lock_wait_seconds_max" 9; then
          echo "another run has held $directory/lock for $lock_wait_seconds_max seconds" >&2
          exit 1
        fi
        if [ "$(stat --format='%F %u %a %d:%i' "$directory" 2>/dev/null)" = "$identity" ]; then
          return
        fi
        exec 9>&-
      done
      echo "could not lock a stable test Postgres directory at $TEST_PG_DIRECTORY" >&2
      exit 1
    }

    sql() {
      psql --no-psqlrc --tuples-only --no-align --quiet --set=ON_ERROR_STOP=1 \
        --dbname="$(postgres-cluster url)" --command="$1"
    }

    migrations_copy() {
      copy="$(mktemp -d "$1/migrations.XXXXXX")"
      find migrations -type f ! -name .diesel_lock \
        -exec cp --parents --target-directory="$copy" {} +
    }

    migrations_hash() {
      find migrations -type f -print0 |
        LC_ALL=C sort --zero-terminated |
        xargs --null --no-run-if-empty sha256sum |
        sha256sum |
        cut --characters=1-32
    }

    drop_all_but_newest() {
      sql "SELECT datname FROM pg_database WHERE starts_with(datname::text, '$1')
           ORDER BY oid DESC OFFSET $2" |
        while read -r name; do
          sql "DROP DATABASE $name WITH (FORCE)"
        done
    }

    template_build() {
      building="test_building_$1"
      sql "CREATE DATABASE $building TEMPLATE template0"
      diesel migration run --database-url "$(postgres-cluster url "$building")" \
        --migration-dir "$2" > /dev/null
      sql "ALTER DATABASE $building ALLOW_CONNECTIONS false"
      sql "ALTER DATABASE $building RENAME TO test_template_$1"
    }

    client_backends="SELECT count(*) FROM pg_stat_activity
      WHERE backend_type = 'client backend' AND pid <> pg_backend_pid()"

    detach() {
      ${pkgs.python3}/bin/python3 -IS - "$0" "$@" <<'PYTHON'
    import subprocess
    import sys

    child = subprocess.Popen(
        sys.argv[1:],
        start_new_session=True,
        pass_fds=(7, 8) if sys.argv[2] == "reap" else (),
        stdin=subprocess.DEVNULL,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    print(child.pid)
    PYTHON
    }

    reap_when_idle() {
      trap "" HUP
      local directory_identity="$1"
      [[ "$directory_identity" = "directory $(id -u) 700 "* ]] || return 1
      [[ "$idle_timeout" =~ ^[1-9][0-9]{0,8}$ ]] || return 1
      cd -- "$directory" || return 0
      [ "$(stat --format='%F %u %a %d:%i' .)" = "$directory_identity" ] || return 0

      local checkpoint=reaper.idle since expected=""
      local sessions pg_sessions datid_sum sample current_identity
      local delay=1 poll_seconds_max=30 read_status=0
      local sample_query="SELECT ($client_backends), sum(sessions),
        (SELECT sessions FROM pg_stat_database WHERE datname = 'postgres'),
        sum(datid::bigint) FROM pg_stat_database"
      SECONDS=0
      if [ -f "$checkpoint" ] && read -r since expected < "$checkpoint" \
        && [[ "$since" =~ ^[1-9][0-9]{0,9}$ ]] && (( since <= EPOCHSECONDS )); then
        SECONDS=$((EPOCHSECONDS - since))
      else
        expected=""
      fi
      while true; do
        read_status=0
        read -r -t "$delay" -u 8 || read_status=$?
        if (( read_status <= 128 )); then
          return 0
        fi
        exec 9< lock || exit 0
        exec 6< runs.lock || exit 0
        if ! flock --nonblock 9 || ! flock --nonblock 6; then
          exec 6>&-
          exec 9>&-
          rm -f "$checkpoint"
          SECONDS=0
          delay=1
          continue
        fi
        current_identity="$(stat --format='%F %u %a %d:%i' "$directory" 2>/dev/null)" || return 0
        if [ "$current_identity" != "$directory_identity" ]; then
          return 0
        fi
        pg_ctl status --pgdata="$directory/data" > /dev/null || return 0
        if sample="$(sql "$sample_query")" && [[ "$sample" =~ ^0([|][0-9]+){3}$ ]]; then
          if [ "$sample" != "$expected" ]; then
            SECONDS=0
          elif (( SECONDS >= idle_timeout )); then
            if destroy_cluster "$directory"; then
              return 0
            fi
            SECONDS=0
          fi
          IFS='|' read -r _ sessions pg_sessions datid_sum <<< "$sample"
          expected="0|$((sessions + 1))|$((pg_sessions + 1))|$datid_sum"
          printf '%s %s\n' "$((EPOCHSECONDS - SECONDS))" "$expected" > "$checkpoint"
        else
          expected=""
          rm -f "$checkpoint"
          SECONDS=0
        fi
        exec 6>&-
        exec 9>&-
        delay=$((idle_timeout - SECONDS))
        if (( delay > poll_seconds_max )); then delay=$poll_seconds_max; fi
        if (( delay < 1 )); then delay=1; fi
      done
    }

    ensure_reaper() {
      rm -f "$directory/reaper.idle"
      if (( idle_timeout == 0 )); then
        stop_reaper "$directory"
        rm -f "$directory/reaper.pid" "$directory/reaper.timeout" "$directory/stop"
        return 0
      fi
      local directory_identity current_timeout=""
      directory_identity="$(stat --format='%F %u %a %d:%i' "$directory")"
      if [[ "$directory_identity" != "directory $(id -u) 700 "* ]]; then
        echo "unexpected directory identity for reaper: $directory_identity" >&2
        exit 1
      fi
      exec 7> "$directory/reaper.lock"
      if ! flock --nonblock 7; then
        exec 7>&-
        if [ -f "$directory/reaper.timeout" ]; then
          IFS= read -r current_timeout < "$directory/reaper.timeout" || current_timeout=""
        fi
        if [ "$current_timeout" = "$idle_timeout" ]; then
          return 0
        fi
        stop_reaper "$directory"
        exec 7> "$directory/reaper.lock"
        if ! flock --nonblock 7; then
          echo "reaper lock for $directory stayed busy after stop" >&2
          exit 1
        fi
      fi
      printf '%s\n' "$idle_timeout" > "$directory/reaper.timeout"
      start_reaper "$directory" "$directory_identity" "$idle_timeout"
    }

    start_reaper() {
      local directory="$1" directory_identity="$2" idle_timeout="$3"
      rm -f "$directory/stop" "$directory/reaper.pid"
      mkfifo "$directory/stop"
      exec 8<> "$directory/stop"
      detach reap "$directory" "$directory_identity" "$idle_timeout" > "$directory/reaper.pid"
      exec 8>&-
      exec 7>&-
    }

    stop_reaper() {
      if [ -p "$1/stop" ]; then
        echo stop 8<> "$1/stop" >&8
        if ! flock --timeout "$lock_wait_seconds_max" "$1/reaper.lock" true; then
          echo "reaper for $1 did not stop within $lock_wait_seconds_max seconds" >&2
          return 1
        fi
      fi
    }

    destroy_cluster() {
      local removed
      if [ -z "$1" ]; then
        return 1
      fi
      if [ "$(stat --format='%F %u %a' "$1" 2>/dev/null)" != "directory $(id -u) 700" ]; then
        return 1
      fi
      TEST_PG_DIRECTORY="$1" postgres-cluster stop 6>&- 7>&- 8>&- 9>&- || return 1
      removed="$(mktemp --directory "$1.removed.XXXXXX")" || return 1
      if ! mv --no-target-directory "$1" "$removed"; then
        rmdir "$removed" 2>/dev/null || true
        return 1
      fi
      rm -rf "$removed"
    }

    ${pkgs.lib.optionalString (worktreeBase != null) ''
      sweep_sibling() {
        [[ "''${1#"$prefix"}" =~ ^[0-9]+$ ]] || exit 0
        identity="$(stat --format='%F %u %a %d:%i' "$1" 2>/dev/null)" || exit 0
        [[ "$identity" = "directory $(id -u) 700 "* ]] || exit 0
        [ -f "$1/worktree" ] || exit 0
        [ -f "$1/lock" ] || exit 0
        { exec 9< "$1/lock"; } 2>/dev/null || exit 0
        flock --nonblock 9 || exit 0
        [ "$(stat --format='%F %u %a %d:%i' "$1" 2>/dev/null)" = "$identity" ] || exit 0
        { IFS= read -r -d "" checkout < "$1/worktree"; } 2>/dev/null || exit 0
        [[ "$checkout" = /* ]] || exit 0
        [ "$1" = "$(worktree_directory "$checkout")" ] || exit 0
        if [ -f "$1/runs.lock" ]; then
          { exec 6< "$1/runs.lock"; } 2>/dev/null || exit 0
          flock --nonblock 6 || exit 0
        fi
        if [ ! -e "$checkout" ]; then
          if [ -p "$1/stop" ]; then
            printf 'stop\n' | dd of="$1/stop" oflag=nonblock status=none || true
          fi
          destroy_cluster "$1"
          return
        fi
        [ -f "$1/runs.lock" ] && [ -f "$1/reaper.timeout" ] || exit 0
        [ -f "$1/reaper.lock" ] || exit 0
        if [ -e "$1/reaper.idle" ] && [ ! -f "$1/reaper.idle" ]; then exit 0; fi
        exec 7< "$1/reaper.lock" || exit 0
        flock --nonblock 7 || exit 0
        IFS= read -r sibling_timeout < "$1/reaper.timeout" || exit 0
        [[ "$sibling_timeout" =~ ^[1-9][0-9]{0,8}$ ]] || exit 0
        start_reaper "$1" "$identity" "$sibling_timeout"
      }

      sweep_siblings() {
        local swept=0 sweep_siblings_max=64
        for sibling in "$prefix"*; do
          if [[ "$sibling" != "$directory" && ! -L "$sibling" ]] \
            && [ -d "$sibling" ] && [ -O "$sibling" ]; then
            sweep_sibling "$sibling" &
            swept=$((swept + 1))
            if (( swept >= sweep_siblings_max )); then
              break
            fi
          fi
        done
        wait
      }
    ''}

    up() {
      idle_timeout="''${GARIMPO_TEST_POSTGRES_IDLE_SECONDS:-${toString idleTimeoutSeconds}}"
      if [[ ! "$idle_timeout" =~ ^(0|[1-9][0-9]{0,8})$ ]]; then
        echo "invalid test Postgres idle timeout: $idle_timeout" >&2
        exit 2
      fi
      take_lock
      ${pkgs.lib.optionalString (worktreeBase != null) ''
        printf '%s\0' "$PWD" > "$directory/worktree"
        detach sweep > /dev/null || echo "could not start sibling cleanup" >&2
      ''}

      rm -rf "$directory"/data.* "$directory"/migrations.*

      : >> "$directory/runs.lock"
      : > "$directory/log"

      postgres-cluster start 6>&- 9>&- > /dev/null
      ensure_reaper

      drop_all_but_newest test_building_ 0

      migrations_copy "$directory"

      hash="$(cd "$copy" && migrations_hash)"
      if [[ ! "$hash" =~ ^[0-9a-f]{32}$ ]]; then
        echo "the hash of migrations/ is '$hash', where database::testing takes 32 hex digits" >&2
        exit 1
      fi
      exists="$(sql "SELECT 1 FROM pg_database WHERE datname = 'test_template_$hash'")"
      if [ "$exists" != 1 ]; then
        template_build "$hash" "$copy/migrations"
        drop_all_but_newest test_template_ "$template_count_max"
      fi
      rm -rf "$copy"

      postgres-cluster url "test_template_$hash"
    }

    ssi_check() {
      take_lock
      for ((tenth = 0; tenth < backend_wait_tenths_max; tenth++)); do
        backends="$(sql "$client_backends")"
        if [ "$backends" = 0 ]; then
          break
        fi
        sleep 0.1
      done

      used="$(sql "SELECT blks_zeroed + blks_hit + blks_read + blks_written
                   FROM pg_stat_slru WHERE name = 'serializable'")"
      if [ -z "$used" ]; then
        echo "pg_stat_slru has no row named serializable, so nothing can see SSI run out" >&2
        exit 1
      fi
      if [ "$used" != 0 ]; then
        sql "SELECT pg_stat_reset_slru('serializable')" > /dev/null
        echo "SSI's bookkeeping ran out since the last check, so a test can have failed" >&2
        echo "because of another's. Raise max_connections in nix/test-postgres.nix, or find" >&2
        echo "what holds a serializable transaction open while the others commit." >&2
        exit 1
      fi
    }

    remove() {
      take_lock
      stop_reaper "$directory"
      postgres-cluster stop 9>&-
      if [ -d "$directory/data" ]; then
        mv --no-target-directory "$directory/data" "$directory/data.removed"
      fi
      find "$directory" -mindepth 1 -maxdepth 1 ! -name lock -exec rm -rf {} +
    }

    case "$#:$*" in
      1:up) up ;;
      4:reap\ *)
        directory="$2"
        TEST_PG_DIRECTORY="$directory"
        idle_timeout="$4"
        reap_when_idle "$3"
        ;;
      ${pkgs.lib.optionalString (worktreeBase != null) ''
        1:sweep)
          directory="$TEST_PG_DIRECTORY"
          cd /
          sweep_siblings
          ;;
      ''}
      1:run-lock) printf '%s\n' "$TEST_PG_DIRECTORY/runs.lock" ;;
      1:ssi-check) ssi_check ;;
      1:remove) remove ;;
      *)
        echo "usage: test-postgres up|run-lock|ssi-check|remove" >&2
        exit 2
        ;;
    esac
  '';
}
