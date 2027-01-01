{ pkgs, ... }:
let
  comments = ../../../.config/ast-grep/comments;
  migrationsOnlyGrow = pkgs.lib.getExe (import ../../migrations-only-grow.nix { inherit pkgs; });
  bashNames = [
    ".env"
    ".envrc"
    ".gitignore"
  ];
  scanned = {
    extensions = [
      "awk"
      "nix"
      "proto"
      "rs"
      "sh"
      "sql"
      "toml"
      "yaml"
      "yml"
    ];
    names = bashNames;
  };
  unscanned = {
    extensions = [
      "css"
      "dict"
      "html"
      "js"
      "json"
      "lock"
      "md"
      "svelte"
      "svg"
      "ts"
    ];
    names = [
      ".gitkeep"
      ".prettierignore"
      ".prettierrc"
      "LICENSE"
      "NOTICE"
      "llms.txt"
    ];
    directories = [
      "fuzz/corpus"
      "prototypes"
      "scripts"
      "site"
    ];
  };
  patterns =
    types:
    pkgs.lib.concatStringsSep " | " (
      map (extension: "*.${pkgs.lib.escapeShellArg extension}") types.extensions
      ++ map pkgs.lib.escapeShellArg types.names
    );
  directoryExcludes =
    directories:
    pkgs.lib.concatMapStringsSep " " (
      directory: pkgs.lib.escapeShellArg ":(exclude)${directory}"
    ) directories;
  grammar = language: "${pkgs.tree-sitter-grammars."tree-sitter-${language}"}/parser";
  runBlock = {
    kind = "block_node";
    inside = {
      kind = "block_mapping_pair";
      has = {
        field = "key";
        regex = "^run$";
      };
    };
  };
  commentsConfig = pkgs.writeText "comments.yml" (
    builtins.toJSON {
      ruleDirs = [ "${comments}/rules" ];
      testConfigs = [ { testDir = "${comments}/rule-tests"; } ];
      customLanguages = pkgs.lib.genAttrs [ "awk" "proto" "sql" "toml" ] (language: {
        libraryPath = grammar language;
        extensions = [ language ];
      });
      languageGlobs.bash = bashNames;
      languageInjections = [
        {
          hostLanguage = "nix";
          rule = {
            kind = "indented_string_expression";
            pattern = "$CONTENT";
          };
          injected = "bash";
        }
        {
          hostLanguage = "yaml";
          rule = {
            kind = "block_scalar";
            pattern = "$CONTENT";
            inside = runBlock;
          };
          injected = "bash";
        }
      ];
    }
  );
