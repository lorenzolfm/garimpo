{ pkgs, root }:
let
  script = root + "/scripts/check-sentinel-probes.py";
  probes = root + "/examples/sentinel-homelab.toml";
  cases = root + "/sentinel/tests/probes.toml";
in
pkgs.runCommand "garimpo-sentinel-probes"
  {
    nativeBuildInputs = [
      pkgs.grafana-loki
      pkgs.prometheus.cli
      pkgs.python3
    ];
  }
  ''
    python3 -I ${script} ${probes} ${cases}
    touch "$out"
  ''
