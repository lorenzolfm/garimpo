{ pkgs, testOnlyQueriesRun }:
assert pkgs.lib.assertMsg (
  builtins.isString testOnlyQueriesRun && testOnlyQueriesRun != ""
) "nix/test-only-queries.nix: testOnlyQueriesRun must be a non-empty string";
let
  seen = pkgs.writeText "test-only-queries-seen.jq" ''
    select(.reason == "compiler-message") | .message
    | if .code.code == "unfulfilled_lint_expectations" then
        .children[].message | capture("^test-only-queries (?<id>[0-9]+)$") | "exists\t\(.id)"
      elif .code.code == "deprecated" then
        (.message | capture(": test-only-queries (?<id>[0-9]+)$")) as $probe
        | .spans[] | select(.is_primary)
        | "use\t\($probe.id)\t\(.file_name)\t\(.line_start)"
      else empty end
  '';
  errors = pkgs.writeText "test-only-queries-errors.jq" ''
    select(.reason == "compiler-message" and .message.level == "error") | .message.rendered
  '';
  canaries = [
    {
      item = "struct TestOnlyQueriesCanaryRow";
      state = "11";
      eliminated = "1:2";
    }
    {
      item = "fn test_only_queries_canary";
      state = "11";
      eliminated = "1:1";
    }
    {
      item = "fn test_only_queries_impl_canary";
      state = "11";
      eliminated = "1:3";
    }
    {
      item = "fn test_only_queries_gated_canary";
      state = "00";
      eliminated = "-";
    }
    {
      item = "fn test_only_queries_used_canary";
      state = "10";
      eliminated = "-";
    }
  ];
  canaryList = pkgs.writeText "test-only-queries-canaries.tsv" (
    pkgs.lib.concatMapStrings (
      canary: "${canary.item}\t${canary.state}\t${canary.eliminated}\n"
    ) canaries
  );
  unused = pkgs.writeText "test-only-queries-unused.awk" ''
    function fail(message) {
      printf "test-only-queries-unused: %s\n", message > "/dev/stderr"
      failed = 1
      exit 1
    }
    FILENAME == ARGV[1] {
      item_id = $1
      item_start = $3 + 0
      item_end = $4 + 0
      if (item_id in file) {
        fail("duplicate item id " item_id)
      }
      if (item_start < 1 || item_end < item_start) {
        fail("invalid item span for " item_id ": " item_start ".." item_end)
      }
      file[item_id] = $2
      start[item_id] = item_start
      end[item_id] = item_end
      file_item_count[$2]++
      file_items[$2, file_item_count[$2]] = item_id
      next
    }
    FILENAME == ARGV[2] {
      impl_from = $2 + 0
      impl_head = $3 + 0
      impl_to = $4 + 0
      if (impl_from < 1 || impl_head < impl_from || impl_to < impl_head) {
        fail("invalid impl span in " $1 ": " impl_from ".." impl_head ".." impl_to)
      }
      impls++
      at[impls] = $1
      from[impls] = impl_from
      head[impls] = impl_head
      to[impls] = impl_to
      file_impl_count[$1]++
      file_impls[$1, file_impl_count[$1]] = impls
      next
    }
    $1 == "exists" {
      if (!($2 in file)) {
        fail("exists references unknown item id " $2)
      }
      if (!($2 in exists)) {
        exists[$2] = 1
        exists_count++
      }
      next
    }
    $1 == "use" {
      use_line = $4 + 0
      if (!($2 in file)) {
        fail("use references unknown item id " $2)
      }
      if (use_line < 1) {
        fail("invalid use line for " $2 ": " use_line)
      }
      uses++
      id[uses] = $2
      in_file[uses] = $3
      line[uses] = use_line
      next
    }
    {
      fail("unexpected seen record kind: " $1)
    }
    END {
      if (failed) {
        exit 1
      }
      for (use = 1; use <= uses; use++) {
        use_file = in_file[use]
        use_line = line[use]
        item_count = file_item_count[use_file] + 0
        for (item_index = 1; item_index <= item_count; item_index++) {
          candidate = file_items[use_file, item_index]
          if (use_line >= start[candidate] && use_line <= end[candidate]) {
            if (use in enclosing_item) {
              fail("overlapping item spans at " use_file ":" use_line)
            }
            enclosing_item[use] = candidate
          }
        }
        impl_count = file_impl_count[use_file] + 0
        for (impl_index = 1; impl_index <= impl_count; impl_index++) {
          impl = file_impls[use_file, impl_index]
          if (use_line >= from[impl] && use_line <= to[impl]) {
            if (use in enclosing_impl) {
              fail("overlapping impl spans at " use_file ":" use_line)
            }
            if (use in enclosing_item) {
              fail("overlapping item and impl spans at " use_file ":" use_line)
            }
            enclosing_impl[use] = impl
            if (use_line <= head[impl]) {
              own[impl, id[use]] = 1
            }
          }
        }
      }
      pass_max = exists_count + 1
      pass = 0
      do {
        pass++
        if (pass > pass_max) {
          fail("fixed point exceeded " pass_max " passes for " exists_count " items")
        }
        delete used
        for (use = 1; use <= uses; use++) {
          item = id[use]
          if (item in dead) {
            continue
          }
          if (use in enclosing_item) {
            holder = enclosing_item[use]
            if (holder == item || (holder in dead)) {
              continue
            }
          }
          if (use in enclosing_impl) {
            impl = enclosing_impl[use]
            if ((impl, item) in own || (impl in dead_impl)) {
              continue
            }
          }
          used[item] = 1
        }
        added = 0
        for (item in exists) {
          if (!(item in dead) && !(item in used)) {
            dead[item] = pass
            added = 1
            for (impl = 1; impl <= impls; impl++) {
              if ((impl, item) in own) {
                dead_impl[impl] = 1
              }
            }
          }
        }
      } while (added)
      for (item in dead) {
        if (dead[item] < 1) {
          fail("invalid dead pass for " item)
        }
        print "item\t" item "\t" dead[item]
        for (impl = 1; impl <= impls; impl++) {
          if ((impl, item) in own && !(impl in out)) {
            out[impl] = 1
            print "impl\t" at[impl] "\t" from[impl]
          }
        }
      }
    }
  '';
