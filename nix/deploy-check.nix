{
  pkgs,
  inputs,
  migrationsOnlyGrow,
  scripts,
  ci,
  images,
  publicPackages,
  batchImages,
  missingInputs,
}:
let
  inherit (pkgs) lib;

  skopeo = pkgs.writeShellApplication {
    name = "skopeo";
    runtimeInputs = [
      pkgs.coreutils
      pkgs.jq
    ];
    text = ''
      printf '%s\n' "$*" >>"$FAKES/arguments"
      env >>"$FAKES/environment"
      login="$(jq --raw-output '.auths["ghcr.io"].auth | @base64d' "$REGISTRY_AUTH_FILE")"
      [ "$login" = "user-secret:ghcr-secret" ]
      source="''${*: -2:1}" target="''${*: -1}"
      if [[ "$target" =~ ''${FAIL_PUSH:-^$} ]]; then
        echo "refused: $target" >&2
        exit 1
      fi
      if [[ "$target" =~ ''${LAG_TAG:-^$} ]]; then
        tries="$FAKES/tries-''${target//[^a-z0-9]/-}"
        echo try >>"$tries"
        if [ "$(wc -l <"$tries")" -le "$LAG_TRIES" ]; then
          echo "reading manifest ''${source##*@}: manifest unknown" >&2
          exit 1
        fi
      fi
      case "$source" in
        docker-archive:*) digest="$(sha256sum <"''${source#docker-archive:}" | cut -d ' ' -f 1)" ;;
        *) digest="''${source##*:}" ;;
      esac
      while [ "$#" -gt 0 ]; do
        if [ "$1" = --digestfile ]; then
          printf 'sha256:%s' "$digest" >"$2"
        fi
        shift
      done
      echo "''${target#docker://ghcr.io/lorenzolfm/} $digest" >>"$FAKES/registry"
    '';
  };

  sleep = pkgs.writeShellApplication {
    name = "sleep";
    text = ''
      echo "$1" >>"$FAKES/sleeps"
    '';
  };

  cachix = pkgs.writeShellApplication {
    name = "cachix";
    text = ''
      printf '%s\n' "$*" >>"$FAKES/arguments"
      [ "$CACHIX_AUTH_TOKEN" = cachix-secret ]
      if env | grep --quiet --extended-regexp '(user|ghcr|homelab|deploy-key)-secret'; then
        echo "cachix got another secret" >&2
        exit 1
      fi
      if [[ "$*" =~ ''${FAIL_CACHIX:-^$} ]]; then
        echo "refused: $*" >&2
        exit 1
      fi
      printf '%s\n' "$*" >>"$FAKES/cachix"
    '';
  };

  imageDeploy = pkgs.writeText "image_deploy.py" ''
    import os
    import pathlib
    import re
    import signal
    import subprocess
    import sys

    arguments = sys.argv[1:]
    fakes = pathlib.Path(os.environ["FAKES"])
    with open(fakes / "arguments", "a", encoding="utf-8") as log:
        log.write(" ".join(arguments) + "\n")
    assert os.environ["GH_TOKEN"] == "homelab-secret"
    assert os.environ["HOMELAB_DEPLOY_KEY"] == "deploy-key-secret"
    secrets = {"CACHIX_AUTH_TOKEN", "GHCR_TOKEN", "GHCR_USERNAME", "HOMELAB_REPO_TOKEN"}
    assert not secrets & set(os.environ)

    merge = os.environ.get("MERGE", "works")
    commit = arguments[arguments.index("--sha") + 1]
    pins = [arguments[at + 1] for at, name in enumerate(arguments) if name == "--pin"]
    for pin in pins.copy():
        manifest, image = pin.split("=", 1)
        assert manifest.startswith("apps/garimpo/")
        mirrored = "--keep-observer" not in arguments and not os.environ.get("LEGACY_HOMELAB")
        if manifest == "apps/garimpo/worker.yaml" and mirrored:
            pins.append(f"{os.environ['OBSERVER']}={image}")
    if "--keep-observer" in arguments:
        assert any(pin.startswith("apps/garimpo/worker.yaml=") for pin in pins)
    if merge == "refused":
        sys.exit("the pull request was refused")


    def git(*command):
        subprocess.run(
            ["git", "-c", "user.name=fake", "-c", "user.email=fake@example.com", *command],
            check=True,
        )


    def land(sha):
        for pin in pins:
            manifest, image = pin.split("=", 1)
            repository, digest = image.split("@")
            path = pathlib.Path(manifest)
            line = rf"((?:image|reference): {re.escape(repository)}):\S+"
            text, count = re.subn(line, rf"\1:{sha}@{digest}", path.read_text(encoding="utf-8"))
            assert count > 0, pin
            path.write_text(text, encoding="utf-8")
        git("commit", "--quiet", "--all", "--message", f"deploy {sha}")
        git("push", "--quiet", "origin", "HEAD:main")


    overtaken = fakes / "overtaken"
    if merge == "overtaken" and not overtaken.exists():
        overtaken.touch()
        land(os.environ["OLDER"])
    else:
        land(commit)
    if merge == "killed":
        os.killpg(0, signal.SIGKILL)
  '';

  nix = pkgs.writeShellApplication {
    name = "nix";
    text = ''
      printf '%s\n' "$*" >>"$CALLS"
      if [ "$1" = "''${FAIL:-}" ]; then
        echo "refused: $1" >&2
        exit 1
      fi
      case "$1" in
        path-info) echo /nix/store/fake.drv ;;
        build) echo "$PACKAGE" ;;
      esac
    '';
  };

  fakes = name: names: pkgs.linkFarm name (lib.genAttrs names (image: pkgs.writeText image image));

  secretsOf =
    name:
    let
      step = lib.findSingle (
        step: step.name == name
      ) (throw "ci.toml has no ${name} step") (throw "ci.toml has two ${name} steps") ci.steps;
    in
    lib.concatStringsSep " " step.secrets;
in
{
  tools = [
    sleep
    cachix
    migrationsOnlyGrow
    pkgs.bash
    pkgs.coreutils
    pkgs.git
    pkgs.gnugrep
    pkgs.gnused
    pkgs.python3
    pkgs.util-linux
    skopeo
  ];
  env = inputs // {
    DEPLOY = pkgs.writeText "deploy.sh" scripts.deploy;
    DEPLOY_IMAGES = fakes "fake-images" images;
    DEPLOY_PACKAGES = fakes "fake-public-packages" publicPackages;
    DEPLOY_SECRETS = secretsOf "deploy";
    MISSING_INPUTS = lib.concatStringsSep " " missingInputs;
    PUBLISH = pkgs.writeText "publish-batch-images.sh" scripts.publish-batch-images;
    PUBLISH_IMAGES = fakes "fake-batch-images" batchImages;
    PUBLISH_SECRETS = secretsOf "publish-batch-images";
  };
  text = ''
    if [ -n "$MISSING_INPUTS" ]; then
      echo "nix/deploy.nix: the observer has no source $MISSING_INPUTS" >&2
      exit 1
    fi
    bash ${./deploy-check.sh} ${imageDeploy}
    PATH="${nix}/bin:$PATH" bash ${./evaluate-first-check.sh} ${../scripts/evaluate-first.sh}
    bash ${./filters-check.sh} ${../scripts/filters.sh}
  '';
}
