import bz2
import gzip
import io
import json
import os
import subprocess
import sys
import tarfile
import tempfile
import unittest

SCRIPT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "verify-image-metadata.py")

VENDOR_ROOT = "/nix/store/00000000000000000000000000000000-vendor"
ENTRYPOINT = "/nix/store/11111111111111111111111111111111-runner/bin/garimpo-job-run"
TOOLCHAIN_BIN = "/nix/store/22222222222222222222222222222222-tools/bin"


def make_layer_tar(entries: list[dict]) -> bytes:
    buf = io.BytesIO()
    with tarfile.open(fileobj=buf, mode="w:") as tf:
        for entry in entries:
            info = tarfile.TarInfo(name=entry["name"])
            kind = entry.get("kind", "file")
            info.mode = entry.get("mode", 0o755 if kind == "dir" else 0o644)
            if kind == "dir":
                info.type = tarfile.DIRTYPE
                tf.addfile(info)
            elif kind == "symlink":
                info.type = tarfile.SYMTYPE
                info.linkname = entry["linkname"]
                tf.addfile(info)
            elif kind == "hardlink":
                info.type = tarfile.LNKTYPE
                info.linkname = entry["linkname"]
                tf.addfile(info)
            else:
                data = entry.get("data", b"")
                info.type = tarfile.REGTYPE
                info.size = len(data)
                tf.addfile(info, io.BytesIO(data))
    return buf.getvalue()


def make_oci_tarball(
    path: str,
    config: dict,
    layers: list[tuple[str, bytes]],
    manifest_override: object | None = None,
    config_name: str = "config.json",
    extra_outer: list[dict] | None = None,
) -> None:
    manifest = (
        manifest_override
        if manifest_override is not None
        else [{"Config": config_name, "Layers": [name for name, _ in layers]}]
    )
    with tarfile.open(path, mode="w:gz") as tf:
        for layer_name, layer_bytes in layers:
            info = tarfile.TarInfo(name=layer_name)
            info.size = len(layer_bytes)
            info.mode = 0o644
            tf.addfile(info, io.BytesIO(layer_bytes))

        cfg_bytes = json.dumps(config).encode("utf-8")
        cfg_info = tarfile.TarInfo(name=config_name)
        cfg_info.size = len(cfg_bytes)
        cfg_info.mode = 0o644
        tf.addfile(cfg_info, io.BytesIO(cfg_bytes))

        manifest_bytes = json.dumps(manifest).encode("utf-8")
        m_info = tarfile.TarInfo(name="manifest.json")
        m_info.size = len(manifest_bytes)
        m_info.mode = 0o644
        tf.addfile(m_info, io.BytesIO(manifest_bytes))

        for item in extra_outer or []:
            info = tarfile.TarInfo(name=item["name"])
            if item.get("kind") == "symlink":
                info.type = tarfile.SYMTYPE
                info.linkname = item["linkname"]
                tf.addfile(info)
            else:
                data = item.get("data", b"")
                info.size = len(data)
                info.mode = item.get("mode", 0o644)
                tf.addfile(info, io.BytesIO(data))


def base_spec() -> dict:
    return {
        "name": "mutants",
        "expectedEntrypoint": [ENTRYPOINT],
        "expectedWorkingDir": "/workspace",
        "expectedUser": "65532:65532",
        "expectedEnv": [
            "CARGO_NET_OFFLINE=true",
            "RUST_BACKTRACE=1",
        ],
        "checkedDirs": ["data", "tmp", "workspace"],
        "checkJobRun": True,
        "metadataChecks": {
            "requiredEnvVars": ["PATH", "GARIMPO_CARGO_VENDOR"],
            "requiredPathTools": ["cargo", "cargo-mutants", "cargo-nextest", "protoc"],
            "requiredFiles": [
                {"path": f"/workspace/{p}", "writable": True}
                for p in [
                    "Cargo.toml",
                    "Cargo.lock",
                    "garimpo.toml",
                    "keytext/src/lib.rs",
                    ".cargo/config.toml",
                    ".cargo/mutants.toml",
                    ".config/nextest.toml",
                ]
            ],
            "cargoVendorCheck": {
                "configPath": "/workspace/.cargo/config.toml",
                "envVar": "GARIMPO_CARGO_VENDOR",
            },
        },
    }


