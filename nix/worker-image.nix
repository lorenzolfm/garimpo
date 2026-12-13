{
  pkgs,
  crane,
  toolchain,
  version,
  src,
  revision,
  homepage,
  meta,
}:
let
  inherit (pkgs) lib;

  staticTarget = pkgs.pkgsStatic.stdenv.hostPlatform.rust.rustcTarget;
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

  staticWorkerDeps = staticCraneLib.buildDepsOnly staticWorkerCommon;

  staticWorker = staticCraneLib.buildPackage (
    staticWorkerCommon
    // {
      pname = "garimpo-worker";
      cargoArtifacts = staticWorkerDeps;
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
      tarball="$1"
      work="$(mktemp -d)"
      trap 'chmod -R u+w "$work" 2>/dev/null || true; rm -rf "$work"' EXIT

      tar -xzf "$tarball" -C "$work"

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

      rootfs="$work/rootfs"
      mkdir -p "$rootfs"
      : > "$work/raw-entries"
      while IFS= read -r layer; do
        tar --list --file "$work/$layer" >> "$work/raw-entries"
        tar --extract --file "$work/$layer" --directory "$rootfs"
      done < <(jq -r '.[0].Layers[]' "$work/manifest.json")

      if grep -E '^(\./|/)?nix/store/.' "$work/raw-entries"; then
        echo "worker image contains unexpected /nix/store paths above" >&2
        exit 1
      fi

      (cd "$rootfs" && find . -mindepth 1 ! -type d -printf '%P\n' | LC_ALL=C sort) \
        > "$work/actual-files"
      if ! diff -u ${allowedFiles} "$work/actual-files"; then
        echo "worker image contents differ from the allowlist above" >&2
        exit 1
      fi

      while IFS= read -r link; do
        target="$(readlink "$link")"
        case "$target" in
          /nix/store | /nix/store/*)
            echo "worker image symlink points into /nix/store: $link -> $target" >&2
            exit 1
            ;;
        esac
        if [ ! -e "$link" ]; then
          echo "worker image has dangling symlink: $link -> $target" >&2
          exit 1
        fi
      done < <(find "$rootfs" -type l)

      for bin in \
        "$rootfs/usr/bin/garimpo-worker" \
        "$rootfs/usr/bin/git" \
        "$rootfs/usr/libexec/git-core/git-remote-http"; do
        if readelf -l "$bin" | grep -q 'INTERP'; then
          echo "worker image binary is dynamically linked: $bin" >&2
          exit 1
        fi
      done

      if [ ! -s "$rootfs/etc/ssl/certs/ca-bundle.crt" ]; then
        echo "worker image CA bundle is missing or empty" >&2
        exit 1
      fi

      if ! grep -q '^experimental-features = nix-command flakes$' "$rootfs/etc/nix/nix.conf"; then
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
        grep -q '^garimpo-worker ' <<<"$version_out"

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
        if grep -q 'pairing without the nix capability' "$TMPDIR/probe.err"; then
          cat "$TMPDIR/probe.err" >&2
          echo "garimpo-worker failed its nix probe when HOME was unset" >&2
          exit 1
        fi
        if ! grep -q 'no credential at' "$TMPDIR/probe.err"; then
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
        home_dir="$TMPDIR/home"
        mkdir -p "$home_dir"
        init_err="$(env -i PATH="$rootfs/usr/bin" HOME="$home_dir" \
          "$rootfs/usr/bin/git" init --quiet "$repo_dir" 2>&1)"
        if [ -n "$init_err" ]; then
          echo "unexpected stderr from git init: $init_err" >&2
          exit 1
        fi

        inject_and_expect_failure() {
          local label="$1" injected_rel="$2"
          local mutated="$TMPDIR/mutated-$label"
          local layer_rel layer_dir
          mkdir -p "$mutated"
          tar -xzf ${image} -C "$mutated"
          chmod -R u+w "$mutated"
          layer_rel="$(jq -r '.[0].Layers[0]' "$mutated/manifest.json")"
          layer_dir="$TMPDIR/layer-$label"
          mkdir -p "$layer_dir"
          tar --extract --file "$mutated/$layer_rel" --directory "$layer_dir"
          chmod -R u+w "$layer_dir"
          mkdir -p "$(dirname "$layer_dir/$injected_rel")"
          printf 'unexpected\n' > "$layer_dir/$injected_rel"
          tar --create --file "$mutated/$layer_rel" --directory "$layer_dir" .
          tar --create --gzip --file "$TMPDIR/$label.tar.gz" --directory "$mutated" .
          if ${lib.getExe verifyScript} "$TMPDIR/$label.tar.gz" 2>/dev/null; then
            echo "verifyScript unexpectedly accepted $label ($injected_rel)" >&2
            exit 1
          fi
        }

        inject_and_expect_failure "unexpected-store-path" \
          "nix/store/00000000000000000000000000000000-extra/bin/sh"
        inject_and_expect_failure "unexpected-binary" "usr/bin/sh"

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
