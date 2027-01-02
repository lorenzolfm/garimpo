shopt -s inherit_errexit

registry=ghcr.io/lorenzolfm
declare -A digests=()

stop() {
  echo "not $doing $sha: $*" >&2
  exit 1
}

enter() {
  export GIT_TERMINAL_PROMPT=0
  cd "$(git rev-parse --show-toplevel)"
  sha="$(git rev-parse HEAD)"
  work="$(mktemp --directory)"
  trap 'rm -rf -- "$work"' EXIT
  if [ "$REVISION" != "$sha" ]; then
    stop "the images are of $REVISION"
  fi
}

fetch_main() {
  timeout 2m git fetch --quiet --no-tags \
    https://github.com/lorenzolfm/garimpo.git refs/heads/main
}

is_ancestor() {
  git merge-base --is-ancestor "$1" "$2" 2>/dev/null
}

copy_image() {
  skopeo --command-timeout 20m --tmpdir "$work" --insecure-policy \
    copy --quiet --retry-times 3 "$@" >&2
}

tag_pushed_image() {
  local name="$1" digest="$2" tag="$3" pause refusal
  for pause in 1 2 4 8 16 0; do
    if copy_image --preserve-digests \
      "docker://$registry/$name@$digest" "docker://$registry/$name:$tag" \
      2>"$work/refusal-$name"; then
      return
    fi
    refusal="$(<"$work/refusal-$name")"
    if [ -n "$refusal" ]; then
      printf '%s\n' "$refusal" >&2
    fi
    if [ "$pause" -eq 0 ] || [[ "$refusal" != *"manifest unknown"* ]]; then
      return 1
    fi
    echo "ghcr.io doesn't show $name@$digest yet: trying again in ${pause}s" >&2
    sleep "$pause"
  done
}

push_image() {
  local name="$1" digest
  copy_image --digestfile "$work/digest-$name" \
    "docker-archive:$IMAGES/$name" "docker://$registry/$name:sha-$sha"
  digest="$(<"$work/digest-$name")"
  if [[ ! "$digest" =~ ^sha256:[0-9a-f]{64}$ ]]; then
    stop "skopeo gave no digest for $name: $digest"
  fi
  tag_pushed_image "$name" "$digest" "$sha"
  echo "pushed $registry/$name:$sha@$digest"
}

push_images() {
  local archive name failed=()
  local -A pushes=()
  export REGISTRY_AUTH_FILE="$work/auth.json"
  printf '{"auths":{"ghcr.io":{"auth":"%s"}}}\n' \
    "$(printf '%s' "$ghcr_login" | base64 --wrap=0)" >"$REGISTRY_AUTH_FILE"

  for archive in "$IMAGES"/*; do
    name="${archive##*/}"
    push_image "$name" &
    pushes[$name]=$!
  done
  for name in "${!pushes[@]}"; do
    if wait "${pushes[$name]}"; then
      digests[$name]="$(<"$work/digest-$name")"
    else
      failed+=("$name")
    fi
  done
  if [ "${#failed[@]}" -ne 0 ]; then
    stop "these images were not pushed: ${failed[*]}"
  fi

  fetch_main
  if [ "$(git rev-parse FETCH_HEAD)" != "$sha" ]; then
    echo "main has moved on: leaving the main tags alone"
    return
  fi
  for name in "${!digests[@]}"; do
    tag_pushed_image "$name" "${digests[$name]}" main
  done
}

keep_builds() {
  local archive
  if [ ! -d "$ROOTS" ] || [ ! -w "$ROOTS" ]; then
    echo "can't write to $ROOTS: the next run may have to build everything again" >&2
    return
  fi
  for archive in "$IMAGES"/*; do
    ln --symbolic --force --no-target-directory \
      "$(readlink "$archive")" "$ROOTS/${archive##*/}"
  done
  if [ -n "${PACKAGES:-}" ]; then
    ln --symbolic --force --no-target-directory "$PACKAGES" "$ROOTS/packages"
  fi
}
