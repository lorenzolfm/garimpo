{
  pkgs,
  crane,
  toolchain,
  version,
  src,
  onlyWorker,
  revision,
  homepage,
  meta,
  workerBuild,
}:
let
  inherit (pkgs) lib;

  staticTarget =
    assert lib.assertMsg pkgs.stdenv.hostPlatform.isLinux
      "nix/worker-image.nix requires a Linux hostPlatform";
    pkgs.pkgsStatic.stdenv.hostPlatform.rust.rustcTarget;
  staticTargetEnv = lib.toUpper (builtins.replaceStrings [ "-" ] [ "_" ] staticTarget);

  staticToolchain = toolchain.override {
    targets = [ staticTarget ];
  };

  staticCraneLib = ((crane.mkLib pkgs).overrideToolchain staticToolchain).overrideScope (
    _: prev: { writeTOML = prev.writeTOMLViaRemarshal; }
  );

  staticWorkerCommon = {
    pname = "garimpo-worker-static";
    inherit version src;
    strictDeps = true;
    cargoExtraArgs = "--locked --package garimpo-worker --bin garimpo-worker";
    CARGO_BUILD_TARGET = staticTarget;
    "CARGO_TARGET_${staticTargetEnv}_LINKER" =
      "${pkgs.pkgsStatic.stdenv.cc}/bin/${pkgs.pkgsStatic.stdenv.cc.targetPrefix}cc";
    "CARGO_TARGET_${staticTargetEnv}_RUSTFLAGS" = "-C target-feature=+crt-static";
    nativeBuildInputs = [
      pkgs.protobuf
      pkgs.pkgsStatic.stdenv.cc
    ];
    doCheck = false;
  };

  staticWorkerDeps = staticCraneLib.buildDepsOnly (
    staticWorkerCommon
    // {
      buildPhaseCargoCommand = "cargoWithProfile build ${staticWorkerCommon.cargoExtraArgs}";
    }
  );

  staticWorker = staticCraneLib.buildPackage (
    staticWorkerCommon
    // onlyWorker
    // {
      pname = "garimpo-worker";
      cargoArtifacts = staticWorkerDeps;
      GARIMPO_WORKER_BUILD = workerBuild;
      inherit meta;
    }
  );

  staticGit =
    (pkgs.pkgsStatic.gitMinimal.override {
      doInstallCheck = false;
      rustSupport = false;
      curl = pkgs.pkgsStatic.curlMinimal;
      inherit (pkgs) coreutils gawk gnused;
    }).overrideAttrs
      (old: {
        configureFlags = (old.configureFlags or [ ]) ++ [
          "ac_cv_lib_curl_curl_global_init=yes"
        ];
        makeFlags = (old.makeFlags or [ ]) ++ [
          "RUNTIME_PREFIX=YesPlease"
          "NO_CURL="
          "gitexecdir=libexec/git-core"
          "template_dir=share/git-core/templates"
        ];
        preBuild = (old.preBuild or "") + ''
          makeFlags+=("CURL_LIBCURL=$($PKG_CONFIG --static --libs libcurl)")
        '';
      });

  nixConf = pkgs.writeText "garimpo-worker-nix.conf" ''
    experimental-features = nix-command flakes
  '';

  uncheckedWorkerImage = pkgs.dockerTools.buildLayeredImage {
    name = "garimpo-worker";
    tag = "local";
    includeStorePaths = false;
    extraCommands = ''
      mkdir -p \
        etc/nix \
        etc/ssl/certs \
        nix/store \
        nix/var/nix/daemon-socket \
        nix/var/nix/profiles \
        tmp \
        usr/bin \
        usr/libexec/git-core \
        usr/share/git-core/templates \
        var/lib/garimpo-worker
      chmod 1777 tmp

      install -m 0755 ${lib.getExe staticWorker} usr/bin/garimpo-worker
      install -m 0755 ${staticGit}/bin/git usr/bin/git
      install -m 0755 ${staticGit}/libexec/git-core/git-remote-http \
        usr/libexec/git-core/git-remote-http
      ${pkgs.pkgsStatic.stdenv.cc.bintools}/bin/${pkgs.pkgsStatic.stdenv.cc.targetPrefix}strip \
        --strip-unneeded \
        usr/bin/garimpo-worker \
        usr/bin/git \
        usr/libexec/git-core/git-remote-http
      chmod 0555 \
        usr/bin/garimpo-worker \
        usr/bin/git \
        usr/libexec/git-core/git-remote-http

      ln -s git-remote-http usr/libexec/git-core/git-remote-https
      ln -s ../../bin/git usr/libexec/git-core/git-upload-pack

      install -m 0444 ${pkgs.cacert}/etc/ssl/certs/ca-bundle.crt etc/ssl/certs/ca-bundle.crt
      ln -s ca-bundle.crt etc/ssl/certs/ca-certificates.crt
      install -m 0444 ${nixConf} etc/nix/nix.conf
    '';
    config = {
      Entrypoint = [ "/usr/bin/garimpo-worker" ];
      Env = [
        "SERVICE_VERSION=${revision}"
        "RUST_LOG=info"
        "HOME=/var/lib/garimpo-worker"
        "PATH=/nix/var/nix/profiles/default/bin:/usr/bin:/bin"
        "SSL_CERT_FILE=/etc/ssl/certs/ca-bundle.crt"
        "NIX_SSL_CERT_FILE=/etc/ssl/certs/ca-bundle.crt"
        "GIT_SSL_CAINFO=/etc/ssl/certs/ca-bundle.crt"
      ];
      User = "65532:65532";
      Labels = {
        "org.opencontainers.image.revision" = revision;
        "org.opencontainers.image.source" = homepage;
      };
    };
  };

  allowedFiles = pkgs.writeText "garimpo-worker-image-allowed-files" (
    lib.concatStringsSep "\n" [
      "etc/nix/nix.conf"
      "etc/ssl/certs/ca-bundle.crt"
      "etc/ssl/certs/ca-certificates.crt"
      "usr/bin/garimpo-worker"
      "usr/bin/git"
      "usr/libexec/git-core/git-remote-http"
      "usr/libexec/git-core/git-remote-https"
      "usr/libexec/git-core/git-upload-pack"
    ]
    + "\n"
  );

  verifyScript = pkgs.writeShellApplication {
    name = "verify-garimpo-worker-image";
    runtimeInputs = [
      pkgs.binutils
      pkgs.coreutils
      pkgs.diffutils
      pkgs.findutils
      pkgs.gnugrep
      pkgs.gnutar
      pkgs.gzip
      pkgs.jq
    ];
    text = ''
      if [ "$#" -ne 1 ]; then
        echo "usage: verify-garimpo-worker-image <image.tar.gz>" >&2
        exit 2
      fi

      tarball="$1"
      if [ ! -f "$tarball" ]; then
        echo "worker image tarball not found: $tarball" >&2
        exit 1
      fi

      work="$(mktemp --directory)"
      trap 'chmod -R u+w "$work" 2>/dev/null || true; rm -rf "$work"' EXIT

      tar --extract --gzip --file "$tarball" --directory "$work"

      manifest_ok='type == "array" and length == 1'
      manifest_ok+=' and (.[0].Config | type == "string" and length > 0)'
      manifest_ok+=' and (.[0].Layers | type == "array" and length > 0)'
      if ! jq -e "$manifest_ok" "$work/manifest.json" >/dev/null; then
        echo "worker image manifest.json is missing expected Config or Layers" >&2
        exit 1
      fi

      config="$work/$(jq -r '.[0].Config' "$work/manifest.json")"
      user="$(jq -r '.config.User // ""' "$config")"
      if [ "$user" != "65532:65532" ]; then
        echo "expected worker image default User 65532:65532, got: $user" >&2
        exit 1
      fi

      entrypoint="$(jq -c '.config.Entrypoint // []' "$config")"
      if [ "$entrypoint" != '["/usr/bin/garimpo-worker"]' ]; then
        echo "unexpected worker image Entrypoint: $entrypoint" >&2
        exit 1
      fi

      for expected_env in \
        'RUST_LOG=info' \
        'HOME=/var/lib/garimpo-worker' \
        'PATH=/nix/var/nix/profiles/default/bin:/usr/bin:/bin' \
        'SSL_CERT_FILE=/etc/ssl/certs/ca-bundle.crt' \
        'NIX_SSL_CERT_FILE=/etc/ssl/certs/ca-bundle.crt' \
        'GIT_SSL_CAINFO=/etc/ssl/certs/ca-bundle.crt'; do
        if ! jq -e --arg v "$expected_env" '.config.Env | index($v) != null' "$config" >/dev/null
        then
          echo "worker image missing expected Env entry: $expected_env" >&2
          exit 1
        fi
      done

      if ! jq -e '.config.Env | any(startswith("SERVICE_VERSION=") and length > 16)' \
        "$config" >/dev/null
      then
        echo "worker image missing non-empty SERVICE_VERSION Env entry" >&2
        exit 1
      fi

      for expected_label in \
        'org.opencontainers.image.revision' \
        'org.opencontainers.image.source'; do
        if ! jq -e --arg k "$expected_label" \
          '(.config.Labels[$k] | type == "string" and length > 0)' "$config" >/dev/null
        then
          echo "worker image missing non-empty OCI label: $expected_label" >&2
          exit 1
        fi
      done

      rootfs="$work/rootfs"
      mkdir -p "$rootfs"
      : > "$work/raw-entries"
      while IFS= read -r layer; do
        tar --list --file "$work/$layer" >> "$work/raw-entries"
        tar --extract --preserve-permissions --file "$work/$layer" --directory "$rootfs"
      done < <(jq -r '.[0].Layers[]' "$work/manifest.json")

      store_grep_status=0
      grep --extended-regexp '^(\./|/)?nix/store/.' "$work/raw-entries" || store_grep_status=$?
      case "$store_grep_status" in
        0)
          echo "worker image contains unexpected /nix/store paths above" >&2
          exit 1
          ;;
        1) ;;
        *) exit "$store_grep_status" ;;
      esac

      (cd "$rootfs" && find . -mindepth 1 ! -type d -printf '%P\n' | LC_ALL=C sort) \
        > "$work/actual-files"
      if ! diff -u ${allowedFiles} "$work/actual-files"; then
        echo "worker image contents differ from the allowlist above" >&2
        exit 1
      fi

      for required_dir in \
        nix/store \
        nix/var/nix/daemon-socket \
        nix/var/nix/profiles \
        tmp \
        usr/share/git-core/templates \
        var/lib/garimpo-worker; do
        if [ ! -d "$rootfs/$required_dir" ] || [ -L "$rootfs/$required_dir" ]; then
          echo "worker image missing required directory: $required_dir" >&2
          exit 1
        fi
      done

      tmp_mode="$(stat --format '%a' "$rootfs/tmp")"
      if [ "$tmp_mode" != "1777" ]; then
        echo "expected worker image /tmp mode 1777, got: $tmp_mode" >&2
        exit 1
      fi

      rootfs_real="$(realpath "$rootfs")"
      while IFS= read -r link; do
        target="$(readlink "$link")"
        case "$target" in
          /*)
            echo "worker image symlink must be relative: $link -> $target" >&2
            exit 1
            ;;
        esac
        resolved="$(realpath --canonicalize-missing "$link")"
        case "$resolved" in
          "$rootfs_real/nix/store" | "$rootfs_real/nix/store"/*)
            echo "worker image symlink resolves into /nix/store: $link -> $target" >&2
            exit 1
            ;;
          "$rootfs_real"/*) ;;
          *)
            echo "worker image symlink escapes rootfs: $link -> $target" >&2
            exit 1
            ;;
        esac
        if [ ! -e "$resolved" ]; then
          echo "worker image has dangling symlink: $link -> $target" >&2
          exit 1
        fi
      done < <(find "$rootfs" -type l)

      for bin in \
        "$rootfs/usr/bin/garimpo-worker" \
        "$rootfs/usr/bin/git" \
        "$rootfs/usr/libexec/git-core/git-remote-http"; do
        if [ ! -f "$bin" ] || [ -L "$bin" ] || [ ! -x "$bin" ]; then
          echo "worker image binary is missing or not executable: $bin" >&2
          exit 1
        fi
        if ! phdrs="$(readelf --program-headers "$bin" 2>&1)"; then
          echo "$phdrs" >&2
          echo "worker image binary is not a valid ELF executable: $bin" >&2
          exit 1
        fi
        interp_status=0
        grep --quiet 'INTERP' <<<"$phdrs" || interp_status=$?
        case "$interp_status" in
          0)
            echo "worker image binary has PT_INTERP (dynamically linked): $bin" >&2
            exit 1
            ;;
          1) ;;
          *) exit "$interp_status" ;;
        esac
        if ! dynamic="$(readelf --dynamic "$bin" 2>&1)"; then
          echo "$dynamic" >&2
          echo "worker image binary failed ELF dynamic-section check: $bin" >&2
          exit 1
        fi
        needed_status=0
        grep --quiet '(NEEDED)' <<<"$dynamic" || needed_status=$?
        case "$needed_status" in
          0)
            echo "worker image binary has DT_NEEDED shared library deps: $bin" >&2
            exit 1
            ;;
          1) ;;
          *) exit "$needed_status" ;;
        esac
      done

      if [ ! -s "$rootfs/etc/ssl/certs/ca-bundle.crt" ]; then
        echo "worker image CA bundle is missing or empty" >&2
        exit 1
      fi

      if ! grep --quiet '^experimental-features = nix-command flakes$' "$rootfs/etc/nix/nix.conf"
      then
        echo "worker image /etc/nix/nix.conf does not enable nix-command and flakes" >&2
        exit 1
      fi
    '';
  };

  image = pkgs.runCommand "garimpo-worker-image.tar.gz" { } ''
    ${lib.getExe verifyScript} ${uncheckedWorkerImage}
    ln -s ${uncheckedWorkerImage} "$out"
  '';

  nixProbeStub = pkgs.writeShellScript "nix" ''
    if [ "''${1:-}" != "--version" ]; then
      exit 2
    fi
    if [ -z "''${HOME:-}" ] || [ ! -d "$HOME" ] || [ ! -O "$HOME" ]; then
      exit 1
    fi
    if [ -n "''${GARIMPO_PROBE_MARKER:-}" ]; then
      : > "$GARIMPO_PROBE_MARKER"
    fi
  '';

  check =
    pkgs.runCommand "garimpo-worker-image-check"
      {
        nativeBuildInputs = [
          pkgs.coreutils
          pkgs.gnugrep
          pkgs.gnutar
          pkgs.gzip
          pkgs.jq
        ];
      }
      ''
        ${lib.getExe verifyScript} ${image}

        extract_dir="$TMPDIR/extracted"
        mkdir -p "$extract_dir"
        tar -xzf ${image} -C "$extract_dir"
        rootfs="$TMPDIR/rootfs"
        mkdir -p "$rootfs"
        while IFS= read -r layer; do
          tar --extract --file "$extract_dir/$layer" --directory "$rootfs"
        done < <(jq -r '.[0].Layers[]' "$extract_dir/manifest.json")

        version_out="$(env -i "$rootfs/usr/bin/garimpo-worker" --version)"
        grep -q '^garimpo-worker .* (build ${workerBuild})$' <<<"$version_out"

        probe_bin="$TMPDIR/probe-bin"
        probe_state="$TMPDIR/probe-state"
        probe_marker="$TMPDIR/nix-probed"
        mkdir -p "$probe_bin"
        ln -s ${nixProbeStub} "$probe_bin/nix"
        if env -i PATH="$probe_bin:$rootfs/usr/bin" GARIMPO_PROBE_MARKER="$probe_marker" \
          "$rootfs/usr/bin/garimpo-worker" run \
            --server http://127.0.0.1:1 \
            --name probe \
            --state-dir "$probe_state" 2>"$TMPDIR/probe.err"
        then
          echo "garimpo-worker run unexpectedly succeeded without credentials" >&2
          exit 1
        fi
        if [ ! -f "$probe_marker" ]; then
          cat "$TMPDIR/probe.err" >&2
          echo "garimpo-worker did not probe nix --version with a UID-owned HOME" >&2
          exit 1
        fi
        probe_grep_status=0
        grep --quiet 'pairing without the nix capability' "$TMPDIR/probe.err" \
          || probe_grep_status=$?
        case "$probe_grep_status" in
          0)
            cat "$TMPDIR/probe.err" >&2
            echo "garimpo-worker failed its nix probe when HOME was unset" >&2
            exit 1
            ;;
          1) ;;
          *) exit "$probe_grep_status" ;;
        esac
        if ! grep --quiet 'no credential at' "$TMPDIR/probe.err"; then
          cat "$TMPDIR/probe.err" >&2
          echo "garimpo-worker failed before reaching credential check" >&2
          exit 1
        fi

        exec_path="$(env -i PATH="$rootfs/usr/bin" "$rootfs/usr/bin/git" --exec-path)"
        if [ "$exec_path" != "$rootfs/usr/libexec/git-core" ]; then
          echo "unexpected relocated git --exec-path: $exec_path" >&2
          exit 1
        fi

        repo_dir="$TMPDIR/repo"
        clone_dir="$TMPDIR/clone"
        home_dir="$TMPDIR/home"
        mkdir -p "$home_dir"
        init_err="$(env -i PATH="$rootfs/usr/bin" HOME="$home_dir" GIT_CONFIG_NOSYSTEM=1 \
          "$rootfs/usr/bin/git" init --quiet "$repo_dir" 2>&1)"
        if [ -n "$init_err" ]; then
          echo "unexpected stderr from git init: $init_err" >&2
          exit 1
        fi

        printf 'hello\n' > "$repo_dir/README.md"
        env -i PATH="$rootfs/usr/bin" HOME="$home_dir" GIT_CONFIG_NOSYSTEM=1 \
          "$rootfs/usr/bin/git" -C "$repo_dir" -c user.name=check -c user.email=check@invalid \
            add README.md
        env -i PATH="$rootfs/usr/bin" HOME="$home_dir" GIT_CONFIG_NOSYSTEM=1 \
          "$rootfs/usr/bin/git" -C "$repo_dir" -c user.name=check -c user.email=check@invalid \
            commit --quiet -m init
        sha="$(env -i PATH="$rootfs/usr/bin" HOME="$home_dir" GIT_CONFIG_NOSYSTEM=1 \
          "$rootfs/usr/bin/git" -C "$repo_dir" rev-parse HEAD)"

        env -i PATH="$rootfs/usr/bin" HOME="$home_dir" GIT_CONFIG_NOSYSTEM=1 \
          "$rootfs/usr/bin/git" init --quiet "$clone_dir"
        env -i PATH="$rootfs/usr/bin" HOME="$home_dir" GIT_CONFIG_NOSYSTEM=1 \
          "$rootfs/usr/bin/git" -C "$clone_dir" fetch --no-tags --quiet "file://$repo_dir" "$sha"
        env -i PATH="$rootfs/usr/bin" HOME="$home_dir" GIT_CONFIG_NOSYSTEM=1 \
          "$rootfs/usr/bin/git" -C "$clone_dir" checkout --quiet --detach "$sha"
        if [ "$(cat "$clone_dir/README.md")" != "hello" ]; then
          echo "relocated git file:// fetch+checkout produced unexpected content" >&2
          exit 1
        fi

        if env -i PATH="$rootfs/usr/bin" HOME="$home_dir" GIT_CONFIG_NOSYSTEM=1 \
          GIT_TERMINAL_PROMPT=0 \
          "$rootfs/usr/bin/git" ls-remote https://127.0.0.1:1/repo.git \
            >"$TMPDIR/https.out" 2>"$TMPDIR/https.err"
        then
          echo "git ls-remote against closed loopback port unexpectedly succeeded" >&2
          exit 1
        fi
        if ! grep --quiet 'unable to access' "$TMPDIR/https.err"; then
          cat "$TMPDIR/https.err" >&2
          echo "relocated git-remote-https failed before libcurl attempted HTTPS" >&2
          exit 1
        fi

        mutate_and_expect_failure() {
          local label="$1" expected_err="$2"
          shift 2
          local mutated="$TMPDIR/mutated-$label"
          local layer_rel layer_dir err_file
          mkdir -p "$mutated"
          tar --extract --gzip --file ${image} --directory "$mutated"
          chmod -R u+w "$mutated"
          layer_rel="$(jq -r '.[0].Layers[0]' "$mutated/manifest.json")"
          layer_dir="$TMPDIR/layer-$label"
          mkdir -p "$layer_dir"
          tar --extract --preserve-permissions --file "$mutated/$layer_rel" --directory "$layer_dir"
          chmod -R u+w "$layer_dir"
          "$@" "$layer_dir"
          tar --create --file "$mutated/$layer_rel" --directory "$layer_dir" .
          tar --create --gzip --file "$TMPDIR/$label.tar.gz" --directory "$mutated" .
          err_file="$TMPDIR/$label.err"
          if ${lib.getExe verifyScript} "$TMPDIR/$label.tar.gz" 2>"$err_file"; then
            echo "verifyScript unexpectedly accepted $label" >&2
            exit 1
          fi
          if ! grep --quiet --fixed-strings -- "$expected_err" "$err_file"; then
            cat "$err_file" >&2
            echo "verifyScript rejected $label without expected error: $expected_err" >&2
            exit 1
          fi
        }

        inject_file() {
          local rel="$1" layer_dir="$2"
          mkdir -p "$(dirname "$layer_dir/$rel")"
          printf 'unexpected\n' > "$layer_dir/$rel"
        }

        replace_with_script() {
          local rel="$1" layer_dir="$2"
          printf '#!/bin/sh\nexit 0\n' > "$layer_dir/$rel"
          chmod 0555 "$layer_dir/$rel"
        }

        replace_with_symlink() {
          local rel="$1" target="$2" layer_dir="$3"
          rm -f "$layer_dir/$rel"
          ln -s "$target" "$layer_dir/$rel"
        }

        mutate_and_expect_failure "unexpected-store-path" \
          "unexpected /nix/store paths" \
          inject_file "nix/store/00000000000000000000000000000000-extra/bin/sh"
        mutate_and_expect_failure "unexpected-binary" \
          "contents differ from the allowlist" \
          inject_file "usr/bin/sh"
        mutate_and_expect_failure "non-elf-binary" \
          "not a valid ELF executable" \
          replace_with_script "usr/bin/git"
        mutate_and_expect_failure "escaping-symlink" \
          "symlink escapes rootfs" \
          replace_with_symlink "etc/ssl/certs/ca-certificates.crt" "../../../../../../nix/store"
        mutate_and_expect_failure "absolute-symlink" \
          "symlink must be relative" \
          replace_with_symlink "etc/ssl/certs/ca-certificates.crt" "/etc/ssl/certs/ca-bundle.crt"

        touch "$out"
      '';
in
{
  inherit
    image
    check
    staticWorker
    staticGit
    ;
}
