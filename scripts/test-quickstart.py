import json
import re
import shlex

REPO = "your-login/demo"
MCP = "https://garimpo-host.your-tailnet.ts.net:8444/mcp"
REBUILD = "nixos-rebuild switch --flake .#garimpo-host"
NIX_SHELL_OPENSSL = "nix shell nixpkgs#openssl -c "
TIMEOUT_SECONDS = 300

with open(GUIDE) as opened:
    guide = opened.read()

blocks = [
    re.sub(f"^{indent}", "", body, flags=re.M)
    for indent, body in re.findall(r"^( *)```sh\n(.*?)^\1```$", guide, re.M | re.S)
]


def block(start):
    found = [body for body in blocks if start in body]
    assert len(found) >= 1, f"the guide has no command with {start!r}"
    assert len(set(found)) == 1, f"the guide has two commands with {start!r}"
    return found[0]


def follow(start, replace=None, machine=server):
    script = block(start)
    for old, new in (replace or {}).items():
        assert old in script, f"{old!r} is not in {script!r}"
        script = script.replace(old, new)
    return machine.succeed(f"cd /root/garimpo-setup && bash -euc {shlex.quote(script)}")


def rebuild(machine, name):
    machine.succeed(
        f"/run/booted-system/specialisation/{name}/bin/switch-to-configuration test >&2"
    )


def checks(sha):
    found = json.loads(server.succeed("cat /srv/checks.json 2>/dev/null || echo '[]'"))
    return {check["name"].split(":")[0]: check for check in found if check["head_sha"] == sha}


def wait_for_check(sha, wanted, name="garimpo / all"):
    def matches(last):
        check = checks(sha).get(name)
        if last:
            server.log(json.dumps(checks(sha), indent=2))
            server.log(server.succeed("journalctl -u garimpo -u garimpo-worker -n 80 --no-pager"))
        if check is None:
            return False
        done = wanted(check)
        assert done or check["status"] != "completed", check
        return done

    retry(matches, timeout_seconds=TIMEOUT_SECONDS)
    return checks(sha)[name]


def concluded(conclusion):
    return lambda check: check.get("conclusion") == conclusion


def says(words):
    return lambda check: words in json.dumps(check, ensure_ascii=False)


def git(command):
    return server.succeed(f"git -C /root/demo {command}").strip()


def commit(message, branch="main"):
    git("add -A")
    git(f"commit -q -m {shlex.quote(message)}")
    git(f"push -q origin HEAD:{branch}")
    return git("rev-parse HEAD")


def push(before, after, login="your-login"):
    server.succeed(f"fake-github push {REPO} {before} {after} {shlex.quote(login)}")


def rpc(tool, method="tools/call", **arguments):
    params = {"name": tool, "arguments": arguments} if tool else {}
    body = json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params})
    answer = json.loads(
        server.succeed(
            "curl -fsS http://127.0.0.1:8082/mcp -H 'Content-Type: application/json' "
            f"-H 'Authorization: Bearer {token}' -d {shlex.quote(body)}"
        )
    )
    assert "error" not in answer, answer
    return answer["result"]


def call(tool, **arguments):
    result = rpc(tool, **arguments)
    assert not result.get("isError"), result
    return json.loads(result["content"][0]["text"])


def web_status(path, options="", host="garimpo-host.your-tailnet.ts.net"):
    return server.succeed(
        f"curl -sS -o /dev/null -w '%{{http_code}}' -H 'Host: {host}' {options} "
        f"http://127.0.0.1:3000{path}"
    )


def mcp_token(output):
    return re.findall(r"gmcp_\S+", output)[0]


start_all()
server.wait_for_unit("multi-user.target")
deployer.wait_for_unit("multi-user.target")

with subtest("2. the files of the GitHub App"):
    server.succeed("mkdir -m 700 /root/garimpo-setup")
    follow("mkdir -m 700", {"mkdir -m 700 ~/garimpo-setup\n": "", NIX_SHELL_OPENSSL: ""})
    server.succeed("openssl genrsa -traditional -out /root/garimpo-setup/app.pem 2048")
    assert "PRIVATE KEY" in follow("head -n 1 app.pem")

