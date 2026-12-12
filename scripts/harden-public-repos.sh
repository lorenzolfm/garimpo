#!/usr/bin/env bash
# Audit and harden GitHub Actions fork-PR approval policy across public repositories.
#
# Dry-run by default: queries each public, non-fork, non-archived repository owned by
# OWNER and reports drift against the required policy (`all_external_contributors`).
# Pass --apply to enforce the policy via `gh api`.
#
# Usage:
#   ./scripts/harden-public-repos.sh [OPTIONS]
#
# Examples:
#   ./scripts/harden-public-repos.sh
#   ./scripts/harden-public-repos.sh --check
#   ./scripts/harden-public-repos.sh --repo elo --repo serialmint --apply
#   ./scripts/harden-public-repos.sh --apply

set -euo pipefail

readonly GITHUB_API_VERSION="2022-11-28"
readonly REPOS_MAX=1000
readonly ARGS_MAX=2048

OWNER="lorenzolfm"
TARGET_POLICY="all_external_contributors"
MODE="dry-run" # Closed set: dry-run | check | apply
INCLUDE_FORKS=false
INCLUDE_ARCHIVED=false
JSON_OUTPUT=false
REPOS=()

usage() {
  cat <<'EOF'
Usage: harden-public-repos.sh [OPTIONS]

Audit and enforce GitHub Actions fork pull request approval policies
("Require approval for all outside collaborators") across public repositories.

Dry-run is the default; pass --apply to make changes.

Options:
  --owner OWNER         GitHub user/owner to audit (default: lorenzolfm)
  --repo NAME           Target specific repo name(s) (repeatable; accepts "repo" or "owner/repo")
  --policy POLICY       Required fork PR approval policy (default: all_external_contributors)
                        Valid values:
                          all_external_contributors
                          first_time_contributors
                          first_time_contributors_new_to_github
  --apply               Apply changes to drifted repositories (mutually exclusive with --check)
  --check               Exit with code 2 if any repository is drifted (mutually exclusive with --apply)
                        (useful for scheduled CI drift detection)
  --include-forks       Include forked public repositories
  --include-archived    Include archived public repositories
  --json                Emit machine-readable JSON summary to stdout
  -h, --help            Show this help message and exit

Exit codes:
  0  Success (or dry-run completed with no errors; in --check mode, zero drift)
  1  Usage, prerequisite, or API error
  2  Drift detected (only when --check is passed)
EOF
}

die() {
  echo "error: $*" >&2
  exit 1
}

assert_eq() {
  local actual="$1"
  local expected="$2"
  local msg="$3"
  if [[ "$actual" != "$expected" ]]; then
    echo "assertion failed: ${msg} (actual='${actual}', expected='${expected}')" >&2
    exit 1
  fi
}

require_cmd() {
  [[ -n "${1:-}" ]] || die "require_cmd requires a command name"
  command -v "$1" >/dev/null 2>&1 || die "required command not found in PATH: $1"
}

validate_policy() {
  local policy="${1:-}"
  case "$policy" in
    all_external_contributors|first_time_contributors|first_time_contributors_new_to_github)
      ;;
    *)
      die "invalid --policy '${policy}' (expected: all_external_contributors, first_time_contributors, or first_time_contributors_new_to_github)"
      ;;
  esac
}

validate_mode() {
  local mode="${1:-}"
  case "$mode" in
    dry-run|check|apply)
      ;;
    *)
      die "internal error: invalid mode '${mode}'"
      ;;
  esac
}

validate_bool() {
  local name="$1"
  local value="${2:-}"
  case "$value" in
    true|false)
      ;;
    *)
      die "internal error: ${name} must be true or false (got '${value}')"
      ;;
  esac
}

