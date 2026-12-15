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
    mapfile -t closures < <(
      nix build --no-update-lock-file --no-link --print-out-paths .#serviceClosures
    )
    wait "$!"
    if [ "''${#closures[@]}" -ne 1 ]; then
      echo "dev vulnix: expected 1 output path for .#serviceClosures, got ''${#closures[@]}" >&2
      exit 1
    fi
    closure="''${closures[0]}"
    case "$closure" in
      ${builtins.storeDir}/*) ;;
      *)
        echo "dev vulnix: unexpected store path '$closure'" >&2
        exit 1
        ;;
    esac
    if [ ! -e "$closure" ]; then
      echo "dev vulnix: closure path does not exist: $closure" >&2
      exit 1
    fi
    vulnix --closure --whitelist vulnix.toml "$@" "$closure"
  '';
}
