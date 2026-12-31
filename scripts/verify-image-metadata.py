import io
import json
import os
import posixpath
import re
import sys
import tarfile
from dataclasses import dataclass

MAX_SYMLINK_HOPS = 40
MAX_METADATA_BYTES = 16 * 1024 * 1024
MAX_READ_FILE_BYTES = 4 * 1024 * 1024


class VerificationError(Exception):
    pass


@dataclass
class VirtualEntry:
    kind: str
    mode: int
    linkname: str = ""
    size: int = 0
    layer_path: str = ""
    member_path: str = ""


@dataclass
class LayerRecord:
    path: str
    kind: str
    mode: int
    linkname: str = ""
    size: int = 0
    content: bytes | None = None


def fail(message: str) -> None:
    raise VerificationError(message)


def normalize_outer_path(raw: str) -> str | None:
    if not raw or raw.startswith("/"):
        return None
    parts: list[str] = []
    for part in raw.split("/"):
        if not part or part == ".":
            continue
        if part == "..":
            if not parts:
                return None
            parts.pop()
        else:
            parts.append(part)
    if not parts:
        return None
    return "/".join(parts)


def validate_archive_relpath(name: str, label: str, raw: str) -> str:
    if raw.startswith("/"):
        fail(f"{name} image {label} path must be relative: {raw}")
    norm = normalize_outer_path(raw)
    if norm is None:
        fail(f"{name} image {label} path escapes archive: {raw}")
    return norm


def normalize_layer_path(name: str, raw: str) -> str:
    cleaned = raw.lstrip("/")
    parts: list[str] = []
    for part in cleaned.split("/"):
        if not part or part == ".":
            continue
        if part == "..":
            fail(f"{name} image layer entry escapes rootfs: {raw}")
        parts.append(part)
    if not parts:
        return "/"
    return "/" + "/".join(parts)


def member_kind(member: tarfile.TarInfo) -> str:
    if member.isdir():
        return "dir"
    if member.issym():
        return "symlink"
    if member.islnk():
        return "hardlink"
    if member.isreg():
        return "file"
    return "other"


def parse_layer_tar(
    name: str,
    fileobj: io.BufferedIOBase,
    read_files: set[str],
) -> list[LayerRecord]:
    records: list[LayerRecord] = []
    try:
        with tarfile.open(fileobj=fileobj, mode="r|*") as layer_tar:
            for member in layer_tar:
                norm_path = normalize_layer_path(name, member.name)
                kind = member_kind(member)
                content: bytes | None = None
                if kind == "file" and norm_path in read_files:
                    if member.size > MAX_READ_FILE_BYTES:
                        fail(
                            f"{name} image inspected file exceeds size limit: {norm_path}"
                        )
                    extracted = layer_tar.extractfile(member)
                    if extracted is not None:
                        content = extracted.read()
                records.append(
                    LayerRecord(
                        path=norm_path,
                        kind=kind,
                        mode=member.mode & 0o7777,
                        linkname=member.linkname or "",
                        size=member.size,
                        content=content,
                    )
                )
    except tarfile.TarError as exc:
        fail(f"{name} image layer tarball is invalid: {exc}")
    return records


def looks_like_layer_tar(norm_path: str, size: int) -> bool:
    if norm_path.endswith((".tar", ".tar.gz", ".tgz")):
        return True
    if norm_path == "manifest.json" or norm_path.endswith(".json"):
        return False
    return size > MAX_METADATA_BYTES


def scan_archive(
    name: str,
    tarball_path: str,
    read_files: set[str],
) -> tuple[dict[str, str], dict[str, bytes], dict[str, list[LayerRecord]]]:
    outer_kinds: dict[str, str] = {}
    outer_blobs: dict[str, bytes] = {}
    layer_records: dict[str, list[LayerRecord]] = {}

    try:
        with tarfile.open(tarball_path, mode="r|*") as outer:
            for member in outer:
                norm = normalize_outer_path(member.name)
                if norm is None:
                    continue
                kind = member_kind(member)
                outer_kinds[norm] = kind
                if kind != "file":
                    outer_blobs.pop(norm, None)
                    layer_records.pop(norm, None)
                    continue
                stream = outer.extractfile(member)
                if stream is None:
                    continue
                if looks_like_layer_tar(norm, member.size):
                    outer_blobs.pop(norm, None)
                    layer_records[norm] = parse_layer_tar(name, stream, read_files)
                else:
                    layer_records.pop(norm, None)
                    outer_blobs[norm] = stream.read(MAX_METADATA_BYTES + 1)
    except (OSError, tarfile.TarError) as exc:
        fail(f"{name} image tarball is invalid: {exc}")

    return outer_kinds, outer_blobs, layer_records