def base_config() -> dict:
    return {
        "config": {
            "User": "65532:65532",
            "WorkingDir": "/workspace",
            "Entrypoint": [ENTRYPOINT],
            "Env": [
                f"PATH={TOOLCHAIN_BIN}:/bin",
                "SERVICE_VERSION=0123456789abcdef",
                "CARGO_NET_OFFLINE=true",
                "RUST_BACKTRACE=1",
                f"GARIMPO_CARGO_VENDOR={VENDOR_ROOT}",
            ],
            "Labels": {
                "org.opencontainers.image.revision": "0123456789abcdef",
                "org.opencontainers.image.source": "https://example.invalid/garimpo",
            },
        }
    }


def base_layer_entries() -> list[dict]:
    cargo_cfg = (
        '[source.crates-io]\nreplace-with = "vendored-sources"\n'
        f'[source.vendored-sources]\ndirectory = "{VENDOR_ROOT}/crates"\n'
    ).encode("utf-8")
    return [
        {"name": "data", "kind": "dir", "mode": 0o755},
        {"name": "tmp", "kind": "dir", "mode": 0o1777},
        {"name": "workspace", "kind": "dir", "mode": 0o755},
        {"name": ENTRYPOINT.lstrip("/"), "mode": 0o755, "data": b"#!/bin/sh\n"},
        {"name": "bin/garimpo-job-run", "kind": "symlink", "linkname": ENTRYPOINT},
        {"name": f"{TOOLCHAIN_BIN.lstrip('/')}/cargo", "mode": 0o755, "data": b"bin"},
        {
            "name": f"{TOOLCHAIN_BIN.lstrip('/')}/cargo-mutants",
            "mode": 0o755,
            "data": b"bin",
        },
        {
            "name": f"{TOOLCHAIN_BIN.lstrip('/')}/cargo-nextest",
            "mode": 0o755,
            "data": b"bin",
        },
        {
            "name": f"{TOOLCHAIN_BIN.lstrip('/')}/protoc-real",
            "mode": 0o755,
            "data": b"bin",
        },
        {
            "name": f"{TOOLCHAIN_BIN.lstrip('/')}/protoc",
            "kind": "symlink",
            "linkname": "protoc-real",
        },
        {"name": "workspace/Cargo.toml", "mode": 0o644, "data": b"[workspace]\n"},
        {"name": "workspace/Cargo.lock", "mode": 0o644, "data": b"version = 4\n"},
        {"name": "workspace/garimpo.toml", "mode": 0o644, "data": b"name = 'g'\n"},
        {"name": "workspace/keytext/src/lib.rs", "mode": 0o644, "data": b""},
        {"name": "workspace/.cargo/config.toml", "mode": 0o644, "data": cargo_cfg},
        {"name": "workspace/.cargo/mutants.toml", "mode": 0o644, "data": b""},
        {"name": "workspace/.config/nextest.toml", "mode": 0o644, "data": b""},
        {
            "name": f"{VENDOR_ROOT.lstrip('/')}/crates/sample-0.1.0/Cargo.toml",
            "mode": 0o644,
            "data": b"[package]\nname = 'sample'\n",
        },
    ]


