: "${GHCR_USERNAME:?}" "${GHCR_TOKEN:?}"
ghcr_login="$GHCR_USERNAME:$GHCR_TOKEN"
unset GHCR_USERNAME GHCR_TOKEN

doing=publishing

enter
fetch_main
if ! is_ancestor "$sha" FETCH_HEAD; then
  stop "it is not on main"
fi
keep_builds
push_images
