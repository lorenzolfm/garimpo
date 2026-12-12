{ pkgs, ... }:
{
  name = "publish";
  usage = "";
  help = "push the three images of a clean HEAD to GHCR, tagged sha-<rev>";
  tools = [
    pkgs.coreutils
    pkgs.gh
    pkgs.git
    pkgs.nix
    pkgs.skopeo
  ];
  text = ''
    registry="''${GARIMPO_REGISTRY:-ghcr.io/lorenzolfm}"

    if [ -n "$(git status --porcelain --untracked-files=no)" ]; then
      echo "dev publish: the tree has uncommitted changes; commit them first" >&2
      exit 1
    fi
    rev="$(git rev-parse HEAD)"

    authfile="$(mktemp)"
    trap 'rm -f "$authfile"' EXIT
    login="$(gh api user --jq .login)"
    host="''${registry%%/*}"
    gh auth token \
      | skopeo login --authfile "$authfile" --username "$login" --password-stdin "$host" >/dev/null

    for pair in image:garimpo webImage:garimpo-web workerImage:garimpo-worker; do
      attr="''${pair%%:*}"
      name="''${pair#*:}"
      archive="$(
        nix build --no-update-lock-file --no-link --print-out-paths ".#$attr"
      )"
      format='{{index .Labels "org.opencontainers.image.revision"}}'
      label="$(skopeo inspect --format "$format" "docker-archive:$archive")"
      if [ "$label" != "$rev" ]; then
        echo "dev publish: $name was built from revision '$label', not $rev" >&2
        exit 1
      fi
      ref="$registry/$name:sha-$rev"
      digestfile="$(mktemp)"
      skopeo copy --quiet --authfile "$authfile" --digestfile "$digestfile" \
        "docker-archive:$archive" "docker://$ref"
      printf '%s@%s\n' "$ref" "$(cat "$digestfile")"
      rm -f "$digestfile"
    done
  '';
}