class VerifyImageMetadataTests(unittest.TestCase):
    def run_verifier(
        self,
        spec: dict,
        config: dict,
        layers: list[tuple[str, bytes]],
        manifest_override: object | None = None,
        config_name: str = "config.json",
        extra_outer: list[dict] | None = None,
        truncate: int = 0,
    ) -> subprocess.CompletedProcess[str]:
        with tempfile.TemporaryDirectory() as td:
            spec_path = os.path.join(td, "spec.json")
            tar_path = os.path.join(td, "image.tar.gz")
            work_tmp = os.path.join(td, "work-tmp")
            os.mkdir(work_tmp)
            with open(spec_path, "w", encoding="utf-8") as handle:
                json.dump(spec, handle)
            make_oci_tarball(
                tar_path,
                config,
                layers,
                manifest_override=manifest_override,
                config_name=config_name,
                extra_outer=extra_outer,
            )
            if truncate:
                os.truncate(tar_path, os.path.getsize(tar_path) - truncate)
            env = dict(os.environ)
            env["TMPDIR"] = work_tmp
            proc = subprocess.run(
                [sys.executable, "-I", SCRIPT, spec_path, tar_path],
                cwd=work_tmp,
                env=env,
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(
                os.listdir(work_tmp),
                [],
                "metadata verifier must not write files to disk",
            )
            return proc

    def test_valid_mutants_image_passes_without_disk_writes(self) -> None:
        layer = make_layer_tar(base_layer_entries())
        proc = self.run_verifier(base_spec(), base_config(), [("layer0/layer.tar", layer)])
        self.assertEqual(proc.returncode, 0, proc.stderr)

    def test_rejects_missing_file(self) -> None:
        entries = [e for e in base_layer_entries() if e["name"] != "workspace/Cargo.toml"]
        proc = self.run_verifier(
            base_spec(), base_config(), [("layer0/layer.tar", make_layer_tar(entries))]
        )
        self.assertEqual(proc.returncode, 1)
        self.assertIn("missing /workspace/Cargo.toml", proc.stderr)

    def test_rejects_missing_writable_bit(self) -> None:
        entries = base_layer_entries()
        for e in entries:
            if e["name"] == "workspace/Cargo.toml":
                e["mode"] = 0o444
        proc = self.run_verifier(
            base_spec(), base_config(), [("layer0/layer.tar", make_layer_tar(entries))]
        )
        self.assertEqual(proc.returncode, 1)
        self.assertIn("missing u+w mode bit", proc.stderr)

    def test_rejects_non_executable_path_tool(self) -> None:
        entries = base_layer_entries()
        for e in entries:
            if e["name"].endswith("/cargo"):
                e["mode"] = 0o644
        proc = self.run_verifier(
            base_spec(), base_config(), [("layer0/layer.tar", make_layer_tar(entries))]
        )
        self.assertEqual(proc.returncode, 1)
        self.assertIn("PATH missing executable tool: cargo", proc.stderr)

    def test_rejects_non_executable_job_run(self) -> None:
        entries = base_layer_entries()
        for e in entries:
            if e["name"] == ENTRYPOINT.lstrip("/"):
                e["mode"] = 0o644
        proc = self.run_verifier(
            base_spec(), base_config(), [("layer0/layer.tar", make_layer_tar(entries))]
        )
        self.assertEqual(proc.returncode, 1)
        self.assertIn("missing executable /bin/garimpo-job-run", proc.stderr)

    def test_rejects_wrong_tmp_mode(self) -> None:
        entries = base_layer_entries()
        for e in entries:
            if e["name"] == "tmp":
                e["mode"] = 0o755
        proc = self.run_verifier(
            base_spec(), base_config(), [("layer0/layer.tar", make_layer_tar(entries))]
        )
        self.assertEqual(proc.returncode, 1)
        self.assertIn("expected mutants image /tmp mode 1777, got: 755", proc.stderr)

    def test_rejects_escaping_symlink(self) -> None:
        entries = base_layer_entries()
        for e in entries:
            if e["name"] == "bin/garimpo-job-run":
                e["linkname"] = "../../../../etc/passwd"
        proc = self.run_verifier(
            base_spec(), base_config(), [("layer0/layer.tar", make_layer_tar(entries))]
        )
        self.assertEqual(proc.returncode, 1)
        self.assertIn("symlink escapes rootfs", proc.stderr)

    def test_rejects_symlink_loop(self) -> None:
        entries = base_layer_entries()
        for e in entries:
            if e["name"] == "bin/garimpo-job-run":
                e["linkname"] = "/loop-a"
        entries.append({"name": "loop-a", "kind": "symlink", "linkname": "/loop-b"})
        entries.append({"name": "loop-b", "kind": "symlink", "linkname": "/loop-a"})
        proc = self.run_verifier(
            base_spec(), base_config(), [("layer0/layer.tar", make_layer_tar(entries))]
        )
        self.assertEqual(proc.returncode, 1)
        self.assertIn("symlink chain exceeds 40 hops", proc.stderr)

    def test_symlink_hop_boundary_40_passes_and_41_fails(self) -> None:
        def build_chain(hops: int) -> list[dict]:
            entries = base_layer_entries()
            for e in entries:
                if e["name"] == "bin/garimpo-job-run":
                    e["linkname"] = "/hop-1"
            for i in range(1, hops):
                entries.append(
                    {
                        "name": f"hop-{i}",
                        "kind": "symlink",
                        "linkname": f"/hop-{i + 1}",
                    }
                )
            entries.append(
                {
                    "name": f"hop-{hops}",
                    "kind": "symlink",
                    "linkname": ENTRYPOINT,
                }
            )
            return entries

        ok = self.run_verifier(
            base_spec(), base_config(), [("l0/layer.tar", make_layer_tar(build_chain(39)))]
        )
        self.assertEqual(ok.returncode, 0, ok.stderr)

        too_many = self.run_verifier(
            base_spec(), base_config(), [("l0/layer.tar", make_layer_tar(build_chain(40)))]
        )
        self.assertEqual(too_many.returncode, 1)
        self.assertIn("symlink chain exceeds 40 hops", too_many.stderr)

    def test_rejects_explicit_whiteout_deletion(self) -> None:
        l0 = make_layer_tar(base_layer_entries())
        l1 = make_layer_tar([{"name": "workspace/.wh.Cargo.toml", "data": b""}])
        proc = self.run_verifier(
            base_spec(),
            base_config(),
            [("l0/layer.tar", l0), ("l1/layer.tar", l1)],
        )
        self.assertEqual(proc.returncode, 1)
        self.assertIn("missing /workspace/Cargo.toml", proc.stderr)

    def test_rejects_explicit_directory_whiteout_deletion(self) -> None:
        l0 = make_layer_tar(base_layer_entries())
        l1 = make_layer_tar([{"name": "workspace/.wh.keytext", "data": b""}])
        proc = self.run_verifier(
            base_spec(),
            base_config(),
            [("l0/layer.tar", l0), ("l1/layer.tar", l1)],
        )
        self.assertEqual(proc.returncode, 1)
        self.assertIn("missing /workspace/keytext/src/lib.rs", proc.stderr)

    def test_rejects_opaque_whiteout_deletion(self) -> None:
        l0 = make_layer_tar(base_layer_entries())
        l1 = make_layer_tar([{"name": "workspace/.wh..wh..opq", "data": b""}])
        proc = self.run_verifier(
            base_spec(),
            base_config(),
            [("l0/layer.tar", l0), ("l1/layer.tar", l1)],
        )
        self.assertEqual(proc.returncode, 1)
        self.assertIn("missing /workspace/Cargo.toml", proc.stderr)

    def test_opaque_whiteout_preserves_same_layer_entries(self) -> None:
        l0 = make_layer_tar(base_layer_entries())
        recreated = [
            e for e in base_layer_entries() if e["name"].startswith("workspace/")
        ]
        recreated.append({"name": "workspace/.wh..wh..opq", "data": b""})
        l1 = make_layer_tar(recreated)
        proc = self.run_verifier(
            base_spec(),
            base_config(),
            [("l0/layer.tar", l0), ("l1/layer.tar", l1)],
        )
        self.assertEqual(proc.returncode, 0, proc.stderr)

    def test_symlinked_cargo_config_uses_targeted_fallback_read(self) -> None:
        entries = base_layer_entries()
        cfg_data = b""
        for e in entries:
            if e["name"] == "workspace/.cargo/config.toml":
                cfg_data = e["data"]
                e["kind"] = "symlink"
                e["linkname"] = "/alt/cargo-config.toml"
                e.pop("data", None)
        entries.append({"name": "alt/cargo-config.toml", "mode": 0o644, "data": cfg_data})
        proc = self.run_verifier(
            base_spec(), base_config(), [("l0/layer.tar", make_layer_tar(entries))]
        )
        self.assertEqual(proc.returncode, 0, proc.stderr)

    def test_hardlink_tool_in_layer_passes(self) -> None:
        entries = base_layer_entries()
        for e in entries:
            if e["name"].endswith("/cargo-nextest"):
                e["kind"] = "hardlink"
                e["linkname"] = f"{TOOLCHAIN_BIN.lstrip('/')}/cargo"
                e.pop("data", None)
        proc = self.run_verifier(
            base_spec(), base_config(), [("l0/layer.tar", make_layer_tar(entries))]
        )
        self.assertEqual(proc.returncode, 0, proc.stderr)

    def test_rejects_unresolved_hardlink_even_with_executable_mode(self) -> None:
        entries = base_layer_entries()
        cargo = next(e for e in entries if e["name"].endswith("/cargo"))
        for target in ("missing", "workspace", cargo["name"]):
            with self.subTest(target=target):
                cargo.update(kind="hardlink", linkname=target)
                proc = self.run_verifier(
                    base_spec(), base_config(), [("layer.tar", make_layer_tar(entries))]
                )
                self.assertEqual(proc.returncode, 1)
                self.assertIn("invalid hardlink", proc.stderr)

    def test_hardlink_preserves_original_file_after_replacement(self) -> None:
        entries = base_layer_entries()
        config = next(e for e in entries if e["name"] == "workspace/.cargo/config.toml")
        entries.insert(0, {"name": "original", "data": config.pop("data")})
        config.update(kind="hardlink", linkname="original")
        replacement = make_layer_tar([{"name": "original", "data": b"invalid"}])
        proc = self.run_verifier(
            base_spec(), base_config(),
            [("first.tar", make_layer_tar(entries)), ("second.tar", replacement)],
        )
        self.assertEqual(proc.returncode, 0, proc.stderr)

    def test_rejects_file_under_non_directory(self) -> None:
        entries = [{"name": "workspace/keytext"}, *base_layer_entries()]
        proc = self.run_verifier(
            base_spec(), base_config(), [("layer.tar", make_layer_tar(entries))]
        )
        self.assertEqual(proc.returncode, 1)
        self.assertIn("not a directory", proc.stderr)

    def test_symlink_must_traverse_existing_directories(self) -> None:
        entries = base_layer_entries()
        protoc = next(e for e in entries if e["name"].endswith("/protoc"))
        for target in ("missing/../protoc-real", "cargo/../protoc-real", "protoc-real/"):
            with self.subTest(target=target):
                protoc["linkname"] = target
                proc = self.run_verifier(
                    base_spec(), base_config(), [("layer.tar", make_layer_tar(entries))]
                )
                self.assertEqual(proc.returncode, 1)
                self.assertIn("PATH missing executable tool: protoc", proc.stderr)

    def test_job_run_shares_one_hop_limit_with_bin(self) -> None:
        entries = base_layer_entries()
        job = next(e for e in entries if e["name"] == "bin/garimpo-job-run")
        job["name"] = "tools/garimpo-job-run"
        for index in range(40):
            source = "bin" if index == 0 else f"dir{index}"
            target = "tools" if index == 39 else f"dir{index + 1}"
            entries.append({"name": source, "kind": "symlink", "linkname": target})
        proc = self.run_verifier(
            base_spec(), base_config(), [("layer.tar", make_layer_tar(entries))]
        )
        self.assertEqual(proc.returncode, 1)
        self.assertIn("symlink chain exceeds 40 hops", proc.stderr)

    def test_relative_path_is_not_root_relative(self) -> None:
        config = base_config()
        config["config"]["Env"][0] = f"PATH={TOOLCHAIN_BIN.lstrip('/')}"
        proc = self.run_verifier(
            base_spec(), config, [("layer.tar", make_layer_tar(base_layer_entries()))]
        )
        self.assertEqual(proc.returncode, 1)
        self.assertIn("PATH", proc.stderr)

    def test_rejects_conflicting_environment(self) -> None:
        config = base_config()
        config["config"]["Env"].append("CARGO_NET_OFFLINE=false")
        proc = self.run_verifier(
            base_spec(), config, [("layer.tar", make_layer_tar(base_layer_entries()))]
        )
        self.assertEqual(proc.returncode, 1)
        self.assertIn("duplicate Env entry: CARGO_NET_OFFLINE", proc.stderr)

    def test_requires_actual_crates_io_replacement(self) -> None:
        entries = base_layer_entries()
        config = next(e for e in entries if e["name"] == "workspace/.cargo/config.toml")
        original = config["data"]
        for data in (
            original.replace(b"[source.crates-io]", b"# [source.crates-io]"),
            original.replace(b"source.vendored-sources", b"source.unrelated"),
            original.replace(b"/crates", b"/../other/crates"),
        ):
            with self.subTest(data=data):
                config["data"] = data
                proc = self.run_verifier(
                    base_spec(), base_config(), [("layer.tar", make_layer_tar(entries))]
                )
                self.assertEqual(proc.returncode, 1)
                self.assertIn("vendor", proc.stderr)

    def test_rejects_ambiguous_archive_members(self) -> None:
        layer = make_layer_tar(base_layer_entries())
        for duplicate in ("./layer.tar", "./config.json"):
            with self.subTest(duplicate=duplicate):
                data = layer if duplicate.endswith(".tar") else json.dumps(base_config()).encode()
                proc = self.run_verifier(
                    base_spec(), base_config(), [("layer.tar", layer)],
                    extra_outer=[{"name": duplicate, "data": data}],
                )
                self.assertEqual(proc.returncode, 1)
                self.assertIn("duplicate archive entry", proc.stderr)

    def test_rejects_duplicate_layer_member(self) -> None:
        entries = base_layer_entries() + [{"name": "./workspace/Cargo.toml"}]
        proc = self.run_verifier(
            base_spec(), base_config(), [("layer.tar", make_layer_tar(entries))]
        )
        self.assertEqual(proc.returncode, 1)
        self.assertIn("duplicate layer entry", proc.stderr)

    def test_rejects_truncated_gzip_footer(self) -> None:
        layer = make_layer_tar(base_layer_entries())
        proc = self.run_verifier(base_spec(), base_config(), [("layer.tar", layer)], truncate=8)
        self.assertEqual(proc.returncode, 1)
        self.assertIn("tarball is invalid", proc.stderr)

    def test_rejects_corrupt_header_after_required_entries(self) -> None:
        entries = base_layer_entries() + [{"name": "last-member"}]
        layer = bytearray(make_layer_tar(entries))
        layer[layer.index(b"last-member")] ^= 1
        proc = self.run_verifier(base_spec(), base_config(), [("layer.tar", bytes(layer))])
        self.assertEqual(proc.returncode, 1)
        self.assertIn("tarball is invalid", proc.stderr)

    def test_compressed_layer_and_manifest_order(self) -> None:
        base = gzip.compress(make_layer_tar(base_layer_entries()))
        whiteout = make_layer_tar([{"name": "workspace/.wh.Cargo.toml"}])
        proc = self.run_verifier(
            base_spec(), base_config(), [("remove.tar", whiteout), ("base.tar.gz", base)],
            manifest_override=[{"Config": "config.json", "Layers": ["base.tar.gz", "remove.tar"]}],
        )
        self.assertEqual(proc.returncode, 1)
        self.assertIn("missing /workspace/Cargo.toml", proc.stderr)

    def test_repeated_reference_reapplies_the_same_layer(self) -> None:
        base = bz2.compress(make_layer_tar(base_layer_entries()))
        whiteout = make_layer_tar([{"name": "workspace/.wh.Cargo.toml"}])
        manifest = [{"Config": "config.json", "Layers": ["base", "remove.tar", "base"]}]
        proc = self.run_verifier(
            base_spec(), base_config(), [("base", base), ("remove.tar", whiteout)],
            manifest_override=manifest,
        )
        self.assertEqual(proc.returncode, 0, proc.stderr)

    def test_cargo_source_uses_toml_and_follows_vendor_symlink(self) -> None:
        entries = base_layer_entries()
        config = next(e for e in entries if e["name"] == "workspace/.cargo/config.toml")
        config["data"] = config["data"].replace(b"directory = ", b"directory=")
        sample = next(e for e in entries if e["name"].endswith("/sample-0.1.0/Cargo.toml"))
        sample["name"] = "registry/sample-0.1.0/Cargo.toml"
        entries.append({
            "name": f"{VENDOR_ROOT.lstrip('/')}/crates",
            "kind": "symlink",
            "linkname": "/registry",
        })
        proc = self.run_verifier(
            base_spec(), base_config(), [("layer.tar", make_layer_tar(entries))]
        )
        self.assertEqual(proc.returncode, 0, proc.stderr)

    def test_rejects_oversized_inspected_file(self) -> None:
        entries = base_layer_entries()
        config = next(e for e in entries if e["name"] == "workspace/.cargo/config.toml")
        config["data"] = config["data"].ljust(4 * 1024 * 1024 + 1)
        proc = self.run_verifier(
            base_spec(), base_config(), [("layer.tar", make_layer_tar(entries))]
        )
        self.assertEqual(proc.returncode, 1)
        self.assertIn("inspected file exceeds size limit", proc.stderr)

    def test_rejects_oversized_json_instead_of_parsing_a_prefix(self) -> None:
        config = base_config()
        config["padding"] = " " * (16 * 1024 * 1024)
        proc = self.run_verifier(
            base_spec(), config, [("layer.tar", make_layer_tar(base_layer_entries()))]
        )
        self.assertEqual(proc.returncode, 1)
        self.assertIn("metadata exceeds size limit", proc.stderr)

    def test_rejects_excess_archive_entries(self) -> None:
        proc = self.run_verifier(
            base_spec(), base_config(), [("layer.tar", make_layer_tar(base_layer_entries()))],
            extra_outer=[{"name": f"extra-{index}"} for index in range(1022)],
        )
        self.assertEqual(proc.returncode, 1)
        self.assertIn("exceeds archive member limit", proc.stderr)

    def test_file_contains_checks_final_layer_content(self) -> None:
        spec = base_spec()
        spec["metadataChecks"]["fileContains"] = [
            {"path": "/workspace/Cargo.toml", "substring": "[workspace]"}
        ]
        base = make_layer_tar(base_layer_entries())
        replacement = make_layer_tar([{"name": "workspace/Cargo.toml", "data": b""}])
        proc = self.run_verifier(
            spec, base_config(), [("base.tar", base), ("replacement.tar", replacement)]
        )
        self.assertEqual(proc.returncode, 1)
        self.assertIn("does not configure [workspace]", proc.stderr)

    def test_rejects_archive_escaping_layer_path(self) -> None:
        l0 = make_layer_tar(base_layer_entries())
        proc = self.run_verifier(
            base_spec(),
            base_config(),
            [("l0/layer.tar", l0)],
            manifest_override=[{"Config": "config.json", "Layers": ["../escape.tar"]}],
        )
        self.assertEqual(proc.returncode, 1)
        self.assertIn("layer path escapes archive", proc.stderr)


if __name__ == "__main__":
    unittest.main()