with subtest("3. the server, Postgres and the web app"):
    server.succeed(f"cp -L {SETUP}/* /root/garimpo-setup/")
    server.succeed("mkdir /root/no-inputs")
    server.fail("cd /root/no-inputs && sh /root/garimpo-setup/make-secrets.sh")
    server.succeed("touch /root/no-inputs/webhook-secret /root/no-inputs/app.pem")
    server.fail("cd /root/no-inputs && sh /root/garimpo-setup/make-secrets.sh")
    server.succeed("test ! -e /etc/garimpo/secrets.env")
    follow("make-secrets.sh", {NIX_SHELL_OPENSSL: ""})
    server.fail("cd /root/garimpo-setup && sh make-secrets.sh")
    assert server.succeed("stat -c %a:%U /etc/garimpo/secrets.env").strip() == "600:root"
    rebuild(server, "server")
    server.wait_until_succeeds(block("readyz").splitlines()[0], timeout=120)
    server.wait_for_open_port(3000)
    assert follow("readyz").strip().endswith("200")
    listening = server.succeed("ss -Hltn | awk '{ print $4 }'").split()
    for port in (3000, 8080, 8081, 8082, 50052):
        found = [address for address in listening if address.endswith(f":{port}")]
        assert found == [f"127.0.0.1:{port}"], found
    unsigned = follow(
        ":8443/webhooks/github",
        {"https://garimpo-host.your-tailnet.ts.net:8443": "http://127.0.0.1:8081"},
    )
    assert unsigned.strip() == "401", unsigned
    admin_output = follow("garimpo admin create")
    print(admin_output)
    admin_info = dict(
        line.split(": ", 1) for line in admin_output.splitlines() if ": " in line
    )
    admin_id = admin_info["public id"]
    assert web_status("/runs") == "303"

with subtest("4. the first worker"):
    follow("--machine builder-1 --accept any-run --ttl")
    rebuild(server, "worker")
    server.wait_until_succeeds("garimpo admin worker list | grep builder-1 | grep online")
    print(follow("sudo garimpo admin worker list"))

with subtest("5. a repository"):
    server.succeed(
        "git config --global user.name 'A Person'",
        "git config --global user.email person@example.com",
        "git config --global init.defaultBranch main",
        "git config --global --add safe.directory '*'",
        f"git init -q --bare /srv/git/{REPO}.git",
        "git init -q /root/demo",
        f"git -C /root/demo remote add origin /srv/git/{REPO}.git",
        f"cp -L {DEMO}/flake.nix {DEMO}/ci.toml /root/demo/",
        "chmod +w /root/demo/*",
        "echo demo > /root/demo/README.md",
    )
    lock = {
        "version": 7,
        "root": "root",
        "nodes": {
            "root": {"inputs": {"nixpkgs": "nixpkgs"}},
            "nixpkgs": {
                "original": {
                    "type": "github",
                    "owner": "NixOS",
                    "repo": "nixpkgs",
                    "ref": "nixos-unstable",
                },
                "locked": {
                    "type": "tarball",
                    "url": f"file://{NIXPKGS}/nixpkgs.tar.gz",
                    "lastModified": 1,
                    "narHash": server.succeed(f"nix hash path {NIXPKGS}/nixpkgs").strip(),
                },
            },
        },
    }
    server.succeed(f"echo {shlex.quote(json.dumps(lock))} > /root/demo/flake.lock")
    first = commit("Add a check and a step")
    server.succeed(
        "cat /root/garimpo-setup/new-project.toml >> /etc/garimpo/projects.toml"
    )
    server.wait_until_succeeds(
        "journalctl -u garimpo | grep 'resolved GitHub repository ID for project'"
    )
    resolved = follow("grep resolved")
    assert "resolved GitHub App installation ID for project" in resolved, resolved
    server.succeed("garimpo-worker validate-config /root/demo/ci.toml")
    server.succeed("cd /root/demo && garimpo-worker run-local . >&2")

    push("0" * 40, first)
    passed = wait_for_check(first, concluded("success"))
    print(passed)
    assert any("hello" in name for name in checks(first)), checks(first)
    assert any("readme" in name for name in checks(first)), checks(first)

