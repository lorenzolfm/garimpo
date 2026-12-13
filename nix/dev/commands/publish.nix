{ pkgs, ... }:
{
  name = "publish";
  usage = "";
  help = "push the three images of a clean HEAD to GHCR, tagged sha-<rev>";
  tools = [
    pkgs.coreutils
    pkgs.gh
    pkgs.git
    pkgs.gnugrep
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

    # A classic token lists its scopes in this header, and GHCR refuses a push
    # without write:packages only after all three images are built. Other
    # tokens send no header, and the push itself is then the check.
    headers="$(gh api --include --silent user)"
    scopes="$(printf '%s\n' "$headers" | grep --ignore-case '^x-oauth-scopes:' || true)"
    if [ -n "$scopes" ]; then
      case "$scopes" in
        *write:packages*) ;;
        *)
          echo "dev publish: the gh token lacks write:packages" >&2
          echo "run gh auth refresh --scopes write:packages, then retry" >&2
          exit 1
          ;;
      esac
    fi
    login="$(gh api user --jq .login)"

    # skopeo creates the authfile itself (an empty one is invalid JSON), and
    # copy needs a trust policy, which a machine without podman lacks. This
    # one accepts only the local archives built below.
    work="$(mktemp --directory)"
    trap 'rm -rf "$work"' EXIT
    authfile="$work/auth.json"
    policy="$work/policy.json"
    cat >"$policy" <<'POLICY'
    {
      "default": [{ "type": "reject" }],
      "transports": { "docker-archive": { "": [{ "type": "insecureAcceptAnything" }] } }
    }
    POLICY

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
      digestfile="$work/$name.digest"
      skopeo --policy "$policy" copy --quiet --authfile "$authfile" --digestfile "$digestfile" \
        "docker-archive:$archive" "docker://$ref"
      printf '%s@%s\n' "$ref" "$(cat "$digestfile")"
    done
  '';
}
