import gzip
import io
import json
import os
import posixpath
import sys
import tarfile
import tomllib
import zlib
from collections import deque
from contextlib import contextmanager
from dataclasses import dataclass
from typing import Never

MAX_SYMLINK_HOPS = 40
MAX_TAR_PADDING_BYTES = 1024 * 1024
MAX_PATH_LENGTH = 4096
MAX_ARCHIVE_MEMBERS = 1024
MAX_LAYER_ENTRIES = 1_000_000
MAX_METADATA_BYTES = 16 * 1024 * 1024
MAX_RETAINED_BYTES = 64 * 1024 * 1024
MAX_READ_FILE_BYTES = 4 * 1024 * 1024


class VerificationError(Exception):
    pass


def fail(message: str) -> Never:
    raise VerificationError(message)


@dataclass(frozen=True, slots=True)
class Directory:
    mode: int


@dataclass(frozen=True, slots=True)
class RegularFile:
    mode: int
    layer: str
    path: str
    content: bytes | None


@dataclass(frozen=True, slots=True)
class Symlink:
    target: str


@dataclass(frozen=True, slots=True)
class Hardlink:
    target: str


Entry = Directory | RegularFile | Symlink
Layer = dict[str, Entry | Hardlink]
Rootfs = dict[str, Entry]


@dataclass(slots=True)
class ScanBudget:
    entries_left: int = MAX_LAYER_ENTRIES
    bytes_left: int = MAX_RETAINED_BYTES

    def retain(self, name: str, size: int) -> None:
        if not 0 <= size <= self.bytes_left:
            fail(f"{name} image exceeds metadata size limit")
        self.bytes_left -= size


class StrictTarInfo(tarfile.TarInfo):
    @classmethod
    def fromtarfile(cls, archive):
        # TarFile.next otherwise treats a damaged header after the first as end-of-archive.
        try:
            return super().fromtarfile(archive)
        except tarfile.EOFHeaderError:
            # Read through the gzip footer only when the scan reaches the end marker.
            padding = archive.fileobj.read(MAX_TAR_PADDING_BYTES + 1)
            if len(padding) > MAX_TAR_PADDING_BYTES or padding.strip(b"\0"):
                raise tarfile.ReadError("invalid tar padding") from None
            raise
        except tarfile.HeaderError as exc:
            raise tarfile.ReadError(str(exc)) from exc


@contextmanager
def open_tar(name: str, source: io.BufferedIOBase):
    try:
        with io.BufferedReader(source) as buffered:
            stream = (
                gzip.GzipFile(fileobj=buffered, mode="rb")
                if buffered.peek(2).startswith(b"\x1f\x8b")
                else buffered
            )
            with stream, tarfile.open(
                fileobj=stream, mode="r|*", stream=True, tarinfo=StrictTarInfo
            ) as archive:
                yield archive
    except (EOFError, OSError, tarfile.TarError, zlib.error) as exc:
        fail(f"{name} image tarball is invalid: {exc}")


def validate_archive_relpath(name: str, label: str, raw: str) -> str:
    if raw.startswith("/"):
        fail(f"{name} image {label} path must be relative: {raw}")
    if not raw or len(raw) > MAX_PATH_LENGTH or "\0" in raw or ".." in raw.split("/"):
        fail(f"{name} image {label} path escapes archive: {raw}")
    return posixpath.normpath(raw)


def normalize_layer_path(name: str, raw: str) -> str:
    if not raw or len(raw) > MAX_PATH_LENGTH or "\0" in raw or ".." in raw.split("/"):
        fail(f"{name} image layer entry escapes rootfs: {raw}")
    return posixpath.normpath("/" + raw.lstrip("/"))


def read_member(name: str, archive: tarfile.TarFile, member: tarfile.TarInfo) -> bytes:
    if not 0 <= member.size <= MAX_READ_FILE_BYTES:
        fail(f"{name} image inspected file exceeds size limit: {member.name}")
    with archive.extractfile(member) as stream:
        return stream.read()