in
pkgs.writeShellApplication {
  name = "test-only-queries";
  runtimeInputs = [
    pkgs.coreutils
    pkgs.findutils
    pkgs.gawk
    pkgs.gnused
    pkgs.jq
  ];
  text = ''
    if [ "$#" -ne 0 ]; then
      echo "usage: test-only-queries, from the root of a copy of the workspace" >&2
      exit 2
    fi
    for file in database/src/queries.rs database/ci/src/queries.rs src/lib.rs; do
      if [ ! -f "$file" ]; then
        echo "test-only-queries: there is no $file here: run it from the root of the workspace" >&2
        exit 2
      fi
    done

    work="$(mktemp --directory)"
    trap 'rm -rf -- "$work"' EXIT

    cat >> database/src/queries.rs <<'EOF'

    pub fn test_only_queries_impl_canary() {}

    #[derive(Debug)]
    pub struct TestOnlyQueriesCanaryRow;

    impl TestOnlyQueriesCanaryRow {
        fn new() -> Self {
            test_only_queries_impl_canary();
            TestOnlyQueriesCanaryRow
        }
    }

    pub fn test_only_queries_canary() -> TestOnlyQueriesCanaryRow {
        TestOnlyQueriesCanaryRow::new()
    }

    #[cfg(feature = "testing")]
    pub fn test_only_queries_gated_canary() {}

    pub fn test_only_queries_used_canary() {}
    EOF
    cat >> src/lib.rs <<'EOF'

    const _: fn() = database::queries::test_only_queries_used_canary;
    EOF

    mapfile -t files < <(
      find database/src database/ci/src \
        \( -path '*/src/queries.rs' -o -path '*/src/queries/*.rs' \) -type f |
        LC_ALL=C sort
    )
    wait "$!"
    touch "$work/items" "$work/impls"
    for file in "''${files[@]}"; do
      last="$(wc --lines < "$work/items")"
      gawk --file ${./test-only-queries.awk} -v file="$file" -v items="$work/items" \
        -v impls="$work/impls" -v last="$last" "$file" > "$work/probed"
      cat "$work/probed" > "$file"
    done

    items="$(wc --lines < "$work/items")"
    touch "$work/found"
    round=1
    while :; do
      if [ "$round" -gt "$((items + 1))" ]; then
        echo "test-only-queries: $round checks, for $items items" >&2
        exit 1
      fi
      status=0
      cargo check --locked --release ${testOnlyQueriesRun} --message-format=json \
        > "$work/messages" || status=$?
      if [ "$status" -ne 0 ]; then
        jq --raw-output --from-file ${errors} "$work/messages" >&2
        if [ "$round" -gt 1 ]; then
          echo "test-only-queries: the workspace fails without an item it took out, which" \
            "something uses that the compiler doesn't warn of: see above" >&2
        fi
        exit "$status"
      fi
      jq --raw-output --from-file ${seen} "$work/messages" > "$work/seen"
      if [ "$round" -eq 1 ]; then
        cp "$work/seen" "$work/first"
      fi

      gawk --field-separator '\t' --file ${unused} "$work/items" "$work/impls" "$work/seen" \
        > "$work/unused"
      if [ ! -s "$work/unused" ]; then
        break
      fi
      gawk --field-separator '\t' -v round="$round" '
        $1 == "item" {
          pass = $3 + 0
          if (round < 1 || pass < 1) {
            printf "test-only-queries: invalid elimination round %s pass %s for %s\n",
              round, $3, $2 > "/dev/stderr"
            failed = 1
            exit 1
          }
          print $2 "\t" round "\t" pass
        }
        END {
          if (failed) {
            exit 1
          }
        }
      ' "$work/unused" >> "$work/found"

      status=0
      gawk --field-separator '\t' '
        BEGIN { has_real = 0 }
        FILENAME == ARGV[1] { canary[$1] = 1; next }
        FILENAME == ARGV[2] { name[$1] = $6; next }
        $1 == "item" {
          if (!($2 in name)) {
            printf "test-only-queries: unknown unused item id %s\n", $2 > "/dev/stderr"
            failed = 1
            exit 2
          }
          if (!(name[$2] in canary)) {
            has_real = 1
          }
        }
        END {
          if (failed) {
            exit 2
          }
          exit has_real
        }
      ' ${canaryList} "$work/items" "$work/unused" || status=$?
      case "$status" in
        0) break ;;
        1) ;;
        *) exit "$status" ;;
      esac

      while IFS=$'\t' read -r kind first second; do
        if [ "$kind" = item ]; then
          IFS=$'\t' read -r _ file start _ < <(gawk -v id="$first" '$1 == id' "$work/items")
          line=$((start - 2))
          want="#[deprecated = \"test-only-queries $first\"]"
        else
          file="$first"
          line=$((second - 1))
          want="#[cfg(all())]"
        fi
        if [ "$(sed --quiet "''${line}p" "$file")" != "$want" ]; then
          echo "test-only-queries: $file:$line isn't $want" >&2
          exit 1
        fi
        sed --in-place "''${line}s/.*/#[cfg(any())]/" "$file"
      done < "$work/unused"
      round=$((round + 1))
    done

    gawk --field-separator '\t' '
      FILENAME == ARGV[1] {
        found_round = $2 + 0
        found_pass = $3 + 0
        if ($1 in found) {
          printf "test-only-queries: duplicate found entry for item id %s\n", $1 > "/dev/stderr"
          failed = 1
          exit 1
        }
        if (found_round < 1 || found_pass < 1) {
          printf "test-only-queries: invalid found entry %s %s for %s\n",
            $2, $3, $1 > "/dev/stderr"
          failed = 1
          exit 1
        }
        found[$1] = found_round ":" found_pass
        next
      }
      FILENAME == ARGV[2] { if ($1 == "exists") { there[$2] = 1 }; next }
      {
        printf "%s\t%s\t%d\t%s\t%s\t%s\n", $1, $2, $5, $6, ($1 in there) ($1 in found), \
          ($1 in found ? found[$1] : "-")
      }
      END {
        if (failed) {
          exit 1
        }
      }
    ' "$work/found" "$work/first" "$work/items" > "$work/report"

    gawk --field-separator '\t' '
      FILENAME == ARGV[1] {
        want_state[$1] = $2
        want_eliminated[$1] = $3
        canary_order[++canary_count] = $1
        next
      }
      $4 in want_state {
        seen_count[$4]++
        got_state[$4] = $5
        got_eliminated[$4] = $6
      }
      END {
        status = 0
        for (canary_index = 1; canary_index <= canary_count; canary_index++) {
          item = canary_order[canary_index]
          if (seen_count[item] + 0 != 1) {
            printf "test-only-queries: expected 1 report entry for canary %s, got %d\n",
              item, seen_count[item] + 0 > "/dev/stderr"
            status = 1
            continue
          }
          if (got_state[item] != want_state[item] \
            || got_eliminated[item] != want_eliminated[item]) {
            printf "test-only-queries: the canary %s is \"%s\" (%s) and not \"%s\" (%s) " \
              "(there, found, round:pass), so the compiler does not say what this reads\n",
              item, got_state[item], got_eliminated[item],
              want_state[item], want_eliminated[item] > "/dev/stderr"
            status = 1
          }
        }
        exit status
      }
    ' ${canaryList} "$work/report"

    status=0
    gawk --field-separator '\t' '
      BEGIN { found = 0 }
      FILENAME == ARGV[1] { canary[$1] = 1; next }
      $5 == "11" && !($4 in canary) {
        printf "%s:%d: %s\n", $2, $3, $4
        found = 1
      }
      END { exit found }
    ' ${canaryList} "$work/report" >&2 || status=$?
    case "$status" in
      0) ;;
      1)
        echo "only the tests use each above: put it behind #[cfg(feature = \"testing\")]" >&2
        exit 1
        ;;
      *) exit "$status" ;;
    esac

    if [ "$round" -gt 1 ]; then
      echo "test-only-queries: clean run took $round checks instead of 1" >&2
      exit 1
    fi
  '';
}
