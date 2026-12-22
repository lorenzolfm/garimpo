set -euo pipefail
shopt -s inherit_errexit

image_deploy="$1"
work="$(mktemp --directory)"
export FAKES="$work/fakes"
export HOME="$work/home"
export GIT_CONFIG_GLOBAL="$work/gitconfig"
roots="$work/roots"
mkdir "$HOME" "$roots"
deployed=(garimpo garimpo-{analyst,web,worker})
published=(garimpo-{fuzz,mutants})
packages=(garimpo garimpo-{web,worker})
declare -A fake_secrets=(
  [CACHIX_AUTH_TOKEN]=cachix-secret
  [GHCR_USERNAME]=user-secret
  [GHCR_TOKEN]=ghcr-secret
  [HOMELAB_REPO_TOKEN]=homelab-secret
  [HOMELAB_DEPLOY_KEY]=deploy-key-secret
)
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
record observer worker/src/daemon_observer.rs
record tip frontend/a.ts
git switch --quiet --create other "${commits[old]}"
record unrelated frontend/b.ts
git switch --quiet main
git clone --quiet "$work/garimpo" "$work/checkout"
unknown=1234567890123456789012345678901234567890

digest="sha256:$(printf 'a%.0s' {1..64})"
other_digest="sha256:$(printf 'b%.0s' {1..64})"

export OBSERVER=apps/garimpo/nix-daemon.yaml

pin() {
  echo "$1: ghcr.io/lorenzolfm/$2:${commits[$3]:-$3}@${4:-$digest}"
}

homelab() {
  rm -rf -- "$FAKES" "$work/homelab" "$work/homelab.git"
  mkdir "$FAKES"
  git init --quiet "$work/homelab"
  cd "$work/homelab"
  mkdir --parents .github/scripts apps/garimpo apps/garimpo-site "$(dirname "$OBSERVER")"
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
  pin '          image' garimpo-worker "${4:-$2}" >"$OBSERVER"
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

run() {
  local script="$1" images="$2" secrets="$3" name="$4" secret given=()
  shift 4
  for secret in $secrets; do
    given+=("$secret=${fake_secrets[$secret]}")
  done
  cd "$work/checkout"
  git checkout --quiet --detach "${commits[$name]}"
  touch "$FAKES/registry"
  status=0
  setsid --wait env "${given[@]}" IMAGES="$images" ROOTS="$roots" \
    REVISION="${commits[$name]}" "$@" \
    bash -o errexit -o nounset -o pipefail "$script" >"$FAKES/log" 2>&1 || status=$?
  if cat "$FAKES"/{log,arguments,environment} 2>/dev/null |
    grep --extended-regexp '(cachix|user|ghcr|homelab|deploy-key)-secret|dXNlci1zZWNyZXQ'; then
    fail "a secret is in the log, an argument or skopeo's environment"
  fi
}

worker_pins() {
  git -C "$work/homelab.git" show main:apps/garimpo/worker.yaml
}

deploy() {
  worker_before="$(worker_pins)"
  rm -f -- "$FAKES/replaces-worker"
  run "$DEPLOY" "$DEPLOY_IMAGES" "$DEPLOY_SECRETS" "$1" PACKAGES="$DEPLOY_PACKAGES" \
    GARIMPO_REPLACES_WORKER="$FAKES/replaces-worker" "${@:2}"
}

publish() {
  run "$PUBLISH" "$PUBLISH_IMAGES" "$PUBLISH_SECRETS" "$@"
}

no_homelab() {
  rm -rf -- "$FAKES" "$work/homelab" "$work/homelab.git"
  mkdir "$FAKES"
}

fail() {
  echo "$current: $*" >&2
  cat "$FAKES/log" >&2
  exit 1
}

expect_wait_for_new_worker() {
  local moved=no waits=no
  if [ "$(worker_pins)" != "$worker_before" ]; then
    moved=yes
  fi
  if [ -e "$FAKES/replaces-worker" ]; then
    waits=yes
  fi
  if [ "$waits" != "$moved" ]; then
    fail "the worker's pin moved: $moved, the worker waits for a new one: $waits"
  fi
}

expect() {
  local found expected
  found="$(
    git -C "$work/homelab.git" grep -h --only-matching --extended-regexp \
      'garimpo(-web|-worker|-analyst)?:[0-9a-f]{40}' main -- apps ":!$OBSERVER" | sort --unique
  )"
  expected="$(
    printf '%s\n' "garimpo:${commits[$1]}" "garimpo-web:${commits[$1]}" \
      "garimpo-worker:${commits[$2]}" "garimpo-analyst:${commits[$3]}" | sort
  )"
  if [ "$status" -ne 0 ] || [ "$found" != "$expected" ]; then
    fail "status $status, expected $expected and found $found"
  fi
  expect_wait_for_new_worker
}

