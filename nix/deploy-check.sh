set -euo pipefail
shopt -s inherit_errexit

script="$1"
image_deploy="$2"
work="$(mktemp --directory)"
export FAKES="$work/fakes"
export HOME="$work/home"
export GIT_CONFIG_GLOBAL="$work/gitconfig"
mkdir "$HOME"
cat >"$GIT_CONFIG_GLOBAL" <<CONFIG
[user]
  name = test
  email = test@example.com
[init]
  defaultBranch = main
[url "file://$work/garimpo"]
  insteadOf = https://github.com/lorenzolfm/garimpo.git
[url "file://$work/homelab.git"]
  insteadOf = https://github.com/lorenzolfm/homelab.git
CONFIG

declare -A commits
record() {
  local name="$1" file
  shift
  for file in "$@"; do
    mkdir --parents "$(dirname "$file")"
    echo "$name" >>"$file"
  done
  git add --all
  git commit --quiet --message "$name"
  commits[$name]="$(git rev-parse HEAD)"
}

git init --quiet "$work/garimpo"
cd "$work/garimpo"
record base README.md migrations/2026-01-01-000000-0000_one/up.sql
record old worker/src/lib.rs analyst/src/lib.rs frontend/a.ts flake.nix
record server src/main.rs
record frontend frontend/a.ts
record migration migrations/2026-01-02-000000-0000_two/up.sql
record runner runner/src/lib.rs
record analyst analyst/src/lib.rs
record proto proto/worker.proto
git mv worker/src/lib.rs docs.md
record moved
record edited migrations/2026-01-01-000000-0000_one/up.sql
record tip frontend/a.ts
git switch --quiet --create other "${commits[old]}"
record unrelated frontend/b.ts
git switch --quiet main
git clone --quiet "$work/garimpo" "$work/checkout"
unknown=1234567890123456789012345678901234567890

digest="sha256:$(printf 'a%.0s' {1..64})"
other_digest="sha256:$(printf 'b%.0s' {1..64})"

pin() {
  echo "$1: ghcr.io/lorenzolfm/$2:${commits[$3]:-$3}@${4:-$digest}"
}

homelab() {
  rm -rf -- "$FAKES" "$work/homelab" "$work/homelab.git"
  mkdir "$FAKES"
  git init --quiet "$work/homelab"
  cd "$work/homelab"
  mkdir --parents .github/scripts apps/garimpo apps/garimpo-site
  cp "$image_deploy" .github/scripts/image_deploy.py
  {
    pin '          image' garimpo "$1"
    pin '        - image' garimpo-web "$1"
  } >apps/garimpo/app.yaml
  {
    pin '          image' garimpo-worker "$2"
    pin '            reference' garimpo-worker "$2"
    pin '            reference' garimpo-worker "$2"
    echo '# see ghcr.io/lorenzolfm/garimpo-worker:main'
  } >apps/garimpo/worker.yaml
  pin '          image' garimpo-analyst "$3" >apps/garimpo/analyst.yaml
  pin '          image' garimpo-site "$unknown" >apps/garimpo-site/app.yaml
  save
}

save() {
  cd "$work/homelab"
  git add --all
  git commit --quiet --message homelab
  rm -rf -- "$work/homelab.git"
  git clone --quiet --bare "$work/homelab" "$work/homelab.git"
  before="$(git rev-parse HEAD)"
}

deploy() {
  local name="$1"
  shift
  cd "$work/checkout"
  git checkout --quiet --detach "${commits[$name]}"
  touch "$FAKES/registry"
  status=0
  setsid --wait env \
    GHCR_USERNAME=user-secret GHCR_TOKEN=ghcr-secret HOMELAB_REPO_TOKEN=homelab-secret \
    REVISION="${commits[$name]}" "$@" \
    bash -o errexit -o nounset -o pipefail "$script" >"$FAKES/log" 2>&1 || status=$?
  if cat "$FAKES"/{log,arguments,environment} 2>/dev/null |
    grep --extended-regexp '(user|ghcr|homelab)-secret|dXNlci1zZWNyZXQ'; then
    fail "a secret is in the log, an argument or skopeo's environment"
  fi
}

fail() {
  echo "$current: $*" >&2
  cat "$FAKES/log" >&2
  exit 1
}

expect() {
  local found expected
  found="$(
    git -C "$work/homelab.git" grep -h --only-matching --extended-regexp \
      'garimpo(-web|-worker|-analyst)?:[0-9a-f]{40}' main -- apps | sort --unique
  )"
  expected="$(
    printf '%s\n' "garimpo:${commits[$1]}" "garimpo-web:${commits[$1]}" \
      "garimpo-worker:${commits[$2]}" "garimpo-analyst:${commits[$3]}" | sort
  )"
  if [ "$status" -ne 0 ] || [ "$found" != "$expected" ]; then
    fail "status $status, expected $expected and found $found"
  fi
}

expect_merges() {
  local merges
  merges="$(git -C "$work/homelab.git" rev-list --count "$before..main")"
  if [ "$merges" -ne "$1" ]; then
    fail "expected $1 homelab pull requests, got $merges"
  fi
}

