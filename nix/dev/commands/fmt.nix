{
  pkgs,
  toolchain,
  lineWidth,
  webPrettier,
  ...
}:
let
  rustfmt = pkgs.writeShellScript "rustfmt" ''
    ${toolchain}/bin/rustfmt "$@" || exit
  '';
in
{
  name = "fmt";
  usage = "[--check]";
  help = "format rust, nix, proto and frontend, and check line width; --check changes nothing";
  tools = [
    toolchain
    pkgs.buf
    pkgs.diffutils
    pkgs.git
    pkgs.nixfmt
    lineWidth
    webPrettier
  ];
  text = ''
    case "$#:$*" in
      0:)
        check=()
        proto=(--write)
        prettier=(--write)
        ;;
      1:--check)
        check=(--check)
        proto=(--diff --exit-code)
        prettier=(--check)
        ;;
      *)
        echo "usage: dev fmt [--check]" >&2
        exit 2
        ;;
    esac

    existing_files() {
      local -n existing="$1"
      shift
      existing=()
      local file
      while IFS= read -r -d "" file; do
        if [ -e "$file" ]; then
          existing+=("$file")
        fi
      done < <(git ls-files -z --cached --others --exclude-standard -- "$@")
      wait "$!"
      if [ "''${#existing[@]}" -eq 0 ]; then
        echo "dev fmt: git lists no file under ''${*:-the tree}" >&2
        exit 1
      fi
    }

    RUSTFMT=${rustfmt} cargo fmt --all "''${check[@]}"

    declare -a nix_files
    existing_files nix_files '*.nix'
    nixfmt "''${check[@]}" -- "''${nix_files[@]}"

    buf format "''${proto[@]}"

    (
      cd frontend
      garimpo-prettier "''${prettier[@]}" .
    )

    declare -a tracked_files
    existing_files tracked_files \
      ':(exclude)README.md' \
      ':(exclude)docs' \
      ':(exclude)examples/loops/recordings' \
      ':(exclude)fuzz/corpus' \
      ':(exclude)frontend/package-lock.json' \
      ':(exclude)prototypes' \
      ':(exclude)scripts' \
      ':(exclude)site'
    line-width "''${tracked_files[@]}"
  '';
}