expect_observer() {
  local found
  found="$(git -C "$work/homelab.git" show "main:$OBSERVER")"
  if [[ "$found" != *"garimpo-worker:${commits[$1]}@"* ]]; then
    fail "expected the observer at $1 and found $found"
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
  local -n images="$1"
  local found expected name tag
  shift
  found="$(cut --delimiter=' ' --fields=1 "$FAKES/registry" | sort)"
  expected="$(
    for name in "${images[@]}"; do
      for tag in "$@"; do
        echo "$name:$tag"
      done
    done | sort
  )"
  if [ "$status" -ne 0 ] || [ "$found" != "$expected" ]; then
    fail "status $status, expected the tags $expected and found $found"
  fi
}

expect_roots() {
  local found expected name images
  found="$(ls "$roots")"
  expected="$(printf '%s\n' "$@" | sort)"
  if [ "$found" != "$expected" ]; then
    fail "expected the roots $expected and found $found"
  fi
  for name in "$@"; do
    if [ "$name" = packages ]; then
      if [ "$(readlink "$roots/$name")" != "$DEPLOY_PACKAGES" ]; then
        fail "the root of the packages is not the packages"
      fi
      continue
    fi
    images="$DEPLOY_IMAGES"
    if [ ! -e "$images/$name" ]; then
      images="$PUBLISH_IMAGES"
    fi
    if [ "$(readlink "$roots/$name")" != "$(readlink "$images/$name")" ]; then
      fail "the root of $name is not its image"
    fi
  done
}

expect_published() {
  local found expected name path
  found="$(cat "$FAKES/cachix" 2>/dev/null || true)"
  expected="$(
    for name in "$@"; do
      path="$(readlink "$DEPLOY_PACKAGES/$name")"
      echo "push garimpo $path"
      echo "pin garimpo $name $path --keep-revisions 3"
    done
  )"
  if [ "$found" != "$expected" ]; then
    fail "expected Cachix to get $expected and it got $found"
  fi
}

expect_refusal() {
  if [ "$status" -eq 0 ]; then
    fail "it passed"
  fi
  if ! grep --quiet --fixed-strings -- "$1" "$FAKES/log"; then
    fail "its log doesn't say: $1"
  fi
}

expect_stop() {
  expect_refusal "$1"
  expect_merges 0
}

expect_nothing_pushed() {
  if [ -s "$FAKES/registry" ]; then
    fail "it pushed an image"
  fi
  expect_published
}

current="only the server changed"
homelab old old old
deploy server
expect server old old
expect_merges 1
expect_tags deployed "${commits[server]}" "sha-${commits[server]}"
expect_roots "${deployed[@]}" packages
expect_published "${packages[@]}"

current="Cachix refuses one package"
homelab old old old
deploy server FAIL_CACHIX='^push .*garimpo-web$'
expect server old old
expect_merges 1
expect_published garimpo garimpo-worker
if ! grep --quiet --fixed-strings "can't publish garimpo-web" "$FAKES/log"; then
  fail "its log doesn't say which package is missing"
fi

current="Cachix is down"
homelab old old old
deploy server FAIL_CACHIX=.
expect server old old
expect_merges 1
expect_published

current="only the frontend changed, on the tip of main"
homelab observer observer observer
deploy tip
expect tip observer observer
expect_merges 1
expect_tags deployed "${commits[tip]}" "sha-${commits[tip]}" main

current="the batch images of the tip of main"
no_homelab
publish tip
expect_tags published "${commits[tip]}" "sha-${commits[tip]}" main
expect_roots "${deployed[@]}" "${published[@]}" packages
expect_published