def read_file_from_layer(
    name: str,
    tarball_path: str,
    target_layer: str,
    target_member_path: str,
) -> bytes | None:
    try:
        with tarfile.open(tarball_path, mode="r|*") as outer:
            for member in outer:
                norm = normalize_outer_path(member.name)
                if norm != target_layer or not member.isreg():
                    continue
                stream = outer.extractfile(member)
                if stream is None:
                    return None
                with tarfile.open(fileobj=stream, mode="r|*") as layer_tar:
                    found: bytes | None = None
                    for inner in layer_tar:
                        if not inner.isreg():
                            continue
                        if normalize_layer_path(name, inner.name) == target_member_path:
                            if inner.size > MAX_READ_FILE_BYTES:
                                fail(
                                    f"{name} image inspected file exceeds size limit: "
                                    f"{target_member_path}"
                                )
                            extracted = layer_tar.extractfile(inner)
                            if extracted is not None:
                                found = extracted.read()
                    return found
    except (OSError, tarfile.TarError) as exc:
        fail(f"{name} image targeted file read failed: {exc}")
    return None


def remove_subtree(
    rootfs: dict[str, VirtualEntry],
    file_contents: dict[str, bytes],
    target: str,
) -> None:
    prefix = "/" if target == "/" else target + "/"
    to_remove = [
        path
        for path in rootfs
        if (target != "/" and path == target) or (path != "/" and path.startswith(prefix))
    ]
    for path in to_remove:
        rootfs.pop(path, None)
        file_contents.pop(path, None)


def remove_children(
    rootfs: dict[str, VirtualEntry],
    file_contents: dict[str, bytes],
    dir_path: str,
) -> None:
    prefix = "/" if dir_path == "/" else dir_path + "/"
    to_remove = [path for path in rootfs if path != "/" and path.startswith(prefix)]
    for path in to_remove:
        rootfs.pop(path, None)
        file_contents.pop(path, None)


def ensure_parent_dirs(rootfs: dict[str, VirtualEntry], path: str) -> None:
    if path == "/":
        return
    parts = path.strip("/").split("/")[:-1]
    cur = ""
    for part in parts:
        cur = f"{cur}/{part}"
        if cur not in rootfs:
            rootfs[cur] = VirtualEntry(kind="dir", mode=0o755)


def apply_layer(
    name: str,
    layer_norm: str,
    records: list[LayerRecord],
    rootfs: dict[str, VirtualEntry],
    file_contents: dict[str, bytes],
) -> None:
    regular_records: list[LayerRecord] = []

    for rec in records:
        if rec.path == "/":
            regular_records.append(rec)
            continue
        parent = posixpath.dirname(rec.path)
        base = posixpath.basename(rec.path)
        if base == ".wh..wh..opq":
            remove_children(rootfs, file_contents, parent)
            continue
        if base.startswith(".wh."):
            victim_name = base[len(".wh.") :]
            if victim_name:
                victim = posixpath.join(parent, victim_name)
                remove_subtree(rootfs, file_contents, victim)
            continue
        regular_records.append(rec)

    for rec in regular_records:
        if rec.path == "/":
            rootfs["/"] = VirtualEntry(
                kind="dir",
                mode=rec.mode,
                layer_path=layer_norm,
                member_path="/",
            )
            continue

        ensure_parent_dirs(rootfs, rec.path)
        existing = rootfs.get(rec.path)
        if existing is not None and existing.kind == "dir" and rec.kind != "dir":
            remove_children(rootfs, file_contents, rec.path)

        if rec.kind == "hardlink":
            target_path = normalize_layer_path(name, rec.linkname)
            target_entry = rootfs.get(target_path)
            if target_entry is not None:
                rootfs[rec.path] = VirtualEntry(
                    kind=target_entry.kind,
                    mode=target_entry.mode,
                    linkname=target_entry.linkname,
                    size=target_entry.size,
                    layer_path=target_entry.layer_path,
                    member_path=target_entry.member_path,
                )
                if target_path in file_contents:
                    file_contents[rec.path] = file_contents[target_path]
                else:
                    file_contents.pop(rec.path, None)
            else:
                rootfs[rec.path] = VirtualEntry(
                    kind="file",
                    mode=rec.mode,
                    size=rec.size,
                    layer_path=layer_norm,
                    member_path=rec.path,
                )
            continue

        rootfs[rec.path] = VirtualEntry(
            kind=rec.kind,
            mode=rec.mode,
            linkname=rec.linkname,
            size=rec.size,
            layer_path=layer_norm,
            member_path=rec.path,
        )
        if rec.kind == "file":
            if rec.content is not None:
                file_contents[rec.path] = rec.content
            else:
                file_contents.pop(rec.path, None)
        else:
            file_contents.pop(rec.path, None)


