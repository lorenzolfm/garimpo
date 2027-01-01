# `garimpo-cli`

`garimpo-cli` is a standalone remote CI client binary that speaks to Garimpo's
`ControlService` gRPC API (`proto/garimpo/v1/control.proto`). It does not link
server database or web framework crates, keeping the binary lightweight and
portable for developer workstations and automation scripts.

Local execution commands (`run-local`, `eval-nix`, `validate-config`) remain in
`garimpo-worker`.

## Configuration and Profiles

`garimpo-cli` resolves the remote server endpoint and admin session token in
the following order of precedence:

1. CLI flags: `--server <url>`, `--token-file <path>`, `--profile <name>`,
   `--config <path>`
2. Environment variables: `GARIMPO_SERVER`, `GARIMPO_TOKEN`, `GARIMPO_PROFILE`,
   `GARIMPO_CONFIG`
3. TOML config file (default: `$XDG_CONFIG_HOME/garimpo/cli.toml` or
   `~/.config/garimpo/cli.toml`)

Example `~/.config/garimpo/cli.toml`:

```toml
default_profile = "homelab"

[profiles.homelab]
server = "https://garimpo.internal:50051"
token_file = "/home/user/.config/garimpo/token"

[profiles.staging]
server = "http://garimpo-staging.internal:50051"
token_file = "/home/user/.config/garimpo/staging-token"
```

Use an HTTP or HTTPS origin without a path or embedded credentials. HTTPS verifies
the server against the PEM bundle in `SSL_CERT_FILE` or a standard system CA bundle.
Plain HTTP sends the token in cleartext. Use it only inside an encrypted tunnel or
on a trusted local connection.

A saved token applies only to its server. A profile without a server inherits the
root server. A profile that changes servers does not inherit the root token.
Set `GARIMPO_SERVER` alongside `GARIMPO_TOKEN` to bind the environment token to that
origin. Without it, the environment token applies to the selected server. An explicit
`--token-file` always applies to the selected server.

## Common Commands

```sh
garimpo-cli run list --project garimpo --limit 20
garimpo-cli run view 42
garimpo-cli run watch 42
garimpo-cli run logs 101 --follow
garimpo-cli run trigger --project garimpo --ref refs/heads/main --sha <40-hex>
garimpo-cli run cancel 42 --reason user_requested
garimpo-cli run rerun 42 --failed-only
garimpo-cli run rerun-job 101
```

Use `garimpo-cli run logs 101 --timestamps` to prefix lines with UTC worker receipt times.
This works with `--follow` and `--after-seq`. Lines in one chunk share a timestamp. With
`--json --timestamps`, each timed chunk has an RFC 3339 `received_at` field alongside the
server's `created_at`. Older logs have neither a prefix nor a `received_at` field.

Project lookup uses the first 500 entries from `ListProjects`. The default eval job
uses the project’s worker labels with either selector. For projects outside that
range, use `--project-id` and supply explicit jobs for triggers.

`--jobs-file` accepts a JSON array of 1 to 512 jobs (4 MiB maximum). For example,

```json
[{"name":"eval","kind":"nix_eval","required_arch":"x86_64","required_labels":["nix"]}]
```

Optional fields include `depends_on`, `required_labels`, `spec_json` (a JSON string)
and `max_attempts`. Custom jobs supply their own labels.

Pass `--json` to any subcommand to emit structured JSON (or newline-delimited
JSON for streaming `watch` and `logs`) on stdout while diagnostics and errors
remain on stderr. When a log chunk contains invalid or partial UTF-8, use its
`data_bytes` array to recover the exact bytes. Interactive output escapes ASCII
control bytes except tabs and newlines. Redirect log output to preserve raw bytes.

`garimpo-cli run watch` exits with code `0` when the run finishes in
`succeeded`, code `1` when it finishes in `failed` or `cancelled`, and code
`130` on `SIGINT`/`SIGTERM`.

## Security and Deployment Requirements

Control calls on `GRPC_SOCKET` require a signed-in admin, including reads and streams.
The server checks the session when the call starts. It allows 10 seconds to receive
the request body. This limit leaves the duration of response streams unchanged.

To use your web session with the CLI, sign in to the web app for the same server and
finish any required password change. Open the browser's developer tools, find Cookies
under Application or Storage, and copy the value of `garimpo_session` for that site.

With `GARIMPO_LOGIN=none`, the web app keeps a shared session on the server. There
is no browser cookie to copy. The CLI still needs a session. Use a separate admin
account and call `AdminService/SignIn` on the private `ADMIN_GRPC_SOCKET` from the
server machine. Use the `session_token` from that response, completing `ChangePassword`
first if required. Signing in as the shared admin would replace the web app's session.

In Bash, save just the value, without the cookie name or a `Bearer` prefix. Paste it at
the prompt and press Enter.

```sh
(
  set +x
  set -e
  umask 077
  mkdir -p ~/.config/garimpo
  read -rs -p 'Session token: ' token || exit 1
  echo
  temporary=$(mktemp ~/.config/garimpo/token.XXXXXXXX)
  trap 'test ! -e "$temporary" || unlink "$temporary"' EXIT
  printf '%s\n' "$token" > "$temporary"
  mv -f "$temporary" ~/.config/garimpo/token
  garimpo-cli --server https://garimpo.internal:50051 --token-file ~/.config/garimpo/token run list
)
```

The CLI sends the value as `authorization: Bearer <token>`. Anyone with it can act as
your admin. Keep the file private and out of version control. Signing out ends the
session. Sessions expire after 30 minutes of inactivity or 8 hours in total. If
yours expires or you sign in again, replace the file with the new token.
Worker credentials, pairing tokens and MCP tokens cannot authorize control calls.

Keep the port private and encrypt traffic between machines. The server speaks plaintext
gRPC, so use a trusted local connection, an encrypted tunnel or a TLS proxy. Workers and
cache publishers use their own credentials on the same port. Ping, health and reflection
remain open. Deploy the web app that forwards sessions before enforcing them on the server.
