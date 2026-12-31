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
            "readFiles": ["/workspace/.cargo/config.toml"],
            "fileContains": [
                {
                    "path": "/workspace/.cargo/config.toml",
                    "substring": "[source.crates-io]",
                }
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