def resolve_in_rootfs(
    name: str,
    rootfs: dict[str, VirtualEntry],
    raw_path: str,
) -> str:
    if not raw_path:
        fail(f"{name} image resolve_in_rootfs requires one non-empty path")

    initial_parts: list[str] = []
    for part in raw_path.split("/"):
        if not part or part == ".":
            continue
        if part == "..":
            if not initial_parts:
                fail(f"{name} image path escapes rootfs: {raw_path}")
            initial_parts.pop()
        else:
            initial_parts.append(part)

    queue: list[tuple[str, str | None]] = [(part, None) for part in initial_parts]
    stack: list[str] = []
    hops = 0

    while queue:
        part, from_target = queue.pop(0)
        if not part or part == ".":
            continue
        if part == "..":
            if not stack:
                if from_target is not None:
                    fail(f"{name} image symlink escapes rootfs: {raw_path} -> {from_target}")
                fail(f"{name} image path escapes rootfs: {raw_path}")
            stack.pop()
            continue

        stack.append(part)
        cur_path = "/" + "/".join(stack)
        entry = rootfs.get(cur_path)
        if entry is not None and entry.kind == "symlink":
            hops += 1
            if hops > MAX_SYMLINK_HOPS:
                fail(f"{name} image symlink chain exceeds {MAX_SYMLINK_HOPS} hops: {raw_path}")
            target = entry.linkname
            if target.startswith("/"):
                stack = []
            else:
                stack.pop()
            target_parts = [(seg, target) for seg in target.split("/") if seg and seg != "."]
            queue = target_parts + queue

    if not stack:
        return "/"
    return "/" + "/".join(stack)


def is_executable_file(entry: VirtualEntry | None) -> bool:
    return entry is not None and entry.kind == "file" and (entry.mode & 0o100) != 0


def is_writable_file(entry: VirtualEntry | None) -> bool:
    return entry is not None and entry.kind == "file" and (entry.mode & 0o200) != 0


def load_file_text(
    name: str,
    tarball_path: str,
    rootfs: dict[str, VirtualEntry],
    file_contents: dict[str, bytes],
    raw_path: str,
) -> str:
    resolved = resolve_in_rootfs(name, rootfs, raw_path)
    entry = rootfs.get(resolved)
    if entry is None or entry.kind != "file":
        fail(f"{name} image missing {raw_path}")
    data = file_contents.get(resolved)
    if data is None:
        data = read_file_from_layer(name, tarball_path, entry.layer_path, entry.member_path)
        if data is None:
            fail(f"{name} image could not read {raw_path}")
        file_contents[resolved] = data
    return data.decode("utf-8", errors="replace")


