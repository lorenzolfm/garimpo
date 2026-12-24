{ pkgs }:
let
  version = "4.10.3";
in
pkgs.stdenvNoCC.mkDerivation {
  pname = "axe-core";
  inherit version;
  src = pkgs.fetchurl {
    url = "https://registry.npmjs.org/axe-core/-/axe-core-${version}.tgz";
    hash = "sha256-DytNfc330SGd+NGVmtaOVl9R0Uw/DYi7cc1Zq+uVYpI=";
  };
  dontConfigure = true;
  dontBuild = true;
  installPhase = ''
    install -Dm444 -t "$out" axe.min.js LICENSE
  '';
  meta = {
    description = "Accessibility checks that garimpo-analyst runs on the pages of a tour";
    license = pkgs.lib.licenses.mpl20;
  };
}
