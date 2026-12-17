{ pkgs, postgres }:
{
  directory ? null,
  worktreeBase ? null,
  idleTimeoutSeconds ? 0,
}:
assert (directory == null) != (worktreeBase == null);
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

    take_lock() {
      local identity
      while true; do
        directory="$(postgres-cluster directory)"
        identity="$(stat --format='%d:%i' "$directory")" || continue
        if ! { exec 9> "$directory/lock"; }; then
          [ ! -d "$directory" ] && continue
          exit 1
        fi
        if ! flock --timeout "$lock_wait_seconds_max" 9; then
          echo "another run has held $directory/lock for $lock_wait_seconds_max seconds" >&2
          exit 1
        fi
        [ "$(stat --format='%d:%i' "$directory" 2>/dev/null)" = "$identity" ] && return
        exec 9>&-
      done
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

    reap_when_idle() {
      trap "" HUP
      cd /
      local previous=-1 was_active=0 sessions backends sample delay=1
      local poll_seconds_max=30
      while ! read -r -t "$delay" -u 8; do
        exec 9< "$directory/lock" || exit 0
        if ! flock -n 9; then
          exec 9>&-
          delay=1
          continue
        fi
        pg_ctl status --pgdata="$directory/data" > /dev/null || return 0
        if sample="$(sql "SELECT ($client_backends), sum(sessions) FROM pg_stat_database")"; then
          IFS='|' read -r backends sessions <<< "$sample"
          if (( backends || was_active || sessions != previous + 1 )); then
            SECONDS=0
          elif (( SECONDS >= idle_timeout )); then
            destroy_cluster "$directory"
            return
          fi
          previous=$sessions
          was_active=$backends
        else
          SECONDS=0
        fi
        exec 9>&-
        delay=$((idle_timeout - SECONDS))
        if (( delay > poll_seconds_max )); then delay=$poll_seconds_max; fi
        if (( delay < 1 )); then delay=1; fi
      done
    }

    ensure_reaper() {
      if (( idle_timeout == 0 )); then return; fi
      exec 7> "$directory/reaper.lock"
      if flock -n 7; then
        rm -f "$directory/stop"
        mkfifo "$directory/stop"
        exec 8<> "$directory/stop"
        reap_when_idle </dev/null >/dev/null 2>&1 9>&- &
        echo "$!" > "$directory/reaper.pid"
        exec 8>&-
      fi
      exec 7>&-
    }

    stop_reaper() {
      if [ -p "$1/stop" ]; then
        echo stop 8<> "$1/stop" >&8
        flock --timeout "$lock_wait_seconds_max" "$1/reaper.lock" true
      fi
    }

    destroy_cluster() {
      local removed
      postgres-cluster stop 9>&- || return 1
      removed="$(mktemp -d "$1.removed.XXXXXX")" || return 1
      mv --no-target-directory "$1" "$removed" || return 1
      rm -rf "$removed"
    }

    ${pkgs.lib.optionalString (worktreeBase != null) ''
      sweep_sibling() (
        TEST_PG_DIRECTORY=$1
        [[ "''${1#"$prefix"}" =~ ^[0-9]+$ ]] || exit 0
        identity="$(stat --format='%F %u %a %d:%i' "$1")" || exit 0
        [[ "$identity" = "directory $(id -u) 700 "* ]] || exit 0
        [ -f "$1/worktree" ] || exit 0
        exec 9< "$1/lock" || exit 0
        flock -n 9 || exit 0
        [ "$(stat --format='%F %u %a %d:%i' "$1")" = "$identity" ] || exit 0
        IFS= read -r -d "" checkout < "$1/worktree" || exit 0
        [[ "$checkout" = /* && ! -e "$checkout" ]] || exit 0
        [ "$1" = "$(worktree_directory "$checkout")" ] || exit 0
        stop_reaper "$1" || exit 1
        destroy_cluster "$1"
      )

      sweep_siblings() {
        for sibling in "$prefix"*; do
          if [[ "$sibling" != "$directory" && -d "$sibling" ]]; then
            sweep_sibling "$sibling" || echo "could not clean up $sibling" >&2
          fi
        done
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
        sweep_siblings
      ''}

      rm -rf "$directory"/data.* "$directory"/migrations.*

      : > "$directory/log"

      postgres-cluster start 9>&- > /dev/null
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
      1:ssi-check) ssi_check ;;
      1:remove) remove ;;
      *)
        echo "usage: test-postgres up|ssi-check|remove" >&2
        exit 2
        ;;
    esac
  '';
}
