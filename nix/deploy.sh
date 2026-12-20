shopt -s inherit_errexit
: "${GHCR_USERNAME:?}" "${GHCR_TOKEN:?}" "${HOMELAB_REPO_TOKEN:?}"
ghcr_login="$GHCR_USERNAME:$GHCR_TOKEN"
homelab_token="$HOMELAB_REPO_TOKEN"
unset GHCR_USERNAME GHCR_TOKEN HOMELAB_REPO_TOKEN

registry=ghcr.io/lorenzolfm
declare -A manifests=(
  [garimpo]=apps/garimpo/app.yaml
  [garimpo-web]=apps/garimpo/app.yaml
  [garimpo-worker]=apps/garimpo/worker.yaml
  [garimpo-analyst]=apps/garimpo/analyst.yaml
)
declare -A pinned=() digests=()
moves=()
export GIT_TERMINAL_PROMPT=0

cd "$(git rev-parse --show-toplevel)"
sha="$(git rev-parse HEAD)"
work="$(mktemp --directory)"
trap 'rm -rf -- "$work"' EXIT
homelab="$work/homelab"

stop() {
  echo "not deploying $sha: $*" >&2
  exit 1
}

with_homelab_token() {
  GH_TOKEN="$homelab_token" \
    GIT_CONFIG_COUNT=1 \
    GIT_CONFIG_KEY_0=credential.https://github.com.helper \
    GIT_CONFIG_VALUE_0='!gh auth git-credential' \
    "$@"
}

fetch_main() {
  timeout 2m git fetch --quiet --no-tags \
    https://github.com/lorenzolfm/garimpo.git refs/heads/main
}

is_ancestor() {
  git merge-base --is-ancestor "$1" "$2" 2>/dev/null
}

read_pins() {
  local lines line name status=0
  local pattern='^([^:]+):[[:space:]]*(- +)?(image|reference): +'
  pattern+="${registry//./\\.}/(garimpo[a-z-]*):"
  pattern+='(sha-)?([0-9a-f]{40}@sha256:[0-9a-f]{64})[[:space:]]*$'
  local -A found=()
  lines="$(
    cd "$homelab"
    grep --recursive --extended-regexp --include='*.yaml' --include='*.yml' \
      "^[^#]*${registry//./\\.}/garimpo(-web|-worker|-analyst)?([^a-z0-9._-]|\$)" apps
  )" || status=$?
  if [ "$status" -ne 0 ]; then
    stop "homelab pins no garimpo image"
  fi
  while IFS= read -r line; do
    if [[ ! "$line" =~ $pattern ]]; then
      stop "homelab has a pin that is not <commit>@<digest>: $line"
    fi
    name="${BASH_REMATCH[4]}"
    if [ "${BASH_REMATCH[1]}" != "${manifests[$name]:-}" ]; then
      stop "homelab pins $name outside ${manifests[$name]:-its manifests}: $line"
    fi
    if [ "${found[$name]:-${BASH_REMATCH[6]}}" != "${BASH_REMATCH[6]}" ]; then
      stop "homelab's pins of $name disagree: ${found[$name]} and ${BASH_REMATCH[6]}"
    fi
    found[$name]="${BASH_REMATCH[6]}"
  done <<<"$lines"

  pinned=()
  for name in "${!manifests[@]}"; do
    if [ -n "${found[$name]:-}" ]; then
      pinned[$name]="${found[$name]%%@*}"
    elif [ "$name" = garimpo-analyst ] && [ ! -e "$homelab/${manifests[$name]}" ]; then
      echo "homelab has no ${manifests[$name]}: leaving out the analyst"
    else
      stop "${manifests[$name]} in homelab does not pin $name"
    fi
  done
  if [ "${pinned[garimpo]}" != "${pinned[garimpo-web]}" ]; then
    stop "homelab pins garimpo at ${pinned[garimpo]} and garimpo-web at ${pinned[garimpo-web]}"
  fi
}

move_if_changed() {
  local name="$1" inputs="$2" paths status=0
  if [ -z "${pinned[$name]:-}" ]; then
    return
  fi
  read -ra paths <<<"$inputs"
  git diff --quiet --no-renames "${pinned[$name]}" "$sha" -- "${paths[@]}" || status=$?
  case "$status" in
    0) ;;
    1) moves+=("$name") ;;
    *) stop "can't compare $name with ${pinned[$name]}" ;;
  esac
}

