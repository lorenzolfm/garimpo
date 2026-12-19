import json
import os
import struct
import subprocess
import sys

CLIENT_MAGIC = 0x390C9DEB
SERVER_MAGIC = 0x5452EECB
SERVE_VERSION = 0x205
QUERY_VALID_PATHS = 1


def words(*values):
    return struct.pack(f"<{len(values)}Q", *values)


def lock_path(store, path):
    encoded = words(len(path)) + path + bytes(-len(path) % 8)
    lock, substitute = 1, 0
    store.stdin.write(words(QUERY_VALID_PATHS, lock, substitute, 1) + encoded)
    store.stdin.flush()
    count = store.stdout.read(8)
    if count == words(0):
        return False
    if count != words(1) or store.stdout.read(len(encoded)) != encoded:
        raise RuntimeError("unexpected nix-store --serve reply")
    return True


def build_rooted(store, installable):
    for _ in range(2):
        path = subprocess.check_output([
            "nix", "build", "-L", "--no-update-lock-file", "--no-link",
            "--print-out-paths", installable,
        ]).strip()
        if not path or b"\n" in path:
            raise RuntimeError(f"expected a single output from {installable}")
        if lock_path(store, path):
            return os.fsdecode(path)
    raise RuntimeError(f"output disappeared before it could be rooted: {installable}")


def main():
    images = os.environ["IMAGES_JSON"]
    with subprocess.Popen(
        ["nix-store", "--serve", "--write"],
        stdin=subprocess.PIPE, stdout=subprocess.PIPE,
    ) as store:
        store.stdin.write(words(CLIENT_MAGIC, SERVE_VERSION))
        store.stdin.flush()
        magic, version = struct.unpack("<QQ", store.stdout.read(16))
        if magic != SERVER_MAGIC or version >> 8 != 2:
            raise RuntimeError("unexpected nix-store --serve handshake")

        tool = build_rooted(store, "path:./prototypes/shared-ci#nix-ci-publish")
        args = [tool + "/bin/nix-ci-publish", "--images-json", images, *sys.argv[1:]]
        for image in json.loads(images):
            args.extend(["--archive", build_rooted(store, ".#" + image["attr"])])
        os.set_inheritable(store.stdin.fileno(), True)
        os.execv(args[0], args)


if __name__ == "__main__":
    main()
