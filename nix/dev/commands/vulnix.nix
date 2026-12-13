{ pkgs, ... }:
{
  name = "vulnix";
  usage = "[args...]";
  help = "check the runtime closures of all deployable services against NVD";
  tools = [
    pkgs.nix
    pkgs.vulnix
  ];
  text = ''
    mapfile -t packages < <(
      nix build --no-update-lock-file --no-link --print-out-paths \
        .#default .#garimpo-worker .#web
    )
    wait "$!"
    vulnix --closure --whitelist vulnix.toml "$@" "''${packages[@]}" "${pkgs.nodejs-slim_24}"
  '';
}
