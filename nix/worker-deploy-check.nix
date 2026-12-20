{
  pkgs,
  root,
}:
let
  inherit (pkgs) lib;
  cargoToml = builtins.fromTOML (builtins.readFile (root + "/Cargo.toml"));
  members = cargoToml.workspace.members;
  memberDirs = lib.unique (lib.optional (cargoToml ? package) "." ++ members);
  depPackageNames =
    attrs:
    lib.mapAttrsToList (
      name: spec: if builtins.isAttrs spec && spec ? package then spec.package else name
    ) attrs;
  tableDeps =
    table:
    let
      runtime = depPackageNames (table.dependencies or { });
      build = depPackageNames (table.build-dependencies or { });
    in
    runtime ++ build;
  readMember =
    member:
    let
      dir = if member == "." then root else root + "/${member}";
      manifest = builtins.fromTOML (builtins.readFile (dir + "/Cargo.toml"));
      targetDeps = builtins.concatMap tableDeps (builtins.attrValues (manifest.target or { }));
      depNames = tableDeps manifest ++ targetDeps;
    in
    {
      name = manifest.package.name;
      value = {
        inherit member;
        deps = lib.unique depNames;
      };
    };
  packagesByName = builtins.listToAttrs (map readMember memberDirs);
  step =
    visited: _:
    lib.unique (
      visited
      ++ builtins.concatMap (
        name: builtins.filter (dep: builtins.hasAttr dep packagesByName) packagesByName.${name}.deps
      ) visited
    );
  crateDirsOf =
    dir: package:
    let
      packages = builtins.foldl' step [ package ] memberDirs;
      crateDirs = lib.sort builtins.lessThan (map (name: packagesByName.${name}.member) packages);
    in
    assert lib.assertMsg (
      builtins.elem dir crateDirs && lib.all (crate: crate != "" && crate != ".") crateDirs
    ) "workerDeploy: invalid workspace crate directories for ${package}";
    crateDirs;
  workerCrateDirs = crateDirsOf "worker" "garimpo-worker";
  analystCrateDirs = crateDirsOf "analyst" "garimpo-analyst";
  ghStub = pkgs.writeShellScript "gh" ''
    set -euo pipefail
    if [ "''${1:-}" != "api" ]; then
      echo "unexpected gh subcommand: $*" >&2
      exit 2
    fi
    url="$2"
    shift 2
    jq_filter=""
    while [ "$#" -gt 0 ]; do
      case "$1" in
        --jq)
          jq_filter="$2"
          shift 2
          ;;
        *)
          echo "unexpected gh api arg: $1" >&2
          exit 2
          ;;
      esac
    done
    app_url="repos/lorenzolfm/garimpo/compare/$MOCK_APP_BASE...$GITHUB_SHA"
    worker_url="repos/lorenzolfm/garimpo/compare/$MOCK_WORKER_BASE...$GITHUB_SHA"
    analyst_url="repos/lorenzolfm/garimpo/compare/''${MOCK_ANALYST_BASE:-none}...$GITHUB_SHA"
    if [ -n "$jq_filter" ] && [ "$url" = "$app_url" ]; then
      payload="$MOCK_APP_JSON"
    elif [ -z "$jq_filter" ] && [ "$url" = "$worker_url" ]; then
      if [ "''${MOCK_WORKER_FAIL:-false}" = "true" ]; then
        exit 1
      fi
      payload="$MOCK_WORKER_JSON"
    elif [ -z "$jq_filter" ] && [ "$url" = "$analyst_url" ]; then
      payload="$MOCK_ANALYST_JSON"
    else
      echo "unexpected gh api url: $url (jq=$jq_filter)" >&2
      exit 1
    fi
    if [ -n "$jq_filter" ]; then
      jq -r "$jq_filter" <<<"$payload"
    else
      printf '%s\n' "$payload"
    fi
  '';