with subtest("5. a deploy step with a secret"):
    server.succeed(
        f"(echo; cat {DEMO}/deploy-step.toml) >> /root/demo/ci.toml",
        f"cp -L {DEMO}/deploy.sh /root/demo/",
    )
    second = commit("Add a deploy step")
    push(first, second)
    failed = wait_for_check(second, concluded("failure"))
    print(failed)
    quoted = re.findall(r"``(Step `deploy` needs secret.*?)``", guide, re.S)[0]
    missing = " ".join(quoted.split())
    assert says(missing)(failed), failed

    def admin_grpc(proto, method, body, bearer=None):
        header = f"-H {shlex.quote(f'authorization: Bearer {bearer}')} " if bearer else ""
        return server.succeed(
            f"grpcurl -plaintext -import-path {PROTO} -proto {proto} "
            f"{header}-d {shlex.quote(json.dumps(body))} 127.0.0.1:50052 {method}"
        )

    initial_password = admin_info["password"]
    admin_password = "correct horse battery staple"
    signed_in = json.loads(
        admin_grpc(
            "garimpo/admin/v1/admin.proto",
            "garimpo.admin.v1.AdminService/SignIn",
            {"email": "you@example.com", "password": initial_password, "none": {}},
        )
    )
    session_token = signed_in["sessionToken"]
    admin_grpc(
        "garimpo/admin/v1/admin.proto",
        "garimpo.admin.v1.AdminService/ChangePassword",
        {
            "current_password": initial_password,
            "new_password": admin_password,
            "none": {},
        },
        session_token,
    )
    admin_grpc(
        "garimpo/admin/v1/admin.proto",
        "garimpo.admin.v1.AdminService/GrantPermission",
        {
            "public_id": admin_info["public id"],
            "method": "/garimpo.v1.ControlService/UpsertProjectSecret",
            "never": {},
            "proof": {"password": {"password": admin_password, "none": {}}},
        },
        session_token,
    )
    admin_grpc(
        "garimpo/v1/control.proto",
        "garimpo.v1.ControlService/UpsertProjectSecret",
        {
            "project_id": 1,
            "name": "DEPLOY_TOKEN",
            "branch_pattern": "refs/heads/main",
            "plaintext_value": "c2VjcmV0LW9mLXRoZS10ZXN0",
        },
        session_token,
    )
    server.succeed("echo more >> /root/demo/README.md")
    third = commit("Deploy again")
    push(second, third)
    wait_for_check(third, says("Step `deploy` waits for a deploy worker."))

    pairing = follow("--machine deployer-1 --label deploy").strip()
    deployer.succeed(
        "install -d -m 700 /etc/garimpo-worker",
        f"(umask 077 && echo {shlex.quote(pairing)} > /etc/garimpo-worker/token)",
    )
    rebuild(deployer, "worker")
    wait_for_check(third, concluded("success"))

with subtest("6. MCP"):
    token = mcp_token(follow("--scope read"))
    listed = follow("tools/call", {MCP: "http://127.0.0.1:8082/mcp",
                                   "$GARIMPO_MCP_TOKEN": token})
    assert "demo" in listed, listed
    readable = {tool["name"] for tool in rpc(None, "tools/list")["tools"]}
    token = mcp_token(
        server.succeed("garimpo admin mcp-token create --name writer --scope write --ttl 1d")
    )
    writable = {tool["name"] for tool in rpc(None, "tools/list")["tools"]} - readable
    documented = re.findall(r"^\| `(\w+)` \| (read|write) \|", guide, re.M)
    assert len(documented) == 8, documented
    for tool, scope in documented:
        assert tool in (readable if scope == "read" else writable), (tool, scope)
    runs = call("list_runs", project="demo")["runs"]
    jobs = call("get_run", run_id=runs[0]["public_id"])["jobs"]
    deploy = next(job for job in jobs if job["name"] == "deploy")
    log = call("job_log", job_id=deploy["public_id"])
    assert f"would deploy {third}" in json.dumps(log), log

with subtest("7. a missing secret, after somebody adds it"):
    run = next(run for run in runs if run["head_sha"] == second)
    jobs = call("get_run", run_id=run["public_id"])["jobs"]
    failed_job = next(job for job in jobs if job["name"] == "deploy")
    call("rerun_job", job_id=failed_job["public_id"])

    def reran(_):
        jobs = call("get_run", run_id=run["public_id"])["jobs"]
        return next(job for job in jobs if job["name"] == "deploy")["state"] == "succeeded"

    retry(reran, timeout_seconds=TIMEOUT_SECONDS)