validate_owner() {
  local owner="${1:-}"
  if [[ -z "$owner" || ${#owner} -gt 39 ]]; then
    die "invalid GitHub owner '${owner}'"
  fi
  if [[ ! "$owner" =~ ^[A-Za-z0-9]([A-Za-z0-9-]{0,37}[A-Za-z0-9])?$ ]]; then
    die "invalid GitHub owner '${owner}' (expected alphanumeric or interior hyphens only)"
  fi
}

validate_repo_name() {
  local repo="${1:-}"
  if [[ -z "$repo" || ${#repo} -gt 100 ]]; then
    die "invalid GitHub repository name '${repo}'"
  fi
  if [[ "$repo" == "." || "$repo" == ".." || "$repo" == -* ]]; then
    die "invalid GitHub repository name '${repo}'"
  fi
  if [[ ! "$repo" =~ ^[A-Za-z0-9._-]+$ ]]; then
    die "invalid GitHub repository name '${repo}' (allowed characters: A-Za-z0-9._-)"
  fi
}

validate_repo_spec() {
  local spec="${1:-}"
  [[ -n "$spec" ]] || die "--repo value must not be empty"
  if [[ "$spec" == */* ]]; then
    local owner_part="${spec%%/*}"
    local repo_part="${spec#*/}"
    if [[ "$repo_part" == */* ]]; then
      die "invalid --repo '${spec}' (expected 'repo' or 'owner/repo')"
    fi
    validate_owner "$owner_part"
    validate_repo_name "$repo_part"
  else
    validate_repo_name "$spec"
  fi
}

validate_full_name() {
  local full_name="${1:-}"
  if [[ "$full_name" != */* ]]; then
    die "internal error: expected owner/repo, got '${full_name}'"
  fi
  local owner_part="${full_name%%/*}"
  local repo_part="${full_name#*/}"
  if [[ "$repo_part" == */* ]]; then
    die "internal error: expected single slash in owner/repo, got '${full_name}'"
  fi
  validate_owner "$owner_part"
  validate_repo_name "$repo_part"
}

set_mode() {
  local requested="$1"
  validate_mode "$requested"
  if [[ "$MODE" != "dry-run" && "$MODE" != "$requested" ]]; then
    die "--apply and --check are mutually exclusive"
  fi
  MODE="$requested"
}

gh_api() {
  [[ $# -ge 1 ]] || die "internal error: gh_api requires arguments"
  gh api \
    -H "Accept: application/vnd.github+json" \
    -H "X-GitHub-Api-Version: ${GITHUB_API_VERSION}" \
    "$@"
}

arg_steps=0
while [[ $# -gt 0 ]]; do
  arg_steps=$((arg_steps + 1))
  if [[ "$arg_steps" -gt "$ARGS_MAX" ]]; then
    die "argument count exceeds limit (${ARGS_MAX})"
  fi
  case "$1" in
    --owner)
      [[ $# -ge 2 ]] || die "--owner requires an argument"
      OWNER="$2"
      shift 2
      ;;
    --repo)
      [[ $# -ge 2 ]] || die "--repo requires an argument"
      REPOS+=("$2")
      shift 2
      ;;
    --policy)
      [[ $# -ge 2 ]] || die "--policy requires an argument"
      TARGET_POLICY="$2"
      shift 2
      ;;
    --apply)
      set_mode "apply"
      shift
      ;;
    --check)
      set_mode "check"
      shift
      ;;
    --include-forks)
      INCLUDE_FORKS=true
      shift
      ;;
    --include-archived)
      INCLUDE_ARCHIVED=true
      shift
      ;;
    --json)
      JSON_OUTPUT=true
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      die "unknown option: $1 (run with --help for usage)"
      ;;
  esac
done

validate_owner "$OWNER"
validate_policy "$TARGET_POLICY"
validate_mode "$MODE"
validate_bool "INCLUDE_FORKS" "$INCLUDE_FORKS"
validate_bool "INCLUDE_ARCHIVED" "$INCLUDE_ARCHIVED"
validate_bool "JSON_OUTPUT" "$JSON_OUTPUT"

if [[ ${#REPOS[@]} -gt "$REPOS_MAX" ]]; then
  die "too many --repo arguments (${#REPOS[@]} exceeds limit ${REPOS_MAX})"
fi
for spec in "${REPOS[@]}"; do
  validate_repo_spec "$spec"
done

require_cmd gh
require_cmd jq

if ! gh auth status >/dev/null 2>&1; then
  die "gh CLI is not authenticated; run 'gh auth login' first"
fi

# Resolve the list of repositories as "owner/name" lines.
resolve_repos() {
  validate_owner "$OWNER"
  validate_bool "INCLUDE_FORKS" "$INCLUDE_FORKS"
  validate_bool "INCLUDE_ARCHIVED" "$INCLUDE_ARCHIVED"

  if [[ ${#REPOS[@]} -gt 0 ]]; then
    local item
    for item in "${REPOS[@]}"; do
      if [[ "$item" == */* ]]; then
        printf '%s\n' "$item"
      else
        printf '%s/%s\n' "$OWNER" "$item"
      fi
    done | LC_ALL=C sort -u
    return 0
  fi

  # Paginate through all public repositories owned by OWNER.
  # Using /users/{owner}/repos?type=owner avoids the 100-item cap of `gh repo list`.
  gh_api --paginate "/users/${OWNER}/repos?type=owner&per_page=100" \
    --jq ".[]
      | select((.private | type) == \"boolean\" and (.private == false))
      | select((.fork | type) == \"boolean\" and (${INCLUDE_FORKS} or (.fork | not)))
      | select((.archived | type) == \"boolean\" and (${INCLUDE_ARCHIVED} or (.archived | not)))
      | .full_name" | LC_ALL=C sort -u
}

emit_json_summary() {
  local total="$1"
  local ok="$2"
  local drifted="$3"
  local updated="$4"
  local skipped="$5"
  local errors="$6"

  validate_mode "$MODE"
  assert_eq "$((ok + drifted + updated + skipped + errors))" "$total" \
    "summary counts must equal total"

  if [[ ${#json_records[@]} -eq 0 ]]; then
    jq -n \
      --arg owner "$OWNER" \
      --arg policy "$TARGET_POLICY" \
      --arg mode "$MODE" \
      --argjson total "$total" \
      --argjson ok "$ok" \
      --argjson drifted "$drifted" \
      --argjson updated "$updated" \
      --argjson skipped "$skipped" \
      --argjson errors "$errors" \
      '{
        owner: $owner,
        target_policy: $policy,
        mode: $mode,
        repositories: [],
        summary: {
          total: $total,
          ok: $ok,
          drifted: $drifted,
          updated: $updated,
          skipped: $skipped,
          errors: $errors
        }
      }'
  else
    printf '%s\n' "${json_records[@]}" | jq -s \
      --arg owner "$OWNER" \
      --arg policy "$TARGET_POLICY" \
      --arg mode "$MODE" \
      --argjson total "$total" \
      --argjson ok "$ok" \
      --argjson drifted "$drifted" \
      --argjson updated "$updated" \
      --argjson skipped "$skipped" \
      --argjson errors "$errors" \
      '{
        owner: $owner,
        target_policy: $policy,
        mode: $mode,
        repositories: .,
        summary: {
          total: $total,
          ok: $ok,
          drifted: $drifted,
          updated: $updated,
          skipped: $skipped,
          errors: $errors
        }
      }'
  fi
}

# Audit (and optionally update) a single repository.
# Populates repo_actions_enabled, repo_approval_policy, repo_wf_perms, repo_status, repo_detail.
audit_repo() {
  local full_name="$1"
  validate_full_name "$full_name"
  validate_mode "$MODE"

  repo_actions_enabled=""
  repo_approval_policy=""
  repo_wf_perms=""
  repo_status="PENDING"
  repo_detail=""

  # 1. Inspect repo metadata when explicitly targeted via --repo.
  if [[ ${#REPOS[@]} -gt 0 ]]; then
    local repo_meta meta_fields is_private is_fork is_archived
    if ! repo_meta="$(gh_api "/repos/${full_name}" 2>&1)"; then
      repo_status="ERROR"
      repo_detail="failed to fetch repo metadata: ${repo_meta}"
      return 0
    fi
    if ! meta_fields="$(jq -er '
      if ((.private | type) == "boolean")
         and ((.fork | type) == "boolean")
         and ((.archived | type) == "boolean")
      then "\(.private)\t\(.fork)\t\(.archived)"
      else error("unexpected repo metadata schema")
      end' <<<"$repo_meta" 2>&1)"; then
      repo_status="ERROR"
      repo_detail="failed to parse repo metadata: ${meta_fields}"
      return 0
    fi
    IFS=$'\t' read -r is_private is_fork is_archived <<<"$meta_fields"

    if [[ "$is_private" == "true" ]]; then
      repo_status="SKIPPED"
      repo_detail="private repository"
      return 0
    fi
    if [[ "$is_fork" == "true" && "$INCLUDE_FORKS" == false ]]; then
      repo_status="SKIPPED"
      repo_detail="forked repository"
      return 0
    fi
    if [[ "$is_archived" == "true" && "$INCLUDE_ARCHIVED" == false ]]; then
      repo_status="SKIPPED"
      repo_detail="archived repository"
      return 0
    fi
  fi

  # 2. Check whether GitHub Actions is enabled on the repository.
  local perms_json parsed_enabled
  if ! perms_json="$(gh_api "/repos/${full_name}/actions/permissions" 2>&1)"; then
    repo_status="ERROR"
    repo_detail="failed to read actions/permissions: ${perms_json}"
    return 0
  fi
  if ! parsed_enabled="$(jq -er '
    if (.enabled | type) == "boolean" then (.enabled | tostring)
    else error("expected boolean .enabled")
    end' <<<"$perms_json" 2>&1)"; then
    repo_status="ERROR"
    repo_detail="failed to parse actions/permissions: ${parsed_enabled}"
    return 0
  fi
  repo_actions_enabled="$parsed_enabled"

  if [[ "$repo_actions_enabled" == "false" ]]; then
    repo_status="SKIPPED"
    repo_detail="actions disabled"
    return 0
  fi
  assert_eq "$repo_actions_enabled" "true" \
    "actions_enabled must be true after false check"

  # 3. Read default GITHUB_TOKEN workflow permissions (advisory audit column).
  local wf_json parsed_wf_perms
  if wf_json="$(gh_api "/repos/${full_name}/actions/permissions/workflow" 2>/dev/null)"; then
    if parsed_wf_perms="$(jq -er '
      if .default_workflow_permissions == "read" or .default_workflow_permissions == "write"
      then .default_workflow_permissions
      else error("unexpected default_workflow_permissions")
      end' <<<"$wf_json" 2>/dev/null)"; then
      repo_wf_perms="$parsed_wf_perms"
    fi
  fi

  # 4. Read current fork PR contributor approval policy.
  local approval_json parsed_policy
  if ! approval_json="$(gh_api "/repos/${full_name}/actions/permissions/fork-pr-contributor-approval" 2>&1)"; then
    repo_status="ERROR"
    repo_detail="failed to read fork-pr-contributor-approval: ${approval_json}"
    return 0
  fi
  if ! parsed_policy="$(jq -er '
    if (.approval_policy | type) == "string" and (.approval_policy | length) > 0
    then .approval_policy
    else error("expected non-empty string .approval_policy")
    end' <<<"$approval_json" 2>&1)"; then
    repo_status="ERROR"
    repo_detail="failed to parse fork-pr-contributor-approval: ${parsed_policy}"
    return 0
  fi
  repo_approval_policy="$parsed_policy"

  if [[ "$repo_approval_policy" == "$TARGET_POLICY" ]]; then
    repo_status="OK"
    return 0
  fi

  if [[ "$MODE" == "apply" ]]; then
    local put_err verify_json verified_policy
    if ! put_err="$(gh_api -X PUT \
      "/repos/${full_name}/actions/permissions/fork-pr-contributor-approval" \
      -f "approval_policy=${TARGET_POLICY}" 2>&1)"; then
      repo_status="ERROR"
      repo_detail="failed to update approval_policy: ${put_err}"
      return 0
    fi

    # Pair assertion: read back after write to verify store transition persisted.
    if ! verify_json="$(gh_api "/repos/${full_name}/actions/permissions/fork-pr-contributor-approval" 2>&1)"; then
      repo_status="ERROR"
      repo_detail="updated approval_policy but verification read failed: ${verify_json}"
      return 0
    fi
    if ! verified_policy="$(jq -er '
      if (.approval_policy | type) == "string" and (.approval_policy | length) > 0
      then .approval_policy
      else error("expected non-empty string .approval_policy")
      end' <<<"$verify_json" 2>&1)"; then
      repo_status="ERROR"
      repo_detail="updated approval_policy but verification parse failed: ${verified_policy}"
      return 0
    fi
    if [[ "$verified_policy" != "$TARGET_POLICY" ]]; then
      repo_status="ERROR"
      repo_detail="verification mismatch after PUT: expected '${TARGET_POLICY}', got '${verified_policy}'"
      repo_approval_policy="$verified_policy"
      return 0
    fi

    repo_status="UPDATED"
    repo_detail="changed from ${repo_approval_policy} to ${TARGET_POLICY}"
    repo_approval_policy="$verified_policy"
    return 0
  fi

  repo_status="WOULD_UPDATE"
  repo_detail="would change ${repo_approval_policy} -> ${TARGET_POLICY}"
}

if ! resolved_repos="$(resolve_repos)"; then
  die "failed to resolve repositories for owner '${OWNER}'"
fi

TARGET_REPOS=()
if [[ -n "$resolved_repos" ]]; then
  mapfile -t TARGET_REPOS <<<"$resolved_repos"
fi

if [[ ${#TARGET_REPOS[@]} -gt "$REPOS_MAX" ]]; then
  die "repository count (${#TARGET_REPOS[@]}) exceeds upper bound (${REPOS_MAX})"
fi

for full_name in "${TARGET_REPOS[@]}"; do
  validate_full_name "$full_name"
done

json_records=()

if [[ ${#TARGET_REPOS[@]} -eq 0 ]]; then
  if [[ "$JSON_OUTPUT" == true ]]; then
    emit_json_summary 0 0 0 0 0 0
  else
    echo "No matching public repositories found for owner '${OWNER}'."
  fi
  exit 0
fi

case "$MODE" in
  dry-run) MODE_LABEL="DRY-RUN" ;;
  check)   MODE_LABEL="CHECK" ;;
  apply)   MODE_LABEL="APPLY" ;;
esac

if [[ "$JSON_OUTPUT" == false ]]; then
  echo "Mode:          ${MODE_LABEL}"
  echo "Owner:         ${OWNER}"
  echo "Target policy: ${TARGET_POLICY}"
  echo "Repositories:  ${#TARGET_REPOS[@]}"
  echo ""
  printf "%-36s %-8s %-38s %-10s %s\n" "REPOSITORY" "ACTIONS" "FORK_PR_APPROVAL" "WF_PERMS" "STATUS"
  printf "%-36s %-8s %-38s %-10s %s\n" "------------------------------------" "--------" "--------------------------------------" "----------" "------------"
fi

count_ok=0
count_drifted=0
count_updated=0
count_skipped=0
count_errors=0

for full_name in "${TARGET_REPOS[@]}"; do
  audit_repo "$full_name"

  case "$repo_status" in
    OK)
      count_ok=$((count_ok + 1))
      ;;
    WOULD_UPDATE)
      count_drifted=$((count_drifted + 1))
      ;;
    UPDATED)
      count_updated=$((count_updated + 1))
      ;;
    SKIPPED)
      count_skipped=$((count_skipped + 1))
      ;;
    ERROR)
      count_errors=$((count_errors + 1))
      ;;
    *)
      die "internal error: unexpected repo_status '${repo_status}' for ${full_name}"
      ;;
  esac

  if [[ "$JSON_OUTPUT" == true ]]; then
    json_records+=("$(jq -cn \
      --arg repo "$full_name" \
      --arg actions_enabled "$repo_actions_enabled" \
      --arg approval_policy "$repo_approval_policy" \
      --arg default_workflow_permissions "$repo_wf_perms" \
      --arg status "$repo_status" \
      --arg detail "$repo_detail" \
      '{
        repository: $repo,
        actions_enabled: (if $actions_enabled == "true" then true elif $actions_enabled == "false" then false else null end),
        approval_policy: (if $approval_policy == "" then null else $approval_policy end),
        default_workflow_permissions: (if $default_workflow_permissions == "" then null else $default_workflow_permissions end),
        status: $status,
        detail: (if $detail == "" then null else $detail end)
      }')")
  else
    fallback_col="unknown"
    if [[ "$repo_status" == "SKIPPED" ]]; then
      fallback_col="-"
    fi
    actions_col="${repo_actions_enabled:-$fallback_col}"
    policy_col="${repo_approval_policy:-$fallback_col}"
    wf_col="${repo_wf_perms:-$fallback_col}"

    status_col="$repo_status"
    if [[ -n "$repo_detail" && "$repo_status" == "SKIPPED" ]]; then
      status_col="${repo_status} (${repo_detail})"
    fi

    printf "%-36s %-8s %-38s %-10s %s\n" \
      "$full_name" "$actions_col" "$policy_col" "$wf_col" "$status_col"
    if [[ "$repo_status" == "ERROR" && -n "$repo_detail" ]]; then
      echo "  -> ${repo_detail}" >&2
    fi
  fi
done

total="${#TARGET_REPOS[@]}"
assert_eq "$((count_ok + count_drifted + count_updated + count_skipped + count_errors))" "$total" \
  "final counts must sum to total"
if [[ "$MODE" == "apply" ]]; then
  assert_eq "$count_drifted" "0" "apply mode must never record WOULD_UPDATE drift"
else
  assert_eq "$count_updated" "0" "non-apply mode must never mutate repositories"
fi

if [[ "$JSON_OUTPUT" == true ]]; then
  emit_json_summary "$total" "$count_ok" "$count_drifted" "$count_updated" "$count_skipped" "$count_errors"
else
  echo ""
  echo "Summary: total=${total} ok=${count_ok} drifted=${count_drifted} updated=${count_updated} skipped=${count_skipped} errors=${count_errors}"
  if [[ "$MODE" != "apply" && "$count_drifted" -gt 0 ]]; then
    echo "Dry-run only: re-run with --apply to enforce '${TARGET_POLICY}' on ${count_drifted} drifted repo(s)."
  fi
fi

if [[ "$count_errors" -gt 0 ]]; then
  exit 1
fi
if [[ "$MODE" == "check" && "$count_drifted" -gt 0 ]]; then
  exit 2
fi
exit 0
