{
  pkgs,
  checkImage,
  analyst,
  revision,
  harness ? "claude",
}:
let
  inherit (pkgs) lib;

  includeClaude =
    assert lib.assertOneOf "harness" harness [
      "claude"
      "api"
    ];
    harness == "claude";

  claude = pkgs.claude-code.overrideAttrs {
    postInstall = ''
      mv --force "$out/bin/.claude-wrapped" "$out/bin/claude"
    '';
  };

  pathPrograms = [ analyst ] ++ lib.optionals includeClaude [ claude ];
  imageTarball =
    if includeClaude then "garimpo-analyst-image.tar.gz" else "garimpo-analyst-api-image.tar.gz";
  checkName = if includeClaude then "garimpo-analyst-image-check" else "garimpo-analyst-api-check";

  user = "65532:65532";
  home = "/var/lib/garimpo-analyst";

  accounts = pkgs.dockerTools.fakeNss.override {
    extraPasswdLines = [ "analyst:x:${user}:garimpo-analyst:${home}:/noshell" ];
    extraGroupLines = [ "analyst:x:65532:" ];
  };

  uncheckedImage = pkgs.dockerTools.buildLayeredImage {
    name = "garimpo-analyst";
    tag = "local";
    contents = [ accounts ];
    fakeRootCommands = ''
      mkdir --parents tmp .${home}
      chmod 1777 tmp
      chmod 0700 .${home}
      chown ${user} .${home}
    '';
    config = {
      Entrypoint = [ (lib.getExe analyst) ];
      WorkingDir = home;
      Env = [
        "SERVICE_VERSION=${revision}"
        "RUST_LOG=info"
        "HOME=${home}"
        "PATH=${lib.makeBinPath pathPrograms}"
        "SSL_CERT_FILE=${pkgs.cacert}/etc/ssl/certs/ca-bundle.crt"
      ]
      ++ lib.optionals includeClaude [ "DISABLE_AUTOUPDATER=1" ];
      User = user;
      Labels = {
        "org.opencontainers.image.revision" = revision;
        "org.opencontainers.image.source" = analyst.meta.homepage;
      };
    };
  };

  image = checkImage imageTarball uncheckedImage (map lib.getExe pathPrograms);

  harnessCheck =
    if includeClaude then
      ''
        in_image claude --version > claude-version
        grep --quiet --fixed-strings '${claude.version} ' claude-version

        login_status=0
        in_image claude auth status --json > login || login_status=$?
        if [ "$login_status" -ne 1 ] || ! jq -e '.loggedIn == false' login > /dev/null; then
          cat login >&2
          echo "claude auth status exited $login_status in the analyst image" >&2
          exit 1
        fi
      ''
    else
      ''
        in_image "$entrypoint" --help > analyst-help
        grep --quiet -- '--model-provider' analyst-help
        if in_image claude --version > /dev/null 2>&1; then
          echo "the API-only analyst image must not include claude" >&2
          exit 1
        fi
      '';

  check =
    pkgs.runCommand checkName
      {
        nativeBuildInputs = [
          pkgs.coreutils
          pkgs.findutils
          pkgs.gnugrep
          pkgs.gnutar
          pkgs.gzip
          pkgs.jq
          pkgs.proot
        ];
      }
      ''
        mkdir image rootfs volume scratch
        tar --extract --gzip --file ${image} --directory image
        while IFS= read -r layer; do
          tar --extract --file "image/$layer" --directory rootfs
        done < <(jq -r '.[0].Layers[]' image/manifest.json)
        wait "$!"
        config="image/$(jq -r '.[0].Config' image/manifest.json)"

        volume_files="$(find "rootfs${home}" rootfs/tmp -mindepth 1)"
        if [ -n "$volume_files" ]; then
          echo "the analyst image holds files where the volumes go: $volume_files" >&2
          exit 1
        fi

        user="$(jq -r '.config.User' "$config")"
        if [ "$user" != "${user}" ]; then
          echo "expected the analyst image's User ${user}, got: $user" >&2
          exit 1
        fi
        mapfile -t environment < <(jq -r '.config.Env[]' "$config")
        wait "$!"
        entrypoint="$(jq -r '.config.Entrypoint[0]' "$config")"

        mkdir --parents rootfs/proc rootfs/dev
        chmod --recursive a-w rootfs
        in_image() {
          env --ignore-environment PROOT_TMP_DIR="$TMPDIR" "''${environment[@]}" \
            ${lib.getExe pkgs.proot} --kill-on-exit --rootfs="$PWD/rootfs" \
            --change-id="$user" --cwd=${home} --bind=/proc --bind=/dev \
            --bind="$PWD/volume:${home}" --bind="$PWD/scratch:/tmp" "$@"
        }

        in_image "$entrypoint" --version > analyst-version
        grep --quiet '^garimpo-analyst ' analyst-version
        ${harnessCheck}

        printf 'ganp_token\n' \
          | in_image "$entrypoint" save-token --token-file ${home}/pairing-token
        if [ "$(cat volume/pairing-token)" != ganp_token ]; then
          echo "garimpo-analyst didn't save the token on the volume" >&2
          exit 1
        fi

        touch "$out"
      '';
in
{
  inherit image check;
}
// lib.optionalAttrs includeClaude {
  inherit claude;
}
