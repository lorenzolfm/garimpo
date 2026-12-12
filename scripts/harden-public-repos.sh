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

OWNER="lorenzolfm"
TARGET_POLICY="all_external_contributors"
APPLY=false
CHECK_MODE=false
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
  --apply               Apply changes to drifted repositories (default: dry-run)
  --check               Exit with code 2 if any repository is drifted or errors occur
                        (useful for scheduled CI drift detection)
  --include-forks       Include forked public repositories
  --include-archived    Include archived public repositories
  --json                Emit machine-readable JSON summary to stdout
  -h, --help            Show this help message and exit

Exit codes:
  0  Success (or dry-run completed with no errors; in --check mode, zero drift)
  1  Usage, prerequisite, or API error
  2  Drift detected (only when --check is passed without --apply, or drift remains)
EOF
}

die() {
  echo "error: $*" >&2
  exit 1
}

require_cmd() {
  command -v "$1" >/dev/null 2>&1 || die "required command not found in PATH: $1"
}

validate_policy() {
  case "$1" in
    all_external_contributors|first_time_contributors|first_time_contributors_new_to_github)
      ;;
    *)
      die "invalid --policy '$1' (expected: all_external_contributors, first_time_contributors, or first_time_contributors_new_to_github)"
      ;;
  esac
}

