import base64
import hashlib
import hmac
import http.server
import json
import os
import pathlib
import re
import subprocess
import sys
import threading
import urllib.parse
import urllib.request
import uuid

ROOT = pathlib.Path("/srv/git")
CHECKS = pathlib.Path("/srv/checks.json")
TOKEN = "installation-token-of-the-test"
WEBHOOK = "http://127.0.0.1:8081/webhooks/github"
PORT = 9000


def git(repo, *args):
    done = subprocess.run(
        ["git", "-C", str(ROOT / f"{repo}.git"), *args],
        capture_output=True,
        text=True,
        check=False,
    )
    return done.stdout.strip() if done.returncode == 0 else None


def repository(repo):
    owner, name = repo.split("/")
    return {
        "id": 42,
        "name": name,
        "full_name": repo,
        "owner": {"id": 7, "login": owner},
        "private": True,
        "archived": False,
        "default_branch": "main",
        "html_url": f"https://github.com/{repo}",
        "clone_url": f"https://github.com/{repo}.git",
    }


class Checks:
    def __init__(self):
        self.lock = threading.Lock()
        self.runs = {}

    def save(self, check_id, repo, fields):
        with self.lock:
            if check_id is None:
                check_id = len(self.runs) + 1
                self.runs[check_id] = {"id": check_id, "repo": repo}
            run = self.runs.get(check_id)
            if run is None or run["repo"] != repo:
                return None
            run.update(fields)
            CHECKS.with_suffix(".new").write_text(json.dumps(list(self.runs.values())))
            CHECKS.with_suffix(".new").rename(CHECKS)
            return run


CHECK_RUNS = Checks()


class GitHub(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def body(self):
        if self.headers.get("Transfer-Encoding", "").lower() == "chunked":
            data = b""
            while size := int(self.rfile.readline().split(b";")[0], 16):
                data += self.rfile.read(size)
                self.rfile.readline()
            self.rfile.readline()
            return data
        return self.rfile.read(int(self.headers.get("Content-Length", 0)))

    def send(self, status, content, kind="application/json", headers=()):
        self.send_response(status)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(content)))
        for name, value in headers:
            self.send_header(name, value)
        self.end_headers()
        self.wfile.write(content)

    def answer(self, value, status=200):
        self.send(status, json.dumps(value).encode())

    def handle_any(self):
        body = self.body()
        url = urllib.parse.urlsplit(self.path)
        if ".git/" in url.path:
            return self.smart_http(url, body)
        found = self.api(url.path, body)
        if found is None:
            return self.answer({"message": "Not Found"}, 404)
        status = 201 if self.command == "POST" else 200
        return self.answer(found, status)

    do_GET = do_POST = do_PATCH = handle_any

    def api(self, path, body):
        if path == "/app/hook/deliveries":
            return []
        if re.fullmatch(r"/app/installations/\d+/access_tokens", path):
            return {"token": TOKEN, "expires_at": "2099-01-01T00:00:00Z"}
        if path == "/installation/repositories":
            repos = [str(p.relative_to(ROOT))[: -len(".git")] for p in ROOT.glob("*/*.git")]
            return {
                "total_count": len(repos),
                "repositories": [repository(repo) for repo in repos],
            }
        match = re.fullmatch(r"/repos/([^/]+/[^/]+)(/.*)?", path)
        if not match or not (ROOT / f"{match[1]}.git").is_dir():
            return None
        repo, rest = match[1], match[2] or ""
        if rest == "":
            return repository(repo)
        if rest == "/installation":
            return {"id": 99}
        if rest == "/pulls":
            return []
        if rest.startswith("/check-runs"):
            check_id = int(rest.rsplit("/", 1)[1]) if self.command == "PATCH" else None
            return CHECK_RUNS.save(check_id, repo, json.loads(body))
        if rest.startswith("/git/ref/"):
            ref = "refs/" + urllib.parse.unquote(rest[len("/git/ref/") :])
            sha = git(repo, "rev-parse", "--verify", ref)
            return sha and {"ref": ref, "object": {"type": "commit", "sha": sha}}
        if rest.startswith("/git/commits/"):
            return {"sha": rest.rsplit("/", 1)[1]}
        return None

    def smart_http(self, url, body):
        basic = base64.b64encode(f"x-access-token:{TOKEN}".encode()).decode()
        scheme, _, sent = self.headers.get("Authorization", "").partition(" ")
        if (scheme.lower(), sent) != ("basic", basic):
            challenge = [("WWW-Authenticate", 'Basic realm="GitHub"')]
            return self.send(401, b"", "text/plain", challenge)
        if self.headers.get("Content-Encoding") == "gzip":
            encoding = {"HTTP_CONTENT_ENCODING": "gzip"}
        else:
            encoding = {}
        done = subprocess.run(
            ["git", "http-backend"],
            input=body,
            capture_output=True,
            check=True,
            env={
                "PATH": os.environ["PATH"],
                "GIT_PROJECT_ROOT": str(ROOT),
                "GIT_HTTP_EXPORT_ALL": "1",
                "GIT_CONFIG_COUNT": "2",
                "GIT_CONFIG_KEY_0": "safe.directory",
                "GIT_CONFIG_VALUE_0": "*",
                "GIT_CONFIG_KEY_1": "uploadpack.allowAnySHA1InWant",
                "GIT_CONFIG_VALUE_1": "true",
                "GIT_PROTOCOL": self.headers.get("Git-Protocol", ""),
                "PATH_INFO": url.path,
                "QUERY_STRING": url.query,
                "REQUEST_METHOD": self.command,
                "CONTENT_TYPE": self.headers.get("Content-Type", ""),
                "CONTENT_LENGTH": str(len(body)),
                **encoding,
            },
        )
        head, _, content = done.stdout.partition(b"\r\n\r\n")
        headers = dict(line.split(": ", 1) for line in head.decode().split("\r\n"))
        status = int(headers.pop("Status", "200").split()[0])
        kind = headers.pop("Content-Type")
        return self.send(status, content, kind, headers.items())


