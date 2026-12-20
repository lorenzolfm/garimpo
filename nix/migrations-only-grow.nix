{ pkgs }:
pkgs.writeShellApplication {
  name = "migrations-only-grow";
  inheritPath = false;
  runtimeInputs = [ pkgs.git ];
  text = ''
    if [ "$#" -ne 1 ]; then
      echo "usage: migrations-only-grow <commit>" >&2
      exit 2
    fi
    against="$1"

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

    migrations_only_grow
  '';
}
