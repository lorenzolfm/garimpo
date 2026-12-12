{
  description = "Prototype shared Rust + Nix CI flake (candidate seed for public lorenzolfm/nix-ci)";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  };

  outputs =
    {
      self,
      nixpkgs,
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
          pkgs.runCommand "${pname}-fmt-nix"
            {
              nativeBuildInputs = [ pkgs.nixfmt ];
              src = pkgs.lib.fileset.toSource {
                root = src;
                fileset = pkgs.lib.fileset.fileFilter (file: file.hasExt "nix") src;
              };
            }
            ''
              find "$src" -name '*.nix' -exec nixfmt --check {} +
              touch "$out"
            '';

        # Reusable `vulnix.toml` schema & 6-month expiry check shared by scaffold/serialmint/garimpo.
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
          assert lib.assertMsg (wrong == { }) (
            "vulnix.toml: entries need cve, until (YYYY-MM-DD), and comment only: "
            + toString (builtins.attrNames wrong)
          );
          pkgs.runCommand "${pname}-vulnix-whitelist" { } ''
            latest=$(date --utc --date 'today + 6 months' +%F)
            check_until() {
              if [ "$(date --utc --date "$2" +%F 2>/dev/null)" != "$2" ]; then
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

        # Reusable OCI image hygiene check (non-root user, only expected binary in *bin/).
        mkCheckedImage =
          {
            pname,
            uncheckedImage,
            expectedBinary,
          }:
          pkgs.runCommand "${pname}-image.tar.gz" { nativeBuildInputs = [ pkgs.jq ]; } ''
            tar -xzf ${uncheckedImage}

            config=$(jq -r '.[0].Config' manifest.json)
            user=$(jq -r '.config.User // ""' "$config")
            case "''${user%%:*}" in
              "" | 0 | root)
                echo "the image would run as root" >&2
                exit 1
                ;;
            esac

            jq -r '.[0].Layers[]' manifest.json | while read -r layer; do
              tar --list --absolute-names --file "$layer"
            done > files
            if grep -E '(^|/)s?bin/.' files | grep -vxF '${expectedBinary}'; then
              echo "the image holds unexpected binaries beyond ${expectedBinary}" >&2
              exit 1
            fi

            ln -s ${uncheckedImage} "$out"
          '';
      };

      perSystem =
        system:
        let
          pkgs = nixpkgs.legacyPackages.${system};
          ciLib = libFor pkgs;

          nixCiRun = pkgs.writeShellApplication {
            name = "nix-ci-run";
            runtimeInputs = [
              pkgs.coreutils
              pkgs.jq
              pkgs.nix
              pkgs.nix-fast-build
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
                --eval-workers <n>      nix-eval-jobs worker count (default: 4)
                --max-jobs <n>          Max parallel Nix builds (passed as -j)
                --attic-cache <name>    Push built outputs to this Attic cache
                --skip-cached           Skip derivations already cached in substituters
                --fail-fast             Stop on first build failure
                --summary-file <path>   Write Markdown summary (default: $GITHUB_STEP_SUMMARY)
                --report-file <path>    Write merged JSON report to this path
                -h, --help              Show this help
              EOF
              }

              flake="."
              system=""
              checks_attr=""
              extra_outputs=()
              eval_workers="4"
              max_jobs=""
              attic_cache=""
              skip_cached="false"
              fail_fast="false"
              summary_file="''${GITHUB_STEP_SUMMARY:-}"
              report_file=""

              while [[ $# -gt 0 ]]; do
                case "$1" in
                  --flake) flake="$2"; shift 2 ;;
                  --system) system="$2"; shift 2 ;;
                  --checks-attr) checks_attr="$2"; shift 2 ;;
                  --extra-output) extra_outputs+=("$2"); shift 2 ;;
                  --eval-workers) eval_workers="$2"; shift 2 ;;
                  --max-jobs) max_jobs="$2"; shift 2 ;;
                  --attic-cache) attic_cache="$2"; shift 2 ;;
                  --skip-cached) skip_cached="true"; shift ;;
                  --fail-fast) fail_fast="true"; shift ;;
                  --summary-file) summary_file="$2"; shift 2 ;;
                  --report-file) report_file="$2"; shift 2 ;;
                  -h | --help) usage; exit 0 ;;
                  *)
                    echo "nix-ci-run: unknown option: $1" >&2
                    usage >&2
                    exit 2
                    ;;
                esac
              done

              if [[ -z "$system" ]]; then
                system="$(nix eval --raw --impure --expr 'builtins.currentSystem')"
              fi
              if [[ -z "$checks_attr" ]]; then
                checks_attr="checks.''${system}"
              fi

              work_dir="$(mktemp --directory)"
              trap 'rm -rf -- "$work_dir"' EXIT

              nfb_common=(
                --no-nom
                --eval-workers "$eval_workers"
                --result-format json
              )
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

                if [[ -f "$part_json" ]]; then
                  jq --arg scope "$attr" \
                    '[.results[] | . + {scope: $scope}]' "$part_json" > "$part_json.scoped"
                  report_parts+=("$part_json.scoped")
                else
                  jq -cn --arg scope "$attr" --arg err "nix-fast-build exited with $status before writing report" \
                    '[{scope: $scope, attr: $scope, type: "EVAL", success: false, duration: 0, error: $err}]' \
                    > "$part_json.scoped"
                  report_parts+=("$part_json.scoped")
                fi

                if [[ "$status" -ne 0 ]]; then
                  overall_status=1
                fi
              }

              run_target "$checks_attr"
              for extra in "''${extra_outputs[@]}"; do
                if [[ -n "$extra" ]]; then
                  run_target "$extra"
                fi
              done

              merged="$work_dir/merged.json"
              jq -s 'add // []' "''${report_parts[@]}" > "$merged"

              if [[ -n "$report_file" ]]; then
                cp "$merged" "$report_file"
              fi

              # Summarize per (scope, attr): prefer BUILD record if present, else EVAL.
              summary_rows="$(jq -r '
                group_by([.scope, .attr])
                | map(
                    (map(select(.type == "BUILD")) | last)
                    // (map(select(.type == "EVAL")) | last)
                  )
                | sort_by(.scope, .attr)
                | .[]
                | [
                    (if .attr == "" then .scope else "\(.scope).\(.attr)" end),
                    (if .success then "pass" else "FAIL" end),
                    ((.duration // 0) | (. * 100 | round / 100) | tostring),
                    ((.error // "") | gsub("[\r\n]+"; " ") | .[0:160])
                  ]
                | @tsv
              ' "$merged")"

              markdown="$work_dir/summary.md"
              {
                echo "### Nix CI Results (\`${system}\`)"
                echo ""
                echo "| Target | Status | Duration (s) | Error |"
                echo "|---|---:|---:|---|"
                while IFS=$'\t' read -r target st dur err; do
                  [[ -z "$target" ]] && continue
                  if [[ "$st" == "pass" ]]; then
                    badge="PASS"
                  else
                    badge="**FAIL**"
                  fi
                  # shellcheck disable=SC2016
                  printf '| `%s` | %s | %s | %s |\n' "$target" "$badge" "$dur" "$err"
                done <<< "$summary_rows"
              } > "$markdown"

              cat "$markdown"

              if [[ -n "$summary_file" ]]; then
                cat "$markdown" >> "$summary_file"
              fi

              if [[ "''${GITHUB_ACTIONS:-}" == "true" ]]; then
                while IFS=$'\t' read -r target st _dur err; do
                  if [[ "$st" == "FAIL" ]]; then
                    echo "::error title=Nix check failed: ''${target}::''${err:-see build log above}"
                  fi
                done <<< "$summary_rows"
              fi

              exit "$overall_status"
            '';
          };
        in
        {
          packages = {
            nix-ci-run = nixCiRun;
            default = nixCiRun;
          };

          checks = {
            nix-ci-run-smoke = pkgs.runCommand "nix-ci-run-smoke" { } ''
              ${pkgs.lib.getExe nixCiRun} --help > /dev/null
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