def parse_layer_tar(
    name: str,
    layer: str,
    fileobj: io.BufferedIOBase,
    read_files: set[str],
    budget: ScanBudget,
) -> Layer:
    records: Layer = {}
    with open_tar(name, fileobj) as archive:
        for member in archive:
            if not budget.entries_left:
                fail(f"{name} image exceeds layer entry limit")
            budget.entries_left -= 1
            path = normalize_layer_path(name, member.name)
            if path in records:
                fail(f"{name} image duplicate layer entry: {path}")
            mode = member.mode & 0o7777
            if member.isdir():
                records[path] = Directory(mode)
            elif path == "/":
                fail(f"{name} image root is not a directory")
            elif member.issym():
                if not member.linkname or len(member.linkname) > MAX_PATH_LENGTH:
                    fail(f"{name} image invalid symlink: {path}")
                records[path] = Symlink(member.linkname)
            elif member.islnk():
                records[path] = Hardlink(normalize_layer_path(name, member.linkname))
            elif member.isreg():
                content = None
                if path in read_files:
                    budget.retain(name, member.size)
                    content = read_member(name, archive, member)
                records[path] = RegularFile(mode, layer, path, content)
            else:
                fail(f"{name} image unsupported layer entry: {path}")
    return records


def scan_archive(
    name: str,
    tarball_path: str,
    read_files: set[str],
    budget: ScanBudget,
) -> dict[str, bytes | Layer]:
    files: dict[str, bytes | Layer] = {}
    seen: set[str] = set()
    with open(tarball_path, "rb") as source, open_tar(name, source) as outer:
        for member in outer:
            if len(seen) >= MAX_ARCHIVE_MEMBERS:
                fail(f"{name} image exceeds archive member limit")
            path = validate_archive_relpath(name, "member", member.name)
            if path in seen:
                fail(f"{name} image duplicate archive entry: {path}")
            seen.add(path)
            if member.isdir():
                continue
            if not member.isreg():
                fail(f"{name} image expected regular archive member: {path}")
            with outer.extractfile(member) as stream:
                if path.endswith((".tar", ".tar.gz", ".tgz")) or (
                    not path.endswith(".json") and member.size > MAX_METADATA_BYTES
                ):
                    files[path] = parse_layer_tar(name, path, stream, read_files, budget)
                else:
                    if member.size > MAX_METADATA_BYTES:
                        fail(f"{name} image metadata exceeds size limit: {path}")
                    budget.retain(name, member.size)
                    files[path] = stream.read()
    return files


def read_file_from_layer(name: str, tarball_path: str, entry: RegularFile) -> bytes:
    with open(tarball_path, "rb") as source, open_tar(name, source) as outer:
        for member in outer:
            if validate_archive_relpath(name, "member", member.name) != entry.layer:
                continue
            with open_tar(name, outer.extractfile(member)) as archive:
                for inner in archive:
                    if normalize_layer_path(name, inner.name) == entry.path:
                        return read_member(name, archive, inner)
    fail(f"{name} image could not read {entry.path}")


def remove_subtree(rootfs: Rootfs, target: str, *, keep_directory: bool) -> None:
    if not keep_directory:
        assert target != "/"
        if not isinstance(rootfs.pop(target, None), Directory):
            return
    prefix = target.rstrip("/") + "/"
    for path in list(rootfs):
        if path != "/" and path.startswith(prefix):
            del rootfs[path]


def ensure_parent_dirs(name: str, rootfs: Rootfs, path: str) -> None:
    assert path.startswith("/")
    assert "/" in rootfs
    parent = posixpath.dirname(path)
    missing = []
    while parent not in rootfs:
        missing.append(parent)
        parent = posixpath.dirname(parent)
    if not isinstance(rootfs[parent], Directory):
        fail(f"{name} image parent is not a directory: {parent}")
    if path not in rootfs and len(rootfs) + len(missing) >= MAX_LAYER_ENTRIES:
        fail(f"{name} image exceeds rootfs entry limit")
    for directory in reversed(missing):
        rootfs[directory] = Directory(0o755)