def user(login):
    return {"login": login, "type": "Bot" if login.endswith("[bot]") else "User"}


def push(repo, before, after, login):
    return {
        "ref": "refs/heads/main",
        "before": before,
        "after": after,
        "deleted": False,
        "repository": repository(repo),
        "sender": user(login),
    }


def pull_request(repo, base, head, login):
    def side(ref, sha):
        return {"ref": ref, "sha": sha, "repo": repository(repo)}

    return {
        "action": "opened",
        "number": 1,
        "pull_request": {
            "number": 1,
            "draft": False,
            "user": user(login),
            "head": side("bump", head),
            "base": side("main", base),
        },
        "repository": repository(repo),
        "sender": user(login),
    }


def deliver(event, payload):
    secret = pathlib.Path("/root/garimpo-setup/webhook-secret").read_text().strip()
    body = json.dumps(payload).encode()
    signature = hmac.new(secret.encode(), body, hashlib.sha256).hexdigest()
    request = urllib.request.Request(
        WEBHOOK,
        data=body,
        headers={
            "Content-Type": "application/json",
            "X-GitHub-Event": event,
            "X-GitHub-Delivery": str(uuid.uuid4()),
            "X-Hub-Signature-256": f"sha256={signature}",
        },
    )
    try:
        with urllib.request.urlopen(request, timeout=60) as response:
            print(response.status, response.read().decode())
    except urllib.error.HTTPError as error:
        sys.exit(f"{error.code} {error.read().decode()}")


def main():
    match sys.argv[1:]:
        case ["serve"]:
            http.server.ThreadingHTTPServer(("0.0.0.0", PORT), GitHub).serve_forever()
        case ["push", repo, before, after, login]:
            deliver("push", push(repo, before, after, login))
        case ["pull-request", repo, base, head, login]:
            deliver("pull_request", pull_request(repo, base, head, login))
        case arguments:
            sys.exit(f"unknown arguments: {arguments}")


main()
