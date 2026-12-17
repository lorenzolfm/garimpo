{
  head,
  base,
  pack,
}:
let
  flake = builtins.getFlake "git+file://${toString ../.}";
  system = builtins.currentSystem;
  pkgs = flake.inputs.nixpkgs.legacyPackages.${system};
  objects = builtins.path {
    path = pack;
    name = "lint.pack";
  };
in
pkgs.runCommand "garimpo-ci-lint"
  {
    nativeBuildInputs = [
      pkgs.git
      flake.packages.${system}.dev
    ];
    inherit head base;
  }
  ''
    git init --quiet repo
    cd repo
    git index-pack --stdin < ${objects} > /dev/null
    git checkout --quiet --detach "$head"
    export BUF_CACHE_DIR="$NIX_BUILD_TOP/buf"
    if [ -n "$base" ]; then
      dev lint --against "$base"
    else
      dev lint --without-base
    fi
    touch "$out"
  ''
