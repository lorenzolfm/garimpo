{ pkgs, ... }:
{
  name = "npm-audit";
  usage = "[args...]";
  help = "check frontend/package-lock.json against npm security advisories";
  tools = [ pkgs.nodejs_24 ];
  text = ''
    npm --prefix frontend audit --package-lock-only "$@"
  '';
}