current="the batch images of an older commit of main"
no_homelab
publish server
expect_tags published "${commits[server]}" "sha-${commits[server]}"

current="a deploy after the batch images"
homelab old old old
deploy server
expect server old old
expect_roots "${deployed[@]}" "${published[@]}" packages

current="the batch images with nowhere to keep them"
no_homelab
publish tip ROOTS="$work/missing"
expect_tags published "${commits[tip]}" "sha-${commits[tip]}" main
if ! grep --quiet --fixed-strings "can't write to $work/missing" "$FAKES/log"; then
  fail "its log doesn't say that the build isn't kept"
fi

current="the batch images of a commit that is not on main"
no_homelab
publish unrelated
expect_refusal 'it is not on main'
expect_nothing_pushed

current="the batch images are of another commit"
no_homelab
publish server REVISION="${commits[old]}"
expect_refusal 'the images are of'
expect_nothing_pushed

for secret in $PUBLISH_SECRETS; do
  current="the batch images without $secret"
  no_homelab
  publish server "$secret="
  expect_refusal "$secret"
  expect_nothing_pushed
done

current="an upload of a batch image fails"
no_homelab
publish server FAIL_PUSH="/garimpo-mutants:${commits[server]}$"
expect_refusal refused

current="a crate of the worker changed"
homelab migration old old
deploy runner
expect runner runner old
expect_merges 1

expect_observer old

current="the observer is still in homelab's apps/github-runner"
OBSERVER=apps/github-runner/app.yaml
homelab migration old old
deploy runner
expect runner runner old
expect_merges 1
expect_observer old
OBSERVER=apps/garimpo/nix-daemon.yaml

current="the worker changed again and the observer lags behind it"
homelab runner runner old old
deploy proto
expect proto proto proto
expect_merges 1
expect_observer old

current="only the server changed and the observer lags behind the worker"
homelab old old old base
deploy server
expect server old old
expect_merges 1
expect_observer base

current="the observer changed"
homelab edited edited edited old
deploy observer
expect observer observer edited
expect_merges 1
expect_observer observer

current="the worker changed before homelab added the observer"
homelab migration old old
echo 'image: nix-daemon:latest' >"$work/homelab/$OBSERVER"
save
deploy runner LEGACY_HOMELAB=1
expect runner runner old
expect_merges 1

current="the worker is too old to wait for a new one"
homelab migration old old
deploy runner GARIMPO_REPLACES_WORKER=
if [ "$status" -ne 0 ]; then
  fail "it failed"
fi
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
: >"$FAKES/cachix"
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
edit "only the observer pins the worker" worker.yaml '1,3d'
refuse 'apps/garimpo/worker.yaml in homelab does not pin garimpo-worker'
edit "the observer is unrelated" nix-daemon.yaml "s/${commits[old]}/${commits[unrelated]}/"
refuse 'homelab pins the observer at'
edit "the observer has no digest" nix-daemon.yaml 's/@.*//'
refuse 'a pin that is not <commit>@<digest>'
edit "the observer's pins disagree" nix-daemon.yaml "\$a $(pin image garimpo-worker base)"
refuse "homelab's pins of observer disagree"
edit "the observer pins the server" nix-daemon.yaml "\$a $(pin image garimpo old)"
refuse 'homelab pins garimpo outside'
edit "another manifest pins the worker" ../garimpo-site/app.yaml \
  "\$a $(pin image garimpo-worker old)"
refuse 'homelab pins garimpo-worker outside'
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

for secret in $DEPLOY_SECRETS; do
  current="$secret is missing"
  homelab old old old
  refuse "$secret" "$secret="
done

for image in "${deployed[@]}"; do
  current="only the upload of $image fails"
  homelab old old old
  deploy server FAIL_PUSH="/$image:${commits[server]}$"
  expect_stop refused
  expect_stop "these images were not pushed: $image"
done

current="a main tag fails"
homelab observer observer observer
deploy tip FAIL_PUSH='/garimpo-web:main$'
expect_stop refused

current="homelab refuses the pull request"
homelab old old old
deploy server MERGE=refused
expect_stop 'the pull request was refused'
