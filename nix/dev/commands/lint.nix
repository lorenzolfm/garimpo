{ pkgs, ... }:
let
  comments = ../../../.config/ast-grep/comments;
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
      "html"
      "js"
      "json"
      "lock"
      "md"
      "svelte"
      "ts"
    ];
    names = [
      ".gitkeep"
      ".prettierignore"
      ".prettierrc"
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
  usage = "[--against <commit> | --without-base]";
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
    if [ "$#" -eq 1 ] && [ "$1" = --without-base ]; then
      against=""
    else
      if [ "$#" -eq 0 ]; then
        if ! against="$(git merge-base HEAD origin/main)"; then
          echo "dev lint: HEAD has no merge base with origin/main: name one with --against" >&2
          exit 2
        fi
      elif [ "$#" -eq 2 ] && [ "$1" = --against ]; then
        against="$2"
      else
        echo "usage: dev lint [--against <commit> | --without-base]" >&2
        exit 2
      fi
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

    failed=()
    rule() {
      local name="$1" status
      shift
      set +o errexit
      (
        set -o errexit
        "$@"
      )
      status=$?
      set -o errexit
      if [ "$status" -ne 0 ]; then
        failed+=("$name")
      fi
    }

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
      local tracked
      tracked="$(git ls-tree --name-only "$against" -- buf.yaml)"
      if [ -z "$tracked" ]; then
        echo "dev lint: $against has no buf.yaml, so there is no protocol to break" >&2
        return 0
      fi
      base="$(mktemp --directory)"
      trap 'rm -rf -- "$base"' EXIT
      git archive "$against" buf.yaml proto | tar --extract --directory "$base"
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
      ast-grep test --config ${commentsConfig} --custom-languages allow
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
      LC_ALL=C gawk --assign attested=.config/migrations-last-release.toml \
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

    migration_version() {
      local migration_path="$1" migration_name version_prefix
      if [[ "$migration_path" != migrations/* ]]; then
        echo "migrations-only-grow: expected migrations/<dir>, got $migration_path" >&2
        return 1
      fi
      migration_name="''${migration_path#migrations/}"
      if [ -z "$migration_name" ] || [[ "$migration_name" == */* ]]; then
        echo "migrations-only-grow: expected migrations/<dir>, got $migration_path" >&2
        return 1
      fi
      version_prefix="''${migration_name%%_*}"
      printf '%s\n' "''${version_prefix//-}"
    }

    migrations_only_grow() {
      export LC_ALL=C
      local dir file rest added version
      local newest_dir="" newest_version="" newest_version_dir=""
      local status=0
      local raw_changed=() changed=() existing=() added_files=()
      local -A changed_seen=() existing_dirs=() checked=()

      if [ -z "$against" ]; then
        echo "migrations-only-grow: missing base commit" >&2
        return 1
      fi

      mapfile -d "" raw_changed < <(
        git diff --no-renames --name-only -z --diff-filter=a "$against" -- \
          migrations/ ':(exclude)migrations/.gitkeep'
        git diff --cached --no-renames --name-only -z --diff-filter=a "$against" -- \
          migrations/ ':(exclude)migrations/.gitkeep'
      )
      wait "$!"
      for file in "''${raw_changed[@]}"; do
        if [ -z "$file" ]; then
          continue
        fi
        if [ -z "''${changed_seen["$file"]:-}" ]; then
          changed_seen["$file"]=1
          changed+=("$file")
        fi
      done

      mapfile -d "" existing < <(
        git ls-tree -d -z --name-only "$against" -- migrations/
      )
      wait "$!"
      for dir in "''${existing[@]}"; do
        if [ -z "$dir" ]; then
          continue
        fi
        version="$(migration_version "$dir")"
        if [ -z "$version" ]; then
          echo "$dir in $against has no diesel migration version" >&2
          return 1
        fi
        existing_dirs["$dir"]=1
        if [ -z "$newest_dir" ] || [[ "$dir" > "$newest_dir" ]]; then
          newest_dir="$dir"
        fi
        if [ -z "$newest_version" ] || [[ "$version" > "$newest_version" ]]; then
          newest_version="$version"
          newest_version_dir="$dir"
        fi
      done

      mapfile -d "" added_files < <(
        git diff --no-renames --name-only -z --diff-filter=A "$against" -- \
          migrations/ ':(exclude)migrations/.gitkeep'
        git diff --cached --no-renames --name-only -z --diff-filter=A "$against" -- \
          migrations/ ':(exclude)migrations/.gitkeep'
        git ls-files -z --others --exclude-standard -- \
          migrations/ ':(exclude)migrations/.gitkeep'
      )
      wait "$!"
      for file in "''${added_files[@]}"; do
        if [ -z "$file" ]; then
          continue
        fi
        if [[ "$file" != migrations/* ]]; then
          echo "migrations-only-grow: unexpected path outside migrations/: $file" >&2
          return 1
        fi
        rest="''${file#migrations/}"
        if [[ "$rest" != */* ]]; then
          continue
        fi
        added="migrations/''${rest%%/*}"
        if [ -n "''${existing_dirs["$added"]:-}" ]; then
          if [ -z "''${changed_seen["$file"]:-}" ]; then
            changed_seen["$file"]=1
            changed+=("$file")
          fi
          continue
        fi
        if [ -n "''${checked["$added"]:-}" ]; then
          continue
        fi
        checked["$added"]=1
        version="$(migration_version "$added")"
        if [ -z "$version" ]; then
          echo "$added has no diesel migration version: rename it" >&2
          status=1
          continue
        fi
        if [ -z "$newest_dir" ]; then
          continue
        fi
        if [[ "$version" > "$newest_version" ]]; then
          if [[ "$added" > "$newest_dir" ]]; then
            continue
          fi
          echo "$added has to sort after $newest_dir, which $against holds: rename it" >&2
          status=1
        else
          echo "$added (version $version) has to sort after $newest_version_dir" \
            "(version $newest_version), which $against holds: rename it" >&2
          status=1
        fi
      done

      if [ "''${#changed[@]}" -ne 0 ]; then
        printf '%s\n' "''${changed[@]}" >&2
        echo "a database that ran these never sees the change: add a new migration" >&2
        status=1
      fi
      return "$status"
    }

    rule nix nix_files
    rule shellcheck shellcheck_scripts
    rule actionlint actionlint_workflows
    rule proto proto
    rule modules modules
    rule layers layers
    rule clippy-configs clippy_configs
    rule ast-grep ast_grep
    rule comments comments
    rule doctests doctests
    rule migrations migrations
    if [ -n "$against" ]; then
      rule breaking breaking
      rule one-migration one_migration
      rule migrations-only-grow migrations_only_grow
    else
      echo "dev lint: skipped protocol and migration history comparisons (--without-base)"
    fi

    if [ "''${#failed[@]}" -ne 0 ]; then
      echo "dev lint: these rules failed: ''${failed[*]}" >&2
      exit 1
    fi
  '';
}
