{ pkgs, ... }:
{
  name = "publish";
  usage = "";
  help = "push the four images of a clean HEAD to GHCR, tagged <rev>";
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

    if [ "''${GITHUB_ACTIONS:-}" = true ]; then
      login="''${GITHUB_ACTOR:?}"
    else
      headers="$(gh api --include --silent user)"
      classic_token_scopes="$(
        printf '%s\n' "$headers" | grep --ignore-case '^x-oauth-scopes:' || true
      )"
      if [ -n "$classic_token_scopes" ]; then
        case "$classic_token_scopes" in
          *write:packages*) ;;
          *)
            echo "dev publish: the gh token lacks write:packages" >&2
            echo "run gh auth refresh --scopes write:packages, then retry" >&2
            exit 1
            ;;
        esac
      fi
      login="$(gh api user --jq .login)"
    fi

    work="$(mktemp --directory)"
    trap 'rm -rf "$work"' EXIT
    authfile="$work/auth.json"
    local_archives_only_policy="$work/policy.json"
    cat >"$local_archives_only_policy" <<'POLICY'
    {
      "default": [{ "type": "reject" }],
      "transports": { "docker-archive": { "": [{ "type": "insecureAcceptAnything" }] } }
    }
    POLICY

    host="''${registry%%/*}"
    gh auth token \
      | skopeo login --authfile "$authfile" --username "$login" --password-stdin "$host" >/dev/null

    for pair in \
      image:garimpo \
      webImage:garimpo-web \
      workerImage:garimpo-worker \
      fuzzImage:garimpo-fuzz; do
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
      ref="$registry/$name:$rev"
      digestfile="$work/$name.digest"
      skopeo --policy "$local_archives_only_policy" copy --quiet \
        --authfile "$authfile" --digestfile "$digestfile" \
        "docker-archive:$archive" "docker://$ref"
      printf '%s@%s\n' "$ref" "$(cat "$digestfile")"
      if [ "$name" = garimpo-fuzz ] && [ "''${GITHUB_REF:-}" = refs/heads/main ]; then
        skopeo --policy "$local_archives_only_policy" copy --quiet \
          --authfile "$authfile" \
          "docker-archive:$archive" "docker://$registry/$name:main"
      fi
    done
  '';
}