while [[ $# -gt 0 ]]; do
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
      APPLY=true
      shift
      ;;
    --check)
      CHECK_MODE=true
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

validate_policy "$TARGET_POLICY"
require_cmd gh
require_cmd jq

if ! gh auth status >/dev/null 2>&1; then
  die "gh CLI is not authenticated; run 'gh auth login' first"
fi

# Resolve the list of repositories as "owner/name" lines.
resolve_repos() {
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
  gh api --paginate "/users/${OWNER}/repos?type=owner&per_page=100" \
    --jq ".[]
      | select(.private == false)
      | select(${INCLUDE_FORKS} or (.fork | not))
      | select(${INCLUDE_ARCHIVED} or (.archived | not))
      | .full_name" | LC_ALL=C sort -u
}

mapfile -t TARGET_REPOS < <(resolve_repos)

if [[ ${#TARGET_REPOS[@]} -eq 0 ]]; then
  if [[ "$JSON_OUTPUT" == true ]]; then
    jq -n --arg owner "$OWNER" --arg policy "$TARGET_POLICY" \
      '{owner: $owner, target_policy: $policy, mode: "dry-run", repositories: [], summary: {total: 0, ok: 0, drifted: 0, updated: 0, skipped: 0, errors: 0}}'
  else
    echo "No matching public repositories found for owner '${OWNER}'."
  fi
  exit 0
fi

MODE_LABEL="DRY-RUN"
if [[ "$APPLY" == true ]]; then
  MODE_LABEL="APPLY"
fi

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
json_records=()

for full_name in "${TARGET_REPOS[@]}"; do
  actions_enabled="unknown"
  current_policy="unknown"
  wf_perms="unknown"
  status="ERROR"
  detail=""

  # 1. Inspect repo metadata when explicitly targeted via --repo (skip archived if not included, check visibility).
  if [[ ${#REPOS[@]} -gt 0 ]]; then
    if repo_meta="$(gh api "/repos/${full_name}" 2>&1)"; then
      is_private="$(jq -r '.private' <<<"$repo_meta")"
      is_archived="$(jq -r '.archived' <<<"$repo_meta")"
      if [[ "$is_private" == "true" ]]; then
        actions_enabled="-"
        current_policy="-"
        wf_perms="-"
        status="SKIPPED"
        detail="private repository"
        count_skipped=$((count_skipped + 1))
      elif [[ "$is_archived" == "true" && "$INCLUDE_ARCHIVED" == false ]]; then
        actions_enabled="-"
        current_policy="-"
        wf_perms="-"
        status="SKIPPED"
        detail="archived repository"
        count_skipped=$((count_skipped + 1))
      fi
    else
      status="ERROR"
      detail="failed to fetch repo metadata: ${repo_meta}"
      count_errors=$((count_errors + 1))
    fi
  fi

  if [[ "$status" != "SKIPPED" && "$detail" == "" ]]; then
    # 2. Check whether GitHub Actions is enabled on the repository.
    if perms_json="$(gh api "/repos/${full_name}/actions/permissions" 2>&1)"; then
      actions_enabled="$(jq -r '.enabled' <<<"$perms_json")"
    else
      status="ERROR"
      detail="failed to read actions/permissions: ${perms_json}"
      count_errors=$((count_errors + 1))
    fi
  fi

  if [[ "$status" != "SKIPPED" && "$detail" == "" ]]; then
    if [[ "$actions_enabled" != "true" ]]; then
      current_policy="-"
      wf_perms="-"
      status="SKIPPED"
      detail="actions disabled"
      count_skipped=$((count_skipped + 1))
    else
      # 3. Read default GITHUB_TOKEN workflow permissions (advisory audit column).
      if wf_json="$(gh api "/repos/${full_name}/actions/permissions/workflow" 2>/dev/null)"; then
        wf_perms="$(jq -r '.default_workflow_permissions // "unknown"' <<<"$wf_json")"
      fi

      # 4. Read current fork PR contributor approval policy.
      if approval_json="$(gh api "/repos/${full_name}/actions/permissions/fork-pr-contributor-approval" 2>&1)"; then
        current_policy="$(jq -r '.approval_policy // "unknown"' <<<"$approval_json")"

        if [[ "$current_policy" == "$TARGET_POLICY" ]]; then
          status="OK"
          count_ok=$((count_ok + 1))
        elif [[ "$APPLY" == true ]]; then
          if put_err="$(gh api -X PUT \
            -H "Accept: application/vnd.github+json" \
            -H "X-GitHub-Api-Version: 2022-11-28" \
            "/repos/${full_name}/actions/permissions/fork-pr-contributor-approval" \
            -f "approval_policy=${TARGET_POLICY}" 2>&1)"; then
            status="UPDATED"
            detail="changed from ${current_policy} to ${TARGET_POLICY}"
            current_policy="${TARGET_POLICY}"
            count_updated=$((count_updated + 1))
          else
            status="ERROR"
            detail="failed to update approval_policy: ${put_err}"
            count_errors=$((count_errors + 1))
          fi
        else
          status="WOULD_UPDATE"
          detail="would change ${current_policy} -> ${TARGET_POLICY}"
          count_drifted=$((count_drifted + 1))
        fi
      else
        status="ERROR"
        detail="failed to read fork-pr-contributor-approval: ${approval_json}"
        count_errors=$((count_errors + 1))
      fi
    fi
  fi

  if [[ "$JSON_OUTPUT" == true ]]; then
    json_records+=("$(jq -n \
      --arg repo "$full_name" \
      --arg actions_enabled "$actions_enabled" \
      --arg approval_policy "$current_policy" \
      --arg default_workflow_permissions "$wf_perms" \
      --arg status "$status" \
      --arg detail "$detail" \
      '{
        repository: $repo,
        actions_enabled: (if $actions_enabled == "true" then true elif $actions_enabled == "false" then false else null end),
        approval_policy: (if $approval_policy == "-" then null else $approval_policy end),
        default_workflow_permissions: (if $default_workflow_permissions == "-" then null else $default_workflow_permissions end),
        status: $status,
        detail: (if $detail == "" then null else $detail end)
      }')")
  else
    status_col="$status"
    if [[ -n "$detail" && "$status" == "SKIPPED" ]]; then
      status_col="${status} (${detail})"
    elif [[ -n "$detail" && "$status" == "ERROR" ]]; then
      status_col="${status}"
    fi
    printf "%-36s %-8s %-38s %-10s %s\n" \
      "$full_name" "$actions_enabled" "$current_policy" "$wf_perms" "$status_col"
    if [[ "$status" == "ERROR" && -n "$detail" ]]; then
      echo "  -> ${detail}" >&2
    fi
  fi
done

total="${#TARGET_REPOS[@]}"

if [[ "$JSON_OUTPUT" == true ]]; then
  printf '%s\n' "${json_records[@]}" | jq -s \
    --arg owner "$OWNER" \
    --arg policy "$TARGET_POLICY" \
    --arg mode "$([[ "$APPLY" == true ]] && echo "apply" || echo "dry-run")" \
    --argjson total "$total" \
    --argjson ok "$count_ok" \
    --argjson drifted "$count_drifted" \
    --argjson updated "$count_updated" \
    --argjson skipped "$count_skipped" \
    --argjson errors "$count_errors" \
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
else
  echo ""
  echo "Summary: total=${total} ok=${count_ok} drifted=${count_drifted} updated=${count_updated} skipped=${count_skipped} errors=${count_errors}"
  if [[ "$APPLY" == false && "$count_drifted" -gt 0 ]]; then
    echo "Dry-run only: re-run with --apply to enforce '${TARGET_POLICY}' on ${count_drifted} drifted repo(s)."
  fi
fi

if [[ "$count_errors" -gt 0 ]]; then
  exit 1
fi
if [[ "$CHECK_MODE" == true && "$count_drifted" -gt 0 ]]; then
  exit 2
fi
exit 0