def apply_layer(name: str, records: Layer, rootfs: Rootfs) -> None:
    # Whiteouts only affect lower layers, even when they follow a replacement in the tar.
    for path in records:
        parent, base = posixpath.split(path)
        if base == ".wh..wh..opq":
            remove_subtree(rootfs, parent, keep_directory=True)
        elif base.startswith(".wh."):
            victim = base.removeprefix(".wh.")
            if victim in ("", ".", ".."):
                fail(f"{name} image invalid whiteout: {path}")
            remove_subtree(rootfs, posixpath.join(parent, victim), keep_directory=False)

    for path, entry in records.items():
        if posixpath.basename(path).startswith(".wh."):
            continue
        ensure_parent_dirs(name, rootfs, path)
        if isinstance(entry, Hardlink):
            target = rootfs.get(entry.target)
            if entry.target == path or not isinstance(target, (RegularFile, Symlink)):
                fail(f"{name} image invalid hardlink: {path} -> {entry.target}")
            entry = target
        if isinstance(rootfs.get(path), Directory) and not isinstance(entry, Directory):
            remove_subtree(rootfs, path, keep_directory=True)
        rootfs[path] = entry


def resolve_in_rootfs(name: str, rootfs: Rootfs, raw_path: str) -> str | None:
    if not raw_path.startswith("/") or len(raw_path) > MAX_PATH_LENGTH:
        fail(f"{name} image expected absolute rootfs path: {raw_path}")
    queue = deque(raw_path.split("/"))
    current = "/"
    hops = 0
    while queue:
        part = queue.popleft()
        if not part or part == ".":
            continue
        if part == "..":
            if current == "/":
                label = "symlink" if hops else "path"
                fail(f"{name} image {label} escapes rootfs: {raw_path}")
            current = posixpath.dirname(current)
            continue

        candidate = posixpath.join(current, part)
        entry = rootfs.get(candidate)
        if isinstance(entry, Symlink):
            hops += 1
            if hops > MAX_SYMLINK_HOPS:
                fail(f"{name} image symlink chain exceeds {MAX_SYMLINK_HOPS} hops: {raw_path}")
            if entry.target.startswith("/"):
                current = "/"
            queue.extendleft(reversed(entry.target.split("/")))
        elif entry is None or (queue and not isinstance(entry, Directory)):
            return None
        else:
            current = candidate
    return current


def lookup(name: str, rootfs: Rootfs, path: str) -> Entry | None:
    resolved = resolve_in_rootfs(name, rootfs, path)
    return rootfs[resolved] if resolved is not None else None


def is_executable_file(entry: Entry | None) -> bool:
    return isinstance(entry, RegularFile) and (entry.mode & 0o100) != 0


def load_file_text(name: str, tarball_path: str, rootfs: Rootfs, raw_path: str) -> str:
    entry = lookup(name, rootfs, raw_path)
    if not isinstance(entry, RegularFile):
        fail(f"{name} image missing {raw_path}")
    data = entry.content
    if data is None:
        data = read_file_from_layer(name, tarball_path, entry)
    try:
        return data.decode("utf-8")
    except UnicodeDecodeError:
        fail(f"{name} image invalid UTF-8 in {raw_path}")


def check_config(name: str, spec: dict, config_obj: dict) -> dict[str, str]:
    cfg = config_obj.get("config")
    if not isinstance(cfg, dict):
        cfg = {}

    expected_user = spec["expectedUser"]
    user = cfg.get("User") or ""
    if user != expected_user:
        fail(f"expected {name} image default User {expected_user}, got: {user}")

    expected_workdir = spec.get("expectedWorkingDir")
    if expected_workdir is not None:
        workdir = cfg.get("WorkingDir") or ""
        if workdir != expected_workdir:
            fail(f"expected {name} image WorkingDir {expected_workdir}, got: {workdir}")

    expected_entrypoint = spec["expectedEntrypoint"]
    entrypoint = cfg.get("Entrypoint")
    if entrypoint is None:
        entrypoint = []
    if entrypoint != expected_entrypoint:
        rendered = json.dumps(entrypoint, separators=(",", ":"))
        fail(f"unexpected {name} image Entrypoint: {rendered}")

    env_list = cfg.get("Env")
    if not isinstance(env_list, list):
        fail(f"{name} image missing Env array")
    env_map: dict[str, str] = {}
    for item in env_list:
        if not isinstance(item, str) or "=" not in item or item.startswith("=") or "\0" in item:
            fail(f"{name} image invalid Env entry")
        key, value = item.split("=", 1)
        if key in env_map:
            fail(f"{name} image duplicate Env entry: {key}")
        env_map[key] = value

    for expected_env in spec.get("expectedEnv", []):
        key, value = expected_env.split("=", 1)
        if env_map.get(key) != value:
            fail(f"{name} image missing expected Env entry: {expected_env}")
    if not env_map.get("SERVICE_VERSION"):
        fail(f"{name} image missing non-empty SERVICE_VERSION Env entry")

    labels = cfg.get("Labels")
    for expected_label in (
        "org.opencontainers.image.revision",
        "org.opencontainers.image.source",
    ):
        val = labels.get(expected_label) if isinstance(labels, dict) else None
        if not isinstance(val, str) or len(val) == 0:
            fail(f"{name} image missing non-empty OCI label: {expected_label}")

    return env_map


