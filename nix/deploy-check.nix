{
  pkgs,
  inputs,
  migrationsOnlyGrow,
}:
let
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
    assert not {"GHCR_TOKEN", "GHCR_USERNAME", "HOMELAB_REPO_TOKEN"} & set(os.environ)

    merge = os.environ.get("MERGE", "works")
    commit = arguments[arguments.index("--sha") + 1]
    pins = [arguments[at + 1] for at, name in enumerate(arguments) if name == "--pin"]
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

  images = pkgs.linkFarm "fake-images" (
    pkgs.lib.genAttrs [
      "garimpo"
      "garimpo-analyst"
      "garimpo-fuzz"
      "garimpo-mutants"
      "garimpo-web"
      "garimpo-worker"
    ] (name: pkgs.writeText name name)
  );
in
pkgs.runCommand "garimpo-deploy-check"
  (
    inputs
    // {
      nativeBuildInputs = [
        migrationsOnlyGrow
        pkgs.git
        pkgs.python3
        pkgs.util-linux
        skopeo
      ];
      IMAGES = images;
    }
  )
  ''
    bash ${./deploy-check.sh} ${./deploy.sh} ${imageDeploy}
    touch "$out"
  ''
