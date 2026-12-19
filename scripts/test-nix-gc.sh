#!/usr/bin/env bash
set -euo pipefail

runtime=$(nix build --no-link --print-out-paths --impure --expr '
  let flake = builtins.getFlake ("git+file://" + toString ./.);
      pkgs = builtins.getAttr builtins.currentSystem flake.inputs.nixpkgs.legacyPackages;
  in pkgs.buildEnv {
    name = "gc-test";
    paths = with pkgs; [ nix nix-eval-jobs python3 bash coreutils util-linux gnutar jq ];
  }')
tool=$(nix build --no-link --print-out-paths path:./prototypes/shared-ci#nix-ci-publish)
work=$(mktemp -d /tmp/garimpo-gc.XXXXXXXX)
trap 'chmod -R u+w "$work"; rm -r "$work"' EXIT
nix copy --no-check-sigs --to "local?root=$work" "$runtime" "$tool"
cp target/debug/garimpo-worker "$work"
mkdir -p "$work/repo" "$work/nix/var/nix/gcroots"
cp scripts/publish.py "$work/repo"
cd "$work"
ln -s "$runtime" nix/var/nix/gcroots/runtime
unshare -Urmpf --mount-proc bash -euc '
  mount --bind ./nix /nix
  exec /nix/var/nix/gcroots/runtime/bin/bash -eu -o pipefail -s "$@"
' bash "$runtime" "$tool" <<'TEST'
cd repo
runtime=$1
tool=$2
export PATH="$runtime/bin"
export HOME="$PWD/../home"
export TMPDIR=/tmp
export NIX_CONF_DIR=/nix/conf
mkdir -p "$HOME" "$NIX_CONF_DIR"

cat > "$NIX_CONF_DIR/nix.conf" <<EOF
experimental-features = nix-command flakes
build-users-group =
sandbox = false
substituters =
keep-outputs = false
keep-derivations = false
EOF
export NIX_DAEMON_SOCKET_PATH=/nix/var/nix/test-socket
export NIX_REMOTE="unix://$NIX_DAEMON_SOCKET_PATH"
unshare -mpf --mount-proc bash -euc '
  mount -t tmpfs tmpfs /tmp
  cd /
  exec nix-daemon --store local
' &
for ((i=0; i<100; i++)); do
  [[ -S $NIX_DAEMON_SOCKET_PATH ]] && break
  sleep .05
done
test -S "$NIX_DAEMON_SOCKET_PATH"

system=$(nix eval --impure --raw --expr builtins.currentSystem)
mkdir -p prototypes/shared-ci image
tar -cf image/layer.tar --files-from /dev/null
sha=$(sha256sum image/layer.tar | cut -d' ' -f1)
jq -n --arg id "sha256:$sha" '{
  architecture:"amd64", os:"linux", rootfs:{type:"layers", diff_ids:[$id]}
}' > image/config.json
echo '[{"Config":"config.json","Layers":["layer.tar"]}]' > image/manifest.json
tar -C image -cf archive.tar manifest.json config.json layer.tar
cat > prototypes/shared-ci/flake.nix <<EOF
{
  outputs = _: {
    packages.$system.nix-ci-publish = derivation {
      name = "publish-with-gc";
      system = "$system";
      builder = "$runtime/bin/bash";
      publisher = builtins.appendContext "$tool" { "$tool".path = true; };
      args = [ "-ec" ''
        $runtime/bin/mkdir -p \$out/bin
        cat > \$out/bin/nix-ci-publish <<WRAPPER
#!$runtime/bin/bash
set -eu
nix store gc
test -f /nix/store/*-publish-second
test -f /nix/store/*-publish-image
if [[ -e crash ]]; then
  kill -KILL "\\\$BASHPID"
fi
exec \$publisher/bin/nix-ci-publish "\\\$@"
WRAPPER
        $runtime/bin/chmod +x \$out/bin/nix-ci-publish
      '' ];
      PATH = "$runtime/bin";
    };
  };
}
EOF
cat > flake.nix <<EOF
{
  outputs = _: let
    image = name: derivation {
      inherit name;
      system = "$system";
      builder = "$runtime/bin/bash";
      archive = ./archive.tar;
      args = [ "-c" "$runtime/bin/cp \$archive \$out" ];
    };
  in {
    checks.$system.example = derivation {
      name = "worker-example";
      system = "$system";
      builder = "$runtime/bin/bash";
      args = [ "-c" "echo built > \$out" ];
    };
    packages.$system.other = image "publish-second";
    packages.$system.image = image "publish-image";
  };
}
EOF

check_publish_released() {
  for ((i=0; i<20; i++)); do
    nix store gc
    if [[ ! -e $tool ]] && ! compgen -G '/nix/store/*-publish-*' > /dev/null; then
      return 0
    fi
    sleep .05
  done
  return 1
}
nix copy --to "file://$PWD/../backup?compression=none" "$tool"
export IMAGES_JSON='[{"attr":"image"},{"attr":"other","suffix":"-other"}]'
python3 publish.py --sha abcdef1 --repository test/test \
  --dest-dir "$PWD/result"
test -s result/0/manifest.json
test -s result/1/manifest.json
test -f /nix/store/*-publish-second
test -f /nix/store/*-publish-image
check_publish_released
nix copy --no-check-sigs --from "file://$PWD/../backup" "$tool"
touch crash
status=0
python3 publish.py --sha abcdef1 --repository test/test --dest-dir "$PWD/again" || status=$?
test "$status" = 137
rm crash
check_publish_released

cat > evaluate <<EOF
#!$runtime/bin/bash
export NIX_CONF_DIR=/nix/conf
exec nix-eval-jobs "\$@"
EOF
cat > build <<EOF
#!$runtime/bin/bash
set -eu
export NIX_CONF_DIR=/nix/conf
nix store gc
test -f /nix/store/*-worker-example.drv
if [[ -e expect-cached ]]; then
  test -f /nix/store/*-worker-example
fi
if [[ -e crash ]]; then
  kill -KILL "\$PPID"
  exit 0
fi
exec nix "\$@"
EOF
chmod +x build evaluate
worker=(../garimpo-worker run-local . --branch main --nix-eval-jobs "$PWD/evaluate")
worker+=(--nix-binary "$PWD/build")
check_released() {
  for ((i=0; i<20; i++)); do
    nix store gc
    if ! compgen -G '/nix/store/*-worker-example*' > /dev/null; then
      return 0
    fi
    sleep .05
  done
  return 1
}
nix build --no-link ".#checks.$system.example"
touch expect-cached
"${worker[@]}"
check_released
rm expect-cached
"${worker[@]}"
test -f /nix/store/*-worker-example
check_released
touch crash
status=0
"${worker[@]}" || status=$?
test "$status" = 137
check_released
rm crash
mkdir local-bin
cat > local-bin/nix-store <<EOF
#!$runtime/bin/bash
export NIX_CONF_DIR=/nix/conf
exec $runtime/bin/nix-store "\$@"
EOF
chmod +x local-bin/nix-store
export PATH="$PWD/local-bin:$PATH"
export NIX_REMOTE=local
"${worker[@]}"
check_released
TEST