with subtest("7. a held bot run"):
    git("checkout -q -b bump")
    server.succeed("echo bump >> /root/demo/README.md")
    bump = commit("Bump", "bump")
    trusted = "GITHUB_TRUSTED_SENDERS=your-login"
    server.succeed(
        f"sed -i 's/^{trusted}$/&,dependabot[bot]/' /etc/garimpo/settings.env",
        "sed -i 's/\\[\"your-login\"\\]/[\"your-login\", \"dependabot[bot]\"]/' "
        "/etc/garimpo/projects.toml",
        "systemctl restart garimpo",
    )
    server.wait_until_succeeds("curl -fsS http://127.0.0.1:8080/readyz")
    server.succeed(f"fake-github pull-request {REPO} {third} {bump} 'dependabot[bot]'")
    held = wait_for_check(bump, says("held, waits for a person"))
    print(held)
    assert call("list_runs", state="held")["runs"][0]["head_sha"] == bump
    call("trigger_run", project="demo", ref="bump")
    wait_for_check(bump, concluded("success"))
    assert "deploy" not in " ".join(checks(bump)), checks(bump)

with subtest("7. a worker that accepts nothing"):
    git("checkout -q main")
    server.succeed("garimpo admin worker update --machine builder-1 --accept nothing")
    server.succeed("echo last >> /root/demo/README.md")
    last = commit("Wait for a worker")
    push(third, last)
    reason = "builder-1 does not accept this commit: it accepts nothing yet"


    def explained(_):
        run = call("list_runs", project="demo", limit=1)["runs"][0]
        assert run["head_sha"] == last, run
        jobs = call("get_run", run_id=run["public_id"])["jobs"]
        return any(job["wait_reason"] == reason for job in jobs)

    retry(explained, timeout_seconds=TIMEOUT_SECONDS)
    follow("worker update --machine builder-1 --accept any-run")
    wait_for_check(last, concluded("success"))

with subtest("3. without a login"):
    server.succeed(
        "sed 's/^GARIMPO_LOGIN_ADMIN=.*/GARIMPO_LOGIN_ADMIN=" + admin_id + "/' "
        "/root/garimpo-setup/no-login.env >> /etc/garimpo/settings.env"
    )
    rebuild(server, "no-login")
    follow("systemctl restart garimpo garimpo-web")
    server.wait_until_succeeds("curl -fsS http://127.0.0.1:8080/readyz")
    server.wait_for_open_port(3000)
    tunnel = {"https://garimpo-host.your-tailnet.ts.net": "http://127.0.0.1:3000"}
    with_host = {"curl -sS": "curl -sS -H 'Host: garimpo-host.your-tailnet.ts.net'"}
    assert follow("Origin: https://example.com", tunnel | with_host).split() == ["200", "403"]
    for path in ("/runs", "/schedule", "/projects/demo/secrets", "/admin"):
        page = f"curl -fsS -H 'Host: garimpo-host.your-tailnet.ts.net' http://127.0.0.1:3000{path}"
        body = server.succeed(page)
        assert "Sign out" not in body, path
    assert admin_id in body, body
    assert web_status("/runs", host="example.com") == "403"
    own = "-X POST -H 'Origin: https://garimpo-host.your-tailnet.ts.net' -H 'Accept: text/html'"
    assert web_status("/login", own) == "303"
    drop_in = "/run/systemd/system/garimpo-web.service.d"
    server.succeed(
        f"mkdir -p {drop_in}",
        f"printf '[Service]\\nUnsetEnvironment=NODE_ENV ORIGIN\\n' > {drop_in}/no-origin.conf",
        "systemctl daemon-reload",
        "systemctl restart --no-block garimpo-web",
    )
    server.wait_until_succeeds("journalctl -u garimpo-web | grep 'ORIGIN is required'")
    server.succeed("sed -i 's/^GARIMPO_LOGIN=none$/GARIMPO_LOGIN=off/' /etc/garimpo/settings.env")
    server.succeed("systemctl restart --no-block garimpo")
    server.wait_until_succeeds("journalctl -u garimpo | grep 'expected required or none'")