expect_tags() {
  local found expected name tag
  found="$(cut --delimiter=' ' --fields=1 "$FAKES/registry" | sort)"
  expected="$(
    for name in garimpo garimpo-{web,worker,analyst,fuzz,mutants}; do
      for tag in "$@"; do
        echo "$name:$tag"
      done
    done | sort
  )"
  if [ "$found" != "$expected" ]; then
    fail "expected the tags $expected and found $found"
  fi
}

expect_stop() {
  if [ "$status" -eq 0 ]; then
    fail "it passed"
  fi
  if ! grep --quiet --fixed-strings -- "$1" "$FAKES/log"; then
    fail "its log doesn't say: $1"
  fi
  expect_merges 0
}

expect_nothing_pushed() {
  if [ -s "$FAKES/registry" ]; then
    fail "it pushed an image"
  fi
}

current="only the server changed"
homelab old old old
deploy server
expect server old old
expect_merges 1
expect_tags "${commits[server]}" "sha-${commits[server]}"

current="only the frontend changed, on the tip of main"
homelab edited edited edited
deploy tip
expect tip edited edited
expect_merges 1
expect_tags "${commits[tip]}" "sha-${commits[tip]}" main

current="a crate of the worker changed"
homelab migration old old
deploy runner
expect runner runner old
expect_merges 1

current="the analyst changed"
homelab runner runner old
deploy analyst
expect analyst runner analyst
expect_merges 1

current="the protocol changed"
homelab analyst runner analyst
deploy proto
expect proto proto proto
expect_merges 1

current="a file left the worker"
homelab proto proto proto
deploy moved
expect moved moved proto
expect_merges 1

current="the worker lags behind the server"
homelab runner old old
deploy runner
expect runner runner old
expect_merges 1

current="homelab has no analyst"
homelab old old old
git -C "$work/homelab" rm --quiet apps/garimpo/analyst.yaml
save
deploy proto
if [ "$status" -ne 0 ]; then
  fail "it failed"
fi
expect_merges 1

current="homelab runs a newer commit"
homelab proto proto proto
deploy server
expect proto proto proto
expect_merges 0
expect_nothing_pushed

current="homelab runs this commit"
homelab server old old
deploy server
expect server old old
expect_merges 0
expect_nothing_pushed

current="an older deploy lands first"
homelab old old old
deploy proto MERGE=overtaken OLDER="${commits[frontend]}"
expect proto proto proto
expect_merges 2

current="the step is killed right after the merge"
homelab old old old
deploy proto MERGE=killed
if [ "$status" -eq 0 ]; then
  fail "it wasn't killed"
fi
status=0
expect proto proto proto
expect_merges 1
: >"$FAKES/registry"
deploy proto
expect proto proto proto
expect_merges 1
expect_nothing_pushed
deploy server
expect proto proto proto
expect_merges 1
expect_nothing_pushed

refuse() {
  local message="$1"
  shift
  deploy server "$@"
  expect_stop "$message"
  expect_nothing_pushed
}

for bad in unrelated "$unknown"; do
  current="homelab pins the unrelated $bad"
  homelab "$bad" old old
  refuse 'which is not in its history'
  homelab old "$bad" old
  refuse 'which is not in its history'
done

current="the worker is newer than the server"
homelab old proto old
refuse 'which is not in its history'

edit() {
  current="$1"
  homelab old old old
  sed --in-place "$3" "$work/homelab/apps/garimpo/$2"
  save
}
edit "the server and the web app disagree" app.yaml "1s/${commits[old]}/${commits[base]}/"
refuse 'and garimpo-web at'
edit "the worker's pins disagree" worker.yaml "3s/${commits[old]}/${commits[base]}/"
refuse "homelab's pins of garimpo-worker disagree"
edit "the worker's digests disagree" worker.yaml "2s/$digest/$other_digest/"
refuse "homelab's pins of garimpo-worker disagree"
edit "a pin has no digest" worker.yaml '2s/@.*//'
refuse 'a pin that is not <commit>@<digest>'
edit "a pin is a moving tag" app.yaml "1s/${commits[old]}/main/"
refuse 'a pin that is not <commit>@<digest>'
edit "a pin is missing" app.yaml 2d
refuse 'does not pin garimpo-web'
edit "the analyst's pin is missing" analyst.yaml 1d
refuse 'apps/garimpo/analyst.yaml in homelab does not pin garimpo-analyst'
edit "a pin is in another manifest" app.yaml "\$a $(pin image garimpo-worker old)"
refuse 'homelab pins garimpo-worker outside'

current="a migration that homelab ran changed"
homelab moved moved moved
deploy edited
expect_stop "its migrations don't only grow"
expect_nothing_pushed

current="the commit is not on main"
homelab base base base
deploy unrelated
expect_stop 'it is not on main'
expect_nothing_pushed

current="the images are of another commit"
homelab old old old
refuse 'the images are of' REVISION="${commits[old]}"

for secret in GHCR_USERNAME GHCR_TOKEN HOMELAB_REPO_TOKEN; do
  current="$secret is missing"
  homelab old old old
  refuse "$secret" "$secret="
done

current="the last upload fails"
homelab old old old
deploy server FAIL_PUSH="/garimpo-worker:${commits[server]}$"
expect_stop refused

current="a main tag fails"
homelab edited edited edited
deploy tip FAIL_PUSH='/garimpo-web:main$'
expect_stop refused

current="homelab refuses the pull request"
homelab old old old
deploy server MERGE=refused
expect_stop 'the pull request was refused'
