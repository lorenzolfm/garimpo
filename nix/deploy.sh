: "${CACHIX_AUTH_TOKEN:?}" "${GHCR_USERNAME:?}" "${GHCR_TOKEN:?}"
: "${HOMELAB_REPO_TOKEN:?}" "${HOMELAB_DEPLOY_KEY:?}"
cachix_token="$CACHIX_AUTH_TOKEN"
ghcr_login="$GHCR_USERNAME:$GHCR_TOKEN"
homelab_token="$HOMELAB_REPO_TOKEN"
homelab_deploy_key="$HOMELAB_DEPLOY_KEY"
unset CACHIX_AUTH_TOKEN GHCR_USERNAME GHCR_TOKEN HOMELAB_REPO_TOKEN HOMELAB_DEPLOY_KEY

doing=deploying
declare -A manifests=(
  [garimpo]=apps/garimpo/app.yaml
  [garimpo-web]=apps/garimpo/app.yaml
  [garimpo-worker]=apps/garimpo/worker.yaml
  [garimpo-analyst]=apps/garimpo/analyst.yaml
)
observer_manifests=(apps/garimpo/nix-daemon.yaml apps/github-runner/app.yaml)
declare -A pinned=()
observer=
moves=()

with_homelab_token() {
  GH_TOKEN="$homelab_token" \
    GIT_CONFIG_COUNT=1 \
    GIT_CONFIG_KEY_0=credential.https://github.com.helper \
    GIT_CONFIG_VALUE_0='!gh auth git-credential' \
    "$@"
}

read_pins() {
  local lines line name status=0
  local pattern='^([^:]+):[[:space:]]*(- +)?(image|reference): +'
  pattern+="${registry//./\\.}/(garimpo[a-z-]*):"
  pattern+='(sha-)?([0-9a-f]{40}@sha256:[0-9a-f]{64})[[:space:]]*$'
  local -A found=()
  pinned=()
  observer=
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
    if [ "${BASH_REMATCH[1]}" = "${manifests[$name]:-}" ]; then
      pinned[$name]="${BASH_REMATCH[6]%%@*}"
    elif [ "$name" = garimpo-worker ] &&
      [[ " ${observer_manifests[*]} " == *" ${BASH_REMATCH[1]} "* ]]; then
      name=observer
      observer="${BASH_REMATCH[6]%%@*}"
    else
      stop "homelab pins $name outside ${manifests[$name]:-its manifests}: $line"
    fi
    if [ "${found[$name]:-${BASH_REMATCH[6]}}" != "${BASH_REMATCH[6]}" ]; then
      stop "homelab's pins of $name disagree: ${found[$name]} and ${BASH_REMATCH[6]}"
    fi
    found[$name]="${BASH_REMATCH[6]}"
  done <<<"$lines"

  for name in "${!manifests[@]}"; do
    if [ -n "${pinned[$name]:-}" ]; then
      continue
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

changed_since() {
  local name="$1" commit="$2" inputs="$3" paths status=0
  read -ra paths <<<"$inputs"
  git diff --quiet --no-renames "$commit" "$sha" -- "${paths[@]}" || status=$?
  case "$status" in
    0) return 1 ;;
    1) return 0 ;;
    *) stop "can't compare $name with $commit" ;;
  esac
}

move_if_changed() {
  local name="$1" inputs="$2"
  if [ -n "${pinned[$name]:-}" ] && changed_since "$name" "${pinned[$name]}" "$inputs"; then
    moves+=("$name")
  fi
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

  if [ -n "$observer" ] && ! is_ancestor "$observer" "$sha"; then
    stop "homelab pins the observer at $observer, which is not in its history"
  fi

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

deploy() {
  local name pins=()
  for name in "${moves[@]}"; do
    pins+=(--pin "${manifests[$name]}=$registry/$name@${digests[$name]}")
    if [ "$name" = garimpo-worker ] && [ -n "$observer" ] &&
      ! changed_since "the observer" "$observer" "$OBSERVER_INPUTS"; then
      echo "leaving the Nix daemon's observer at $observer"
      pins+=(--keep-observer)
    fi
  done
  if [[ " ${moves[*]} " == *" garimpo-worker "* ]] && [ -n "${GARIMPO_REPLACES_WORKER:-}" ]; then
    touch "$GARIMPO_REPLACES_WORKER"
  fi
  echo "moving ${moves[*]} to $sha. The merge restarts garimpo and may stop this step:" \
    "homelab's pins then say whether it deployed, and a rerun is safe."
  (
    cd "$homelab"
    HOMELAB_DEPLOY_KEY="$homelab_deploy_key" with_homelab_token \
      python3 .github/scripts/image_deploy.py \
      --app garimpo --source lorenzolfm/garimpo --sha "$sha" --wait 900 "${pins[@]}"
  )
}

publish_package() {
  local name="$1" path
  path="$(readlink "$PACKAGES/$name")"
  CACHIX_AUTH_TOKEN="$cachix_token" timeout 3m cachix push garimpo "$path" >&2 &&
    CACHIX_AUTH_TOKEN="$cachix_token" timeout 30s \
      cachix pin garimpo "$name" "$path" --keep-revisions 3 >&2
}

publish_packages() {
  local link name
  for link in "$PACKAGES"/*; do
    name="${link##*/}"
    if publish_package "$name"; then
      echo "published $name of $sha to garimpo.cachix.org"
    else
      echo "can't publish $name to garimpo.cachix.org: deploying without it, so whoever installs" \
        "$sha compiles it" >&2
    fi
  done
}

enter
homelab="$work/homelab"
check_homelab
push_images
keep_builds
publish_packages
for _ in 1 2; do
  check_homelab
  deploy
done
check_homelab
stop "homelab still doesn't pin it after two tries"