def direct_children(rootfs: dict[str, VirtualEntry], dir_path: str) -> list[str]:
    prefix = "/" if dir_path == "/" else dir_path + "/"
    children: list[str] = []
    for path in rootfs:
        if path == "/" or not path.startswith(prefix):
            continue
        rest = path[len(prefix) :]
        if "/" not in rest:
            children.append(path)
    children.sort()
    return children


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
    for expected_env in spec.get("expectedEnv", []):
        if not isinstance(env_list, list) or expected_env not in env_list:
            fail(f"{name} image missing expected Env entry: {expected_env}")

    has_service_version = isinstance(env_list, list) and any(
        isinstance(item, str) and item.startswith("SERVICE_VERSION=") and len(item) > 16
        for item in env_list
    )
    if not has_service_version:
        fail(f"{name} image missing non-empty SERVICE_VERSION Env entry")

    labels = cfg.get("Labels")
    for expected_label in (
        "org.opencontainers.image.revision",
        "org.opencontainers.image.source",
    ):
        val = labels.get(expected_label) if isinstance(labels, dict) else None
        if not isinstance(val, str) or len(val) == 0:
            fail(f"{name} image missing non-empty OCI label: {expected_label}")

    env_map: dict[str, str] = {}
    if isinstance(env_list, list):
        for item in env_list:
            if isinstance(item, str) and "=" in item:
                key, val = item.split("=", 1)
                if key not in env_map:
                    env_map[key] = val
    return env_map