in
{
  name = "lint";
  usage = "[--against <commit> | --without-base | --compare-only <commit>]";
  help = "the rules clippy can't check; --against is the commit they compare with";
  tools = [
    pkgs.actionlint
    pkgs.ast-grep
    pkgs.buf
    pkgs.coreutils
    pkgs.deadnix
    pkgs.gawk
    pkgs.git
    pkgs.gnugrep
    pkgs.gnutar
    pkgs.shellcheck
    pkgs.statix
  ];
  text = ''
    case "$#:''${1:-}" in
      0:)
        rules=all
        if ! against="$(git merge-base HEAD origin/main)"; then
          echo "dev lint: HEAD has no merge base with origin/main: name one with --against" >&2
          exit 2
        fi
        ;;
      2:--against)
        rules=all
        against="$2"
        ;;
      1:--without-base) rules=tree ;;
      2:--compare-only)
        rules=base
        against="$2"
        ;;
      *)
        echo "usage: dev lint [--against <commit> | --without-base | --compare-only <commit>]" >&2
        exit 2
        ;;
    esac

    if [ "$rules" != tree ]; then
      if ! commit="$(git rev-parse --verify --quiet "$against^{commit}")"; then
        echo "dev lint: \"$against\" names no commit" >&2
        exit 2
      fi
      against="$commit"
    fi

    files() {
      local -n into="$1"
      shift
      local listed=() file
      mapfile -d "" listed < <(git ls-files -z --cached --others --exclude-standard "$@")
      wait "$!"
      into=()
      for file in "''${listed[@]}"; do
        if [ -e "$file" ]; then
          into+=("$file")
        fi
      done
    }

    ${import ../../side-by-side.nix}

    nix_files() {
      local nix=()
      files nix '*.nix'
      if [ "''${#nix[@]}" -eq 0 ]; then
        echo "dev lint: no .nix files found" >&2
        return 1
      fi
      local status=0
      statix check . || status=1
      deadnix --fail -- "''${nix[@]}" || status=1
      return "$status"
    }

    shellcheck_scripts() {
      local scripts=()
      files scripts 'scripts/*.sh'
      if [ "''${#scripts[@]}" -eq 0 ]; then
        echo "dev lint: no .sh files found under scripts/" >&2
        return 1
      fi
      shellcheck -- "''${scripts[@]}"
    }

    actionlint_workflows() {
      local root_workflows=() shared_workflows=() shared_examples=()
      files root_workflows '.github/workflows/*.yml' '.github/workflows/*.yaml'
      if [ "''${#root_workflows[@]}" -eq 0 ]; then
        echo "dev lint: no workflow files found under .github/workflows/" >&2
        return 1
      fi
      files shared_workflows \
        'prototypes/shared-ci/workflows/*.yml' \
        'prototypes/shared-ci/workflows/*.yaml'
      if [ "''${#shared_workflows[@]}" -eq 0 ]; then
        echo "dev lint: no workflow files found under prototypes/shared-ci/workflows/" >&2
        return 1
      fi
      files shared_examples \
        'prototypes/shared-ci/examples/*.yml' \
        'prototypes/shared-ci/examples/*.yaml'
      if [ "''${#shared_examples[@]}" -eq 0 ]; then
        echo "dev lint: no workflow files found under prototypes/shared-ci/examples/" >&2
        return 1
      fi
      actionlint -- "''${root_workflows[@]}" "''${shared_workflows[@]}" "''${shared_examples[@]}"
    }

    proto() {
      buf lint
    }

    breaking() {
      base="$(mktemp --directory)"
      trap 'rm -rf -- "$base"' EXIT
      git archive "$against" buf.yaml proto | tar --extract --directory "$base"
      local api="$base/proto/garimpo/v1"
      if [[ -f "$api/analyses.proto" ]] &&
        [[ $(git hash-object "$api/analyses.proto") == 2b698d8d6ed152050d36650451bc2761ccbb4562 ]]
      then
        awk '
          /^service / { retired = 1 }
          !retired { print }
          /^}/ { retired = 0 }
        ' "$api/analyses.proto" > "$api/analyses.proto.new"
        mv "$api/analyses.proto.new" "$api/analyses.proto"
      fi
      retire() {
        local file="$api/$1.proto"
        if [[ -f "$file" ]] && [[ $(git hash-object "$file") == "$2" ]]; then
          rm "$file"
        fi
      }
      retire data_sources ca6aebf0bff2b3e4b3b0e27b30f5526260cc5911
      retire observability 92af3ca6643f815330df2ec171fbf91ed34e8132
      retire sentinel 4adc92dc189730f8de93f5f10b04d84d01c92eea
      local inbox="$api/inbox.proto"
      if [[ -f "$inbox" ]] &&
        [[ $(git hash-object "$inbox") == 12674112cab529159d085328ba4424d7ba2959b5 ]]
      then
        awk '!/^  rpc UnmuteInboxItem\(/' "$inbox" > "$inbox.new"
        mv "$inbox.new" "$inbox"
      fi
      buf breaking --config "$base/buf.yaml" --against "$base"
    }

    modules() {
      local found=()
      files found mod.rs '*/mod.rs'
      if [ "''${#found[@]}" -eq 0 ]; then
        return 0
      fi
      printf '%s\n' "''${found[@]}" >&2
      echo "each above is a mod.rs: name the file for its module, beside its directory" >&2
      return 1
    }

    layers() {
      local features=() status=0
      files features 'features/src/*'
      if [ "''${#features[@]}" -eq 0 ]; then
        return 0
      fi
      grep --with-filename --line-number --perl-regexp '\b(tonic|prost|axum)(\b|[_-])' \
        "''${features[@]}" >&2 || status=$?
      case "$status" in
        0)
          echo "a feature above names a transport: that belongs in handlers/src/grpc or" \
            "handlers/src/rest" >&2
          return 1
          ;;
        1) return 0 ;;
        *) return "$status" ;;
      esac
    }

    clippy_configs() {
      local configs=()
      files configs '*/clippy.toml'
      if [ "''${#configs[@]}" -eq 0 ]; then
        return 0
      fi
      gawk '
        function finish(file) {
          if (file == "" || file == root) {
            return
          }
          for (key in root_settings) {
            if (!(key in settings) || settings[key] != root_settings[key]) {
              printf "%s: missing or mismatched root clippy.toml setting %s = %s\n",
                file, key, root_settings[key] > "/dev/stderr"
              status = 1
            }
          }
          for (entry in root_paths) {
            if (!(entry in paths)) {
              split(entry, parts, SUBSEP)
              printf "%s: missing root clippy.toml %s path %s\n",
                file, parts[1], parts[2] > "/dev/stderr"
              status = 1
            }
          }
        }
        FNR == 1 {
          finish(current)
          current = FILENAME
          if (root == "") {
            root = FILENAME
          }
          section = ""
          in_array = 0
          delete settings
          delete paths
        }
        /^\[\[[a-z-]+\]\]/ {
          section = $0
          sub(/^\[\[/, "", section)
          sub(/\]\].*$/, "", section)
          in_array = 0
          next
        }
        /^[a-z-]+[[:space:]]*=[[:space:]]*\[/ {
          match($0, /^([a-z-]+)[[:space:]]*=/, m)
          section = m[1]
          in_array = 1
          if (match($0, /path[[:space:]]*=[[:space:]]*"([^"]+)"/, p)) {
            if (FILENAME == root) {
              root_paths[section, p[1]] = 1
            } else {
              paths[section, p[1]] = 1
            }
          }
          if ($0 ~ /\][[:space:]]*$/) {
            in_array = 0
            section = ""
          }
          next
        }
        in_array {
          if (match($0, /path[[:space:]]*=[[:space:]]*"([^"]+)"/, p)) {
            if (FILENAME == root) {
              root_paths[section, p[1]] = 1
            } else {
              paths[section, p[1]] = 1
            }
          }
          if ($0 ~ /\][[:space:]]*$/) {
            in_array = 0
            section = ""
          }
          next
        }
        section != "" && match($0, /^path[[:space:]]*=[[:space:]]*"([^"]+)"/, p) {
          if (FILENAME == root) {
            root_paths[section, p[1]] = 1
          } else {
            paths[section, p[1]] = 1
          }
          next
        }
        section == "" && match($0, /^([a-z-]+)[[:space:]]*=[[:space:]]*(.+)$/, m) {
          val = m[2]
          sub(/[[:space:]]+$/, "", val)
          if (FILENAME == root) {
            root_settings[m[1]] = val
          } else {
            settings[m[1]] = val
          }
        }
        END {
          finish(current)
          if (length(root_settings) == 0 || length(root_paths) == 0) {
            print "clippy.toml: parsed no root settings or paths" > "/dev/stderr"
            exit 1
          }
          exit status
        }
      ' clippy.toml "''${configs[@]}"
    }

    ast_grep() {
      ast-grep test --config sgconfig.yml
      ast-grep scan --config sgconfig.yml
    }

    comments() {
      local tree=() scan=() unread=() file status=0
      files tree -- ${directoryExcludes unscanned.directories}
      for file in "''${tree[@]}"; do
        case "''${file##*/}" in
          ${patterns scanned}) scan+=("$file") ;;
          ${patterns unscanned}) ;;
          *) unread+=("$file") ;;
        esac
      done
      if [ "''${#scan[@]}" -ne 0 ]; then
        ast-grep scan --config ${commentsConfig} --custom-languages allow -- "''${scan[@]}" ||
          status=1
      fi
      if [ "''${#unread[@]}" -ne 0 ]; then
        printf '%s\n' "''${unread[@]}" >&2
        echo "no comment rule reads the type of each file above: give it a rule in" \
          ".config/ast-grep/comments, or list it as unscanned in nix/dev/commands/lint.nix" >&2
        status=1
      fi
      return "$status"
    }

    doctests() {
      local found=() orphans=() listings=() undeclared=() file name listing root status
      files found 'src/doctests/*' '*/src/doctests/*'
      for file in "''${found[@]}"; do
        name="''${file##*/}"
        name="''${name%.rs}"
        listing="''${file%/*}.rs"
        if [ "$name.rs" != "''${file##*/}" ] || [[ ! "$name" =~ ^[a-z0-9_]+$ ]]; then
          orphans+=("$file")
          continue
        fi
        if [ ! -e "$listing" ]; then
          orphans+=("$file")
          continue
        fi
        status=0
        grep --quiet --extended-regexp "^[[:space:]]*$name:" -- "$listing" || status=$?
        case "$status" in
          0) ;;
          1) orphans+=("$file") ;;
          *) return "$status" ;;
        esac
      done
      files listings src/doctests.rs '*/src/doctests.rs'
      for listing in "''${listings[@]}"; do
        root="''${listing%doctests.rs}lib.rs"
        if [ ! -e "$root" ]; then
          undeclared+=("$listing")
          continue
        fi
        status=0
        grep --quiet --null-data --perl-regexp \
          '(^|\n)#\[cfg\(doctest\)\]\nmod doctests;\n' -- "$root" || status=$?
        case "$status" in
          0) ;;
          1) undeclared+=("$listing") ;;
          *) return "$status" ;;
        esac
      done
      if [ "''${#orphans[@]}" -eq 0 ] && [ "''${#undeclared[@]}" -eq 0 ]; then
        return 0
      fi
      if [ "''${#orphans[@]}" -ne 0 ]; then
        printf '%s\n' "''${orphans[@]}" >&2
        echo "each above is a doctest its doctests.rs doesn't name, so rustdoc never runs it" >&2
      fi
      if [ "''${#undeclared[@]}" -ne 0 ]; then
        printf '%s\n' "''${undeclared[@]}" >&2
        echo "each above is a doctests.rs that its lib.rs doesn't declare as" \
          "#[cfg(doctest)] mod doctests;, so rustdoc never runs it" >&2
      fi
      return 1
    }

    migrations() {
      local all=() sql=() bad=() missing_up=() file rest dir base status=0
      local -A dirs=() has_up=()
      files all 'migrations/' ':(exclude)migrations/.gitkeep' \
        ':(exclude)migrations/00000000000000_diesel_initial_setup/'
      for file in "''${all[@]}"; do
        rest="''${file#migrations/}"
        if [[ "$rest" != */* ]]; then
          bad+=("$file")
          continue
        fi
        dir="''${rest%%/*}"
        base="''${rest#*/}"
        dirs["$dir"]=1
        case "$base" in
          up.sql)
            has_up["$dir"]=1
            sql+=("$file")
            ;;
          down.sql)
            sql+=("$file")
            ;;
          metadata.toml) ;;
          *) bad+=("$file") ;;
        esac
      done
      for dir in "''${!dirs[@]}"; do
        if [ -z "''${has_up["$dir"]:-}" ]; then
          missing_up+=("migrations/$dir")
        fi
      done
      if [ "''${#bad[@]}" -ne 0 ]; then
        printf '%s\n' "''${bad[@]}" >&2
        echo "each migration holds only up.sql, down.sql and optional metadata.toml" >&2
        status=1
      fi
      if [ "''${#missing_up[@]}" -ne 0 ]; then
        printf '%s\n' "''${missing_up[@]}" >&2
        echo "each migration above has no up.sql" >&2
        status=1
      fi
      env LC_ALL=C gawk --assign attested=.config/migrations-last-release.toml \
        --file ${../migrations.awk} "''${sql[@]}" || status=1
      return "$status"
    }

    one_migration() {
      local now=() before=() added=() file rest migration
      local -A held=() seen=()
      files now 'migrations/*/*' ':(exclude)migrations/00000000000000_diesel_initial_setup/'
      mapfile -d "" before < <(git ls-tree -z --name-only "$against" -- migrations/)
      wait "$!"
      for migration in "''${before[@]}"; do
        held["$migration"]=1
      done
      for file in "''${now[@]}"; do
        rest="''${file#migrations/}"
        migration="migrations/''${rest%%/*}"
        if [ -z "''${held["$migration"]:-}" ] && [ -z "''${seen["$migration"]:-}" ]; then
          seen["$migration"]=1
          added+=("$migration")
        fi
      done
      if [ "''${#added[@]}" -le 1 ]; then
        return 0
      fi
      printf '%s\n' "''${added[@]}" >&2
      echo "these are ''${#added[@]} new migrations against $against: a change adds one at most" >&2
      return 1
    }

    start_tree_rules() {
      start nix nix_files
      start shellcheck shellcheck_scripts
      start actionlint actionlint_workflows
      start proto proto
      start modules modules
      start layers layers
      start clippy-configs clippy_configs
      start ast-grep ast_grep
      start comments comments
      start comment-tests ast-grep test --config ${commentsConfig} --custom-languages allow
      start doctests doctests
      start migrations migrations
    }

    start_base_rules() {
      start breaking breaking
      start one-migration one_migration
      start migrations-only-grow ${migrationsOnlyGrow} "$against"
    }

    case "$rules" in
      all)
        start_tree_rules
        start_base_rules
        ;;
      tree)
        start_tree_rules
        echo "dev lint: skipped protocol and migration history comparisons (--without-base)"
        ;;
      base) start_base_rules ;;
    esac
    finish "dev lint: these rules failed"
  '';
}
