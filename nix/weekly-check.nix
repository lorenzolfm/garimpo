{ pkgs, root }:
let
  inherit (pkgs) lib;
  fake =
    name: text:
    pkgs.writeShellApplication {
      inherit name text;
    };
  dev = fake "dev" ''
    [ "$*" = vulnix ]
    echo dev >>calls
    status="$(head -n 1 statuses)"
    sed -i 1d statuses
    exit "$status"
  '';
  nix = fake "nix" ''
    echo nix >>calls
    printf '%s\n' "''${@: -1}" >expression
    exit "$(cat statuses)"
  '';
  sleep = fake "sleep" ''
    echo "sleep $*" >>calls
  '';
in
{
  tools = [
    dev
    nix
    sleep
    pkgs.bash
    pkgs.coreutils
    pkgs.gnugrep
    pkgs.gnused
  ];
  text = ''
    script=${
      lib.fileset.toSource {
        inherit root;
        fileset = root + "/scripts/weekly.sh";
      }
    }/scripts/weekly.sh

    fail() {
      echo "$1" >&2
      cat calls output summary >&2
      exit 1
    }

    run() {
      local expected="$1" want="$2" event="$3" started="$4" check="$5" status=0
      local -a statuses
      read -ra statuses <<<"$6"
      printf '%s\n' "''${statuses[@]}" >statuses
      rm -f calls output summary expression
      touch calls output summary expression
      if [[ "$started" == *-* ]]; then
        started="$(date --utc --date="$started" +%s)"
        printf -v started '%012x' "$((started * 1000))"
        started="''${started:0:8}-''${started:8}-7000-8000-000000000000"
      fi
      TZ=BRT3 GARIMPO_EVENT="$event" GARIMPO_RUN_ID="$started" GARIMPO_STEP_SUMMARY=summary \
        bash "$script" "$check" >output 2>&1 || status=$?
      if [ "$status" != "$expected" ]; then
        fail "$event $4 $check ended with $status, not $expected"
      fi
      if [ "$(paste --serial --delimiters=, calls)" != "$want" ]; then
        fail "$event $4 $check called other programs than $want"
      fi
    }

    monday=2026-12-28T04:00:00Z friday=2026-12-25T04:00:00Z

    for check in vulnix properties; do
      for day in "$friday" 2026-12-27T23:59:59Z 2026-12-29T00:00:00Z; do
        run 0 "" schedule "$day" "$check" 1
        grep --quiet 'only Monday' summary || fail "the summary doesn't say why it checked nothing"
      done
    done
    run 0 dev schedule "$monday" vulnix 0
    run 0 dev schedule 2026-12-28T00:00:00Z vulnix 0
    run 0 dev schedule 2026-12-28T23:59:59Z vulnix 0
    run 0 nix schedule "$monday" properties 0
    run 0 dev workflow_dispatch "$friday" vulnix 0
    run 0 nix workflow_dispatch "$friday" properties 0
    run 0 dev schedule 42 vulnix 0

    run 2 dev schedule "$monday" vulnix 2
    run 0 "dev,sleep 600,dev,sleep 600,dev" schedule "$monday" vulnix "1 1 0"
    run 1 "dev,sleep 600,dev,sleep 600,dev" schedule "$monday" vulnix "1 1 1"

    run 7 nix schedule "$monday" properties 7
    seed="$(sed -nE 's/^Property tests on seed ([0-9]+)\..*/\1/p' summary)"
    [ -n "$seed" ] || fail "the summary has no seed"
    command="PROPTEST_RNG_SEED=$seed PROPTEST_CASES=2048 dev test --profile sweep"
    grep --quiet --line-regexp "    $command" summary || fail "the summary has no command"
    grep --quiet --line-regexp "On seed $seed: $command" output || fail "the log has no command"
    grep --quiet --line-regexp "Property tests failed on seed $seed: $command" output ||
      fail "the log doesn't end with the command that repeats the failure"
    for setting in NEXTEST_PROFILE=sweep PROPTEST_CASES=2048 "PROPTEST_RNG_SEED=$seed"; do
      grep --quiet "''${setting%%=*} = \"''${setting#*=}\";" expression || fail "no $setting"
    done
    first="$seed"
    run 0 nix schedule "$monday" properties 0
    if grep --quiet "seed $first" summary; then
      fail "two sweeps ran on the same seed"
    fi

    export GARIMPO_INPUT_PROPTEST_CASES
    for GARIMPO_INPUT_PROPTEST_CASES in 256 2147483647; do
      run 0 nix workflow_dispatch "$friday" properties 0
      grep --quiet "PROPTEST_CASES = \"$GARIMPO_INPUT_PROPTEST_CASES\";" expression ||
        fail "the sweep ignores proptest_cases"
    done
    for GARIMPO_INPUT_PROPTEST_CASES in 255 2147483648 0256 1.5 -1 '1";'; do
      run 1 "" workflow_dispatch "$friday" properties 0
    done
    unset GARIMPO_INPUT_PROPTEST_CASES

    run 2 "" workflow_dispatch "$friday" other 0
  '';
}
