{
  pkgs,
  name,
  uncheckedImage,
  expectedEntrypoint,
  expectedEnv ? [ ],
  expectedUser ? "65532:65532",
  expectedWorkingDir ? null,
  requiredDirs ? [ "tmp" ],
  checkJobRun ? false,
  recordRawEntries ? false,
  extraRuntimeInputs ? [ ],
  extraChecks ? "",
}:
let
  inherit (pkgs) lib;

  scriptName = "verify-garimpo-${name}-image";
  imageName = "garimpo-${name}-image.tar.gz";
  checkedDirs = lib.unique (requiredDirs ++ [ "tmp" ]);

  workingDirCheck = lib.optionalString (expectedWorkingDir != null) ''
    workdir="$(jq -r '.config.WorkingDir // ""' "$config")"
    if [ "$workdir" != ${lib.escapeShellArg expectedWorkingDir} ]; then
      echo "expected ${name} image WorkingDir ${expectedWorkingDir}, got: $workdir" >&2
      exit 1
    fi
  '';

  envCheck = lib.optionalString (expectedEnv != [ ]) ''
    for expected_env in ${lib.escapeShellArgs expectedEnv}; do
      if ! jq -e --arg v "$expected_env" '.config.Env | index($v) != null' "$config" >/dev/null
      then
        echo "${name} image missing expected Env entry: $expected_env" >&2
        exit 1
      fi
    done
  '';

  initRawEntries = lib.optionalString recordRawEntries ''
    : > "$work/raw-entries"
  '';

  recordLayerEntries = lib.optionalString recordRawEntries ''
    tar --list --file "$work/$layer" >> "$work/raw-entries"
  '';

  jobRunCheck = lib.optionalString checkJobRun ''
    resolved_bin_dir="$(resolve_in_rootfs "$rootfs/bin")"
    resolved_job_run="$(resolve_in_rootfs "$resolved_bin_dir/garimpo-job-run")"
    if [ ! -x "$resolved_job_run" ]; then
      echo "${name} image missing executable /bin/garimpo-job-run" >&2
      exit 1
    fi
  '';

  verifyScript = pkgs.writeShellApplication {
    name = scriptName;
    runtimeInputs = [
      pkgs.coreutils
      pkgs.findutils
      pkgs.gnugrep
      pkgs.gnutar
      pkgs.gzip
      pkgs.jq
    ]
    ++ extraRuntimeInputs;
    text = ''
      if [ "$#" -ne 1 ]; then
        echo "usage: ${scriptName} <image.tar.gz>" >&2
        exit 2
      fi

      tarball="$1"
      if [ ! -f "$tarball" ]; then
        echo "${name} image tarball not found: $tarball" >&2
        exit 1
      fi

      work="$(mktemp --directory)"
      trap 'chmod -R u+w "$work" 2>/dev/null || true; rm -rf "$work"' EXIT

      tar --extract --gzip --file "$tarball" --directory "$work"

      manifest_ok='type == "array" and length == 1'
      manifest_ok+=' and (.[0].Config | type == "string" and length > 0)'
      manifest_ok+=' and (.[0].Layers | type == "array" and length > 0)'
      if ! jq -e "$manifest_ok" "$work/manifest.json" >/dev/null; then
        echo "${name} image manifest.json is missing expected Config or Layers" >&2
        exit 1
      fi

      config="$work/$(jq -r '.[0].Config' "$work/manifest.json")"
      user="$(jq -r '.config.User // ""' "$config")"
      if [ "$user" != ${lib.escapeShellArg expectedUser} ]; then
        echo "expected ${name} image default User ${expectedUser}, got: $user" >&2
        exit 1
      fi

      ${workingDirCheck}
      entrypoint="$(jq -c '.config.Entrypoint // []' "$config")"
      if [ "$entrypoint" != ${lib.escapeShellArg (builtins.toJSON expectedEntrypoint)} ]; then
        echo "unexpected ${name} image Entrypoint: $entrypoint" >&2
        exit 1
      fi

      ${envCheck}
      if ! jq -e '.config.Env | any(startswith("SERVICE_VERSION=") and length > 16)' \
        "$config" >/dev/null
      then
        echo "${name} image missing non-empty SERVICE_VERSION Env entry" >&2
        exit 1
      fi

      for expected_label in \
        'org.opencontainers.image.revision' \
        'org.opencontainers.image.source'; do
        if ! jq -e --arg k "$expected_label" \
          '(.config.Labels[$k] | type == "string" and length > 0)' "$config" >/dev/null
        then
          echo "${name} image missing non-empty OCI label: $expected_label" >&2
          exit 1
        fi
      done

      rootfs="$work/rootfs"
      mkdir -p "$rootfs"
      ${initRawEntries}
      while IFS= read -r layer; do
        ${recordLayerEntries}
        tar --extract --preserve-permissions --file "$work/$layer" --directory "$rootfs"
      done < <(jq -r '.[0].Layers[]' "$work/manifest.json")

      resolve_in_rootfs() {
        local entry="$1" target
        if [ -L "$entry" ]; then
          target="$(readlink "$entry")"
          case "$target" in
            /*) printf '%s%s\n' "$rootfs" "$target" ;;
            *) printf '%s/%s\n' "$(dirname "$entry")" "$target" ;;
          esac
        else
          printf '%s\n' "$entry"
        fi
      }

      ${jobRunCheck}
      for required_dir in ${lib.escapeShellArgs checkedDirs}; do
        if [ ! -d "$rootfs/$required_dir" ] || [ -L "$rootfs/$required_dir" ]; then
          echo "${name} image missing required directory: $required_dir" >&2
          exit 1
        fi
      done

      tmp_mode="$(stat --format '%a' "$rootfs/tmp")"
      if [ "$tmp_mode" != "1777" ]; then
        echo "expected ${name} image /tmp mode 1777, got: $tmp_mode" >&2
        exit 1
      fi

      ${extraChecks}
    '';
  };

  image = pkgs.runCommand imageName { } ''
    ${lib.getExe verifyScript} ${uncheckedImage}
    ln -s ${uncheckedImage} "$out"
  '';
in
{
  inherit verifyScript image;
}