def run_metadata_checks(
    name: str,
    tarball_path: str,
    checks: dict,
    env_map: dict[str, str],
    rootfs: Rootfs,
) -> None:
    for var_name in checks.get("requiredEnvVars", []):
        if not env_map.get(var_name):
            fail(f"{name} image missing {var_name} Env entry")

    required_tools = checks.get("requiredPathTools", [])
    if required_tools:
        path_dirs = env_map.get("PATH", "").split(":")
        if not all(directory.startswith("/") for directory in path_dirs):
            fail(f"{name} image PATH requires absolute directories")
        for tool in required_tools:
            if not any(
                is_executable_file(lookup(name, rootfs, posixpath.join(directory, tool)))
                for directory in path_dirs
            ):
                fail(f"{name} image PATH missing executable tool: {tool}")

    for file_spec in checks.get("requiredFiles", []):
        file_path = file_spec["path"]
        entry = lookup(name, rootfs, file_path)
        if not isinstance(entry, RegularFile):
            fail(f"{name} image missing {file_path}")
        if file_spec.get("writable", False) and (entry.mode & 0o200) == 0:
            fail(f"{name} image {file_path} is missing u+w mode bit")
        if file_spec.get("executable", False) and not is_executable_file(entry):
            fail(f"{name} image {file_path} is not executable")

    for contains_spec in checks.get("fileContains", []):
        file_path = contains_spec["path"]
        needle = contains_spec["substring"]
        text = load_file_text(name, tarball_path, rootfs, file_path)
        if needle not in text:
            fail(f"{name} image {file_path} does not configure {needle}")

    vendor_check = checks.get("cargoVendorCheck")
    if vendor_check is not None:
        env_var = vendor_check["envVar"]
        vendor_env = env_map.get(env_var)
        if not vendor_env:
            fail(f"{name} image missing {env_var} Env entry")
        text = load_file_text(name, tarball_path, rootfs, vendor_check["configPath"])
        check_cargo_vendor(name, rootfs, vendor_env, text)


def check_cargo_vendor(name: str, rootfs: Rootfs, vendor_env: str, text: str) -> None:
    try:
        sources = tomllib.loads(text)["source"]
        replacement = sources["crates-io"]["replace-with"]
        vendor_dir = sources[replacement]["directory"]
    except (tomllib.TOMLDecodeError, KeyError, TypeError):
        fail(f"{name} image .cargo/config.toml missing crates-io vendor configuration")
    if not isinstance(vendor_dir, str) or not vendor_dir.startswith("/"):
        fail(f"{name} image .cargo/config.toml missing absolute vendored crate directory")
    if (
        normalize_layer_path(name, vendor_dir) != vendor_dir
        or normalize_layer_path(name, vendor_env) != vendor_env
        or posixpath.commonpath([vendor_env, vendor_dir]) != vendor_env
    ):
        fail(f"{name} image vendor dir ({vendor_dir}) is outside {vendor_env}")

    resolved = resolve_in_rootfs(name, rootfs, vendor_dir)
    if resolved is None or not isinstance(rootfs[resolved], Directory):
        fail(f"{name} image missing vendored crate directory in rootfs: {vendor_dir}")
    prefix = resolved.rstrip("/") + "/"
    sample = min(
        (path for path in rootfs if path.startswith(prefix) and "/" not in path[len(prefix) :]),
        default=None,
    )
    if sample is None:
        fail(f"{name} image vendored crate directory is empty: {vendor_dir}")
    if not isinstance(lookup(name, rootfs, f"{sample}/Cargo.toml"), RegularFile):
        fail(f"{name} image vendored crate missing Cargo.toml in rootfs: {sample}")