in
pkgs.runCommand "garimpo-worker-deploy-check"
  {
    nativeBuildInputs = [
      pkgs.bash
      pkgs.coreutils
      pkgs.gnugrep
      pkgs.gnused
      pkgs.jq
      pkgs.python3
    ];
    src = lib.fileset.toSource {
      inherit root;
      fileset = root + "/.github/workflows/ci.yml";
    };
  }
  ''
    set -euo pipefail

    work="$TMPDIR/work"
    mkdir -p "$work/bin" "$work/apps/garimpo"

    python3 - "$src/.github/workflows/ci.yml" "$work/compare.sh" <<'PY'
    import sys

    workflow_path, out_path = sys.argv[1], sys.argv[2]
    lines = open(workflow_path, encoding="utf-8").read().splitlines()

    workflow = "\n".join(lines)
    for name in ["worker", "analyst"]:
        output = "garimpo-%s: ''${{ steps.publish.outputs.garimpo-%s }}" % (name, name)
        if output not in workflow:
            raise SystemExit(f"publish job does not output garimpo-{name}")
        pin = f"apps/garimpo/{name}.yaml=$GARIMPO_{name.upper()}"
        if f'--pin "{pin}"' not in workflow:
            raise SystemExit(f"deploy job does not pin {pin}")

    step_idx = None
    for i, line in enumerate(lines):
        if line.strip() == "- name: Compare with the deployed commit":
            step_idx = i
            break
    if step_idx is None:
        raise SystemExit("missing Compare with the deployed commit step")

    run_idx = None
    for i in range(step_idx + 1, len(lines)):
        if lines[i].lstrip().startswith("- name:"):
            break
        if lines[i].strip() == "run: |":
            run_idx = i
            break
    if run_idx is None:
        raise SystemExit("Compare with the deployed commit step has no run: | block")

    run_indent = len(lines[run_idx]) - len(lines[run_idx].lstrip(" "))
    body = []
    body_indent = None
    for line in lines[run_idx + 1 :]:
        if line.strip() == "":
            body.append("")
            continue
        indent = len(line) - len(line.lstrip(" "))
        if indent <= run_indent:
            break
        if body_indent is None:
            body_indent = indent
        body.append(line[body_indent:])

    with open(out_path, "w", encoding="utf-8") as handle:
        handle.write("\n".join(body) + "\n")
    PY

    ln -s ${ghStub} "$work/bin/gh"

    sha_a="1111111111111111111111111111111111111111"
    sha_b="2222222222222222222222222222222222222222"
    sha_c="3333333333333333333333333333333333333333"
    sha_d="4444444444444444444444444444444444444444"
    digest_1="sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
    digest_2="sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"

    write_manifests() {
      local app_sha="$1" worker_img_tag="$2" worker_img_digest="$3"
      local worker_ref_tag="$4" worker_ref_digest="$5"
      cat > "$work/apps/garimpo/app.yaml" <<EOF
    spec:
      template:
        spec:
          containers:
            - name: garimpo
              image: ghcr.io/lorenzolfm/garimpo:$app_sha@$digest_1
            - name: garimpo-web
              image: ghcr.io/lorenzolfm/garimpo-web:$app_sha@$digest_2
    EOF
      cat > "$work/apps/garimpo/worker.yaml" <<EOF
    spec:
      template:
        spec:
          containers:
            - name: garimpo-worker
              image: ghcr.io/lorenzolfm/garimpo-worker:$worker_img_tag@$worker_img_digest
          volumes:
            - name: worker-image
              image:
                reference: ghcr.io/lorenzolfm/garimpo-worker:$worker_ref_tag@$worker_ref_digest
    EOF
    }

    assert_case_pins() {
      local label="$1"
      local app_sha="$2"
      local worker_img_tag="$3"
      local worker_img_digest="$4"
      local worker_ref_tag="$5"
      local worker_ref_digest="$6"
      local app_json="$7"
      local worker_json="$8"
      local worker_fail="$9"
      local expect_app="''${10}"
      local expect_worker="''${11}"

      write_manifests "$app_sha" "$worker_img_tag" "$worker_img_digest" \
        "$worker_ref_tag" "$worker_ref_digest"
      local out_file="$work/github-output"
      : > "$out_file"
      (
        cd "$work"
        PATH="$work/bin:$PATH" \
          GITHUB_REPOSITORY="lorenzolfm/garimpo" \
          GITHUB_SHA="$sha_c" \
          GITHUB_OUTPUT="$out_file" \
          MOCK_APP_BASE="$app_sha" \
          MOCK_WORKER_BASE="''${worker_img_tag#sha-}" \
          MOCK_APP_JSON="$app_json" \
          MOCK_WORKER_JSON="$worker_json" \
          MOCK_WORKER_FAIL="$worker_fail" \
          bash "$work/compare.sh"
      )
      local got_app got_worker got_analyst
      got_app="$(sed -nE 's/^deploy_app=(.*)$/\1/p' "$out_file")"
      got_worker="$(sed -nE 's/^deploy_worker=(.*)$/\1/p' "$out_file")"
      if [ "$got_app" != "$expect_app" ] || [ "$got_worker" != "$expect_worker" ]; then
        echo "case $label failed: expected app=$expect_app worker=$expect_worker," \
          "got app=$got_app worker=$got_worker" >&2
        exit 1
      fi
      got_analyst="$(sed -nE 's/^deploy_analyst=(.*)$/\1/p' "$out_file")"
      if [ "$got_analyst" != false ]; then
        echo "case $label failed: no analyst.yaml, but got analyst=$got_analyst" >&2
        exit 1
      fi
    }

    assert_case() {
      local label="$1"
      local app_sha="$2"
      local worker_img_sha="$3"
      local worker_ref_sha="$4"
      local app_json="$5"
      local worker_json="$6"
      local worker_fail="$7"
      local expect_app="$8"
      local expect_worker="$9"
      assert_case_pins "$label" "$app_sha" "$worker_img_sha" "$digest_1" \
        "$worker_ref_sha" "$digest_1" "$app_json" "$worker_json" "$worker_fail" \
        "$expect_app" "$expect_worker"
    }

    ahead_json() {
      local path="$1"
      jq -nc --arg p "$path" '{status: "ahead", total_commits: 1, files: [{filename: $p}]}'
    }

    app_ahead='{"status":"ahead","total_commits":1,"files":[]}'
    app_identical='{"status":"identical","total_commits":0,"files":[]}'
    app_behind='{"status":"behind","total_commits":0,"files":[]}'

    for crate_dir in ${lib.escapeShellArgs workerCrateDirs}; do
      assert_case "crate-$crate_dir" "$sha_b" "$sha_b" "$sha_b" \
        "$app_ahead" "$(ahead_json "$crate_dir/src/lib.rs")" false true true
    done

    for build_input in \
      proto/garimpo/v1/worker.proto \
      Cargo.toml \
      Cargo.lock \
      rust-toolchain.toml \
      flake.nix \
      flake.lock \
      nix/worker-image.nix \
      .cargo/config.toml; do
      assert_case "input-$build_input" "$sha_b" "$sha_b" "$sha_b" \
        "$app_ahead" "$(ahead_json "$build_input")" false true true
    done

    for non_worker in \
      frontend/src/App.svelte \
      src/main.rs \
      handlers/src/grpc/ci.rs \
      database/src/queries/ci_runs.rs \
      docs/worker.md \
      AGENTS.md; do
      assert_case "non-worker-$non_worker" "$sha_b" "$sha_b" "$sha_b" \
        "$app_ahead" "$(ahead_json "$non_worker")" false true false
    done

    behind_worker_json="$(
      jq -nc '{
        status: "ahead",
        total_commits: 4,
        files: [
          {filename: "frontend/src/App.svelte"},
          {filename: "worker/src/job.rs"}
        ]
      }'
    )"
    assert_case "worker-behind-catches-up" "$sha_b" "$sha_a" "$sha_a" \
      "$app_ahead" "$behind_worker_json" false true true

    rename_json="$(
      jq -nc '{
        status: "ahead",
        total_commits: 1,
        files: [{filename: "docs/old.md", previous_filename: "worker/src/old.rs"}]
      }'
    )"
    assert_case "rename-from-worker" "$sha_b" "$sha_b" "$sha_b" \
      "$app_ahead" "$rename_json" false true true

    many_files="$(
      jq -nc '[range(0; 300) | {filename: "frontend/f\(. ).ts"}]
        | {status: "ahead", total_commits: 2, files: .}'
    )"
    assert_case "truncated-300-files" "$sha_b" "$sha_a" "$sha_a" \
      "$app_ahead" "$many_files" false true true

    assert_case "truncated-commits" "$sha_b" "$sha_a" "$sha_a" \
      "$app_ahead" '{"status":"ahead","total_commits":251,"files":[{"filename":"frontend/a.ts"}]}' \
      false true true

    assert_case "missing-files-array" "$sha_b" "$sha_a" "$sha_a" \
      "$app_ahead" '{"status":"ahead","total_commits":1}' false true true

    assert_case "compare-api-error" "$sha_b" "$sha_a" "$sha_a" \
      "$app_ahead" '{}' true true true

    assert_case "drifted-worker-pins" "$sha_b" "$sha_a" "$sha_b" \
      "$app_ahead" '{}' false true true

    assert_case "app-behind-skips-both" "$sha_b" "$sha_a" "$sha_a" \
      "$app_behind" "$(ahead_json worker/src/agent.rs)" false false false

    assert_case "app-identical-worker-catches-up" "$sha_c" "$sha_a" "$sha_a" \
      "$app_identical" "$(ahead_json worker/src/agent.rs)" false false true

    assert_case "worker-already-identical" "$sha_b" "$sha_c" "$sha_c" \
      "$app_ahead" '{"status":"identical","total_commits":0,"files":[]}' false true false

    assert_case "worker-behind" "$sha_b" "$sha_c" "$sha_c" \
      "$app_ahead" '{"status":"behind","total_commits":0,"files":[]}' false true false

    assert_case "worker-diverged" "$sha_b" "$sha_a" "$sha_a" \
      "$app_ahead" '{"status":"diverged","total_commits":1,"files":[]}' false true true

    assert_case "malformed-file-entry" "$sha_b" "$sha_a" "$sha_a" \
      "$app_ahead" '{"status":"ahead","total_commits":1,"files":[{}]}' false true true

    assert_case "invalid-compare-json" "$sha_b" "$sha_a" "$sha_a" \
      "$app_ahead" 'not-json' false true true

    assert_case_pins "sha-prefix-non-worker" "$sha_b" "sha-$sha_b" "$digest_1" \
      "sha-$sha_b" "$digest_1" "$app_ahead" "$(ahead_json frontend/src/App.svelte)" false true false

    assert_case_pins "non-commit-tag" "$sha_b" "latest" "$digest_1" \
      "latest" "$digest_1" "$app_ahead" '{}' false true true

    assert_case_pins "drifted-worker-digests" "$sha_b" "$sha_b" "$digest_1" \
      "$sha_b" "$digest_2" "$app_ahead" '{}' false true true

    run_analyst_case() {
      local app_json="$1" analyst_json="$2"
      : > "$work/analyst-output"
      (
        cd "$work"
        PATH="$work/bin:$PATH" \
          GITHUB_REPOSITORY="lorenzolfm/garimpo" \
          GITHUB_SHA="$sha_c" \
          GITHUB_OUTPUT="$work/analyst-output" \
          MOCK_APP_BASE="$sha_b" \
          MOCK_WORKER_BASE="$sha_a" \
          MOCK_ANALYST_BASE="$sha_d" \
          MOCK_APP_JSON="$app_json" \
          MOCK_WORKER_JSON='{"status":"identical","total_commits":0,"files":[]}' \
          MOCK_ANALYST_JSON="$analyst_json" \
          bash "$work/compare.sh"
      )
    }

    assert_analyst_case() {
      local label="$1" app_json="$2" analyst_json="$3" expect="$4" got
      run_analyst_case "$app_json" "$analyst_json"
      got="$(sed -nE 's/^deploy_(worker|analyst)=(.*)$/\1=\2/p' "$work/analyst-output")"
      if [ "$got" != "worker=false"$'\n'"analyst=$expect" ]; then
        echo "case analyst-$label failed: expected only analyst=$expect, got: $got" >&2
        exit 1
      fi
    }

    write_manifests "$sha_b" "$sha_a" "$digest_1" "$sha_a" "$digest_1"
    analyst_manifest="$work/apps/garimpo/analyst.yaml"
    printf '      image: ghcr.io/lorenzolfm/garimpo-analyst:%s@%s\n' "$sha_d" "$digest_1" \
      > "$analyst_manifest"

    for crate_dir in ${lib.escapeShellArgs analystCrateDirs}; do
      assert_analyst_case "crate-$crate_dir" "$app_ahead" \
        "$(ahead_json "$crate_dir/src/lib.rs")" true
    done

    for build_input in \
      proto/garimpo/v1/analyses.proto \
      Cargo.toml \
      Cargo.lock \
      rust-toolchain.toml \
      flake.nix \
      flake.lock \
      nix/analyst-image.nix \
      .cargo/config.toml; do
      assert_analyst_case "input-$build_input" "$app_ahead" "$(ahead_json "$build_input")" true
    done

    for non_analyst in \
      worker/src/agent.rs \
      nix/worker-image.nix \
      features/src/analyses.rs \
      docs/analyst.md \
      prototypes/shared-ci/flake.nix \
      worker/Cargo.toml; do
      assert_analyst_case "non-analyst-$non_analyst" "$app_ahead" \
        "$(ahead_json "$non_analyst")" false
    done

    assert_analyst_case "app-behind" "$app_behind" "$(ahead_json analyst/src/lib.rs)" false
    assert_analyst_case "invalid-compare-json" "$app_ahead" not-json true

    echo 'kind: Deployment' > "$analyst_manifest"
    if run_analyst_case "$app_ahead" '{}' 2> "$work/no-pin"; then
      echo "case analyst-no-pin passed without a pin in analyst.yaml" >&2
      exit 1
    fi
    grep --quiet 'analyst.yaml does not pin garimpo-analyst' "$work/no-pin"

    touch "$out"
  ''
