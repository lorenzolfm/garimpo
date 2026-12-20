{
  pkgs,
  checkImage,
  analyst,
  revision,
}:
let
  inherit (pkgs) lib;

  claude = pkgs.claude-code.overrideAttrs {
    postInstall = ''
      mv --force "$out/bin/.claude-wrapped" "$out/bin/claude"
    '';
  };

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
        "PATH=${
          lib.makeBinPath [
            analyst
            claude
          ]
        }"
        "DISABLE_AUTOUPDATER=1"
        "SSL_CERT_FILE=${pkgs.cacert}/etc/ssl/certs/ca-bundle.crt"
      ];
      User = user;
      Labels = {
        "org.opencontainers.image.revision" = revision;
        "org.opencontainers.image.source" = analyst.meta.homepage;
      };
    };
  };

  image = checkImage "garimpo-analyst-image.tar.gz" uncheckedImage [
    (lib.getExe analyst)
    (lib.getExe claude)
  ];

  check =
    pkgs.runCommand "garimpo-analyst-image-check"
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
        in_image claude --version > claude-version
        grep --quiet --fixed-strings '${claude.version} ' claude-version

        login_status=0
        in_image claude auth status --json > login || login_status=$?
        if [ "$login_status" -ne 1 ] || ! jq -e '.loggedIn == false' login > /dev/null; then
          cat login >&2
          echo "claude auth status exited $login_status in the analyst image" >&2
          exit 1
        fi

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
  inherit image check claude;
}
