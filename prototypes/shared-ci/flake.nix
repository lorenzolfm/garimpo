{
  description = "Prototype shared Rust + Nix CI flake (candidate seed for public lorenzolfm/nix-ci)";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  };

  outputs =
    {
      nixpkgs,
      ...
    }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
        "aarch64-darwin"
      ];

      libFor = pkgs: {
        # Reusable Nix formatting check (`nixfmt --check`) shared across repos.
        mkFmtNix =
          {
            pname,
            src,
          }:
          assert pkgs.lib.assertMsg (
            builtins.isString pname && pname != ""
          ) "mkFmtNix: pname must be a non-empty string";
          pkgs.runCommand "${pname}-fmt-nix"
            {
              nativeBuildInputs = [ pkgs.nixfmt ];
              src = pkgs.lib.fileset.toSource {
                root = src;
                fileset = pkgs.lib.fileset.fileFilter (file: file.hasExt "nix") src;
              };
            }
            ''
              set -euo pipefail
              mapfile -d "" nix_files < <(find "$src" -type f -name '*.nix' -print0)
              if [[ "''${#nix_files[@]}" -eq 0 ]]; then
                echo "mkFmtNix: no .nix files found in $src" >&2
                exit 1
              fi
              nixfmt --check "''${nix_files[@]}"
              touch "$out"
            '';

        # Reusable `vulnix.toml` schema & 6-month expiry check.
        mkVulnixWhitelistCheck =
          {
            pname,
            vulnixToml,
          }:
          let
            inherit (pkgs) lib;
            entries = builtins.fromTOML (builtins.readFile vulnixToml);
            listOf =
              matches: values:
              builtins.isList values
              && values != [ ]
              && lib.all (value: builtins.isString value && matches value) values;
            right =
              entry:
              builtins.isAttrs entry
              &&
                builtins.attrNames entry == [
                  "comment"
                  "cve"
                  "until"
                ]
              && listOf (cve: builtins.match "CVE-[0-9]{4}-[0-9]{4,}" cve != null) entry.cve
              && listOf (line: builtins.match "[[:space:]]*" line == null) entry.comment
              && builtins.isString entry.until
              && builtins.match "[0-9]{4}-[0-9]{2}-[0-9]{2}" entry.until != null;
            wrong = lib.filterAttrs (_: entry: !right entry) entries;
          in
          assert lib.assertMsg (
            builtins.isString pname && pname != ""
          ) "mkVulnixWhitelistCheck: pname must be a non-empty string";
          assert lib.assertMsg (wrong == { }) (
            "vulnix.toml: entries need cve, until (YYYY-MM-DD), and comment only: "
            + toString (builtins.attrNames wrong)
          );
          pkgs.runCommand "${pname}-vulnix-whitelist" { } ''
            set -euo pipefail
            export LC_ALL=C
            latest=$(date --utc --date 'today + 6 months' +%F)
            check_until() {
              local parsed=""
              if ! parsed=$(date --utc --date "$2" +%F 2>/dev/null) || [[ "$parsed" != "$2" ]]; then
                echo "vulnix.toml: $1's until ($2) is not a valid calendar date" >&2
                exit 1
              fi
              if [[ "$2" > "$latest" ]]; then
                echo "vulnix.toml: $1's until ($2) is past $latest (6 months from today)" >&2
                exit 1
              fi
            }
            ${lib.concatStrings (
              lib.mapAttrsToList (name: entry: ''
                check_until ${lib.escapeShellArg name} ${lib.escapeShellArg entry.until}
              '') entries
            )}
            touch "$out"
          '';

        # Reusable OCI image hygiene check (non-root user, expected binary present and only binary in *bin/).
        mkCheckedImage =
          {
            pname,
            uncheckedImage,
            expectedBinary,
          }:
          let
            inherit (pkgs) lib;
          in
          assert lib.assertMsg (
            builtins.isString pname && pname != ""
          ) "mkCheckedImage: pname must be a non-empty string";
          assert lib.assertMsg (
            builtins.isString expectedBinary && expectedBinary != ""
          ) "mkCheckedImage: expectedBinary must be a non-empty string";
          pkgs.runCommand "${pname}-image.tar.gz" { nativeBuildInputs = [ pkgs.jq ]; } ''
            set -euo pipefail
            tar -xzf ${lib.escapeShellArg "${uncheckedImage}"}

            config=$(jq -er '.[0].Config | select(type == "string" and length > 0)' manifest.json)
            user=$(jq -r '.config.User // ""' "$config")
            uid="''${user%%:*}"
            if [[ -z "$uid" || "$uid" == "root" || "$uid" =~ ^0+$ ]]; then
              echo "the image would run as root (User='$user')" >&2
              exit 1
            fi

            mapfile -t layers < <(jq -er '.[0].Layers[] | select(type == "string" and length > 0)' manifest.json)
            if [[ "''${#layers[@]}" -eq 0 ]]; then
              echo "the image manifest contains no layers" >&2
              exit 1
            fi
            : > files
            for layer in "''${layers[@]}"; do
              tar --list --absolute-names --file "$layer" >> files
            done

            expected=${lib.escapeShellArg expectedBinary}
            if ! grep -qxF -- "$expected" files; then
              echo "the image is missing expected binary: $expected" >&2
              exit 1
            fi
            if grep -E '(^|/)s?bin/.' files | grep -vxF -- "$expected"; then
              echo "the image holds unexpected binaries beyond $expected" >&2
              exit 1
            fi

            ln -s ${lib.escapeShellArg "${uncheckedImage}"} "$out"
          '';
      };

      perSystem =
        system:
        let
          pkgs = nixpkgs.legacyPackages.${system};
          ciLib = libFor pkgs;

          mkNixCiRun =
            nixFastBuildPkg:
            pkgs.writeShellApplication {
              name = "nix-ci-run";
              runtimeInputs = [
                pkgs.attic-client
                pkgs.coreutils
                pkgs.git
                pkgs.jq
                pkgs.nix
                nixFastBuildPkg
              ];
              text = ''
                usage() {
                  cat <<'EOF'
                usage: nix-ci-run [options]

                Evaluate and build a flake's checks.<system> (plus optional extra outputs)
                in parallel via nix-fast-build, and render a Markdown summary table.

                Options:
                  --flake <ref>           Flake reference (default: .)
                  --system <system>       Target Nix system (default: current system)
                  --checks-attr <attr>    Checks attr path (default: checks.<system>)
                  --extra-output <attr>   Additional flake output attr to build (repeatable),
                                          e.g. packages.x86_64-linux.default
                  --eval-workers <n>      nix-eval-jobs worker count (default: 4, >= 1)
                  --eval-max-memory-size <MiB>
                                          Per-worker eval memory budget in MiB (default: 4096, >= 1;
                                          workers * limit is enforced as a hard combined cap)
                  --max-jobs <n>          Max parallel Nix builds (passed as -j, >= 0)
                  --attic-cache <name>    Push built outputs to this Attic cache
                  --skip-cached           Skip derivations already cached in substituters
                  --fail-fast             Stop on first build failure
                  --summary-file <path>   Write Markdown summary (default: $GITHUB_STEP_SUMMARY)
                  --report-file <path>    Write merged JSON report to this path
                  -h, --help              Show this help
                EOF
                }

                die_usage() {
                  echo "nix-ci-run: $1" >&2
                  usage >&2
                  exit 2
                }

                require_arg() {
                  local opt="$1"
                  local count="$2"
                  local val="''${3:-}"
                  if [[ "$count" -lt 2 || -z "$val" ]]; then
                    die_usage "$opt requires a non-empty argument"
                  fi
                }

                flake="."
                system=""
                checks_attr=""
                extra_outputs=()
                eval_workers="4"
                eval_max_memory_size=""
                max_jobs=""
                attic_cache=""
                skip_cached="false"
                fail_fast="false"
                summary_file="''${GITHUB_STEP_SUMMARY:-}"
                report_file=""

                while [[ $# -gt 0 ]]; do
                  case "$1" in
                    --flake)
                      require_arg "$1" "$#" "''${2:-}"
                      flake="$2"
                      shift 2
                      ;;
                    --system)
                      require_arg "$1" "$#" "''${2:-}"
                      system="$2"
                      shift 2
                      ;;
                    --checks-attr)
                      require_arg "$1" "$#" "''${2:-}"
                      checks_attr="$2"
                      shift 2
                      ;;
                    --extra-output)
                      require_arg "$1" "$#" "''${2:-}"
                      extra_outputs+=("$2")
                      shift 2
                      ;;
                    --eval-workers)
                      require_arg "$1" "$#" "''${2:-}"
                      eval_workers="$2"
                      shift 2
                      ;;
                    --eval-max-memory-size)
                      require_arg "$1" "$#" "''${2:-}"
                      eval_max_memory_size="$2"
                      shift 2
                      ;;
                    --max-jobs)
                      require_arg "$1" "$#" "''${2:-}"
                      max_jobs="$2"
                      shift 2
                      ;;
                    --attic-cache)
                      require_arg "$1" "$#" "''${2:-}"
                      attic_cache="$2"
                      shift 2
                      ;;
                    --skip-cached)
                      skip_cached="true"
                      shift
                      ;;
                    --fail-fast)
                      fail_fast="true"
                      shift
                      ;;
                    --summary-file)
                      require_arg "$1" "$#" "''${2:-}"
                      summary_file="$2"
                      shift 2
                      ;;
                    --report-file)
                      require_arg "$1" "$#" "''${2:-}"
                      report_file="$2"
                      shift 2
                      ;;
                    -h | --help)
                      usage
                      exit 0
                      ;;
                    *)
                      die_usage "unknown option: $1"
                      ;;
                  esac
                done

                if [[ ! "$eval_workers" =~ ^[1-9][0-9]*$ ]]; then
                  die_usage "--eval-workers must be a positive integer, got: $eval_workers"
                fi
                if [[ -n "$eval_max_memory_size" ]]; then
                  if [[ ! "$eval_max_memory_size" =~ ^[1-9][0-9]*$ ]]; then
                    die_usage "--eval-max-memory-size must be a positive integer (MiB), got: $eval_max_memory_size"
                  fi
                  if [[ "''${#eval_max_memory_size}" -gt 10 ]] || ((10#$eval_max_memory_size > 2147483647)); then
                    die_usage "--eval-max-memory-size must be <= 2147483647 MiB, got: $eval_max_memory_size"
                  fi
                fi
                if [[ -n "$max_jobs" && ! "$max_jobs" =~ ^[0-9]+$ ]]; then
                  die_usage "--max-jobs must be a non-negative integer, got: $max_jobs"
                fi

                validate_attr_path() {
                  local opt="$1"
                  local attr="$2"
                  if [[ ! "$attr" =~ ^[A-Za-z0-9_][A-Za-z0-9_-]*(\.[A-Za-z0-9_][A-Za-z0-9_-]*)*$ ]]; then
                    die_usage "$opt must be a valid dot-separated attribute path, got: $attr"
                  fi
                }

                if [[ -n "$checks_attr" ]]; then
                  validate_attr_path "--checks-attr" "$checks_attr"
                fi
                for extra in "''${extra_outputs[@]}"; do
                  validate_attr_path "--extra-output" "$extra"
                done

                if [[ -z "$system" ]]; then
                  system="$(nix eval --raw --impure --expr 'builtins.currentSystem')"
                fi
                if [[ -z "$system" ]]; then
                  echo "nix-ci-run: failed to determine Nix system" >&2
                  exit 1
                fi
                if [[ -z "$checks_attr" ]]; then
                  checks_attr="checks.''${system}"
                fi
                validate_attr_path "--checks-attr" "$checks_attr"

                work_dir="$(mktemp --directory)"
                trap 'rm -rf -- "$work_dir"' EXIT

                nfb_common=(
                  --no-nom
                  --eval-workers "$eval_workers"
                  --result-format json
                )
                if [[ -n "$eval_max_memory_size" ]]; then
                  nfb_common+=(--eval-max-memory-size "$eval_max_memory_size")
                fi
                if [[ -n "$max_jobs" ]]; then
                  nfb_common+=(-j "$max_jobs")
                fi
                if [[ -n "$attic_cache" ]]; then
                  nfb_common+=(--attic-cache "$attic_cache")
                fi
                if [[ "$skip_cached" == "true" ]]; then
                  nfb_common+=(--skip-cached)
                fi
                if [[ "$fail_fast" == "true" ]]; then
                  nfb_common+=(--fail-fast)
                fi

                overall_status=0
                report_parts=()
                part_idx=0

                run_target() {
                  local attr="$1"
                  local part_json="$work_dir/part-''${part_idx}.json"
                  part_idx=$((part_idx + 1))

                  echo "=== nix-fast-build ''${flake}#''${attr} ==="
                  local status=0
                  nix-fast-build "''${nfb_common[@]}" \
                    --flake "''${flake}#''${attr}" \
                    --result-file "$part_json" || status=$?

                  if [[ -s "$part_json" ]] && jq -e '(.results | type) == "array"' "$part_json" >/dev/null 2>&1; then
                    jq --arg scope "$attr" \
                      '[.results[] | . + {scope: $scope}]' "$part_json" > "$part_json.scoped"
                  else
                    jq -cn --arg scope "$attr" --arg err "nix-fast-build exited with $status before writing valid JSON report" \
                      '[{scope: $scope, attr: "", type: "EVAL", success: false, duration: 0, error: $err}]' \
                      > "$part_json.scoped"
                  fi

                  if [[ "$status" -ne 0 ]]; then
                    overall_status=1
                    # Guarantee at least one failing record explains a non-zero exit (e.g. Attic upload failure or empty results).
                    if ! jq -e 'any(.[]; .success == false)' "$part_json.scoped" >/dev/null; then
                      jq --arg scope "$attr" --arg err "nix-fast-build exited with $status" \
                        '. + [{scope: $scope, attr: "", type: "RUN", success: false, duration: 0, error: $err}]' \
                        "$part_json.scoped" > "$part_json.scoped.tmp"
                      mv "$part_json.scoped.tmp" "$part_json.scoped"
                    fi
                  fi

                  report_parts+=("$part_json.scoped")
                }

                nix_string_literal() {
                  jq -rn --arg s "$1" '$s | tojson | gsub("\\$\\{"; "\\" + "$" + "{")'
                }

                nix_attr_path_list() {
                  jq -rn --arg p "$1" '"[ " + ($p | split(".") | map(tojson) | join(" ")) + " ]"'
                }

                resolve_flake_url() {
                  local ref="$1"
                  if [[ "$ref" == path:* ]]; then
                    local rest="''${ref#path:}"
                    local raw_path="''${rest%%\?*}"
                    local query="''${rest#"$raw_path"}"
                    if [[ "$raw_path" != /* ]]; then
                      raw_path="$(realpath -m -- "$raw_path")"
                    fi
                    printf 'path:%s%s\n' "$raw_path" "$query"
                    return
                  fi
                  if [[ "$ref" =~ ^[A-Za-z][A-Za-z0-9+.-]*: ]]; then
                    printf '%s\n' "$ref"
                    return
                  fi
                  local abs_path
                  abs_path="$(realpath -m -- "$ref")"
                  local git_root=""
                  if [[ -d "$abs_path" ]]; then
                    git_root="$(git -c safe.directory='*' -C "$abs_path" rev-parse --show-toplevel 2>/dev/null || true)"
                  fi
                  if [[ -n "$git_root" ]]; then
                    git_root="$(realpath -m -- "$git_root")"
                    local encoded_root
                    encoded_root="$(jq -rn --arg p "$git_root" '$p | split("/") | map(@uri) | join("/")')"
                    if [[ "$abs_path" == "$git_root" ]]; then
                      printf 'git+file://%s\n' "$encoded_root"
                      return
                    fi
                    if [[ "$abs_path" == "$git_root/"* ]]; then
                      local rel_dir="''${abs_path#"$git_root"/}"
                      local encoded_dir
                      encoded_dir="$(jq -rn --arg d "$rel_dir" '$d | @uri')"
                      printf 'git+file://%s?dir=%s\n' "$encoded_root" "$encoded_dir"
                      return
                    fi
                  fi
                  printf 'path:%s\n' "$abs_path"
                }

                run_combined() {
                  local wrapper_dir="$work_dir/wrapper"
                  mkdir -p "$wrapper_dir"

                  local target_url
                  target_url="$(resolve_flake_url "$flake")"
                  local target_url_nix
                  target_url_nix="$(nix_string_literal "$target_url")"

                  local targets=("$checks_attr" "''${extra_outputs[@]}")
                  local scope_map="{}"
                  local slot_lines=""
                  local idx=0
                  local target_attr slot_name path_expr
                  for target_attr in "''${targets[@]}"; do
                    slot_name="slot_''${idx}"
                    idx=$((idx + 1))
                    scope_map="$(jq -cn --argjson m "$scope_map" --arg k "$slot_name" --arg v "$target_attr" '$m + {($k): $v}')"
                    path_expr="$(nix_attr_path_list "$target_attr")"
                    slot_lines+="        ''${slot_name} = wrap (selectAttr target ''${path_expr});"$'\n'
                  done

                  cat > "$wrapper_dir/flake.nix" <<EOF
                {
                  inputs.target.url = ''${target_url_nix};
                  outputs =
                    { target, ... }:
                    let
                      selectAttr = root: path: builtins.foldl' (acc: name: acc.\''${name}) root path;
                      wrap =
                        v:
                        if builtins.isAttrs v && (v.type or null) != "derivation" then
                          v // { recurseForDerivations = true; }
                        else
                          v;
                    in
                    {
                      combined = {
                ''${slot_lines}      };
                    };
                }
                EOF

                  local part_json="$work_dir/part-''${part_idx}.json"
                  part_idx=$((part_idx + 1))

                  echo "=== nix-fast-build ''${flake}#''${checks_attr} (+ ''${#extra_outputs[@]} extra outputs) ==="
                  local status=0
                  nix-fast-build "''${nfb_common[@]}" \
                    --flake "path:''${wrapper_dir}#combined" \
                    --result-file "$part_json" || status=$?

                  if [[ -s "$part_json" ]] && jq -e '(.results | type) == "array"' "$part_json" >/dev/null 2>&1; then
                    jq --argjson scope_map "$scope_map" --arg default_scope "$checks_attr" '
                      [
                        .results[]
                        | (.attr // "") as $a
                        | if ($scope_map | has($a)) then
                            . + {scope: $scope_map[$a], attr: ""}
                          else
                            ($a | split(".")[0]) as $prefix
                            | if ($prefix != "" and ($scope_map | has($prefix)) and ($a | startswith("\($prefix)."))) then
                                . + {scope: $scope_map[$prefix], attr: ($a | ltrimstr("\($prefix)."))}
                              else
                                . + {scope: $default_scope}
                              end
                          end
                      ]
                    ' "$part_json" > "$part_json.scoped"
                  else
                    jq -cn --arg scope "$checks_attr" --arg err "nix-fast-build exited with $status before writing valid JSON report" \
                      '[{scope: $scope, attr: "", type: "EVAL", success: false, duration: 0, error: $err}]' \
                      > "$part_json.scoped"
                  fi

                  if [[ "$status" -ne 0 ]]; then
                    overall_status=1
                    if ! jq -e 'any(.[]; .success == false)' "$part_json.scoped" >/dev/null; then
                      jq --arg scope "$checks_attr" --arg err "nix-fast-build exited with $status" \
                        '. + [{scope: $scope, attr: "", type: "RUN", success: false, duration: 0, error: $err}]' \
                        "$part_json.scoped" > "$part_json.scoped.tmp"
                      mv "$part_json.scoped.tmp" "$part_json.scoped"
                    fi
                  fi

                  report_parts+=("$part_json.scoped")
                }

                if [[ "''${#extra_outputs[@]}" -eq 0 ]]; then
                  run_target "$checks_attr"
                else
                  run_combined
                fi

                merged="$work_dir/merged.json"
                jq -s 'add // []' "''${report_parts[@]}" > "$merged"

                if [[ -n "$report_file" ]]; then
                  cp "$merged" "$report_file"
                fi

                # Summarize per (scope, attr): prefer BUILD record if present, else EVAL, else last record.
                summarized="$work_dir/summarized.json"
                jq '
                  group_by([.scope, .attr])
                  | map(
                      (map(select(.type == "BUILD")) | last)
                      // (map(select(.type == "EVAL")) | last)
                      // last
                    )
                  | sort_by(.scope, .attr)
                  | map({
                      target: (if (.attr // "") == "" then .scope else "\(.scope).\(.attr)" end),
                      success: (.success == true),
                      duration: ((.duration // 0) | (. * 100 | round / 100)),
                      error: ((.error // "") | gsub("[\r\n\t]+"; " ") | .[0:160])
                    })
                ' "$merged" > "$summarized"

                # Pair invariant: any failing summarized row must fail the command even if nix-fast-build exited 0.
                if jq -e 'any(.[]; .success == false)' "$summarized" >/dev/null; then
                  overall_status=1
                fi

                markdown="$work_dir/summary.md"
                {
                  printf "### Nix CI Results (\`%s\`)\n\n" "$system"
                  printf '| Target | Status | Duration (s) | Error |\n'
                  printf '|---|---:|---:|---|\n'
                  jq -r '
                    def md_escape:
                      gsub("\\\\"; "\\\\")
                      | gsub("\\|"; "\\|")
                      | gsub("`"; "\\`");
                    .[]
                    | "| `\(.target | gsub("`"; ""))` | \(if .success then "PASS" else "**FAIL**" end) | \(.duration) | \(.error | md_escape) |"
                  ' "$summarized"
                } > "$markdown"

                cat "$markdown"

                if [[ -n "$summary_file" ]]; then
                  cat "$markdown" >> "$summary_file"
                fi

                if [[ "''${GITHUB_ACTIONS:-}" == "true" ]]; then
                  jq -r '
                    def gha_escape:
                      gsub("%"; "%25")
                      | gsub("\r"; "%0D")
                      | gsub("\n"; "%0A");
                    def gha_prop_escape:
                      gha_escape
                      | gsub(":"; "%3A")
                      | gsub(","; "%2C");
                    .[]
                    | select(.success == false)
                    | "::error title=Nix check failed: \(.target | gha_prop_escape)::\((if .error == "" then "see build log above" else .error end) | gha_escape)"
                  ' "$summarized"
                fi

                exit "$overall_status"
              '';
            };

          nixCiRun = mkNixCiRun pkgs.nix-fast-build;

          mkNixCiPublish =
            nixPkg:
            pkgs.writeShellApplication {
              name = "nix-ci-publish";
              runtimeInputs = [
                pkgs.coreutils
                pkgs.jq
                nixPkg
                pkgs.skopeo
              ];
              text = ''
                usage() {
                  cat <<'EOF'
                usage: nix-ci-publish --images-json <json> --repository <owner/repo> --sha <sha> [options]

                Build Nix OCI image archives and push them to a container registry via skopeo
                (no Docker daemon required; works on rootless Kubernetes and GitHub-hosted runners).

                Options:
                  --images-json <json>       JSON array of {"attr":"...","suffix":""} objects (required)
                  --repository <repo>        Repository path, e.g. owner/repo (required)
                  --sha <sha>                Git commit SHA for the :sha-<sha> tag (required)
                  --registry <host>          Registry hostname (default: ghcr.io)
                  --username <user>          Registry login username (required unless --dest-dir)
                  --tag-latest <name>        Additional tag to push (e.g. "main" when on branch tip)
                  --flake <ref>              Flake reference (default: .)
                  --dest-dir <path>          Copy images to local dir:<path> instead of pushing (for testing)
                  --digest-manifest <path>   Write JSON array of published image digests to <path>
                  -h, --help                 Show this help

                Environment:
                  REGISTRY_TOKEN             Registry password/token (required unless --dest-dir)
                EOF
                }

                die_usage() {
                  echo "nix-ci-publish: $1" >&2
                  usage >&2
                  exit 2
                }

                require_arg() {
                  local opt="$1"
                  local count="$2"
                  local val="''${3:-}"
                  if [[ "$count" -lt 2 || -z "$val" ]]; then
                    die_usage "$opt requires a non-empty argument"
                  fi
                }

                images_json=""
                repository=""
                sha=""
                registry="ghcr.io"
                username=""
                tag_latest=""
                flake="."
                dest_dir=""
                digest_manifest=""

                while [[ $# -gt 0 ]]; do
                  case "$1" in
                    --images-json)
                      require_arg "$1" "$#" "''${2:-}"
                      images_json="$2"
                      shift 2
                      ;;
                    --repository)
                      require_arg "$1" "$#" "''${2:-}"
                      repository="$2"
                      shift 2
                      ;;
                    --sha)
                      require_arg "$1" "$#" "''${2:-}"
                      sha="$2"
                      shift 2
                      ;;
                    --registry)
                      require_arg "$1" "$#" "''${2:-}"
                      registry="$2"
                      shift 2
                      ;;
                    --username)
                      require_arg "$1" "$#" "''${2:-}"
                      username="$2"
                      shift 2
                      ;;
                    --tag-latest)
                      require_arg "$1" "$#" "''${2:-}"
                      tag_latest="$2"
                      shift 2
                      ;;
                    --flake)
                      require_arg "$1" "$#" "''${2:-}"
                      flake="$2"
                      shift 2
                      ;;
                    --dest-dir)
                      require_arg "$1" "$#" "''${2:-}"
                      dest_dir="$2"
                      shift 2
                      ;;
                    --digest-manifest)
                      require_arg "$1" "$#" "''${2:-}"
                      digest_manifest="$2"
                      shift 2
                      ;;
                    -h | --help)
                      usage
                      exit 0
                      ;;
                    *)
                      die_usage "unknown option: $1"
                      ;;
                  esac
                done

                if [[ -z "$images_json" ]]; then
                  die_usage "--images-json is required"
                fi
                if [[ -z "$repository" ]]; then
                  die_usage "--repository is required"
                fi
                if [[ ! "$sha" =~ ^[0-9a-fA-F]{7,64}$ ]]; then
                  die_usage "--sha must be a hex commit SHA, got: $sha"
                fi
                if [[ -n "$tag_latest" && ! "$tag_latest" =~ ^[A-Za-z0-9._-]+$ ]]; then
                  die_usage "--tag-latest contains invalid characters: $tag_latest"
                fi

                if ! jq -e '
                  type == "array"
                  and length > 0
                  and all(.[];
                    type == "object"
                    and ((keys - ["attr", "suffix"]) | length == 0)
                    and (.attr | type == "string" and length > 0)
                    and ((.suffix // "") | type == "string" and test("^([-a-z0-9._/]*)$"))
                  )
                ' >/dev/null 2>&1 <<< "$images_json"; then
                  die_usage "--images-json must be a non-empty JSON array of {attr, suffix?} objects"
                fi

                if [[ -z "$dest_dir" ]]; then
                  if [[ -z "$username" ]]; then
                    die_usage "--username is required when pushing to a registry"
                  fi
                  if [[ -z "''${REGISTRY_TOKEN:-}" ]]; then
                    echo "nix-ci-publish: REGISTRY_TOKEN must be set when pushing to a registry" >&2
                    exit 2
                  fi
                fi

                old_umask="$(umask)"
                umask 077
                work_dir="$(mktemp --directory)"
                umask "$old_umask"
                trap 'rm -rf -- "$work_dir"' EXIT
                # skopeo ignores TMPDIR and stages decompressed archives in /var/tmp,
                # which is absent in the Nix sandbox and on some rootless runners.
                # Every `skopeo copy` passes --tmpdir "$work_dir" so the EXIT trap
                # removes those files too.

                repo_lower="''${repository,,}"

                policy="$work_dir/policy.json"
                jq -n \
                  --arg registry "$registry" \
                  --arg repo "$repo_lower" \
                  --argjson images "$images_json" \
                  '{
                    default: [{type: "reject"}],
                    transports: {
                      "docker-archive": {
                        "": [{type: "insecureAcceptAnything"}]
                      },
                      docker: (
                        $images
                        | map({
                            key: "\($registry)/\($repo)\(.suffix // "")",
                            value: [{type: "insecureAcceptAnything"}]
                          })
                        | from_entries
                      )
                    }
                  }' > "$policy"

                authfile="$work_dir/auth.json"
                if [[ -z "$dest_dir" ]]; then
                  skopeo login \
                    --authfile "$authfile" \
                    --username "$username" \
                    --password-stdin \
                    "$registry" <<< "$REGISTRY_TOKEN"
                fi

                manifest_parts=()
                count="$(jq 'length' <<< "$images_json")"
                for ((i = 0; i < count; i++)); do
                  attr="$(jq -r --argjson i "$i" '.[$i].attr' <<< "$images_json")"
                  suffix="$(jq -r --argjson i "$i" '.[$i].suffix // ""' <<< "$images_json")"
                  target="''${registry}/''${repo_lower}''${suffix}"
                  out_link="$work_dir/image-$i"
                  digest_file="$work_dir/digest-$i"

                  nix build -L --no-update-lock-file --out-link "$out_link" "''${flake}#''${attr}"
                  archive="$(readlink -f "$out_link")"
                  if [[ ! -f "$archive" ]]; then
                    echo "nix-ci-publish: expected archive file at $archive for $attr" >&2
                    exit 1
                  fi

                  if [[ -n "$dest_dir" ]]; then
                    mkdir -p "$dest_dir/$i"
                    skopeo --tmpdir "$work_dir" copy \
                      --policy "$policy" \
                      --digestfile "$digest_file" \
                      "docker-archive:$archive" \
                      "dir:$dest_dir/$i"
                  else
                    skopeo --tmpdir "$work_dir" copy \
                      --policy "$policy" \
                      --retry-times 3 \
                      --dest-authfile "$authfile" \
                      --digestfile "$digest_file" \
                      "docker-archive:$archive" \
                      "docker://''${target}:sha-''${sha}"
                  fi

                  digest="$(tr -d '[:space:]' < "$digest_file")"
                  if [[ ! "$digest" =~ ^sha256:[0-9a-f]{64}$ ]]; then
                    echo "nix-ci-publish: invalid digest captured for $attr: $digest" >&2
                    exit 1
                  fi

                  # Retag by digest from the registry, not by re-pushing the archive:
                  # --preserve-digests fails the copy unless the extra tag resolves to
                  # exactly the digest recorded (and attested) for sha-<sha>.
                  if [[ -z "$dest_dir" && -n "$tag_latest" ]]; then
                    skopeo --tmpdir "$work_dir" copy \
                      --policy "$policy" \
                      --retry-times 3 \
                      --src-authfile "$authfile" \
                      --dest-authfile "$authfile" \
                      --preserve-digests \
                      "docker://''${target}@''${digest}" \
                      "docker://''${target}:''${tag_latest}"
                  fi

                  record_file="$work_dir/record-$i.json"
                  jq -n \
                    --arg attr "$attr" \
                    --arg image "$target" \
                    --arg digest "$digest" \
                    --arg sha_tag "sha-''${sha}" \
                    --arg tag_latest "$tag_latest" \
                    '{
                      attr: $attr,
                      image: $image,
                      digest: $digest,
                      tags: (if $tag_latest == "" then [$sha_tag] else [$sha_tag, $tag_latest] end)
                    }' > "$record_file"
                  manifest_parts+=("$record_file")
                done

                if [[ -n "$digest_manifest" ]]; then
                  mkdir -p "$(dirname "$digest_manifest")"
                  jq -s '.' "''${manifest_parts[@]}" > "$work_dir/digest-manifest.json"
                  cp "$work_dir/digest-manifest.json" "$digest_manifest"
                fi
              '';
            };

          nixCiPublish = mkNixCiPublish pkgs.nix;

          # Helper to construct a minimal synthetic Docker archive tarball for testing mkCheckedImage.
          mkSyntheticImage =
            {
              name,
              user,
              files,
            }:
            pkgs.runCommand "synthetic-${name}.tar.gz" { nativeBuildInputs = [ pkgs.jq ]; } ''
              set -euo pipefail
              mkdir -p work/layer
              ${pkgs.lib.concatMapStringsSep "\n" (file: ''
                mkdir -p "work/layer/$(dirname ${pkgs.lib.escapeShellArg file})"
                touch "work/layer/"${pkgs.lib.escapeShellArg file}
              '') files}
              tar -C work/layer -cf work/layer.tar .
              layer_sha="$(sha256sum work/layer.tar | cut -d' ' -f1)"
              jq -n \
                --arg user ${pkgs.lib.escapeShellArg user} \
                --arg diff_id "sha256:$layer_sha" \
                '{
                  architecture: "amd64",
                  os: "linux",
                  config: {User: $user},
                  rootfs: {type: "layers", diff_ids: [$diff_id]}
                }' > work/config.json
              jq -n '[{Config: "config.json", Layers: ["layer.tar"]}]' > work/manifest.json
              tar -C work -czf "$out" manifest.json config.json layer.tar
            '';

          validSyntheticImage = mkSyntheticImage {
            name = "valid";
            user = "65532:65532";
            files = [ "bin/app" ];
          };

          stubNix = pkgs.writeShellScriptBin "nix" ''
            set -euo pipefail
            out_link=""
            while [[ $# -gt 0 ]]; do
              case "$1" in
                --out-link)
                  out_link="$2"
                  shift 2
                  ;;
                *)
                  shift
                  ;;
              esac
            done
            if [[ -z "$out_link" ]]; then
              echo "stub nix: missing --out-link" >&2
              exit 1
            fi
            ln -s ${pkgs.lib.escapeShellArg "${validSyntheticImage}"} "$out_link"
          '';

          stubNixFastBuild = pkgs.writeShellScriptBin "nix-fast-build" ''
            set -euo pipefail
            if [[ -n "''${STUB_NFB_CALL_COUNT_FILE:-}" ]]; then
              count=0
              if [[ -f "$STUB_NFB_CALL_COUNT_FILE" ]]; then
                count="$(cat "$STUB_NFB_CALL_COUNT_FILE")"
              fi
              printf '%s\n' "$((count + 1))" > "$STUB_NFB_CALL_COUNT_FILE"
            fi
            if [[ -n "''${STUB_NFB_ARGS_FILE:-}" ]]; then
              printf '%s\n' "$@" > "$STUB_NFB_ARGS_FILE"
            fi
            result_file=""
            flake_arg=""
            while [[ $# -gt 0 ]]; do
              case "$1" in
                --result-file)
                  result_file="$2"
                  shift 2
                  ;;
                --flake)
                  flake_arg="$2"
                  shift 2
                  ;;
                *)
                  shift
                  ;;
              esac
            done
            if [[ -n "''${STUB_NFB_WRAPPER_CAPTURE_FILE:-}" && "$flake_arg" == path:*#* ]]; then
              wrapper_path="''${flake_arg#path:}"
              wrapper_path="''${wrapper_path%%#*}"
              if [[ -f "$wrapper_path/flake.nix" ]]; then
                cp "$wrapper_path/flake.nix" "$STUB_NFB_WRAPPER_CAPTURE_FILE"
              fi
            fi
            if [[ -z "$result_file" ]]; then
              echo "stub nix-fast-build: missing --result-file" >&2
              exit 1
            fi
            if [[ -n "''${STUB_NFB_RESULTS_JSON:-}" ]]; then
              printf '%s\n' "$STUB_NFB_RESULTS_JSON" > "$result_file"
            else
              printf '{"results":[{"attr":"stub","type":"BUILD","success":true,"duration":0.1}]}\n' \
                > "$result_file"
            fi
            exit "''${STUB_NFB_EXIT_CODE:-0}"
          '';

          nixCiRunTest = mkNixCiRun stubNixFastBuild;

          nixCiPublishTest = mkNixCiPublish stubNix;

          validVulnixToml = builtins.toFile "vulnix.toml" ''
            [example-pkg]
            cve = ["CVE-2026-0001"]
            until = "2026-12-31"
            comment = ["Test entry valid within 6 months."]
          '';
        in
        {
          packages = {
            nix-ci-run = nixCiRun;
            nix-ci-publish = nixCiPublish;
            default = nixCiRun;
          };

          checks = {
            nix-ci-run-cli =
              pkgs.runCommand "nix-ci-run-cli"
                {
                  nativeBuildInputs = [
                    pkgs.git
                    pkgs.jq
                  ];
                }
                ''
                  set -euo pipefail
                  bin=${pkgs.lib.getExe nixCiRun}
                  test_bin=${pkgs.lib.getExe nixCiRunTest}

                  "$bin" --help > /dev/null

                  assert_rejects() {
                    local status=0
                    "$bin" "$@" >/dev/null 2>&1 || status=$?
                    if [[ "$status" -ne 2 ]]; then
                      echo "expected exit 2 for: $*, got $status" >&2
                      exit 1
                    fi
                  }

                  assert_rejects --unknown-flag
                  assert_rejects --flake
                  assert_rejects --flake ""
                  assert_rejects --eval-workers 0
                  assert_rejects --eval-workers -1
                  assert_rejects --eval-workers abc
                  assert_rejects --eval-max-memory-size
                  assert_rejects --eval-max-memory-size ""
                  assert_rejects --eval-max-memory-size 0
                  assert_rejects --eval-max-memory-size -1
                  assert_rejects --eval-max-memory-size 010
                  assert_rejects --eval-max-memory-size 2G
                  assert_rejects --eval-max-memory-size 2147483648
                  assert_rejects --eval-max-memory-size 99999999999999999999
                  assert_rejects --max-jobs -1
                  assert_rejects --extra-output ""
                  assert_rejects --extra-output ".foo"
                  assert_rejects --extra-output "foo."
                  assert_rejects --extra-output "foo..bar"
                  assert_rejects --extra-output "foo bar"
                  assert_rejects --extra-output "foo;bar"
                  assert_rejects --extra-output 'foo"bar'
                  assert_rejects --extra-output "foo#bar"
                  assert_rejects --extra-output "-foo"
                  assert_rejects --checks-attr "checks..x86_64-linux"
                  assert_rejects --checks-attr "checks;bad"

                  malformed_calls="$TMPDIR/malformed-calls.txt"
                  malformed_status=0
                  STUB_NFB_CALL_COUNT_FILE="$malformed_calls" \
                    "$test_bin" --system x86_64-linux --extra-output "bad..attr" >/dev/null 2>&1 || malformed_status=$?
                  if [[ "$malformed_status" -ne 2 ]]; then
                    echo "expected exit 2 for malformed --extra-output, got $malformed_status" >&2
                    exit 1
                  fi
                  if [[ -e "$malformed_calls" ]]; then
                    echo "nix-fast-build should not be called on malformed --extra-output" >&2
                    exit 1
                  fi

                  assert_arg_pair() {
                    local file="$1"
                    local flag="$2"
                    local expected="$3"
                    awk -v flag="$flag" -v expected="$expected" '
                      expect_val { matched = ($0 == expected); exit (matched ? 0 : 1) }
                      $0 == flag { expect_val = 1 }
                      END { exit (matched ? 0 : 1) }
                    ' "$file"
                  }

                  args_with_limit="$TMPDIR/args-with-limit.txt"
                  direct_calls="$TMPDIR/direct-calls.txt"
                  STUB_NFB_ARGS_FILE="$args_with_limit" \
                    STUB_NFB_CALL_COUNT_FILE="$direct_calls" \
                    "$test_bin" --system x86_64-linux --eval-workers 1 --eval-max-memory-size 2048 > /dev/null
                  assert_arg_pair "$args_with_limit" "--eval-workers" "1"
                  assert_arg_pair "$args_with_limit" "--eval-max-memory-size" "2048"
                  assert_arg_pair "$args_with_limit" "--flake" ".#checks.x86_64-linux"
                  if [[ "$(cat "$direct_calls")" != "1" ]]; then
                    echo "expected 1 direct nix-fast-build call, got $(cat "$direct_calls")" >&2
                    exit 1
                  fi

                  args_min_limit="$TMPDIR/args-min-limit.txt"
                  STUB_NFB_ARGS_FILE="$args_min_limit" \
                    "$test_bin" --system x86_64-linux --eval-max-memory-size 1 > /dev/null
                  assert_arg_pair "$args_min_limit" "--eval-max-memory-size" "1"

                  args_max_limit="$TMPDIR/args-max-limit.txt"
                  STUB_NFB_ARGS_FILE="$args_max_limit" \
                    "$test_bin" --system x86_64-linux --eval-max-memory-size 2147483647 > /dev/null
                  assert_arg_pair "$args_max_limit" "--eval-max-memory-size" "2147483647"

                  args_without_limit="$TMPDIR/args-without-limit.txt"
                  STUB_NFB_ARGS_FILE="$args_without_limit" \
                    "$test_bin" --system x86_64-linux > /dev/null
                  if grep -qxF -- "--eval-max-memory-size" "$args_without_limit"; then
                    echo "unexpected --eval-max-memory-size when unset" >&2
                    exit 1
                  fi

                  # Regression test: multiple --extra-output flags must invoke nix-fast-build once
                  # via a generated wrapper flake preserving git+file:// for local git checkouts.
                  git_repo="$TMPDIR/git-repo"
                  mkdir -p "$git_repo/sub"
                  git -C "$git_repo" init --quiet

                  combined_args="$TMPDIR/combined-args.txt"
                  combined_calls="$TMPDIR/combined-calls.txt"
                  combined_wrapper="$TMPDIR/combined-wrapper.nix"
                  combined_report="$TMPDIR/combined-report.json"
                  combined_summary="$TMPDIR/combined-summary.md"
                  combined_results='{"results":[
                    {"attr":"slot_0.clippy","type":"BUILD","success":true,"duration":1.2},
                    {"attr":"slot_0.workerImage","type":"BUILD","success":true,"duration":2.3},
                    {"attr":"slot_1","type":"BUILD","success":true,"duration":3.4},
                    {"attr":"slot_2","type":"BUILD","success":true,"duration":4.5},
                    {"attr":"slot_3","type":"BUILD","success":true,"duration":0.1},
                    {"attr":"slot_4","type":"BUILD","success":true,"duration":5.6}
                  ]}'

                  STUB_NFB_ARGS_FILE="$combined_args" \
                    STUB_NFB_CALL_COUNT_FILE="$combined_calls" \
                    STUB_NFB_WRAPPER_CAPTURE_FILE="$combined_wrapper" \
                    STUB_NFB_RESULTS_JSON="$combined_results" \
                    "$test_bin" \
                      --flake "$git_repo" \
                      --system x86_64-linux \
                      --eval-workers 1 \
                      --eval-max-memory-size 2048 \
                      --max-jobs 2 \
                      --attic-cache ci-cache \
                      --skip-cached \
                      --fail-fast \
                      --extra-output packages.x86_64-linux.default \
                      --extra-output packages.x86_64-linux.image \
                      --extra-output packages.x86_64-linux.workerImage \
                      --extra-output packages.x86_64-linux.webImage \
                      --report-file "$combined_report" \
                      --summary-file "$combined_summary" > /dev/null

                  if [[ "$(cat "$combined_calls")" != "1" ]]; then
                    echo "expected exactly 1 nix-fast-build call with --extra-output, got $(cat "$combined_calls")" >&2
                    exit 1
                  fi

                  assert_arg_pair "$combined_args" "--eval-workers" "1"
                  assert_arg_pair "$combined_args" "--eval-max-memory-size" "2048"
                  assert_arg_pair "$combined_args" "-j" "2"
                  assert_arg_pair "$combined_args" "--attic-cache" "ci-cache"
                  grep -qxF -- "--skip-cached" "$combined_args"
                  grep -qxF -- "--fail-fast" "$combined_args"

                  wrapper_flake_arg="$(awk 'expect { print; exit } $0 == "--flake" { expect = 1 }' "$combined_args")"
                  if [[ "$wrapper_flake_arg" != path:*#combined ]]; then
                    echo "expected wrapper flake ref path:...#combined, got: $wrapper_flake_arg" >&2
                    exit 1
                  fi
                  wrapper_dir="''${wrapper_flake_arg#path:}"
                  wrapper_dir="''${wrapper_dir%%#*}"
                  if [[ -e "$wrapper_dir" ]]; then
                    echo "wrapper directory was not cleaned up on exit: $wrapper_dir" >&2
                    exit 1
                  fi

                  grep -qF "git+file://''${git_repo}" "$combined_wrapper"
                  grep -qF '[ "checks" "x86_64-linux" ]' "$combined_wrapper"
                  grep -qF '[ "packages" "x86_64-linux" "default" ]' "$combined_wrapper"
                  grep -qF '[ "packages" "x86_64-linux" "workerImage" ]' "$combined_wrapper"
                  grep -qF '[ "packages" "x86_64-linux" "webImage" ]' "$combined_wrapper"

                  jq -e '
                    length == 6
                    and any(.[]; .scope == "checks.x86_64-linux" and .attr == "clippy" and .success == true)
                    and any(.[]; .scope == "checks.x86_64-linux" and .attr == "workerImage" and .success == true)
                    and any(.[]; .scope == "packages.x86_64-linux.default" and .attr == "" and .success == true)
                    and any(.[]; .scope == "packages.x86_64-linux.image" and .attr == "" and .success == true)
                    and any(.[]; .scope == "packages.x86_64-linux.workerImage" and .attr == "" and .success == true)
                    and any(.[]; .scope == "packages.x86_64-linux.webImage" and .attr == "" and .success == true)
                  ' "$combined_report" > /dev/null

                  grep -qF '| `checks.x86_64-linux.clippy` | PASS |' "$combined_summary"
                  grep -qF '| `checks.x86_64-linux.workerImage` | PASS |' "$combined_summary"
                  grep -qF '| `packages.x86_64-linux.default` | PASS |' "$combined_summary"
                  grep -qF '| `packages.x86_64-linux.image` | PASS |' "$combined_summary"
                  grep -qF '| `packages.x86_64-linux.workerImage` | PASS |' "$combined_summary"
                  grep -qF '| `packages.x86_64-linux.webImage` | PASS |' "$combined_summary"

                  # Subdirectory inside git repo preserves git+file://...?dir=sub.
                  subdir_wrapper="$TMPDIR/subdir-wrapper.nix"
                  STUB_NFB_WRAPPER_CAPTURE_FILE="$subdir_wrapper" \
                    "$test_bin" \
                      --flake "$git_repo/sub" \
                      --system x86_64-linux \
                      --extra-output packages.x86_64-linux.default > /dev/null
                  grep -qF "git+file://''${git_repo}?dir=sub" "$subdir_wrapper"

                  # Failure mapping and GitHub Actions annotations preserve original target names.
                  fail_stdout="$TMPDIR/fail-stdout.txt"
                  fail_report="$TMPDIR/fail-report.json"
                  fail_summary="$TMPDIR/fail-summary.md"
                  fail_results='{"results":[
                    {"attr":"slot_0.clippy","type":"BUILD","success":false,"duration":1.0,"error":"clippy failed"},
                    {"attr":"slot_1","type":"BUILD","success":true,"duration":2.0},
                    {"attr":"slot_2","type":"BUILD","success":false,"duration":3.0,"error":"image build failed"}
                  ]}'
                  fail_status=0
                  GITHUB_ACTIONS=true \
                    STUB_NFB_RESULTS_JSON="$fail_results" \
                    STUB_NFB_EXIT_CODE=1 \
                    "$test_bin" \
                      --system x86_64-linux \
                      --extra-output packages.x86_64-linux.default \
                      --extra-output packages.x86_64-linux.image \
                      --report-file "$fail_report" \
                      --summary-file "$fail_summary" > "$fail_stdout" || fail_status=$?
                  if [[ "$fail_status" -ne 1 ]]; then
                    echo "expected exit 1 on failed combined run, got $fail_status" >&2
                    exit 1
                  fi
                  grep -qF '::error title=Nix check failed: checks.x86_64-linux.clippy::clippy failed' "$fail_stdout"
                  grep -qF '::error title=Nix check failed: packages.x86_64-linux.image::image build failed' "$fail_stdout"
                  grep -qF '| `checks.x86_64-linux.clippy` | **FAIL** |' "$fail_summary"
                  grep -qF '| `packages.x86_64-linux.image` | **FAIL** |' "$fail_summary"

                  touch "$out"
                '';

            nix-ci-publish-cli = pkgs.runCommand "nix-ci-publish-cli" { nativeBuildInputs = [ pkgs.jq ]; } ''
              set -euo pipefail
              bin=${pkgs.lib.getExe nixCiPublish}
              test_bin=${pkgs.lib.getExe nixCiPublishTest}

              "$bin" --help > /dev/null

              assert_rejects() {
                local status=0
                "$bin" "$@" >/dev/null 2>&1 || status=$?
                if [[ "$status" -ne 2 ]]; then
                  echo "expected exit 2 for: $*, got $status" >&2
                  exit 1
                fi
              }

              assert_rejects
              assert_rejects --images-json '[]' --repository owner/repo --sha abcdef1 --dest-dir /tmp
              assert_rejects --images-json '[{"attr":""}]' --repository owner/repo --sha abcdef1 --dest-dir /tmp
              assert_rejects --images-json '[{"attr":"pkg","suffix":"BAD_UPPER"}]' --repository owner/repo --sha abcdef1 --dest-dir /tmp
              assert_rejects --images-json '[{"attr":"pkg","extra":1}]' --repository owner/repo --sha abcdef1 --dest-dir /tmp
              assert_rejects --images-json '[{"attr":"pkg"}]' --repository owner/repo --sha not-a-sha --dest-dir /tmp
              assert_rejects --images-json '[{"attr":"pkg"}]' --repository owner/repo --sha abcdef1
              assert_rejects --images-json '[{"attr":"pkg"}]' --repository owner/repo --sha abcdef1 --dest-dir /tmp --digest-manifest
              assert_rejects --images-json '[{"attr":"pkg"}]' --repository owner/repo --sha abcdef1 --dest-dir /tmp --digest-manifest ""

              dest_single="$TMPDIR/dest-single"
              manifest_single="$TMPDIR/out/single-digests.json"
              "$test_bin" \
                --images-json '[{"attr":"packages.x86_64-linux.image","suffix":""}]' \
                --repository Owner/Repo \
                --sha abcdef1 \
                --dest-dir "$dest_single" \
                --digest-manifest "$manifest_single"

              test -f "$dest_single/0/manifest.json"
              jq -e '
                type == "array"
                and length == 1
                and .[0].attr == "packages.x86_64-linux.image"
                and .[0].image == "ghcr.io/owner/repo"
                and (.[0].digest | test("^sha256:[0-9a-f]{64}$"))
                and .[0].tags == ["sha-abcdef1"]
              ' "$manifest_single" > /dev/null

              dest_multi="$TMPDIR/dest-multi"
              manifest_multi="$TMPDIR/out/multi-digests.json"
              "$test_bin" \
                --images-json '[{"attr":"packages.x86_64-linux.image","suffix":""},{"attr":"packages.x86_64-linux.fuzz-image","suffix":"-fuzz"}]' \
                --repository Owner/Repo \
                --sha abcdef1 \
                --tag-latest main \
                --dest-dir "$dest_multi" \
                --digest-manifest "$manifest_multi"

              test -f "$dest_multi/0/manifest.json"
              test -f "$dest_multi/1/manifest.json"
              jq -e '
                type == "array"
                and length == 2
                and .[0].attr == "packages.x86_64-linux.image"
                and .[0].image == "ghcr.io/owner/repo"
                and (.[0].digest | test("^sha256:[0-9a-f]{64}$"))
                and .[0].tags == ["sha-abcdef1", "main"]
                and .[1].attr == "packages.x86_64-linux.fuzz-image"
                and .[1].image == "ghcr.io/owner/repo-fuzz"
                and (.[1].digest | test("^sha256:[0-9a-f]{64}$"))
                and .[1].tags == ["sha-abcdef1", "main"]
              ' "$manifest_multi" > /dev/null

              touch "$out"
            '';

            checked-image-valid = ciLib.mkCheckedImage {
              pname = "synthetic-valid";
              uncheckedImage = validSyntheticImage;
              expectedBinary = "./bin/app";
            };

            vulnix-whitelist-valid = ciLib.mkVulnixWhitelistCheck {
              pname = "synthetic-vulnix";
              vulnixToml = validVulnixToml;
            };

            actionlint =
              pkgs.runCommand "actionlint"
                {
                  nativeBuildInputs = [
                    pkgs.actionlint
                    pkgs.findutils
                  ];
                }
                ''
                  set -euo pipefail
                  mapfile -d "" workflow_files < <(
                    find ${./workflows} -type f \( -name '*.yml' -o -name '*.yaml' \) -print0
                  )
                  wait "$!"
                  if [[ "''${#workflow_files[@]}" -eq 0 ]]; then
                    echo "actionlint: no workflow files found under workflows/" >&2
                    exit 1
                  fi
                  mapfile -d "" example_files < <(
                    find ${./examples} -type f \( -name '*.yml' -o -name '*.yaml' \) -print0
                  )
                  wait "$!"
                  if [[ "''${#example_files[@]}" -eq 0 ]]; then
                    echo "actionlint: no workflow files found under examples/" >&2
                    exit 1
                  fi
                  actionlint -- "''${workflow_files[@]}" "''${example_files[@]}"
                  touch "$out"
                '';

            fmtNix = ciLib.mkFmtNix {
              pname = "nix-ci-prototype";
              src = ./.;
            };
          };

          formatter = pkgs.nixfmt;
        };

      bySystem = nixpkgs.lib.genAttrs systems perSystem;
    in
    {
      lib = nixpkgs.lib.genAttrs systems (system: libFor nixpkgs.legacyPackages.${system});
      packages = nixpkgs.lib.mapAttrs (_: s: s.packages) bySystem;
      checks = nixpkgs.lib.mapAttrs (_: s: s.checks) bySystem;
      formatter = nixpkgs.lib.mapAttrs (_: s: s.formatter) bySystem;
    };
}