check_homelab() {
  local deployed name
  rm -rf -- "$homelab"
  with_homelab_token timeout 2m git clone --quiet --depth 1 --branch main \
    https://github.com/lorenzolfm/homelab.git "$homelab"
  fetch_main
  if ! is_ancestor "$sha" FETCH_HEAD; then
    stop "it is not on main"
  fi
  read_pins

  deployed="${pinned[garimpo]}"
  if [ "$deployed" != "$sha" ] &&
    is_ancestor "$sha" "$deployed" && is_ancestor "$deployed" FETCH_HEAD; then
    echo "homelab already pins $deployed, which is newer than $sha"
    exit 0
  fi
  for name in "${!pinned[@]}"; do
    if ! is_ancestor "${pinned[$name]}" "$sha"; then
      stop "homelab pins $name at ${pinned[$name]}, which is not in its history"
    fi
  done

  moves=()
  if [ "$deployed" != "$sha" ]; then
    moves+=(garimpo garimpo-web)
  fi
  move_if_changed garimpo-worker "$WORKER_INPUTS"
  move_if_changed garimpo-analyst "$ANALYST_INPUTS"
  if [ "${#moves[@]}" -eq 0 ]; then
    echo "homelab pins $sha: it is deployed"
    exit 0
  fi
  if ! migrations-only-grow "$deployed"; then
    stop "its migrations don't only grow from $deployed, which homelab pins"
  fi
}

copy_image() {
  skopeo --command-timeout 20m --tmpdir "$work" --insecure-policy \
    copy --quiet --retry-times 3 "$@" >&2
}

push_images() {
  local archive name digest
  export REGISTRY_AUTH_FILE="$work/auth.json"
  printf '{"auths":{"ghcr.io":{"auth":"%s"}}}\n' \
    "$(printf '%s' "$ghcr_login" | base64 --wrap=0)" >"$REGISTRY_AUTH_FILE"

  for archive in "$IMAGES"/*; do
    name="${archive##*/}"
    copy_image --digestfile "$work/digest" \
      "docker-archive:$archive" "docker://$registry/$name:sha-$sha"
    digest="$(<"$work/digest")"
    if [[ ! "$digest" =~ ^sha256:[0-9a-f]{64}$ ]]; then
      stop "skopeo gave no digest for $name: $digest"
    fi
    digests[$name]="$digest"
    copy_image --preserve-digests \
      "docker://$registry/$name@$digest" "docker://$registry/$name:$sha"
    echo "pushed $registry/$name:$sha@$digest"
  done

  fetch_main
  if [ "$(git rev-parse FETCH_HEAD)" != "$sha" ]; then
    echo "main has moved on: leaving the main tags alone"
    return
  fi
  for name in "${!digests[@]}"; do
    copy_image --preserve-digests \
      "docker://$registry/$name@${digests[$name]}" "docker://$registry/$name:main"
  done
}

keep_builds() {
  local roots=/nix/var/nix/gcroots/deploy archive
  if [ ! -d "$roots" ] || [ ! -w "$roots" ]; then
    echo "can't write to $roots: the next deploy may have to build everything again" >&2
    return
  fi
  for archive in "$IMAGES"/*; do
    ln --symbolic --force --no-target-directory \
      "$(readlink "$archive")" "$roots/${archive##*/}"
  done
}

deploy() {
  local name pins=()
  for name in "${moves[@]}"; do
    pins+=(--pin "${manifests[$name]}=$registry/$name@${digests[$name]}")
  done
  echo "moving ${moves[*]} to $sha. The merge restarts garimpo and may stop this step:" \
    "homelab's pins then say whether it deployed, and a rerun is safe."
  (
    cd "$homelab"
    with_homelab_token python3 .github/scripts/image_deploy.py \
      --app garimpo --source lorenzolfm/garimpo --sha "$sha" --wait 900 "${pins[@]}"
  )
}

if [ "$REVISION" != "$sha" ]; then
  stop "the images are of $REVISION"
fi

check_homelab
push_images
keep_builds
for _ in 1 2; do
  check_homelab
  deploy
done
check_homelab
stop "homelab still doesn't pin it after two tries"
