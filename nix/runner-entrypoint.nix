{
  pkgs,
  systems,
}:
let
  runnerEntrypoint = pkgs.writeShellApplication {
    name = "garimpo-job-run";
    runtimeInputs = [
      pkgs.coreutils
      pkgs.findutils
      pkgs.gnugrep
    ]
    ++ pkgs.lib.optional pkgs.stdenv.hostPlatform.isLinux pkgs.acl;
    passthru = { inherit mockFuzz mockMutants; };
    excludeShellChecks = [ "SC2329" ];
    text = ''
      umask 077

      readonly SEGMENT_BYTES_MAX=255
      readonly PATH_BYTES_MAX=4096
      readonly CRASH_KIND_BYTES_MAX=9
      readonly SHA256_HEX_LEN=64
      readonly LOG_TAIL_BYTES_MAX=1048576
      readonly CRASH_ARTIFACTS_MAX=4096
      readonly CORPUS_FILES_MAX=100000
      readonly MUTATION_DIFFS_MAX=100000
      readonly MUTATION_DIFF_DEPTH_MAX=4
      readonly WAIT_INTERRUPTS_MAX=1024
      readonly FUZZ_MERGE_RESERVE_MAX_SECONDS=30
      readonly FUZZ_CHILD_GRACE_MIN_SECONDS=2
      readonly FUZZ_CHILD_GRACE_MAX_SECONDS=15
      readonly FUZZ_KILL_GRACE_MIN_SECONDS=2
      readonly FUZZ_KILL_GRACE_MAX_SECONDS=5
      readonly FUZZ_MERGE_MARGIN_SECONDS=15
      readonly LIBFUZZER_INTERRUPTED_EXIT=72
      readonly CHILD_TERM_GRACE_POLLS=50
      readonly SNAPSHOT_FIRST_SECONDS=1
      readonly SNAPSHOT_MAX_SECONDS=32

      die() {
        local code="$1"
        shift
        printf 'garimpo-job-run: %s\n' "$*" >&2
        exit "$code"
      }

      validate_segment() {
        local LC_ALL=C
        local name="$1" value="$2"
        [ -n "$name" ] || die 1 "internal invariant: empty segment name"
        if [ -z "$value" ]; then
          die 64 "$name must not be empty"
        fi
        if [ "''${#value}" -gt "$SEGMENT_BYTES_MAX" ]; then
          die 64 "$name exceeds $SEGMENT_BYTES_MAX bytes"
        fi
        if [[ "$value" == *".."* ]] || [[ "$value" == *"/"* ]] || [[ "$value" == *"\\"* ]]; then
          die 64 "$name contains forbidden path characters: $value"
        fi
        if [[ "$value" =~ [[:space:][:cntrl:]] ]]; then
          die 64 "$name contains whitespace or control characters"
        fi
        if [[ ! "$value" =~ ^[A-Za-z0-9][A-Za-z0-9._-]*$ ]]; then
          die 64 "$name is not a valid path segment: $value"
        fi
        [ "''${#value}" -ge 1 ] || die 1 "internal invariant: empty validated segment"
        [ "''${#value}" -le "$SEGMENT_BYTES_MAX" ] ||
          die 1 "internal invariant: segment exceeds max bytes"
      }

      normalize_abs_dir() {
        local LC_ALL=C
        local name="$1" value="$2"
        [ -n "$name" ] || die 1 "internal invariant: empty directory variable name"
        if [ -z "$value" ]; then
          die 64 "$name must not be empty"
        fi
        if [ "''${#value}" -gt "$PATH_BYTES_MAX" ]; then
          die 64 "$name exceeds $PATH_BYTES_MAX bytes"
        fi
        if [[ "$value" != /* ]]; then
          die 64 "$name must be an absolute path: $value"
        fi
        if [[ "$value" =~ [[:space:][:cntrl:]] ]] || [[ "$value" == *"\\"* ]]; then
          die 64 "$name contains whitespace, control characters, or backslashes"
        fi
        if [[ "$value" == *"//"* ]]; then
          die 64 "$name contains empty segments: $value"
        fi
        if [ "$value" = "/" ]; then
          die 64 "$name must not be /"
        fi
        if [[ "$value" == */ ]]; then
          value="''${value%/}"
        fi
        if [ -z "$value" ] || [ "$value" = "/" ]; then
          die 64 "$name must not be /"
        fi
        case "$value/" in
          *"/../"* | *"/./"*)
            die 64 "$name contains traversal segments: $value"
            ;;
        esac
        [[ "$value" == /* ]] || die 1 "internal invariant: normalized path is not absolute"
        [[ "$value" != */ ]] || die 1 "internal invariant: normalized path ends with /"
        printf '%s' "$value"
      }

      reject_overlapping_dirs() {
        local left_name="$1" left="$2" right_name="$3" right="$4"
        [[ "$left" == /* ]] || die 1 "internal invariant: left path is not absolute"
        [[ "$right" == /* ]] || die 1 "internal invariant: right path is not absolute"
        if [ "$left" = "$right" ] || [[ "$left" == "$right/"* ]] ||
          [[ "$right" == "$left/"* ]]; then
          die 64 "$left_name ($left) and $right_name ($right) must not overlap"
        fi
      }

      validate_positive_int() {
        local LC_ALL=C
        local name="$1" value="$2"
        [ -n "$name" ] || die 1 "internal invariant: empty integer variable name"
        if [[ ! "$value" =~ ^[1-9][0-9]*$ ]] || [ "''${#value}" -gt 9 ]; then
          die 64 "$name must be a positive integer: $value"
        fi
        [ "$value" -ge 1 ] || die 1 "internal invariant: integer not positive"
      }

      validate_fuzz_commit() {
        local LC_ALL=C
        local target_name="$1" value="$2" max_crash_name_len
        [ -n "$target_name" ] || die 1 "internal invariant: empty target name"
        if [[ ! "$value" =~ ^[0-9a-fA-F]{7,40}$ ]]; then
          die 64 "GARIMPO_COMMIT_SHA must be 7-40 hex characters for fuzz runs: $value"
        fi
        max_crash_name_len=$((
          ''${#target_name} + 1 + ''${#value} + 1 + CRASH_KIND_BYTES_MAX + 1 + SHA256_HEX_LEN
        ))
        if [ "$max_crash_name_len" -gt "$SEGMENT_BYTES_MAX" ]; then
          die 64 "target and commit exceed maximum crash filename length ($SEGMENT_BYTES_MAX bytes)"
        fi
        printf '%s' "''${value,,}"
      }

      is_cargo_mutants_cmd() {
        [ "$#" -ge 2 ] && { [ "$1" = "cargo" ] || [[ "$1" == */cargo ]]; } && [ "$2" = "mutants" ]
      }

      reject_fuzzer_override() {
        local arg
        for arg in "$@"; do
          case "$arg" in
            -artifact_prefix | -artifact_prefix=* | -exact_artifact_path | -exact_artifact_path=* \
              | -max_total_time | -max_total_time=*)
              die 64 "do not pass $arg; garimpo-job-run manages budget and artifact_prefix"
              ;;
          esac
        done
      }

      reject_output_override() {
        local arg
        for arg in "$@"; do
          case "$arg" in
            --) return 0 ;;
            -o | -o* | --output | --output=*)
              die 64 "do not pass $arg; garimpo-job-run manages --output"
              ;;
          esac
        done
      }

      verify_no_symlink_ancestors() {
        local current="$1" rel="$2" segment
        local IFS='/'
        for segment in $rel; do
          [ -n "$segment" ] || continue
          current="$current/$segment"
          if [ -L "$current" ]; then
            die 1 "refusing symlink directory component: $current"
          fi
        done
      }

      ensure_diff_dir() {
        local dir="$1" relative="$2" depth
        [ -d "$dir" ] && [ ! -L "$dir" ] || die 1 "invalid report directory: $dir"
        [[ "$relative" == diff/* ]] || die 1 "invalid diff path: $relative"
        for ((depth = 0; depth < MUTATION_DIFF_DEPTH_MAX; depth++)); do
          dir="$dir/''${relative%%/*}"
          relative="''${relative#*/}"
          if [ -L "$dir" ]; then
            die 1 "refusing symlink output directory: $dir"
          fi
          if [ ! -d "$dir" ]; then
            mkdir -- "$dir"
            if [ -n "$worker_uid" ]; then
              setfacl -P --set "u::rwx,u:$worker_uid:--x,g::---,o::---" -- "$dir"
            fi
          fi
          [[ "$relative" == */* ]] || return 0
        done
        die 1 "mutation diff path exceeds depth limit"
      }

      ATOMIC_COPY_SEQ=0

      atomic_copy() {
        local src="$1" dst="$2" dst_dir tmp_dst
        [ -n "$src" ] || die 1 "internal invariant: atomic_copy empty source"
        [ -n "$dst" ] || die 1 "internal invariant: atomic_copy empty destination"
        [[ "$dst" == /* ]] || die 1 "internal invariant: atomic_copy destination not absolute"
        if [ -L "$src" ] || [ ! -f "$src" ]; then
          die 1 "refusing to copy symlink or non-regular source: $src"
        fi
        if [ -L "$dst" ] || [ -d "$dst" ]; then
          die 1 "refusing to overwrite symlink or directory destination: $dst"
        fi
        dst_dir="''${dst%/*}"
        [ -d "$dst_dir" ] && [ ! -L "$dst_dir" ] || die 1 "invalid output directory: $dst_dir"
        case "$3" in
          worker | private) ;;
          *) die 1 "invalid output access: $3" ;;
        esac
        ATOMIC_COPY_SEQ=$((ATOMIC_COPY_SEQ + 1))
        tmp_dst="$dst_dir/.tmp.$$.$ATOMIC_COPY_SEQ"
        if [ -n "$worker_uid" ] || [ -e "$tmp_dst" ] || [ -L "$tmp_dst" ]; then
          tmp_dst="$(mktemp "$dst_dir/.tmp.XXXXXX")"
        fi
        if ! cp --no-dereference -- "$src" "$tmp_dst"; then
          rm --force -- "$tmp_dst"
          return 1
        fi
        if [ -L "$tmp_dst" ] || [ ! -f "$tmp_dst" ]; then
          rm --force -- "$tmp_dst"
          die 1 "refusing symlink or non-regular file after copy: $src"
        fi
        if [ -n "$worker_uid" ] && [ "$3" = worker ]; then
          if ! setfacl -P --set "u::rw-,u:$worker_uid:r--,g::---,o::---" -- "$tmp_dst"; then
            rm --force -- "$tmp_dst"
            die 1 "cannot grant worker read access to $dst"
          fi
        fi
        if ! mv --force --no-target-directory -- "$tmp_dst" "$dst"; then
          rm --force -- "$tmp_dst"
          return 1
        fi
        if [ -L "$dst" ] || [ ! -f "$dst" ]; then
          die 1 "internal invariant: atomic_copy destination invalid after rename: $dst"
        fi
      }

      classify_log_tail() {
        local LC_ALL=C
        local log_file="$1"
        if [ -s "$log_file" ]; then
          if grep --text --quiet --fixed-strings 'panicked at ' -- "$log_file"; then
            printf 'panic'
            return 0
          fi
          if grep --text --quiet --fixed-strings 'ERROR: AddressSanitizer:' -- "$log_file" ||
            grep --text --quiet --fixed-strings 'SUMMARY: AddressSanitizer:' -- "$log_file" ||
            grep --text --quiet --fixed-strings 'runtime error:' -- "$log_file"; then
            printf 'asan'
            return 0
          fi
          if grep --text --quiet --fixed-strings \
            'ERROR: libFuzzer: out-of-memory' -- "$log_file" ||
            grep --text --quiet --fixed-strings \
              'SUMMARY: libFuzzer: out-of-memory' -- "$log_file"; then
            printf 'oom'
            return 0
          fi
          if grep --text --quiet --fixed-strings 'ERROR: libFuzzer: timeout' -- "$log_file" ||
            grep --text --quiet --fixed-strings 'SUMMARY: libFuzzer: timeout' -- "$log_file" ||
            grep --text --quiet --extended-regexp \
              '^[[:space:]]*ALARM: working on the last Unit' -- "$log_file"; then
            printf 'timeout'
            return 0
          fi
          if grep --text --quiet --fixed-strings 'ERROR: LeakSanitizer:' -- "$log_file" ||
            grep --text --quiet --fixed-strings 'SUMMARY: LeakSanitizer:' -- "$log_file"; then
            printf 'leak'
            return 0
          fi
        fi
        printf 'crash'
      }

      harvest_crashes() {
        local LC_ALL=C
        local crash_dir="$1" dest_dir="$2" log_file="$3"
        local entry artifact base sha kind log_fallback dest_name dest_path
        local list_file hashes_file count=0
        [ -d "$crash_dir" ] && [ ! -L "$crash_dir" ] ||
          die 1 "internal invariant: invalid crash_dir: $crash_dir"
        [ -d "$dest_dir" ] && [ ! -L "$dest_dir" ] ||
          die 1 "internal invariant: invalid crashes dest_dir: $dest_dir"
        list_file="$(mktemp "$run_tmp/crashes-list.XXXXXX")"
        hashes_file="$(mktemp "$run_tmp/crashes-hashes.XXXXXX")"
        find -P "$crash_dir" -maxdepth 1 -type f ! -name '.*' -print0 |
          head --zero-terminated --lines="$((CRASH_ARTIFACTS_MAX + 1))" |
          LC_ALL=C sort --zero-terminated > "$list_file"
        if [ -s "$list_file" ]; then
          log_fallback="$(classify_log_tail "$log_file")"
          xargs --null --no-run-if-empty sha256sum --zero -- < "$list_file" > "$hashes_file"
          while IFS= read -r -d "" entry; do
            count=$((count + 1))
            if [ "$count" -gt "$CRASH_ARTIFACTS_MAX" ]; then
              die 1 "crash artifact count exceeds limit ($CRASH_ARTIFACTS_MAX)"
            fi
            sha="''${entry%%  *}"
            artifact="''${entry#*  }"
            if [[ ! "$sha" =~ ^[0-9a-f]{64}$ ]]; then
              die 1 "internal invariant: invalid sha256 digest: $sha"
            fi
            if [ -L "$artifact" ] || [ ! -f "$artifact" ]; then
              die 1 "refusing to hash symlink or non-regular file: $artifact"
            fi
            base="''${artifact##*/}"
            case "$base" in
              oom-*) kind="oom" ;;
              timeout-*) kind="timeout" ;;
              leak-*) kind="leak" ;;
              slow-unit-* | slow_unit-*) kind="slow_unit" ;;
              *) kind="$log_fallback" ;;
            esac
            case "$kind" in
              panic | asan | oom | timeout | leak | slow_unit | crash) ;;
              *)
                die 1 "internal invariant: unexpected crash kind: $kind"
                ;;
            esac
            dest_name="''${target}-''${commit}-''${kind}-''${sha}"
            if [ "''${#dest_name}" -gt "$SEGMENT_BYTES_MAX" ]; then
              die 1 "crash filename exceeds $SEGMENT_BYTES_MAX bytes: $dest_name"
            fi
            dest_path="$dest_dir/$dest_name"
            if [ -L "$dest_path" ] || { [ -e "$dest_path" ] && [ ! -f "$dest_path" ]; }; then
              die 1 "destination path is not a regular file: $dest_path"
            fi
            if [ ! -f "$dest_path" ]; then
              atomic_copy "$artifact" "$dest_path" worker
            fi
          done < "$hashes_file"
        fi
        rm --force -- "$list_file" "$hashes_file"
      }

      merge_corpus() {
        local LC_ALL=C
        local work_dir="$1" dest_dir="$2" deadline="''${3:-}"
        local entry input sha dest_path list_file hashes_file count=0 copied=0
        [ -d "$work_dir" ] && [ ! -L "$work_dir" ] ||
          die 1 "internal invariant: invalid work_dir: $work_dir"
        [ -d "$dest_dir" ] && [ ! -L "$dest_dir" ] ||
          die 1 "internal invariant: invalid corpus dest_dir: $dest_dir"
        list_file="$(mktemp "$run_tmp/corpus-list.XXXXXX")"
        hashes_file="$(mktemp "$run_tmp/corpus-hashes.XXXXXX")"
        find -P "$work_dir" -mindepth 1 -maxdepth 4 \( -name '.*' -prune \) \
          -o \( -type f -print0 \) |
          head --zero-terminated --lines="$((CORPUS_FILES_MAX + 1))" |
          LC_ALL=C sort --zero-terminated > "$list_file"
        if [ -s "$list_file" ]; then
          xargs --null --no-run-if-empty sha256sum --zero -- < "$list_file" > "$hashes_file"
          while IFS= read -r -d "" entry; do
            count=$((count + 1))
            if [ "$count" -gt "$CORPUS_FILES_MAX" ]; then
              die 1 "discovered corpus file count exceeds limit ($CORPUS_FILES_MAX)"
            fi
            sha="''${entry%%  *}"
            input="''${entry#*  }"
            if [[ ! "$sha" =~ ^[0-9a-f]{64}$ ]]; then
              die 1 "internal invariant: invalid sha256 digest: $sha"
            fi
            if [ -L "$input" ] || [ ! -f "$input" ]; then
              die 1 "refusing to hash symlink or non-regular file: $input"
            fi
            dest_path="$dest_dir/$sha"
            if [ -L "$dest_path" ] || { [ -e "$dest_path" ] && [ ! -f "$dest_path" ]; }; then
              die 1 "destination path is not a regular file: $dest_path"
            fi
            if [ ! -f "$dest_path" ]; then
              if [ -n "$deadline" ] && [ "$SECONDS" -ge "$deadline" ]; then
                printf 'garimpo-job-run: corpus merge stopped at deadline after %d new files\n' \
                  "$copied" >&2
                break
              fi
              atomic_copy "$input" "$dest_path" private
              copied=$((copied + 1))
            fi
          done < "$hashes_file"
        fi
        rm --force -- "$list_file" "$hashes_file"
      }

      copy_mutation_outputs() {
        local LC_ALL=C
        local out_root="$1" report_dir="$2"
        local src_dir="" diff_file rel_path list_file count=0
        [ -d "$out_root" ] && [ ! -L "$out_root" ] ||
          die 1 "internal invariant: invalid mutants out_root: $out_root"
        [ -d "$report_dir" ] && [ ! -L "$report_dir" ] ||
          die 1 "internal invariant: invalid report_dir: $report_dir"
        if [ -L "$out_root/mutants.out" ]; then
          die 1 "refusing symlink mutation output directory: $out_root/mutants.out"
        fi
        if [ -d "$out_root/mutants.out" ] && [ -e "$out_root/mutants.out/outcomes.json" ]; then
          src_dir="$out_root/mutants.out"
        elif [ -e "$out_root/outcomes.json" ]; then
          src_dir="$out_root"
        elif [ -d "$out_root/mutants.out" ]; then
          src_dir="$out_root/mutants.out"
        else
          src_dir="$out_root"
        fi

        if [ -L "$src_dir/mutants.json" ]; then
          die 1 "refusing symlink mutation inventory: $src_dir/mutants.json"
        fi
        if [ -f "$src_dir/mutants.json" ]; then
          atomic_copy "$src_dir/mutants.json" "$report_dir/mutants.json" worker
        fi
        if [ -L "$src_dir/diff" ]; then
          die 1 "refusing symlink mutation diff directory: $src_dir/diff"
        fi
        if [ -d "$src_dir/diff" ]; then
          list_file="$(mktemp "$run_tmp/diff-list.XXXXXX")"
          find -P "$src_dir/diff" -mindepth 1 -maxdepth "$MUTATION_DIFF_DEPTH_MAX" \
            \( -name '.*' -prune \) \
            -o \( -type f -print0 \) |
            head --zero-terminated --lines="$((MUTATION_DIFFS_MAX + 1))" |
            LC_ALL=C sort --zero-terminated > "$list_file"
          while IFS= read -r -d "" diff_file; do
            count=$((count + 1))
            if [ "$count" -gt "$MUTATION_DIFFS_MAX" ]; then
              die 1 "mutation diff count exceeds limit ($MUTATION_DIFFS_MAX)"
            fi
            rel_path="''${diff_file#"$src_dir"/}"
            if [ -z "$rel_path" ] || [ "$rel_path" = "$diff_file" ] ||
              [[ "$rel_path" == /* ]] || [[ "$rel_path" == *".."* ]]; then
              die 1 "internal invariant: unsafe diff relative path: $rel_path"
            fi
            ensure_diff_dir "$report_dir" "$rel_path"
            atomic_copy "$diff_file" "$report_dir/$rel_path" worker
          done < "$list_file"
          rm --force -- "$list_file"
        fi

        list_file="$(mktemp "$run_tmp/top-diff-list.XXXXXX")"
        find -P "$src_dir" -maxdepth 1 -type f ! -name '.*' -name '*.diff' -print0 |
          head --zero-terminated --lines="$((MUTATION_DIFFS_MAX + 1))" |
          LC_ALL=C sort --zero-terminated > "$list_file"
        while IFS= read -r -d "" diff_file; do
          count=$((count + 1))
          if [ "$count" -gt "$MUTATION_DIFFS_MAX" ]; then
            die 1 "mutation diff count exceeds limit ($MUTATION_DIFFS_MAX)"
          fi
          rel_path="''${diff_file#"$src_dir"/}"
          if [ -z "$rel_path" ] || [ "$rel_path" = "$diff_file" ] ||
            [[ "$rel_path" == /* ]] || [[ "$rel_path" == *".."* ]]; then
            die 1 "internal invariant: unsafe top-level diff path: $rel_path"
          fi
          atomic_copy "$diff_file" "$report_dir/$rel_path" worker
        done < "$list_file"
        rm --force -- "$list_file"

        if [ -L "$src_dir/missed.txt" ]; then
          die 1 "refusing symlink mutation output: $src_dir/missed.txt"
        fi
        if [ -f "$src_dir/missed.txt" ]; then
          atomic_copy "$src_dir/missed.txt" "$report_dir/missed.txt" private
        fi
        if [ -L "$src_dir/outcomes.json" ]; then
          die 1 "refusing symlink mutation output: $src_dir/outcomes.json"
        fi
        if [ -f "$src_dir/outcomes.json" ]; then
          atomic_copy "$src_dir/outcomes.json" "$report_dir/outcomes.json" worker
        fi
      }

      snapshot_json() {
        local src="$1" dst="$2" staged="$run_tmp/snapshot.json"
        if [ -L "$src" ] || [ ! -f "$src" ]; then
          return 0
        fi
        cp --no-dereference -- "$src" "$staged"
        if tail --lines=1 -- "$staged" \
          | grep --text --quiet --extended-regexp '^([[{].*)?[]}]$'; then
          atomic_copy "$staged" "$dst" worker
        fi
        rm --force -- "$staged"
      }

      snapshot_mutation_outputs() {
        local src_dir="$1/mutants.out" report_dir="$2" list_file diff_file count=0
        if [ -L "$src_dir" ] || [ ! -f "$src_dir/outcomes.json" ]; then
          return 0
        fi
        if [ ! -f "$report_dir/mutants.json" ]; then
          snapshot_json "$src_dir/mutants.json" "$report_dir/mutants.json"
        fi
        if [ -d "$src_dir/diff" ] && [ ! -L "$src_dir/diff" ]; then
          list_file="$(mktemp "$run_tmp/snapshot-list.XXXXXX")"
          find -P "$src_dir/diff" -mindepth 1 -maxdepth 1 -type f -name '*.diff' -print0 \
            > "$list_file"
          while IFS= read -r -d "" diff_file; do
            count=$((count + 1))
            if [ "$count" -gt "$MUTATION_DIFFS_MAX" ]; then
              break
            fi
            if [ ! -e "$report_dir/diff/''${diff_file##*/}" ]; then
              ensure_diff_dir "$report_dir" "diff/''${diff_file##*/}"
              atomic_copy "$diff_file" "$report_dir/diff/''${diff_file##*/}" worker
            fi
          done < "$list_file"
          rm --force -- "$list_file"
        fi
        snapshot_json "$src_dir/outcomes.json" "$report_dir/outcomes.json"
      }

      if [ "$#" -gt 0 ] && [ "$1" = "--" ]; then
        shift
      fi
      if [ "$#" -eq 0 ]; then
        die 64 "missing target command"
      fi
      if [ -z "$1" ]; then
        die 64 "target command must not be empty"
      fi
      if [[ "$1" == -* ]]; then
        die 64 "target command must not start with '-': $1"
      fi

      run_id="''${GARIMPO_RUN_ID:-}"
      project="''${GARIMPO_PROJECT:-}"
      target="''${GARIMPO_TARGET:-}"
      kind="''${GARIMPO_KIND:-}"
      commit_raw="''${GARIMPO_COMMIT_SHA:-''${GARIMPO_COMMIT_REF:-}}"
      budget="''${GARIMPO_TIME_BUDGET_SECONDS:-}"
      seed_corpus_raw="''${GARIMPO_SEED_CORPUS_DIR:-}"

      worker_uid="''${GARIMPO_WORKER_UID:-}"
      if [ -n "$worker_uid" ]; then
        if [[ ! "$worker_uid" =~ ^[1-9][0-9]{0,9}$ ]] || ((worker_uid >= 4294967295)); then
          die 64 "invalid GARIMPO_WORKER_UID"
        fi
        if [ "$worker_uid" = "$EUID" ]; then
          worker_uid=""
        fi
      fi

      validate_segment "GARIMPO_RUN_ID" "$run_id"
      validate_segment "GARIMPO_PROJECT" "$project"
      validate_segment "GARIMPO_TARGET" "$target"
      if [[ "$target" == *- ]]; then
        die 64 "GARIMPO_TARGET must not end with '-': $target"
      fi
      validate_segment "GARIMPO_COMMIT_SHA" "$commit_raw"

      data_dir="$(normalize_abs_dir "GARIMPO_DATA_DIR" "''${GARIMPO_DATA_DIR-/data}")"
      tmp_root="$(normalize_abs_dir "TMPDIR" "''${TMPDIR-/tmp}")"
      reject_overlapping_dirs "GARIMPO_DATA_DIR" "$data_dir" "TMPDIR" "$tmp_root"
      seed_corpus=""
      if [ -n "$seed_corpus_raw" ]; then
        seed_corpus="$(normalize_abs_dir "GARIMPO_SEED_CORPUS_DIR" "$seed_corpus_raw")"
      fi

      commit=""
      case "$kind" in
        fuzz)
          if [ -z "$budget" ]; then
            die 64 "GARIMPO_TIME_BUDGET_SECONDS is required for fuzz runs"
          fi
          validate_positive_int "GARIMPO_TIME_BUDGET_SECONDS" "$budget"
          commit="$(validate_fuzz_commit "$target" "$commit_raw")"
          reject_fuzzer_override "''${@:2}"
          ;;
        mutation)
          if [ -n "$budget" ]; then
            validate_positive_int "GARIMPO_TIME_BUDGET_SECONDS" "$budget"
          fi
          if is_cargo_mutants_cmd "$@"; then
            reject_output_override "''${@:3}"
          else
            reject_output_override "''${@:2}"
          fi
          ;;
        *)
          die 64 "GARIMPO_KIND must be 'fuzz' or 'mutation' (got '$kind')"
          ;;
      esac

      child_pid=""
      watchdog_pid=""
      tee_pid=""
      diag_pid=""
      termination_signal=""
      signal_count=0
      signal_forwarded=0
      child_exit=0
      cleanup_paths=()

      compute_fuzz_schedule() {
        local total="$1" reserve
        reserve=$((total / 10))
        if [ "$reserve" -gt "$FUZZ_MERGE_RESERVE_MAX_SECONDS" ]; then
          reserve="$FUZZ_MERGE_RESERVE_MAX_SECONDS"
        fi
        if [ "$reserve" -ge "$total" ]; then
          reserve=0
        fi
        fuzz_budget=$((total - reserve))
        [ "$fuzz_budget" -ge 1 ] || die 1 "internal invariant: non-positive fuzz_budget"
        [ "$fuzz_budget" -le "$total" ] || die 1 "internal invariant: fuzz_budget exceeds budget"

        fuzz_child_grace="$reserve"
        if [ "$fuzz_child_grace" -lt "$FUZZ_CHILD_GRACE_MIN_SECONDS" ]; then
          fuzz_child_grace="$FUZZ_CHILD_GRACE_MIN_SECONDS"
        fi
        if [ "$fuzz_child_grace" -gt "$FUZZ_CHILD_GRACE_MAX_SECONDS" ]; then
          fuzz_child_grace="$FUZZ_CHILD_GRACE_MAX_SECONDS"
        fi

        fuzz_kill_grace="$reserve"
        if [ "$fuzz_kill_grace" -lt "$FUZZ_KILL_GRACE_MIN_SECONDS" ]; then
          fuzz_kill_grace="$FUZZ_KILL_GRACE_MIN_SECONDS"
        fi
        if [ "$fuzz_kill_grace" -gt "$FUZZ_KILL_GRACE_MAX_SECONDS" ]; then
          fuzz_kill_grace="$FUZZ_KILL_GRACE_MAX_SECONDS"
        fi

        fuzz_term_after=$((fuzz_budget + fuzz_child_grace))
        fuzz_merge_deadline=$((SECONDS + total + FUZZ_MERGE_MARGIN_SECONDS))
      }

      start_snapshots() {
        local out_root="$1" report_dir="$2"
        (
          sleep_pid=""
          is_stopping=0
          on_snapshots_stop() {
            is_stopping=1
            if [ -n "$sleep_pid" ]; then
              kill -TERM "$sleep_pid" 2>/dev/null || true
            fi
          }
          trap - EXIT
          trap on_snapshots_stop TERM INT
          pause="$SNAPSHOT_FIRST_SECONDS"
          while [ "$is_stopping" -eq 0 ] && kill -0 "$$" 2>/dev/null; do
            sleep "$pause" &
            sleep_pid=$!
            wait "$sleep_pid" 2>/dev/null || true
            sleep_pid=""
            if [ "$is_stopping" -eq 0 ] && kill -0 "$$" 2>/dev/null; then
              snapshot_mutation_outputs "$out_root" "$report_dir"
            fi
            pause=$((pause * 2))
            if [ "$pause" -gt "$SNAPSHOT_MAX_SECONDS" ]; then
              pause="$SNAPSHOT_MAX_SECONDS"
            fi
          done
        ) &
        watchdog_pid=$!
      }

      stop_watchdog() {
        if [ -n "$watchdog_pid" ]; then
          kill -TERM "$watchdog_pid" 2>/dev/null || true
          set +o errexit
          wait "$watchdog_pid" 2>/dev/null
          set -o errexit
          watchdog_pid=""
        fi
      }

      cleanup() {
        stop_watchdog
        if [ -n "$child_pid" ]; then
          kill -TERM "$child_pid" 2>/dev/null || true
        fi
        if [ -n "$tee_pid" ]; then
          kill -KILL "$tee_pid" 2>/dev/null || true
          wait "$tee_pid" 2>/dev/null || true
          tee_pid=""
        fi
        if [ -n "$diag_pid" ]; then
          kill -KILL "$diag_pid" 2>/dev/null || true
          wait "$diag_pid" 2>/dev/null || true
          diag_pid=""
        fi
        if [ "''${#cleanup_paths[@]}" -gt 0 ]; then
          rm --recursive --force -- "''${cleanup_paths[@]}"
        fi
      }

      forward_signal() {
        local sig="$1"
        termination_signal="$sig"
        signal_count=$((signal_count + 1))
        if [ -n "$child_pid" ]; then
          signal_forwarded=1
          kill "-$sig" "$child_pid" 2>/dev/null || true
        fi
      }

      wait_for_child() {
        local LC_ALL=C
        local pid="$1" status=0 before_count attempt=0 poll=0
        [[ "$pid" =~ ^[1-9][0-9]*$ ]] || die 1 "internal invariant: invalid child pid: $pid"
        while [ "$attempt" -lt "$WAIT_INTERRUPTS_MAX" ] && [ -z "$termination_signal" ]; do
          attempt=$((attempt + 1))
          before_count="$signal_count"
          set +o errexit
          wait "$pid"
          status=$?
          set -o errexit
          if [ "$signal_count" -eq "$before_count" ] || ! kill -0 "$pid" 2>/dev/null; then
            child_exit="$status"
            return 0
          fi
        done
        if [ -z "$termination_signal" ]; then
          die 1 "exceeded maximum signal interrupts ($WAIT_INTERRUPTS_MAX) waiting for child $pid"
        fi
        while [ "$poll" -lt "$CHILD_TERM_GRACE_POLLS" ]; do
          if ! kill -0 "$pid" 2>/dev/null; then
            set +o errexit
            wait "$pid"
            child_exit=$?
            set -o errexit
            return 0
          fi
          poll=$((poll + 1))
          sleep 0.1 || true
        done
        kill -KILL "$pid" 2>/dev/null || true
        set +o errexit
        wait "$pid"
        child_exit=$?
        set -o errexit
      }

      wait_for_helper() {
        local LC_ALL=C
        local pid="$1" poll=0
        [[ "$pid" =~ ^[1-9][0-9]*$ ]] || die 1 "internal invariant: invalid helper pid: $pid"
        while [ "$poll" -lt 50 ]; do
          if ! kill -0 "$pid" 2>/dev/null; then
            set +o errexit
            wait "$pid" 2>/dev/null
            set -o errexit
            return 0
          fi
          poll=$((poll + 1))
          sleep 0.1
        done
        kill -KILL "$pid" 2>/dev/null || true
        set +o errexit
        wait "$pid" 2>/dev/null
        set -o errexit
      }

      trap cleanup EXIT
      trap 'forward_signal TERM' TERM
      trap 'forward_signal INT' INT

      if [ "$kind" = "fuzz" ]; then
        binary="$1"
        shift
        corpus_dir="$data_dir/projects/$project/corpus/$target"
        crashes_dir="$data_dir/projects/$project/crashes/$run_id"
        verify_no_symlink_ancestors "$data_dir" "projects/$project/corpus/$target"
        verify_no_symlink_ancestors "$data_dir" "projects/$project/crashes/$run_id"
        mkdir --parents -- "$corpus_dir" "$crashes_dir"

        run_tmp="$(mktemp --directory "$tmp_root/garimpo-run.XXXXXX")"
        cleanup_paths=("$run_tmp")
        work_corpus="$run_tmp/corpus"
        crash_tmp="$run_tmp/crashes"
        mkdir --parents -- "$work_corpus" "$crash_tmp"

        log_fifo="$run_tmp/fuzzer.fifo"
        diag_fifo="$run_tmp/diag.fifo"
        log_file="$run_tmp/fuzzer.log"
        mkfifo "$log_fifo" "$diag_fifo"

        compute_fuzz_schedule "$budget"
        budget_marker="$run_tmp/budget-expired"

        fuzzer_args=("$work_corpus" "$corpus_dir")
        if [ -n "$seed_corpus" ]; then
          if [ -L "$seed_corpus" ]; then
            die 64 "GARIMPO_SEED_CORPUS_DIR must not be a symlink: $seed_corpus"
          fi
          if [ -d "$seed_corpus" ] && [ "$seed_corpus" != "$corpus_dir" ]; then
            fuzzer_args+=("$seed_corpus")
          fi
        fi
        fuzzer_args+=(
          "-max_total_time=$fuzz_budget"
          "-artifact_prefix=$crash_tmp/"
          "$@"
        )

        if [ -n "$termination_signal" ]; then
          if [ "$termination_signal" = "INT" ]; then
            exit 130
          fi
          exit 143
        fi

        (
          trap "" TERM INT
          exec tail --bytes="$LOG_TAIL_BYTES_MAX" < "$diag_fifo" > "$log_file"
        ) &
        diag_pid=$!

        (
          trap "" TERM INT
          exec tee -- "$diag_fifo" < "$log_fifo"
        ) &
        tee_pid=$!

        "$binary" "''${fuzzer_args[@]}" > "$log_fifo" 2>&1 &
        child_pid=$!
        if [ -n "$termination_signal" ] && [ "$signal_forwarded" -eq 0 ]; then
          signal_forwarded=1
          kill "-$termination_signal" "$child_pid" 2>/dev/null || true
        fi

        (
          sleep_pid=""
          on_watchdog_stop() {
            if [ -n "$sleep_pid" ]; then
              kill -TERM "$sleep_pid" 2>/dev/null || true
            fi
            exit 0
          }
          trap on_watchdog_stop TERM INT
          sleep "$fuzz_term_after" &
          sleep_pid=$!
          wait "$sleep_pid" 2>/dev/null || exit 0
          sleep_pid=""
          if kill -0 "$child_pid" 2>/dev/null; then
            printf 'garimpo-job-run: fuzz child %s exceeded %ss budget; sending SIGTERM\n' \
              "$child_pid" "$budget" >&2
            : > "$budget_marker"
            kill -TERM "$child_pid" 2>/dev/null || true
            sleep "$fuzz_kill_grace" &
            sleep_pid=$!
            wait "$sleep_pid" 2>/dev/null || exit 0
            sleep_pid=""
            if kill -0 "$child_pid" 2>/dev/null; then
              printf 'garimpo-job-run: fuzz child %s ignored SIGTERM; sending SIGKILL\n' \
                "$child_pid" >&2
              kill -KILL "$child_pid" 2>/dev/null || true
            fi
          fi
        ) &
        watchdog_pid=$!

        wait_for_child "$child_pid"
        child_pid=""
        stop_watchdog
        if [ -f "$budget_marker" ] && [ -z "$termination_signal" ]; then
          case "$child_exit" in
            "$LIBFUZZER_INTERRUPTED_EXIT" | 143)
              printf 'garimpo-job-run: fuzz child stopped at its budget (exit %s)\n' \
                "$child_exit" >&2
              child_exit=0
              ;;
          esac
        fi

        wait_for_helper "$tee_pid"
        tee_pid=""
        wait_for_helper "$diag_pid"
        diag_pid=""

        harvest_crashes "$crash_tmp" "$crashes_dir" "$log_file"
        merge_corpus "$work_corpus" "$corpus_dir" "$fuzz_merge_deadline"

        exit "$child_exit"
      fi

      report_dir="$data_dir/projects/$project/reports/$run_id"
      verify_no_symlink_ancestors "$data_dir" "projects/$project/reports/$run_id"
      mkdir --parents -- "$report_dir"

      run_tmp="$(mktemp --directory "$tmp_root/garimpo-run.XXXXXX")"
      cleanup_paths=("$run_tmp")
      mutants_out="$run_tmp/mutants-out"
      mkdir --parents -- "$mutants_out"

      if [ -L "$report_dir/changes.diff" ]; then
        die 1 "refusing symlink mutation diff file: $report_dir/changes.diff"
      fi
      if [ -L "$report_dir/src" ]; then
        die 1 "refusing symlink mutation source directory: $report_dir/src"
      fi
      if [ -d "$report_dir/src" ]; then
        if find -P "$report_dir/src" \( -type l -o \( ! -type f -a ! -type d \) \) \
          -print -quit | grep --quiet .; then
          die 1 "refusing symlink or special file inside mutation source directory: $report_dir/src"
        fi
        staged_src="$run_tmp/src"
        cp --recursive --no-dereference --no-preserve=ownership -- "$report_dir/src" "$staged_src"
        chmod --recursive u+rwX,go-rwx -- "$staged_src"
        if [ -f "$PWD/.cargo/config.toml" ] && [ ! -L "$PWD/.cargo/config.toml" ]; then
          cargo_home="$run_tmp/cargo-home"
          mkdir --parents -- "$cargo_home"
          cp --no-dereference -- "$PWD/.cargo/config.toml" "$cargo_home/config.toml"
          export CARGO_HOME="$cargo_home"
        fi
        cd "$staged_src"
      fi

      if is_cargo_mutants_cmd "$@"; then
        cargo_bin="$1"
        shift 2
        mutation_cmd=("$cargo_bin" mutants --output "$mutants_out" "$@")
      else
        mutation_bin="$1"
        shift
        mutation_cmd=("$mutation_bin" --output "$mutants_out" "$@")
      fi

      if [ -n "$termination_signal" ]; then
        if [ "$termination_signal" = "INT" ]; then
          exit 130
        fi
        exit 143
      fi

      "''${mutation_cmd[@]}" &
      child_pid=$!
      if [ -n "$termination_signal" ] && [ "$signal_forwarded" -eq 0 ]; then
        signal_forwarded=1
        kill "-$termination_signal" "$child_pid" 2>/dev/null || true
      fi

      start_snapshots "$mutants_out" "$report_dir"
      wait_for_child "$child_pid"
      child_pid=""
      stop_watchdog

      copy_mutation_outputs "$mutants_out" "$report_dir"
      if [ "$termination_signal" = "INT" ]; then
        exit 130
      fi
      if [ -n "$termination_signal" ]; then
        exit 143
      fi

      exit "$child_exit"
    '';
    meta = {
      description = "Container entrypoint wrapper for garimpo fuzzing and mutation jobs";
      homepage = "https://github.com/lorenzolfm/garimpo";
      license = pkgs.lib.licenses.asl20;
      mainProgram = "garimpo-job-run";
      platforms = systems;
    };
  };

  mockFuzz = pkgs.writeShellScript "mock-fuzz" ''
    set -euo pipefail
    work_corpus="$1"
    persistent_corpus="$2"
    shift 2

    artifact_prefix=""
    max_total_time=""
    saw_extra_flag=0
    seed_dir=""
    for arg in "$@"; do
      case "$arg" in
        -artifact_prefix=*) artifact_prefix="''${arg#-artifact_prefix=}" ;;
        -max_total_time=*) max_total_time="''${arg#-max_total_time=}" ;;
        -max_len=4096) saw_extra_flag=1 ;;
        -*) ;;
        *) seed_dir="$arg" ;;
      esac
    done

    if [ -n "''${MOCK_ARGS_LOG:-}" ]; then
      printf 'work=%s\npersistent=%s\nseed=%s\nbudget=%s\nprefix=%s\nextra=%s\n' \
        "$work_corpus" "$persistent_corpus" "$seed_dir" \
        "$max_total_time" "$artifact_prefix" "$saw_extra_flag" > "$MOCK_ARGS_LOG"
    fi

    case "''${MOCK_MODE:-normal}" in
      normal)
        printf 'corpus-alpha' > "$work_corpus/new_1"
        printf 'corpus-beta' > "$work_corpus/new_2"
        printf '%s\n' '#1024 DONE cov: 42 ft: 99 corp: 2/23b exec/s: 512 rss: 32Mb'
        exit 0
        ;;
      crashes)
        printf 'pre-crash-seed' > "$work_corpus/before_crash"
        chmod 0666 "$work_corpus/before_crash"
        printf 'crash-payload-generic' > "''${artifact_prefix}crash-deadbeef"
        printf 'crash-backslash-payload' > "''${artifact_prefix}crash\\weird"
        printf 'oom-payload' > "''${artifact_prefix}oom-1111"
        printf 'timeout-payload' > "''${artifact_prefix}timeout-2222"
        printf 'leak-payload' > "''${artifact_prefix}leak-3333"
        printf 'slow-payload' > "''${artifact_prefix}slow-unit-4444"
        printf 'ERROR: libFuzzer: deadly signal\n' >&2
        exit 77
        ;;
      panic)
        printf 'panic-payload' > "''${artifact_prefix}crash-aaaa"
        printf "junk\x00binary\nthread 'main' panicked at src/lib.rs:12:5: boom\n" >&2
        exit 77
        ;;
      noisy_panic)
        printf 'noisy-panic-payload' > "''${artifact_prefix}crash-cccc"
        head --bytes=1500000 /dev/zero | tr '\0' 'x'
        printf "\nthread 'main' panicked at src/lib.rs:99:1: after-noise\n" >&2
        exit 77
        ;;
      asan)
        printf 'asan-payload' > "''${artifact_prefix}crash-bbbb"
        printf 'ERROR: AddressSanitizer: heap-buffer-overflow on address 0x1\n' >&2
        exit 1
        ;;
      sigterm)
        stop_requested=0
        on_term() {
          stop_requested=1
        }
        trap on_term TERM
        : > "$MOCK_READY_FILE"
        step=0
        while [ "$stop_requested" -eq 0 ] && [ "$step" -lt 400 ]; do
          step=$((step + 1))
          sleep 0.05
        done
        printf 'flushed-on-term' > "$work_corpus/flushed"
        : > "$MOCK_TERM_FILE"
        printf '%s\n' '#50 DONE cov: 10 ft: 12 corp: 1/15b exec/s: 100 rss: 20Mb'
        exit 0
        ;;
      overrun_term)
        stop_requested=0
        on_term() {
          stop_requested=1
        }
        trap on_term TERM
        step=0
        while [ "$stop_requested" -eq 0 ] && [ "$step" -lt 400 ]; do
          step=$((step + 1))
          sleep 0.05
        done
        if [ "$stop_requested" -eq 1 ]; then
          printf 'flushed-on-budget' > "$work_corpus/budget_flushed"
          : > "$MOCK_TERM_FILE"
          exit 72
        fi
        exit 0
        ;;
      overrun_kill)
        trap "" TERM
        printf 'before-budget-kill' > "$work_corpus/before_kill"
        step=0
        while [ "$step" -lt 400 ]; do
          step=$((step + 1))
          sleep 0.05
        done
        exit 0
        ;;
      sigterm_stubborn)
        trap "" TERM
        mkdir --parents "$out_dir/mutants.out"
        printf '{"outcomes":[{"scenario":"Baseline","summary":"Success"}]}\n' \
          > "$out_dir/mutants.out/outcomes.json"
        : > "$MOCK_READY_FILE"
        sleep 60
        ;;
      *)
        exit 99
        ;;
    esac
  '';

  mockMutants = pkgs.writeShellScript "mock-mutants" ''
    set -euo pipefail
    out_dir=""
    expect_output=0
    args_seen=""
    for arg in "$@"; do
      if [ "$expect_output" -eq 1 ]; then
        out_dir="$arg"
        expect_output=0
        continue
      fi
      case "$arg" in
        --output) expect_output=1 ;;
        --output=*) out_dir="''${arg#--output=}" ;;
        *) args_seen="''${args_seen} ''${arg}" ;;
      esac
    done

    if [ -n "''${MOCK_ARGS_LOG:-}" ]; then
      exec_ok="no"
      if [ -n "''${MOCK_CHECK_EXEC:-}" ] && [ -x "$MOCK_CHECK_EXEC" ]; then
        exec_ok="yes"
      fi
      printf 'out=%s\nargs=%s\npwd=%s\ncargo_home=%s\nexec_ok=%s\n' \
        "$out_dir" "$args_seen" "$PWD" "''${CARGO_HOME:-}" "$exec_ok" > "$MOCK_ARGS_LOG"
    fi

    case "''${MOCK_MODE:-nested}" in
      nested)
        mkdir --parents "$out_dir/mutants.out/diff"
        printf '[{}]\n' > "$out_dir/mutants.out/mutants.json"
        printf '{"outcomes":[{"scenario":"Baseline","summary":"Success"}]}\n' \
          > "$out_dir/mutants.out/outcomes.json"
        printf -- '--- a/src/lib.rs\n+++ b/src/lib.rs\n' \
          > "$out_dir/mutants.out/diff/0001.diff"
        printf 'src/lib.rs:10: missed\n' > "$out_dir/mutants.out/missed.txt"
        chmod 0666 "$out_dir/mutants.out/missed.txt"
        mkdir --parents "$out_dir/mutants.out/diff/a/b/c"
        printf 'deep diff\n' > "$out_dir/mutants.out/diff/a/b/c/deep.diff"
        exit 2
        ;;
      flat)
        mkdir --parents "$out_dir/diff"
        printf '{"outcomes":[]}\n' > "$out_dir/outcomes.json"
        printf -- '--- flat\n' > "$out_dir/diff/0002.diff"
        printf -- '--- hidden\n' > "$out_dir/.hidden.diff"
        exit 0
        ;;
      symlink)
        mkdir --parents "$out_dir/mutants.out"
        ln -s "$MOCK_SYMLINK_TARGET" "$out_dir/mutants.out/outcomes.json"
        exit 0
        ;;
      sigterm)
        stop_requested=0
        on_term() {
          stop_requested=1
        }
        trap on_term TERM
        : > "$MOCK_READY_FILE"
        step=0
        while [ "$stop_requested" -eq 0 ] && [ "$step" -lt 400 ]; do
          step=$((step + 1))
          sleep 0.05
        done
        mkdir --parents "$out_dir/mutants.out"
        printf '{"outcomes":[{"scenario":"Baseline","summary":"Success"}]}\n' \
          > "$out_dir/mutants.out/outcomes.json"
        : > "$MOCK_TERM_FILE"
        exit 143
        ;;
      sigterm_stubborn)
        trap "" TERM
        mkdir --parents "$out_dir/mutants.out"
        printf '{"outcomes":[{"scenario":"Baseline","summary":"Success"}]}\n' \
          > "$out_dir/mutants.out/outcomes.json"
        : > "$MOCK_READY_FILE"
        sleep 60
        ;;
      killed)
        mkdir --parents "$out_dir/mutants.out/diff"
        printf '[\n  {}\n]' > "$out_dir/mutants.out/mutants.json"
        printf -- '--- kept\n' > "$out_dir/mutants.out/diff/0001.diff"
        printf '{\n  "outcomes": [\n    {}\n  ]\n}' > "$out_dir/mutants.out/outcomes.json"
        until [ -f "$MOCK_COPIED_FILE" ]; do
          sleep 0.05
        done
        printf '{\n  "outcomes": [\n    {}' > "$out_dir/mutants.out/outcomes.json"
        printf -- '--- later\n' > "$out_dir/mutants.out/diff/0002.diff"
        step=0
        while [ ! -e "$MOCK_STOP_FILE" ] && [ "$step" -lt 1200 ]; do
          step=$((step + 1))
          sleep 0.05
        done
        ;;
      *)
        exit 99
        ;;
    esac
  '';

  mockCargo = pkgs.writeShellScript "cargo" ''
    set -euo pipefail
    if [ "$1" != "mutants" ]; then
      exit 98
    fi
    shift
    exec ${mockMutants} "$@"
  '';

  runnerEntrypointCheck =
    pkgs.runCommand "garimpo-runner-entrypoint-check"
      {
        nativeBuildInputs = [
          runnerEntrypoint
          pkgs.coreutils
          pkgs.findutils
          pkgs.gnugrep
        ];
      }
      ''
        set -euo pipefail

        fail() {
          printf 'FAIL: %s\n' "$*" >&2
          exit 1
        }

        assert_eq() {
          local actual="$1" expected="$2" label="$3"
          if [ "$actual" != "$expected" ]; then
            fail "$label: expected '$expected', got '$actual'"
          fi
        }

        wait_for_file() {
          local path="$1" step
          for ((step = 0; step < 200; step++)); do
            if [ -e "$path" ]; then
              return 0
            fi
            sleep 0.05
          done
          fail "timed out waiting for $path"
        }

        test_fuzz_normal_and_corpus_merge() {
          local root data tmp seed args_log status=0
          root="$(mktemp --directory "$NIX_BUILD_TOP/fuzz-normal.XXXXXX")"
          data="$root/data"
          tmp="$root/tmp"
          seed="$root/seed"
          args_log="$root/args.log"
          mkdir --parents "$data" "$tmp" "$seed"
          printf 'seed-0' > "$seed/init"

          TMPDIR="$tmp" \
          GARIMPO_RUN_ID="run-001" \
          GARIMPO_PROJECT="elo" \
          GARIMPO_TARGET="machines" \
          GARIMPO_KIND="fuzz" \
          GARIMPO_COMMIT_SHA="a1b2c3d4" \
          GARIMPO_DATA_DIR="$data" \
          GARIMPO_TIME_BUDGET_SECONDS="45" \
          GARIMPO_SEED_CORPUS_DIR="$seed" \
          MOCK_MODE="normal" \
          MOCK_ARGS_LOG="$args_log" \
            garimpo-job-run ${mockFuzz} -max_len=4096 || status=$?

          assert_eq "$status" "0" "fuzz normal exit code"
          grep --quiet --fixed-strings "budget=41" "$args_log" || fail "missing max_total_time"
          grep --quiet --extended-regexp "^prefix=$tmp/garimpo-run\.[^/]+/crashes/$" "$args_log" ||
            fail "missing isolated artifact_prefix"
          grep --quiet --fixed-strings \
            "persistent=$data/projects/elo/corpus/machines" "$args_log" ||
            fail "missing persistent corpus arg"
          grep --quiet --fixed-strings "seed=$seed" "$args_log" || fail "missing seed corpus arg"
          grep --quiet --fixed-strings "extra=1" "$args_log" || fail "missing extra flag"

          [ -d "$data/projects/elo/crashes/run-001" ] || fail "crashes dir not created"
          assert_eq "$(find "$data/projects/elo/crashes/run-001" -mindepth 1 | wc -l)" "0" \
            "crashes dir should be empty"
          assert_eq "$(find "$tmp" -mindepth 1 | wc -l)" "0" "tmp dir not cleaned up"

          local sha_a sha_b
          sha_a="$(printf 'corpus-alpha' | sha256sum | cut --delimiter=' ' --fields=1)"
          sha_b="$(printf 'corpus-beta' | sha256sum | cut --delimiter=' ' --fields=1)"
          [ -f "$data/projects/elo/corpus/machines/$sha_a" ] || fail "missing merged corpus-alpha"
          [ -f "$data/projects/elo/corpus/machines/$sha_b" ] || fail "missing merged corpus-beta"
          assert_eq "$(cat "$data/projects/elo/corpus/machines/$sha_a")" "corpus-alpha" \
            "corpus-alpha bytes"
          assert_eq "$(find "$data/projects/elo/corpus/machines" -type f | wc -l)" "2" \
            "merged corpus file count"
        }

        test_fuzz_crashes_hashing_and_classification() {
          local root data tmp status=0
          root="$(mktemp --directory "$NIX_BUILD_TOP/fuzz-crashes.XXXXXX")"
          data="$root/data"
          tmp="$root/tmp"
          mkdir --parents "$data" "$tmp"

          TMPDIR="$tmp" \
          GARIMPO_RUN_ID="run-crash-1" \
          GARIMPO_PROJECT="elo" \
          GARIMPO_TARGET="compact_size" \
          GARIMPO_KIND="fuzz" \
          GARIMPO_COMMIT_SHA="DEADBEEF1234" \
          GARIMPO_DATA_DIR="$data" \
          GARIMPO_TIME_BUDGET_SECONDS="30" \
          MOCK_MODE="crashes" \
            garimpo-job-run ${mockFuzz} || status=$?

          assert_eq "$status" "77" "fuzz crash exit code"

          local cdir="$data/projects/elo/crashes/run-crash-1"
          local s_crash s_bs s_oom s_to s_leak s_slow s_seed
          s_crash="$(printf 'crash-payload-generic' | sha256sum | cut --delimiter=' ' --fields=1)"
          s_bs="$(printf 'crash-backslash-payload' | sha256sum | cut --delimiter=' ' --fields=1)"
          s_oom="$(printf 'oom-payload' | sha256sum | cut --delimiter=' ' --fields=1)"
          s_to="$(printf 'timeout-payload' | sha256sum | cut --delimiter=' ' --fields=1)"
          s_leak="$(printf 'leak-payload' | sha256sum | cut --delimiter=' ' --fields=1)"
          s_slow="$(printf 'slow-payload' | sha256sum | cut --delimiter=' ' --fields=1)"
          s_seed="$(printf 'pre-crash-seed' | sha256sum | cut --delimiter=' ' --fields=1)"

          [ -f "$cdir/compact_size-deadbeef1234-crash-$s_crash" ] || fail "missing crash artifact"
          [ -f "$cdir/compact_size-deadbeef1234-crash-$s_bs" ] ||
            fail "missing backslash-named crash artifact"
          [ -f "$cdir/compact_size-deadbeef1234-oom-$s_oom" ] || fail "missing oom artifact"
          [ -f "$cdir/compact_size-deadbeef1234-timeout-$s_to" ] || fail "missing timeout artifact"
          [ -f "$cdir/compact_size-deadbeef1234-leak-$s_leak" ] || fail "missing leak artifact"
          [ -f "$cdir/compact_size-deadbeef1234-slow_unit-$s_slow" ] ||
            fail "missing slow_unit artifact"
          assert_eq "$(cat "$cdir/compact_size-deadbeef1234-crash-$s_crash")" \
            "crash-payload-generic" "crash payload bytes"
          assert_eq "$(find "$cdir" -name '.tmp.*' | wc -l)" "0" "no leftover tmp files"
          [ -f "$data/projects/elo/corpus/compact_size/$s_seed" ] ||
            fail "pre-crash corpus not merged"

          status=0
          TMPDIR="$tmp" \
          GARIMPO_RUN_ID="run-panic-1" \
          GARIMPO_PROJECT="elo" \
          GARIMPO_TARGET="frame" \
          GARIMPO_KIND="fuzz" \
          GARIMPO_COMMIT_REF="0123456789abcdef" \
          GARIMPO_DATA_DIR="$data" \
          GARIMPO_TIME_BUDGET_SECONDS="30" \
          MOCK_MODE="panic" \
            garimpo-job-run ${mockFuzz} || status=$?

          assert_eq "$status" "77" "fuzz panic exit code"
          local s_panic
          s_panic="$(printf 'panic-payload' | sha256sum | cut --delimiter=' ' --fields=1)"
          [ -f "$data/projects/elo/crashes/run-panic-1/frame-0123456789abcdef-panic-$s_panic" ] ||
            fail "missing panic-classified crash artifact"

          status=0
          TMPDIR="$tmp" \
          GARIMPO_RUN_ID="run-noisy-1" \
          GARIMPO_PROJECT="elo" \
          GARIMPO_TARGET="frame" \
          GARIMPO_KIND="fuzz" \
          GARIMPO_COMMIT_SHA="0123456789abcdef" \
          GARIMPO_DATA_DIR="$data" \
          GARIMPO_TIME_BUDGET_SECONDS="30" \
          MOCK_MODE="noisy_panic" \
            garimpo-job-run ${mockFuzz} > /dev/null || status=$?

          assert_eq "$status" "77" "fuzz noisy panic exit code"
          local s_noisy
          s_noisy="$(printf 'noisy-panic-payload' | sha256sum | cut --delimiter=' ' --fields=1)"
          [ -f "$data/projects/elo/crashes/run-noisy-1/frame-0123456789abcdef-panic-$s_noisy" ] ||
            fail "missing noisy panic crash artifact"

          status=0
          TMPDIR="$tmp" \
          GARIMPO_RUN_ID="run-asan-1" \
          GARIMPO_PROJECT="elo" \
          GARIMPO_TARGET="block" \
          GARIMPO_KIND="fuzz" \
          GARIMPO_COMMIT_SHA="abcdef0" \
          GARIMPO_DATA_DIR="$data" \
          GARIMPO_TIME_BUDGET_SECONDS="30" \
          MOCK_MODE="asan" \
            garimpo-job-run ${mockFuzz} || status=$?

          assert_eq "$status" "1" "fuzz asan exit code"
          local s_asan
          s_asan="$(printf 'asan-payload' | sha256sum | cut --delimiter=' ' --fields=1)"
          [ -f "$data/projects/elo/crashes/run-asan-1/block-abcdef0-asan-$s_asan" ] ||
            fail "missing asan-classified crash artifact"
        }

        test_fuzz_sigterm_forwarding() {
          local root data tmp ready term_seen pid status=0
          root="$(mktemp --directory "$NIX_BUILD_TOP/fuzz-sigterm.XXXXXX")"
          data="$root/data"
          tmp="$root/tmp"
          ready="$root/ready"
          term_seen="$root/term-seen"
          mkdir --parents "$data" "$tmp"

          TMPDIR="$tmp" \
          GARIMPO_RUN_ID="run-term-1" \
          GARIMPO_PROJECT="elo" \
          GARIMPO_TARGET="utxo" \
          GARIMPO_KIND="fuzz" \
          GARIMPO_COMMIT_SHA="1234567" \
          GARIMPO_DATA_DIR="$data" \
          GARIMPO_TIME_BUDGET_SECONDS="600" \
          MOCK_MODE="sigterm" \
          MOCK_READY_FILE="$ready" \
          MOCK_TERM_FILE="$term_seen" \
            garimpo-job-run ${mockFuzz} &
          pid=$!

          wait_for_file "$ready"
          kill -TERM "$pid"
          wait "$pid" || status=$?

          assert_eq "$status" "0" "fuzz sigterm clean flush exit code"
          [ -f "$term_seen" ] || fail "child did not receive SIGTERM"
          local s_flushed
          s_flushed="$(printf 'flushed-on-term' | sha256sum | cut --delimiter=' ' --fields=1)"
          [ -f "$data/projects/elo/corpus/utxo/$s_flushed" ] ||
            fail "corpus flushed during SIGTERM was not merged"
        }

        test_fuzz_budget_watchdog_and_merge_reserve() {
          local root data tmp args_log term_seen t0 t1 elapsed status=0
          root="$(mktemp --directory "$NIX_BUILD_TOP/fuzz-budget.XXXXXX")"
          data="$root/data"
          tmp="$root/tmp"
          args_log="$root/args.log"
          term_seen="$root/term-seen"
          mkdir --parents "$data" "$tmp"

          t0="$SECONDS"
          TMPDIR="$tmp" \
          GARIMPO_RUN_ID="run-budget-term" \
          GARIMPO_PROJECT="elo" \
          GARIMPO_TARGET="watchdog" \
          GARIMPO_KIND="fuzz" \
          GARIMPO_COMMIT_SHA="1234567" \
          GARIMPO_DATA_DIR="$data" \
          GARIMPO_TIME_BUDGET_SECONDS="2" \
          MOCK_MODE="overrun_term" \
          MOCK_ARGS_LOG="$args_log" \
          MOCK_TERM_FILE="$term_seen" \
            garimpo-job-run ${mockFuzz} || status=$?
          t1="$SECONDS"
          elapsed=$((t1 - t0))

          assert_eq "$status" "0" "budget watchdog SIGTERM exit code"
          grep --quiet --fixed-strings "budget=2" "$args_log" ||
            fail "small budget should pass full max_total_time"
          [ -f "$term_seen" ] || fail "watchdog did not deliver SIGTERM to overrun fuzz child"
          if [ "$elapsed" -gt 10 ]; then
            fail "overrun_term child outlived budget margin: elapsed=''${elapsed}s"
          fi
          local s_term
          s_term="$(printf 'flushed-on-budget' | sha256sum | cut --delimiter=' ' --fields=1)"
          [ -f "$data/projects/elo/corpus/watchdog/$s_term" ] ||
            fail "corpus flushed on budget SIGTERM was not merged"

          status=0
          t0="$SECONDS"
          TMPDIR="$tmp" \
          GARIMPO_RUN_ID="run-budget-kill" \
          GARIMPO_PROJECT="elo" \
          GARIMPO_TARGET="watchdog" \
          GARIMPO_KIND="fuzz" \
          GARIMPO_COMMIT_SHA="1234567" \
          GARIMPO_DATA_DIR="$data" \
          GARIMPO_TIME_BUDGET_SECONDS="2" \
          MOCK_MODE="overrun_kill" \
            garimpo-job-run ${mockFuzz} || status=$?
          t1="$SECONDS"
          elapsed=$((t1 - t0))

          assert_eq "$status" "137" "budget watchdog SIGKILL exit code"
          if [ "$elapsed" -gt 12 ]; then
            fail "overrun_kill child outlived budget margin: elapsed=''${elapsed}s"
          fi
          local s_kill
          s_kill="$(printf 'before-budget-kill' | sha256sum | cut --delimiter=' ' --fields=1)"
          [ -f "$data/projects/elo/corpus/watchdog/$s_kill" ] ||
            fail "corpus written before budget SIGKILL was not merged"

          status=0
          t0="$SECONDS"
          TMPDIR="$tmp" \
          GARIMPO_RUN_ID="run-budget-reserve" \
          GARIMPO_PROJECT="elo" \
          GARIMPO_TARGET="watchdog" \
          GARIMPO_KIND="fuzz" \
          GARIMPO_COMMIT_SHA="1234567" \
          GARIMPO_DATA_DIR="$data" \
          GARIMPO_TIME_BUDGET_SECONDS="400" \
          MOCK_MODE="normal" \
          MOCK_ARGS_LOG="$args_log" \
            garimpo-job-run ${mockFuzz} || status=$?
          t1="$SECONDS"
          elapsed=$((t1 - t0))

          assert_eq "$status" "0" "large budget normal exit code"
          grep --quiet --fixed-strings "budget=370" "$args_log" ||
            fail "large budget did not reserve 30s for post-fuzz merge"
          if [ "$elapsed" -gt 5 ]; then
            fail "fast exit on large budget waited for watchdog: elapsed=''${elapsed}s"
          fi
        }

        test_mutation_outputs_and_cargo_subcommand() {
          local root data tmp args_log bin_dir secret status=0
          root="$(mktemp --directory "$NIX_BUILD_TOP/mutants-normal.XXXXXX")"
          data="$root/data"
          tmp="$root/tmp"
          args_log="$root/args.log"
          bin_dir="$root/bin"
          secret="$root/secret.txt"
          mkdir --parents "$data" "$tmp" "$bin_dir"
          ln -s ${mockCargo} "$bin_dir/cargo"
          printf 'top-secret\n' > "$secret"

          PATH="$bin_dir:$PATH" \
          TMPDIR="$tmp" \
          GARIMPO_RUN_ID="mut-001" \
          GARIMPO_PROJECT="elo" \
          GARIMPO_TARGET="elo-mutants" \
          GARIMPO_KIND="mutation" \
          GARIMPO_COMMIT_SHA="a1b2c3d" \
          GARIMPO_DATA_DIR="$data" \
          MOCK_MODE="nested" \
          MOCK_ARGS_LOG="$args_log" \
            garimpo-job-run cargo mutants --package elo -- --nocapture || status=$?

          assert_eq "$status" "2" "mutation missed-mutants exit code"
          grep --quiet --extended-regexp "^out=$tmp/garimpo-run\.[^/]+/mutants-out$" "$args_log" ||
            fail "missing isolated --output arg"
          grep --quiet --fixed-strings "args= --package elo -- --nocapture" "$args_log" ||
            fail "extra mutation args not preserved"
          [ -f "$data/projects/elo/reports/mut-001/mutants.json" ] ||
            fail "missing mutants.json"
          [ -f "$data/projects/elo/reports/mut-001/outcomes.json" ] ||
            fail "missing outcomes.json"
          [ -f "$data/projects/elo/reports/mut-001/diff/0001.diff" ] ||
            fail "missing missed diff"
          [ -f "$data/projects/elo/reports/mut-001/missed.txt" ] ||
            fail "missing missed.txt"

          status=0
          TMPDIR="$tmp" \
          GARIMPO_RUN_ID="mut-002" \
          GARIMPO_PROJECT="elo" \
          GARIMPO_TARGET="elo-mutants" \
          GARIMPO_KIND="mutation" \
          GARIMPO_COMMIT_SHA="a1b2c3d" \
          GARIMPO_DATA_DIR="$data" \
          MOCK_MODE="flat" \
            garimpo-job-run ${mockMutants} --jobs 2 || status=$?

          assert_eq "$status" "0" "flat mutation exit code"
          [ -f "$data/projects/elo/reports/mut-002/outcomes.json" ] ||
            fail "missing flat outcomes.json"
          [ -f "$data/projects/elo/reports/mut-002/diff/0002.diff" ] ||
            fail "missing flat diff"
          [ ! -e "$data/projects/elo/reports/mut-002/.hidden.diff" ] ||
            fail "hidden diff file should not be copied"

          status=0
          TMPDIR="$tmp" \
          GARIMPO_RUN_ID="mut-003" \
          GARIMPO_PROJECT="elo" \
          GARIMPO_TARGET="elo-mutants" \
          GARIMPO_KIND="mutation" \
          GARIMPO_COMMIT_SHA="a1b2c3d" \
          GARIMPO_DATA_DIR="$data" \
          MOCK_MODE="nested" \
            garimpo-job-run "$bin_dir/cargo" mutants --package elo || status=$?

          assert_eq "$status" "2" "absolute cargo path mutation exit code"
          [ -f "$data/projects/elo/reports/mut-003/outcomes.json" ] ||
            fail "missing outcomes.json for absolute cargo path"

          mkdir --parents "$root/outside/b/c" "$data/projects/elo/reports/mut-link/diff"
          ln -s "$root/outside" "$data/projects/elo/reports/mut-link/diff/a"
          status=0
          TMPDIR="$tmp" GARIMPO_DATA_DIR="$data" GARIMPO_RUN_ID="mut-link" \
          GARIMPO_PROJECT="elo" GARIMPO_TARGET="elo-mutants" GARIMPO_KIND="mutation" \
          GARIMPO_COMMIT_SHA="a1b2c3d" MOCK_MODE="nested" \
            garimpo-job-run ${mockMutants} > /dev/null 2>&1 || status=$?
          assert_eq "$status" "1" "refuse a symlink above an existing diff directory"
          [ ! -e "$root/outside/b/c/deep.diff" ] || fail "diff escaped the report directory"

          status=0
          TMPDIR="$tmp" \
          GARIMPO_RUN_ID="mut-symlink" \
          GARIMPO_PROJECT="elo" \
          GARIMPO_TARGET="elo-mutants" \
          GARIMPO_KIND="mutation" \
          GARIMPO_COMMIT_SHA="a1b2c3d" \
          GARIMPO_DATA_DIR="$data" \
          MOCK_MODE="symlink" \
          MOCK_SYMLINK_TARGET="$secret" \
            garimpo-job-run ${mockMutants} > /dev/null 2>&1 || status=$?

          assert_eq "$status" "1" "symlink outcomes.json should fail with exit 1"
          [ ! -e "$data/projects/elo/reports/mut-symlink/outcomes.json" ] ||
            fail "symlink outcomes.json should not be copied"
        }

        test_mutation_sigterm_forwarding() {
          local root data tmp ready term_seen pid status=0
          root="$(mktemp --directory "$NIX_BUILD_TOP/mutants-sigterm.XXXXXX")"
          data="$root/data"
          tmp="$root/tmp"
          ready="$root/ready"
          term_seen="$root/term-seen"
          mkdir --parents "$data" "$tmp"

          TMPDIR="$tmp" \
          GARIMPO_RUN_ID="mut-term-1" \
          GARIMPO_PROJECT="elo" \
          GARIMPO_TARGET="elo-mutants" \
          GARIMPO_KIND="mutation" \
          GARIMPO_COMMIT_SHA="a1b2c3d" \
          GARIMPO_DATA_DIR="$data" \
          MOCK_MODE="sigterm" \
          MOCK_READY_FILE="$ready" \
          MOCK_TERM_FILE="$term_seen" \
            garimpo-job-run ${mockMutants} &
          pid=$!

          wait_for_file "$ready"
          kill -TERM "$pid"
          wait "$pid" || status=$?

          assert_eq "$status" "143" "mutation sigterm exit code"
          [ -f "$term_seen" ] || fail "mutation child did not receive SIGTERM"
          [ -f "$data/projects/elo/reports/mut-term-1/outcomes.json" ] ||
            fail "partial outcomes.json not copied on SIGTERM"
        }

        test_mutation_sigterm_stubborn_child() {
          local root data tmp ready pid status=0
          root="$(mktemp --directory "$NIX_BUILD_TOP/mutants-stubborn.XXXXXX")"
          data="$root/data"
          tmp="$root/tmp"
          ready="$root/ready"
          mkdir --parents "$data" "$tmp"

          TMPDIR="$tmp" \
          GARIMPO_RUN_ID="mut-stubborn-1" \
          GARIMPO_PROJECT="elo" \
          GARIMPO_TARGET="elo-mutants" \
          GARIMPO_KIND="mutation" \
          GARIMPO_COMMIT_SHA="a1b2c3d" \
          GARIMPO_DATA_DIR="$data" \
          MOCK_MODE="sigterm_stubborn" \
          MOCK_READY_FILE="$ready" \
            garimpo-job-run ${mockMutants} &
          pid=$!

          wait_for_file "$ready"
          kill -TERM "$pid"
          wait "$pid" || status=$?

          assert_eq "$status" "143" "stubborn mutation sigterm exit code"
          [ -f "$data/projects/elo/reports/mut-stubborn-1/outcomes.json" ] ||
            fail "partial outcomes.json not copied after killing stubborn child"
        }

        test_mutation_keeps_results_when_killed() {
          local root data tmp report stop held reader pid step status=0
          root="$(mktemp --directory "$NIX_BUILD_TOP/mutants-killed.XXXXXX")"
          data="$root/data"
          tmp="$root/tmp"
          report="$data/projects/elo/reports/mut-killed-1"
          stop="$root/stop"
          held="$root/held"
          mkdir --parents "$data" "$tmp"
          mkfifo "$held"
          cat "$held" > /dev/null &
          reader=$!

          TMPDIR="$tmp" \
          GARIMPO_RUN_ID="mut-killed-1" \
          GARIMPO_PROJECT="elo" \
          GARIMPO_TARGET="elo-mutants" \
          GARIMPO_KIND="mutation" \
          GARIMPO_COMMIT_SHA="a1b2c3d" \
          GARIMPO_DATA_DIR="$data" \
          MOCK_MODE="killed" \
          MOCK_COPIED_FILE="$report/outcomes.json" \
          MOCK_STOP_FILE="$stop" \
            garimpo-job-run ${mockMutants} > "$held" &
          pid=$!

          wait_for_file "$report/diff/0002.diff"
          kill -KILL "$pid"
          wait "$pid" || status=$?
          : > "$stop"

          assert_eq "$status" "137" "killed mutation exit code"
          assert_eq "$(tail --lines=1 "$report/outcomes.json")" "}" "snapshot of whole outcomes"
          [ -f "$report/mutants.json" ] || fail "snapshot has no mutants.json"
          [ -f "$report/diff/0001.diff" ] || fail "snapshot has no diff"

          for ((step = 0; step < 800; step++)); do
            kill -0 "$reader" 2>/dev/null || break
            sleep 0.05
          done
          ! kill -0 "$reader" 2>/dev/null || fail "snapshots outlived the killed entrypoint"
        }

        test_mutation_staged_source_and_cargo_home() {
          local root data tmp img_ws args_log status=0
          root="$(mktemp --directory "$NIX_BUILD_TOP/mutants-staged.XXXXXX")"
          data="$root/data"
          tmp="$root/tmp"
          img_ws="$root/image-workspace"
          args_log="$root/args.log"
          mkdir --parents "$data/projects/elo/reports/mut-diff-1/src/src" \
            "$data/projects/elo/reports/mut-diff-1/src/scripts" \
            "$tmp" "$img_ws/.cargo"
          printf '[source.crates-io]\nreplace-with = "vendored-sources"\n' \
            > "$img_ws/.cargo/config.toml"
          printf 'pub fn pr_code() -> u32 { 42 }\n' \
            > "$data/projects/elo/reports/mut-diff-1/src/src/lib.rs"
          printf 'exit 0\n' \
            > "$data/projects/elo/reports/mut-diff-1/src/scripts/helper.sh"
          chmod 755 "$data/projects/elo/reports/mut-diff-1/src/scripts/helper.sh"
          printf -- '--- a/src/lib.rs\n+++ b/src/lib.rs\n' \
            > "$data/projects/elo/reports/mut-diff-1/changes.diff"

          (
            cd "$img_ws"
            TMPDIR="$tmp" \
            GARIMPO_RUN_ID="mut-diff-1" \
            GARIMPO_PROJECT="elo" \
            GARIMPO_TARGET="elo-mutants" \
            GARIMPO_KIND="mutation" \
            GARIMPO_COMMIT_SHA="a1b2c3d" \
            GARIMPO_DATA_DIR="$data" \
            MOCK_MODE="flat" \
            MOCK_ARGS_LOG="$args_log" \
            MOCK_CHECK_EXEC="scripts/helper.sh" \
              garimpo-job-run ${mockMutants} \
                --in-diff "$data/projects/elo/reports/mut-diff-1/changes.diff"
          ) || status=$?

          assert_eq "$status" "0" "staged mutation diff exit code"
          grep --quiet --extended-regexp "^pwd=$tmp/garimpo-run\.[^/]+/src$" "$args_log" ||
            fail "staged mutation did not cd into isolated src copy"
          grep --quiet --extended-regexp "^cargo_home=$tmp/garimpo-run\.[^/]+/cargo-home$" \
            "$args_log" || fail "staged mutation did not propagate CARGO_HOME"
          grep --quiet --fixed-strings -- "exec_ok=yes" "$args_log" ||
            fail "staged mutation did not preserve executable bit on scripts/helper.sh"
          grep --quiet --fixed-strings -- \
            "--in-diff $data/projects/elo/reports/mut-diff-1/changes.diff" "$args_log" ||
            fail "staged mutation did not forward --in-diff"
          [ -f "$data/projects/elo/reports/mut-diff-1/outcomes.json" ] ||
            fail "missing outcomes.json for staged mutation diff"

          mkdir --parents "$data/projects/elo/reports/mut-diff-link/src"
          ln -s "$img_ws/.cargo/config.toml" \
            "$data/projects/elo/reports/mut-diff-link/src/escape"
          status=0
          (
            cd "$img_ws"
            TMPDIR="$tmp" \
            GARIMPO_RUN_ID="mut-diff-link" \
            GARIMPO_PROJECT="elo" \
            GARIMPO_TARGET="elo-mutants" \
            GARIMPO_KIND="mutation" \
            GARIMPO_COMMIT_SHA="a1b2c3d" \
            GARIMPO_DATA_DIR="$data" \
            MOCK_MODE="flat" \
              garimpo-job-run ${mockMutants} > /dev/null 2>&1
          ) || status=$?
          assert_eq "$status" "1" "symlink inside staged src should fail with exit 1"

          mkdir --parents "$data/projects/elo/reports/mut-diff-difflink"
          ln -s "$img_ws/.cargo/config.toml" \
            "$data/projects/elo/reports/mut-diff-difflink/changes.diff"
          status=0
          (
            cd "$img_ws"
            TMPDIR="$tmp" \
            GARIMPO_RUN_ID="mut-diff-difflink" \
            GARIMPO_PROJECT="elo" \
            GARIMPO_TARGET="elo-mutants" \
            GARIMPO_KIND="mutation" \
            GARIMPO_COMMIT_SHA="a1b2c3d" \
            GARIMPO_DATA_DIR="$data" \
            MOCK_MODE="flat" \
              garimpo-job-run ${mockMutants} > /dev/null 2>&1
          ) || status=$?
          assert_eq "$status" "1" "symlink changes.diff should fail with exit 1"
        }

        test_invalid_inputs_never_touch_data() {
          local root data tmp long_target
          root="$(mktemp --directory "$NIX_BUILD_TOP/invalid.XXXXXX")"
          data="$root/data"
          tmp="$root/tmp"
          mkdir --parents "$data" "$tmp"
          long_target="$(printf 'a%.0s' {1..180})"

          expect_rejected() {
            local label="$1" status=0
            shift
            env "$@" > /dev/null 2>&1 || status=$?
            assert_eq "$status" "64" "invalid case '$label' exit code"
            assert_eq "$(find "$data" -mindepth 1 | wc -l)" "0" \
              "invalid case '$label' touched $data"
          }

          local base=(
            "TMPDIR=$tmp"
            "GARIMPO_RUN_ID=run-1"
            "GARIMPO_PROJECT=elo"
            "GARIMPO_TARGET=machines"
            "GARIMPO_KIND=fuzz"
            "GARIMPO_COMMIT_SHA=a1b2c3d"
            "GARIMPO_DATA_DIR=$data"
            "GARIMPO_TIME_BUDGET_SECONDS=30"
          )

          local invalid_uid
          for invalid_uid in 0 01 1:rwx 4294967295 10000000000; do
            expect_rejected "worker-uid-$invalid_uid" "''${base[@]}" \
              "GARIMPO_WORKER_UID=$invalid_uid" garimpo-job-run ${mockFuzz}
          done
          expect_rejected "dotdot-project" "''${base[@]}" "GARIMPO_PROJECT=../etc" \
            garimpo-job-run ${mockFuzz}
          expect_rejected "slash-project" "''${base[@]}" "GARIMPO_PROJECT=a/b" \
            garimpo-job-run ${mockFuzz}
          expect_rejected "space-project" "''${base[@]}" "GARIMPO_PROJECT=a b" \
            garimpo-job-run ${mockFuzz}
          expect_rejected "dotdot-target" "''${base[@]}" "GARIMPO_TARGET=foo..bar" \
            garimpo-job-run ${mockFuzz}
          expect_rejected "trailing-dash-target" "''${base[@]}" "GARIMPO_TARGET=bad-" \
            garimpo-job-run ${mockFuzz}
          expect_rejected "overlong-crash-name" "''${base[@]}" "GARIMPO_TARGET=$long_target" \
            garimpo-job-run ${mockFuzz}
          expect_rejected "leading-dash-run-id" "''${base[@]}" "GARIMPO_RUN_ID=-bad" \
            garimpo-job-run ${mockFuzz}
          expect_rejected "non-hex-commit" "''${base[@]}" "GARIMPO_COMMIT_SHA=not-hex" \
            garimpo-job-run ${mockFuzz}
          expect_rejected "traversal-data-dir" "''${base[@]}" "GARIMPO_DATA_DIR=$data/../x" \
            garimpo-job-run ${mockFuzz}
          expect_rejected "relative-data-dir" "''${base[@]}" "GARIMPO_DATA_DIR=rel/data" \
            garimpo-job-run ${mockFuzz}
          expect_rejected "empty-data-dir" "''${base[@]}" "GARIMPO_DATA_DIR=" \
            garimpo-job-run ${mockFuzz}
          expect_rejected "empty-tmpdir" "''${base[@]}" "TMPDIR=" \
            garimpo-job-run ${mockFuzz}
          expect_rejected "overlapping-data-tmp" "''${base[@]}" "GARIMPO_DATA_DIR=$tmp/sub" \
            garimpo-job-run ${mockFuzz}
          expect_rejected "bad-kind" "''${base[@]}" "GARIMPO_KIND=unknown" \
            garimpo-job-run ${mockFuzz}
          expect_rejected "zero-budget" "''${base[@]}" "GARIMPO_TIME_BUDGET_SECONDS=0" \
            garimpo-job-run ${mockFuzz}
          expect_rejected "missing-cmd" "''${base[@]}" garimpo-job-run
          expect_rejected "empty-cmd" "''${base[@]}" garimpo-job-run ""
          expect_rejected "flag-as-cmd" "''${base[@]}" garimpo-job-run -max_len=1024
          expect_rejected "fuzz-budget-override" "''${base[@]}" \
            garimpo-job-run ${mockFuzz} -max_total_time=0
          expect_rejected "fuzz-prefix-override" "''${base[@]}" \
            garimpo-job-run ${mockFuzz} -artifact_prefix=/tmp/evil/
          expect_rejected "output-override" "''${base[@]}" "GARIMPO_KIND=mutation" \
            garimpo-job-run ${mockMutants} --output /tmp/other
        }

        test_fuzz_normal_and_corpus_merge
        test_fuzz_crashes_hashing_and_classification
        test_fuzz_sigterm_forwarding
        test_fuzz_budget_watchdog_and_merge_reserve
        test_mutation_outputs_and_cargo_subcommand
        test_mutation_sigterm_forwarding
        test_mutation_sigterm_stubborn_child
        test_mutation_keeps_results_when_killed
        test_mutation_staged_source_and_cargo_home
        test_invalid_inputs_never_touch_data

        touch "$out"
      '';
in
{
  package = runnerEntrypoint;
  check = runnerEntrypointCheck;
}
