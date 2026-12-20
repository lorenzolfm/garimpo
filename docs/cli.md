# `garimpo-cli`

`garimpo-cli` is a standalone remote CI client binary that speaks to Garimpo's
`ControlService` gRPC API (`proto/garimpo/v1/control.proto`). It does not link
server database or web framework crates, keeping the binary lightweight and
portable for developer workstations and automation scripts.

Local execution commands (`run-local`, `eval-nix`, `validate-config`) remain in
`garimpo-worker`.

## Configuration and Profiles

`garimpo-cli` resolves the remote server endpoint and optional bearer token in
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

`ControlService` in `handlers/src/grpc.rs` currently mounts on the gRPC router
without global gRPC authentication middleware. Do **not** expose the
`ControlService` gRPC port directly on the public internet:

- Reach `ControlService` only over a private network (for example WireGuard,
  Tailscale, or an internal cluster network), or front it with an mTLS/auth
  reverse proxy.
- When a server-side bearer-token gRPC interceptor is enabled in front of or
  inside `ControlService`, pass credentials via `--token-file`,
  `GARIMPO_TOKEN`, or a profile `token_file`, which `garimpo-cli` sends as
  `authorization: Bearer <token>` gRPC metadata.
