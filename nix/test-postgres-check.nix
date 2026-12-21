{
  pkgs,
  postgres,
  sandboxTestPostgres,
  onTestPostgres,
  testPostgres,
}:
let
  worktreeTestPostgres = testPostgres {
    worktreeBase = "$NIX_BUILD_TOP";
    idleTimeoutSeconds = 900;
  };
in
pkgs.runCommand "garimpo-test-postgres"
  {
    nativeBuildInputs = [
      postgres.postgresql
      sandboxTestPostgres
      pkgs.python3
      pkgs.flock
    ];

    __darwinAllowLocalNetworking = true;
  }
  ''
    fail() {
      echo "$1" >&2
      exit 1
    }

    expect_failure() {
      reason="$1"
      shift
      if "$@" > /dev/null 2> "$NIX_BUILD_TOP/stderr"; then
        fail "$* passed, where it has to fail and say: $reason"
      fi
      grep --quiet --fixed-strings "$reason" "$NIX_BUILD_TOP/stderr" ||
        fail "$* failed for another reason: $(cat "$NIX_BUILD_TOP/stderr")"
    }

    sql_on() {
      psql --no-psqlrc --tuples-only --no-align --quiet --set=ON_ERROR_STOP=1 \
        --dbname="$server/$1" --command="$2"
    }

    sql() {
      sql_on postgres "$1"
    }

    database_of() {
      name="''${1##*/}"
      printf '%s\n' "''${name%%\?*}"
    }

    oid_of() {
      sql "SELECT oid FROM pg_database WHERE datname = '$(database_of "$1")'"
    }

    count_named() {
      sql "SELECT count(*) FROM pg_database WHERE starts_with(datname::text, '$1')"
    }

    same_migrations_keep_the_template() {
      first_oid="$(oid_of "$first")"
      [ -n "$first_oid" ] || fail "the first up named a database that doesn't exist"
      [ "$(test-postgres up)" = "$first" ] || fail "a second up named another template"
      [ "$(oid_of "$first")" = "$first_oid" ] || fail "a second up built the template again"
    }

    a_template_takes_no_connections() {
      expect_failure "is not currently accepting connections" \
        psql --no-psqlrc --dbname="$first" --command='SELECT 1'
    }

    a_changed_migration_builds_a_new_template() {
      echo 'CREATE TABLE changed (id INT);' >> "$migration/up.sql"
      changed="$(test-postgres up)"
      [ "$changed" != "$first" ] || fail "changing a migration kept the template"
      [ -n "$(oid_of "$first")" ] || fail "changing a migration removed the first template"

      sql "CREATE DATABASE clone_of_changed TEMPLATE $(database_of "$changed")"
      tables="$(sql_on clone_of_changed "SELECT count(*) FROM information_schema.tables
                                         WHERE table_name IN ('first', 'changed')")"
      [ "$tables" = 2 ] || fail "the new template doesn't hold the changed migration"
      sql "DROP DATABASE clone_of_changed"

      mv "$migration" migrations/2000-01-02-000000_first
      migration=migrations/2000-01-02-000000_first
      [ "$(test-postgres up)" != "$changed" ] || fail "renaming a migration kept the template"
    }

    a_template_holds_what_its_name_says() {
      editor=migrations/2000-01-03-000000_editor
      edited=migrations/2000-01-04-000000_edited
      mkdir "$editor" "$edited"
      echo "COPY (SELECT 'CREATE TABLE edited (id INT);')
              TO PROGRAM 'cat >> $NIX_BUILD_TOP/$edited/up.sql';" > "$editor/up.sql"
      echo 'SELECT 1;' > "$editor/down.sql"
      echo 'SELECT 1;' > "$edited/up.sql"
      echo 'DROP TABLE IF EXISTS edited;' > "$edited/down.sql"

      template="$(test-postgres up)"
      sql "CREATE DATABASE clone_of_edited TEMPLATE $(database_of "$template")"
      tables="$(sql_on clone_of_edited "SELECT count(*) FROM information_schema.tables
                                        WHERE table_name = 'edited'")"
      sql "DROP DATABASE clone_of_edited"
      [ "$tables" = 0 ] || fail "a template holds what a migration became during its build"
      [ "$(test-postgres up)" != "$template" ] || fail "an edit during a build kept the template"

      rm -r "$editor" "$edited"
    }

    copies_of_migrations() {
      find "$directory" -mindepth 1 -maxdepth 1 -name 'migrations.*' | wc --lines
    }

    a_failed_build_names_no_template() {
      echo 'NOT SQL;' > "$migration/up.sql"
      expect_failure "syntax error" test-postgres up
      [ "$(count_named test_building_)" = 1 ] ||
        fail "this case no longer leaves a build behind, so it shows nothing"
      [ "$(copies_of_migrations)" = 1 ] ||
        fail "this case no longer leaves a copy of migrations/ behind, so it shows nothing"

      echo 'CREATE TABLE fixed (id INT);' > "$migration/up.sql"
      test-postgres up > /dev/null
      [ "$(count_named test_building_)" = 0 ] || fail "the next up left a killed build's database"
      [ "$(copies_of_migrations)" = 0 ] || fail "the next up left a killed build's copy"
    }

    templates_have_a_limit_that_keeps_the_newest() {
      for edit in 1 2 3 4 5 6 7 8 9 10; do
        echo "CREATE TABLE edit_$edit (id INT);" >> "$migration/up.sql"
        newest="$(test-postgres up)"
      done
      [ "$(count_named test_template_)" = 8 ] || fail "edits left other than eight templates"
      [ -n "$(oid_of "$newest")" ] || fail "the limit on templates took the newest"
    }

    exhaust_ssi() {
      sql "CREATE DATABASE ssi"
      sql_on ssi 'CREATE TABLE t (id INT)'
      mkfifo "$NIX_BUILD_TOP/holder"
      psql --no-psqlrc --quiet --dbname="$server/ssi" < "$NIX_BUILD_TOP/holder" > /dev/null &
      holder=$!
      exec 8> "$NIX_BUILD_TOP/holder"
      echo 'BEGIN; INSERT INTO t VALUES (0); SELECT count(*) FROM t;' >&8

      for ((tenth = 0; tenth < 100; tenth++)); do
        open="$(sql "SELECT count(*) FROM pg_stat_activity
                     WHERE datname = 'ssi' AND state = 'idle in transaction'")"
        if [ "$open" = 1 ]; then
          break
        fi
        sleep 0.1
      done
      [ "$open" = 1 ] || fail "the transaction that has to stay open never got there"

      echo 'INSERT INTO t VALUES (1); SELECT count(*) FROM t;' > "$NIX_BUILD_TOP/txn.sql"
      pgbench --no-vacuum --file="$NIX_BUILD_TOP/txn.sql" --transactions=48000 \
        "$server/ssi" > /dev/null
      echo 'ROLLBACK;' >&8
      exec 8>&-
      wait "$holder"
      sql "DROP DATABASE ssi"
    }

    ssi_running_out_fails_the_check() {
      test-postgres ssi-check || fail "ssi-check failed with nothing run out"
      exhaust_ssi
      test-postgres up > /dev/null
      expect_failure "ran out" test-postgres ssi-check
      test-postgres ssi-check || fail "ssi-check reported the same thing twice"
    }

    the_log_holds_one_run() {
      echo 'from an earlier run' >> "$directory/log"
      test-postgres up > /dev/null
      if grep --quiet --fixed-strings 'from an earlier run' "$directory/log"; then
        fail "up kept the log of an earlier run"
      fi
    }

    remove_leaves_only_the_lock() {
      postmaster="$(head -n 1 "$directory/data/postmaster.pid")"
      test-postgres remove
      [ "$(find "$directory" -mindepth 1)" = "$directory/lock" ] ||
        fail "remove left: $(find "$directory" -mindepth 1)"
      if kill -0 "$postmaster" 2> /dev/null; then
        fail "remove left the server running"
      fi
    }

    expect_stopped() {
      for ((attempt = 0; attempt < 50; attempt++)); do
        if ! kill -0 "$1" 2> /dev/null; then return; fi
        sleep 0.1
      done
      fail "$2 is still running"
    }

    up_detaches_one_reaper() {
      timeout 15 bash -c 'url="$(test-postgres up 2>&1)" && echo "$url"' > first-url
      first="$(cat first-url)"
      reaper="$(cat "$directory/reaper.pid")"
      [ "$(timeout 15 test-postgres up)" = "$first" ] || fail "up changed the template"
      [ "$(cat "$directory/reaper.pid")" = "$reaper" ] || fail "up replaced the reaper"
      kill -0 "$reaper" || fail "up left no reaper"
      remove_leaves_only_the_lock
      expect_stopped "$reaper" "the reaper after remove"
    }

    expect_removed() {
      for ((attempt = 0; attempt < ''${3:-100}; attempt++)); do
        if [ ! -e "$1" ]; then return; fi
        sleep 0.1
      done
      fail "$2"
    }

    reaper_survives_group_kill() {
      GARIMPO_TEST_POSTGRES_IDLE_SECONDS=2 python3 - <<'PYTHON'
    import os
    import signal
    import subprocess
    from pathlib import Path

    with subprocess.Popen(
        ["bash", "-c", "test-postgres up && exec sleep 30"],
        start_new_session=True, stdout=subprocess.PIPE,
    ) as command:
        if not command.stdout.readline():
            raise SystemExit("test-postgres up failed")
        reaper = int(Path("test-postgres/reaper.pid").read_text())
        os.killpg(command.pid, signal.SIGKILL)
        if os.getsid(reaper) != reaper:
            raise SystemExit("reaper did not start a new session")
    PYTHON
      postmaster="$(head -n 1 "$directory/data/postmaster.pid")"
      kill -0 "$postmaster" || fail "group kill stopped Postgres"
      expect_removed "$directory" "group kill left an idle server"
      expect_stopped "$postmaster" "the postmaster after group kill"
    }

    idle_cleanup_waits_for_clients_and_the_lock() {
      first="$(GARIMPO_TEST_POSTGRES_IDLE_SECONDS=2 test-postgres up)"
      server="''${first%/*}"
      postmaster="$(head -n 1 "$directory/data/postmaster.pid")"
      reaper="$(cat "$directory/reaper.pid")"
      mkfifo client
      psql --no-psqlrc --dbname="$server/postgres" < client > /dev/null &
      client=$!
      exec 8> client
      sleep 4
      echo 'SELECT 1;' >&8
      exec 8>&-
      wait "$client" || fail "idle cleanup disconnected an open client"

      exec 7< "$directory/lock"
      flock 7
      sleep 4
      kill -0 "$postmaster" || fail "idle cleanup ignored the lock"
      exec 7>&-

      sleep 1
      kill -0 "$postmaster" || fail "idle cleanup did not reset idle timer while locked"

      test-postgres ssi-check
      sleep 1
      kill -0 "$postmaster" || fail "idle cleanup ignored ssi-check"
      expect_removed "$directory" "idle cleanup left the directory"
      expect_stopped "$postmaster" "the idle postmaster"
      expect_stopped "$reaper" "the idle reaper"
    }

    idle_timeout_changes_update_or_stop_reaper() {
      GARIMPO_TEST_POSTGRES_IDLE_SECONDS=900 test-postgres up > /dev/null
      reaper_900="$(cat "$directory/reaper.pid")"
      GARIMPO_TEST_POSTGRES_IDLE_SECONDS=0 test-postgres up > /dev/null
      expect_stopped "$reaper_900" "the reaper after disabling idle cleanup"
      [ ! -e "$directory/reaper.pid" ] || fail "disabling idle cleanup left reaper.pid"

      GARIMPO_TEST_POSTGRES_IDLE_SECONDS=900 test-postgres up > /dev/null
      reaper_900="$(cat "$directory/reaper.pid")"
      postmaster="$(head -n 1 "$directory/data/postmaster.pid")"
      GARIMPO_TEST_POSTGRES_IDLE_SECONDS=2 test-postgres up > /dev/null
      reaper_2="$(cat "$directory/reaper.pid")"
      [ "$reaper_2" != "$reaper_900" ] || fail "changing idle timeout kept the old reaper"
      expect_stopped "$reaper_900" "the replaced reaper"
      expect_removed "$directory" "the updated idle timeout did not reap the cluster"
      expect_stopped "$postmaster" "the postmaster after timeout update"
      expect_stopped "$reaper_2" "the reaper after timeout update"
    }

    stale_reaper_ignores_recreated_directory() {
      GARIMPO_TEST_POSTGRES_IDLE_SECONDS=2 test-postgres up > /dev/null
      old_reaper="$(cat "$directory/reaper.pid")"
      kill -STOP "$old_reaper"
      mv "$directory" "$directory.old"
      GARIMPO_TEST_POSTGRES_IDLE_SECONDS=0 test-postgres up > /dev/null
      new_postmaster="$(head -n 1 "$directory/data/postmaster.pid")"
      (
        exec 6< "$directory/lock"
        flock 6
        echo replacement > "$directory/reaper.idle"
        kill -CONT "$old_reaper"
        expect_stopped "$old_reaper" "the stale reaper"
        [ -s "$directory/reaper.idle" ] || fail "stale reaper erased the new idle checkpoint"
      )
      kill -0 "$new_postmaster" || fail "stale reaper stopped a recreated cluster"
      pg_ctl stop --silent --pgdata="$directory.old/data" --mode=fast --wait
      rm -rf "$directory.old"
      remove_leaves_only_the_lock
    }

    a_run_survives_without_clients() (
      export GARIMPO_TEST_POSTGRES_IDLE_SECONDS=1
      ${onTestPostgres "sleep 4"}
      [ -s "$directory/data/postmaster.pid" ] || fail "idle cleanup interrupted a test run"
      remove_leaves_only_the_lock
    )

    worktree_up() (
      cd "$1"
      "$worktree_postgres" up
    )

    sweep_deleted_worktrees() {
      worktree_postgres="${pkgs.lib.getExe worktreeTestPostgres}"
      for checkout in active stale current; do
        mkdir "$checkout"
        cp -r migrations "$checkout/"
      done

      active="$(GARIMPO_TEST_POSTGRES_IDLE_SECONDS=0 worktree_up active)"
      stale="$(worktree_up stale)"
      checksum="$(printf %s "$PWD/stale" | cksum | cut --delimiter=' ' --fields=1)"
      stale_dir="$NIX_BUILD_TOP/garimpo-test-$(id -u)-$checksum"
      reaper="$(cat "$stale_dir/reaper.pid")"
      postmaster="$(head -n 1 "$stale_dir/data/postmaster.pid")"
      rm -r stale
      exec 6< "$stale_dir/lock"
      flock 6
      current="$(worktree_up current 6>&-)"
      [ "$current" != "$active" ] && [ "$current" != "$stale" ] || fail "worktrees shared a URL"
      kill -0 "$postmaster" || fail "sweep stopped a locked sibling"
      exec 6>&-
      for ((attempt = 0; attempt < 5; attempt++)); do
        worktree_up current > /dev/null
        if [ ! -e "$stale_dir" ]; then break; fi
      done
      [ ! -e "$stale_dir" ] || fail "sweep left a deleted worktree's cluster"
      expect_stopped "$postmaster" "the deleted worktree's postmaster"
      expect_stopped "$reaper" "the deleted worktree's reaper"
      for checkout in active current; do
        (cd "$checkout" && "$worktree_postgres" ssi-check && "$worktree_postgres" remove)
      done
    }

    sweep_recovers_a_dead_reaper() {
      local sibling postmaster reaper
      GARIMPO_TEST_POSTGRES_IDLE_SECONDS=6 worktree_up active > /dev/null
      sibling="$(cd active && "$worktree_postgres" run-lock)"
      sibling="''${sibling%/*}"
      postmaster="$(head -n 1 "$sibling/data/postmaster.pid")"
      reaper="$(cat "$sibling/reaper.pid")"
      for ((attempt = 0; attempt < 100; attempt++)); do
        if [ -s "$sibling/reaper.idle" ]; then break; fi
        sleep 0.1
      done
      [ -s "$sibling/reaper.idle" ] || fail "reaper never sampled the idle sibling"
      kill -KILL "$reaper"
      expect_stopped "$reaper" "the killed reaper"

      exec 6< "$sibling/runs.lock"
      flock --shared 6
      sleep 7
      (cd current && timeout 10 "$worktree_postgres" up) 6>&- > /dev/null
      sleep 2
      kill -0 "$postmaster" || fail "sweep interrupted a running test"
      [ "$(cat "$sibling/reaper.pid")" = "$reaper" ] || fail "sweep took a busy sibling"
      exec 6>&-

      GARIMPO_TEST_POSTGRES_IDLE_SECONDS=0 worktree_up current > /dev/null
      expect_removed "$sibling" "sweep left a sibling without a reaper" 50
      expect_stopped "$postmaster" "the sibling postmaster"
      (cd current && "$worktree_postgres" remove)
    }

    up_at_once() {
      at_once=()
      for index in 1 2 3 4 5 6 7 8; do
        test-postgres up > "$NIX_BUILD_TOP/at-once-$index" &
        at_once+=($!)
      done
      for pid in "''${at_once[@]}"; do
        wait "$pid" || fail "an up beside others failed"
      done
      [ "$(sort --unique "$NIX_BUILD_TOP"/at-once-* | wc --lines)" = 1 ] ||
        fail "up beside others named more than one template"
    }

    many_at_once_all_pass() {
      up_at_once
      for round in 1 2 3 4 5; do
        pg_ctl stop --silent --pgdata="$directory/data" --mode=fast --wait
        echo "CREATE TABLE round_$round (id INT);" >> "$migration/up.sql"
        up_at_once
      done
    }

    a_directory_others_can_reach_is_refused() {
      test-postgres remove
      chmod 755 "$directory"
      expect_failure "has to be a directory of this account's" test-postgres up

      rm -rf "$directory"
      mkdir --mode=700 "$NIX_BUILD_TOP/elsewhere"
      ln -s "$NIX_BUILD_TOP/elsewhere" "$directory"
      expect_failure "has to be a directory of this account's" test-postgres up
      rm "$directory"

      ln -s "$NIX_BUILD_TOP/missing" "$directory"
      expect_failure "File exists" test-postgres up
      rm "$directory"
    }

    cd "$NIX_BUILD_TOP"
    directory="$NIX_BUILD_TOP/test-postgres"
    migration=migrations/2000-01-01-000000_first
    mkdir -p "$migration"
    echo 'CREATE TABLE first (id INT);' > "$migration/up.sql"
    echo 'DROP TABLE first;' > "$migration/down.sql"

    trap 'test-postgres remove' EXIT
    first="$(test-postgres up)"
    server="''${first%/*}"
    export PGREQUIREAUTH=none

    [ ! -e "$directory/reaper.pid" ] || fail "the sandbox enabled idle cleanup by default"
    same_migrations_keep_the_template
    a_template_takes_no_connections
    a_changed_migration_builds_a_new_template
    a_template_holds_what_its_name_says
    a_failed_build_names_no_template
    templates_have_a_limit_that_keeps_the_newest
    ssi_running_out_fails_the_check
    the_log_holds_one_run
    remove_leaves_only_the_lock
    many_at_once_all_pass
    a_directory_others_can_reach_is_refused

    GARIMPO_TEST_POSTGRES_IDLE_SECONDS=900 up_detaches_one_reaper
    reaper_survives_group_kill
    idle_cleanup_waits_for_clients_and_the_lock
    idle_timeout_changes_update_or_stop_reaper
    stale_reaper_ignores_recreated_directory
    a_run_survives_without_clients
    sweep_deleted_worktrees
    sweep_recovers_a_dead_reaper

    touch "$out"
  ''