def verify_image(spec: dict, tarball_path: str) -> None:
    name = spec["name"]
    if not os.path.isfile(tarball_path):
        fail(f"{name} image tarball not found: {tarball_path}")

    checks = spec.get("metadataChecks") or {}
    read_files: set[str] = set()
    for p in checks.get("readFiles", []):
        read_files.add(normalize_layer_path(name, p))
    for item in checks.get("fileContains", []):
        read_files.add(normalize_layer_path(name, item["path"]))
    vendor_check = checks.get("cargoVendorCheck")
    if vendor_check is not None:
        read_files.add(normalize_layer_path(name, vendor_check["configPath"]))

    budget = ScanBudget()
    files = scan_archive(name, tarball_path, read_files, budget)
    manifest_bytes = files.get("manifest.json")
    if not isinstance(manifest_bytes, bytes):
        fail(f"{name} image manifest.json is missing expected Config or Layers")
    try:
        manifest = json.loads(manifest_bytes.decode("utf-8"))
    except (ValueError, RecursionError):
        fail(f"{name} image manifest.json is missing expected Config or Layers")

    if (
        not isinstance(manifest, list)
        or len(manifest) != 1
        or not isinstance(manifest[0], dict)
    ):
        fail(f"{name} image manifest.json is missing expected Config or Layers")
    entry0 = manifest[0]
    config_rel = entry0.get("Config")
    layers = entry0.get("Layers")
    if (
        not isinstance(config_rel, str)
        or not config_rel
        or not isinstance(layers, list)
        or len(layers) == 0
        or len(layers) > MAX_ARCHIVE_MEMBERS
        or not all(isinstance(layer, str) and len(layer) > 0 for layer in layers)
    ):
        fail(f"{name} image manifest.json is missing expected Config or Layers")

    config_norm = validate_archive_relpath(name, "Config", config_rel)
    config_bytes = files.get(config_norm)
    if not isinstance(config_bytes, bytes):
        fail(f"{name} image Config file not found: {config_rel}")
    try:
        config_obj = json.loads(config_bytes.decode("utf-8"))
    except (ValueError, RecursionError):
        fail(f"{name} image Config file is not valid JSON: {config_rel}")
    if not isinstance(config_obj, dict):
        fail(f"{name} image Config file is not valid JSON: {config_rel}")

    env_map = check_config(name, spec, config_obj)

    rootfs: Rootfs = {"/": Directory(0o755)}
    applied_entries = 0
    for layer in layers:
        layer_norm = validate_archive_relpath(name, "layer", layer)
        records = files.get(layer_norm)
        if records is None:
            fail(f"{name} image layer tarball not found: {layer}")
        if isinstance(records, bytes):
            records = parse_layer_tar(name, layer_norm, io.BytesIO(records), read_files, budget)
            files[layer_norm] = records
        applied_entries += len(records)
        if applied_entries > MAX_LAYER_ENTRIES:
            fail(f"{name} image exceeds applied layer entry limit")
        apply_layer(name, records, rootfs)

    if spec.get("checkJobRun", False):
        if not is_executable_file(lookup(name, rootfs, "/bin/garimpo-job-run")):
            fail(f"{name} image missing executable /bin/garimpo-job-run")

    for required_dir in spec.get("checkedDirs", ["tmp"]):
        if not isinstance(rootfs.get("/" + required_dir.strip("/")), Directory):
            fail(f"{name} image missing required directory: {required_dir}")

    tmp_entry = rootfs.get("/tmp")
    tmp_mode = f"{tmp_entry.mode:o}" if isinstance(tmp_entry, Directory) else ""
    if tmp_mode != "1777":
        fail(f"expected {name} image /tmp mode 1777, got: {tmp_mode}")

    run_metadata_checks(name, tarball_path, checks, env_map, rootfs)


def main(argv: list[str]) -> int:
    if len(argv) != 3:
        sys.stderr.write("usage: verify-image-metadata.py <spec.json> <image.tar.gz>\n")
        return 2
    spec_path, tarball_path = argv[1], argv[2]
    try:
        with open(spec_path, "r", encoding="utf-8") as handle:
            spec = json.load(handle)
        verify_image(spec, tarball_path)
    except (VerificationError, OSError, json.JSONDecodeError) as exc:
        sys.stderr.write(f"{exc}\n")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
