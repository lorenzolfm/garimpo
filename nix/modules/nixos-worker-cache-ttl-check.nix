{
  self ? builtins.getFlake (toString ../..),
  nixpkgs ? self.inputs.nixpkgs,
  system ? builtins.currentSystem,
  pkgs ? import nixpkgs { inherit system; },
}:
let
  inherit (pkgs) lib;

  fakeWorker = pkgs.writeShellScriptBin "garimpo-worker" "";

  testCache = {
    url = "https://garimpo.test/cache/main";
    publicKey = "main:jsYxrjpZdCmsfLFTrbKjrm/CBUDPqjn007YXpaRKRhg=";
  };

  failedAssertions =
    eval: map (item: item.message) (builtins.filter (item: !item.assertion) eval.config.assertions);

  assertAllPassed =
    label: eval:
    let
      failures = failedAssertions eval;
    in
    assert lib.assertMsg (
      failures == [ ]
    ) "${label}: unexpected assertion failures: ${lib.concatStringsSep "; " failures}";
    eval;

  evalNixos =
    module:
    nixpkgs.lib.nixosSystem {
      system = null;
      inherit pkgs;
      modules = [
        self.nixosModules.garimpo-worker
        (
          { lib, ... }:
          {
            networking.hostName = "test-host";
            fileSystems."/" = {
              device = "/dev/null";
              fsType = "ext4";
            };
            boot.loader.grub.enable = false;
            system.stateVersion = lib.trivial.release;
          }
        )
        module
      ];
    };

  baseWorker = {
    enable = true;
    package = fakeWorker;
    serverUrl = "https://garimpo.test";
    tokenFile = "/run/secrets/garimpo-worker-token";
  };

  withCaches = assertAllPassed "nixos-worker-with-caches" (evalNixos {
    services.garimpo-worker = baseWorker // {
      caches = [ testCache ];
    };
  });

  withoutCaches = assertAllPassed "nixos-worker-without-caches" (evalNixos {
    services.garimpo-worker = baseWorker // {
      caches = [ ];
    };
  });

  explicitOverride = assertAllPassed "nixos-worker-explicit-override" (evalNixos {
    services.garimpo-worker = baseWorker // {
      caches = [ testCache ];
    };
    nix.settings = {
      narinfo-cache-negative-ttl = 60;
      fallback = false;
    };
  });

  withCachesSettings = withCaches.config.nix.settings;
  withoutCachesSettings = withoutCaches.config.nix.settings;
  explicitOverrideSettings = explicitOverride.config.nix.settings;
in
assert lib.assertMsg (
  withCachesSettings.narinfo-cache-negative-ttl == 0
) "expected non-empty caches to set narinfo-cache-negative-ttl = 0";
assert lib.assertMsg (
  withCachesSettings.fallback == true
) "expected non-empty caches to set fallback = true";
assert lib.assertMsg (
  !(withoutCachesSettings ? narinfo-cache-negative-ttl)
) "expected empty caches to omit narinfo-cache-negative-ttl";
assert lib.assertMsg (!(withoutCachesSettings ? fallback)) "expected empty caches to omit fallback";
assert lib.assertMsg (
  explicitOverrideSettings.narinfo-cache-negative-ttl == 60
) "expected explicit host narinfo-cache-negative-ttl to override lib.mkDefault";
assert lib.assertMsg (
  explicitOverrideSettings.fallback == false
) "expected explicit host fallback to override lib.mkDefault";
{
  withCaches = {
    inherit (withCachesSettings) narinfo-cache-negative-ttl fallback;
  };
  withoutCaches = {
    hasNarinfoCacheNegativeTtl = withoutCachesSettings ? narinfo-cache-negative-ttl;
    hasFallback = withoutCachesSettings ? fallback;
  };
  explicitOverride = {
    inherit (explicitOverrideSettings) narinfo-cache-negative-ttl fallback;
  };
}