def run_metadata_checks(
    name: str,
    tarball_path: str,
    checks: dict,
    env_map: dict[str, str],
    rootfs: dict[str, VirtualEntry],
    file_contents: dict[str, bytes],
) -> None:
    for var_name in checks.get("requiredEnvVars", []):
        if not env_map.get(var_name):
            fail(f"{name} image missing {var_name} Env entry")

    required_tools = checks.get("requiredPathTools", [])
    if required_tools:
        path_env = env_map.get("PATH", "")
        if not path_env:
            fail(f"{name} image missing PATH Env entry")
        path_dirs = [d for d in path_env.split(":") if d]
        for tool in required_tools:
            found = False
            for directory in path_dirs:
                raw_candidate = f"{directory.rstrip('/')}/{tool}"
                if not raw_candidate.startswith("/"):
                    raw_candidate = "/" + raw_candidate
                candidate = resolve_in_rootfs(name, rootfs, raw_candidate)
                if is_executable_file(rootfs.get(candidate)):
                    found = True
                    break
            if not found:
                fail(f"{name} image PATH missing executable tool: {tool}")

    for file_spec in checks.get("requiredFiles", []):
        file_path = file_spec["path"]
        resolved = resolve_in_rootfs(name, rootfs, file_path)
        entry = rootfs.get(resolved)
        if entry is None or entry.kind != "file":
            fail(f"{name} image missing {file_path}")
        if file_spec.get("writable", False) and not is_writable_file(entry):
            fail(f"{name} image {file_path} is missing u+w mode bit")
        if file_spec.get("executable", False) and not is_executable_file(entry):
            fail(f"{name} image {file_path} is not executable")

    for contains_spec in checks.get("fileContains", []):
        file_path = contains_spec["path"]
        needle = contains_spec["substring"]
        text = load_file_text(name, tarball_path, rootfs, file_contents, file_path)
        if needle not in text:
            fail(f"{name} image {file_path} does not configure {needle}")

    vendor_check = checks.get("cargoVendorCheck")
    if vendor_check is not None:
        config_path = vendor_check["configPath"]
        env_var = vendor_check["envVar"]
        vendor_env = env_map.get(env_var, "")
        if not vendor_env:
            fail(f"{name} image missing {env_var} Env entry")
        text = load_file_text(name, tarball_path, rootfs, file_contents, config_path)
        match = re.search(r'^directory = "([^"]+)"$', text, flags=re.MULTILINE)
        if match is None or not match.group(1):
            fail(f"{name} image .cargo/config.toml missing vendored crate directory")
        vendor_dir = match.group(1)
        if vendor_dir != vendor_env and not vendor_dir.startswith(vendor_env + "/"):
            fail(f"{name} image vendor dir ({vendor_dir}) is outside {vendor_env}")
        resolved_vendor = resolve_in_rootfs(name, rootfs, vendor_dir)
        vendor_entry = rootfs.get(resolved_vendor)
        if vendor_entry is None or vendor_entry.kind != "dir":
            fail(
                f"{name} image missing vendored crate directory in rootfs: {vendor_dir}"
            )
        children = direct_children(rootfs, resolved_vendor)
        if not children:
            fail(f"{name} image vendored crate directory is empty: {vendor_dir}")
        sample_crate = children[0]
        resolved_crate = resolve_in_rootfs(name, rootfs, sample_crate)
        crate_toml = resolve_in_rootfs(name, rootfs, f"{resolved_crate}/Cargo.toml")
        crate_toml_entry = rootfs.get(crate_toml)
        if crate_toml_entry is None or crate_toml_entry.kind != "file":
            fail(
                f"{name} image vendored crate missing Cargo.toml in rootfs: {sample_crate}"
            )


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

    outer_kinds, outer_blobs, layer_records = scan_archive(name, tarball_path, read_files)

    if outer_kinds.get("manifest.json") != "file" or "manifest.json" not in outer_blobs:
        fail(f"{name} image manifest.json is missing expected Config or Layers")
    try:
        manifest = json.loads(outer_blobs["manifest.json"].decode("utf-8"))
    except (UnicodeDecodeError, json.JSONDecodeError):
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
        or not all(isinstance(layer, str) and len(layer) > 0 for layer in layers)
    ):
        fail(f"{name} image manifest.json is missing expected Config or Layers")

    config_norm = validate_archive_relpath(name, "Config", config_rel)
    if outer_kinds.get(config_norm) != "file" or config_norm not in outer_blobs:
        fail(f"{name} image Config file not found: {config_rel}")
    try:
        config_obj = json.loads(outer_blobs[config_norm].decode("utf-8"))
    except (UnicodeDecodeError, json.JSONDecodeError):
        fail(f"{name} image Config file is not valid JSON: {config_rel}")
    if not isinstance(config_obj, dict):
        fail(f"{name} image Config file is not valid JSON: {config_rel}")

    env_map = check_config(name, spec, config_obj)

    rootfs: dict[str, VirtualEntry] = {"/": VirtualEntry(kind="dir", mode=0o755)}
    file_contents: dict[str, bytes] = {}

    for layer in layers:
        layer_norm = validate_archive_relpath(name, "layer", layer)
        if outer_kinds.get(layer_norm) != "file":
            fail(f"{name} image layer tarball not found: {layer}")
        records = layer_records.get(layer_norm)
        if records is None:
            blob = outer_blobs.get(layer_norm)
            if blob is None:
                fail(f"{name} image layer tarball not found: {layer}")
            records = parse_layer_tar(name, io.BytesIO(blob), read_files)
        apply_layer(name, layer_norm, records, rootfs, file_contents)

    if spec.get("checkJobRun", False):
        resolved_bin_dir = resolve_in_rootfs(name, rootfs, "/bin")
        resolved_job_run = resolve_in_rootfs(
            name, rootfs, f"{resolved_bin_dir.rstrip('/')}/garimpo-job-run"
        )
        if not is_executable_file(rootfs.get(resolved_job_run)):
            fail(f"{name} image missing executable /bin/garimpo-job-run")

    for required_dir in spec.get("checkedDirs", ["tmp"]):
        dir_path = "/" + required_dir.strip("/")
        entry = rootfs.get(dir_path)
        if entry is None or entry.kind != "dir":
            fail(f"{name} image missing required directory: {required_dir}")

    tmp_entry = rootfs.get("/tmp")
    tmp_mode = f"{tmp_entry.mode:o}" if tmp_entry is not None else ""
    if tmp_mode != "1777":
        fail(f"expected {name} image /tmp mode 1777, got: {tmp_mode}")

    run_metadata_checks(name, tarball_path, checks, env_map, rootfs, file_contents)


def main(argv: list[str]) -> int:
    if len(argv) != 3:
        sys.stderr.write("usage: verify-image-metadata.py <spec.json> <image.tar.gz>\n")
        return 2
    spec_path, tarball_path = argv[1], argv[2]
    try:
        with open(spec_path, "r", encoding="utf-8") as handle:
            spec = json.load(handle)
        verify_image(spec, tarball_path)
    except VerificationError as exc:
        sys.stderr.write(f"{exc}\n")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
