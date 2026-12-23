import {
  manualRunJobs,
  PROJECTS_LIMIT,
  RUNS_FETCH_MAX,
  getDispatchInputs,
  grpcProblem,
  iso,
  listProjects,
  listUndeclaredRepos,
  parseBranch,
  parseCommit,
  parseId,
  projectMode,
  resolveCommit,
  resolveGitHubRepoId,
  runActor,
  runView,
  type ProjectModeName,
} from "$lib/server/ci";
import {
  DEFAULT_BRANCH_PROJECTS_MAX,
  DEFAULT_BRANCH_RUNS_MAX,
  matchDefaultBranchRuns,
  normalizeDefaultBranch,
  type DefaultBranchRunSummary,
} from "$lib/projects";
import { ProjectMode, ProjectVisibility, RunState } from "$lib/proto/garimpo/v1/types";
import { DISPATCH_INPUT_FIELD_PREFIX, type DispatchInputSpecView, type RunView } from "$lib/runs";
import { control, describeGrpcError, grpcStatusToHttp, invariant, unary } from "$lib/server/grpc";
import { fail, redirect } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

invariant(
  PROJECTS_LIMIT <= DEFAULT_BRANCH_PROJECTS_MAX,
  "PROJECTS_LIMIT must not exceed DEFAULT_BRANCH_PROJECTS_MAX",
);
invariant(
  RUNS_FETCH_MAX <= DEFAULT_BRANCH_RUNS_MAX,
  "RUNS_FETCH_MAX must not exceed DEFAULT_BRANCH_RUNS_MAX",
);

const SLUG_PATTERN = /^[a-z0-9]+(-[a-z0-9]+)*$/;
const LOGIN_PATTERN = /^[A-Za-z0-9]([A-Za-z0-9-]{0,37}[A-Za-z0-9])?$/;
const REPO_PATTERN = /^[A-Za-z0-9._-]{1,100}$/;

type UndeclaredRepoView = {
  repository: string;
  githubOwner: string;
  githubRepo: string;
  githubRepoId: string;
  installationId: string;
  visibility: string;
  defaultBranch: string;
  archived: boolean;
  suggestedSlug: string;
  projectsTomlSnippet: string;
};

type UndeclaredState =
  | { kind: "not_configured" }
  | { kind: "listed"; repos: UndeclaredRepoView[] }
  | { kind: "error"; problem: string };

async function loadUndeclaredState(): Promise<UndeclaredState> {
  try {
    const response = await listUndeclaredRepos();
    const outcome = response.outcome;
    switch (outcome.oneofKind) {
      case "notConfigured":
        return { kind: "not_configured" };
      case "listed":
        return {
          kind: "listed",
          repos: outcome.listed.repos.map((repo) => ({
            repository: `${repo.githubOwner}/${repo.githubRepo}`,
            githubOwner: repo.githubOwner,
            githubRepo: repo.githubRepo,
            githubRepoId: repo.githubRepoId.toString(),
            installationId: repo.installationId.toString(),
            visibility: repo.visibility === ProjectVisibility.PRIVATE ? "private" : "public",
            defaultBranch: repo.defaultBranch,
            archived: repo.archived,
            suggestedSlug: repo.suggestedSlug,
            projectsTomlSnippet: repo.projectsTomlSnippet,
          })),
        };
      case "error":
        return { kind: "error", problem: outcome.error };
      case undefined:
        return {
          kind: "error",
          problem: "ListUndeclaredRepos returned an empty response.",
        };
    }
  } catch (caught) {
    console.error("ListUndeclaredRepos failed:", caught);
    return { kind: "error", problem: grpcProblem(caught) };
  }
}

type RecentRunsResult =
  | { readonly ok: true; readonly runs: readonly RunView[] }
  | { readonly ok: false; readonly problem: string };

async function loadRecentRuns(): Promise<RecentRunsResult> {
  try {
    const client = control();
    const response = await unary(client, client.listRuns, { limit: RUNS_FETCH_MAX });
    invariant(
      response.runs.length <= RUNS_FETCH_MAX,
      `ListRuns returned ${response.runs.length} runs for limit ${RUNS_FETCH_MAX}`,
    );
    const seenIds = new Set<bigint>();
    const runs: RunView[] = [];
    for (const run of response.runs) {
      invariant(run.id > 0n, "ListRuns returned non-positive run id");
      invariant(run.projectId > 0n, "ListRuns returned non-positive project id");
      invariant(!seenIds.has(run.id), `ListRuns repeated run #${run.id}`);
      invariant(run.refName.trim().length > 0, `ListRuns run #${run.id} missing refName`);
      invariant(run.headSha.trim().length > 0, `ListRuns run #${run.id} missing headSha`);
      seenIds.add(run.id);
      runs.push(runView(run));
    }
    return { ok: true, runs };
  } catch (caught) {
    console.error("ListRuns for projects overview failed:", caught);
    return { ok: false, problem: grpcProblem(caught) };
  }
}

async function loadHeldRunCounts(): Promise<Record<string, number> | null> {
  try {
    const client = control();
    const response = await unary(client, client.listRuns, {
      state: RunState.HELD,
      limit: RUNS_FETCH_MAX,
    });
    const counts: Record<string, number> = {};
    for (const run of response.runs) {
      if (run.state !== RunState.HELD) {
        continue;
      }
      const key = run.projectId.toString();
      counts[key] = (counts[key] ?? 0) + 1;
    }
    return counts;
  } catch (caught) {
    console.error("ListRuns for held runs overview failed:", caught);
    return null;
  }
}

export const load: PageServerLoad = async ({ depends, url }) => {
  depends("garimpo:projects");
  const undeclaredState = loadUndeclaredState();
  const recentRunsPromise = loadRecentRuns();
  const heldRunCountsPromise = loadHeldRunCounts();

  let projects: {
    id: string;
    slug: string;
    repository: string;
    githubRepoId: string | null;
    defaultBranch: string;
    visibility: string;
    mode: ProjectModeName;
    labels: string[];
    trustedAuthors: string[];
    allowForks: boolean;
    enabled: boolean;
    managedInGit: boolean;
    holdBotPullRequests: boolean;
    heldRunCount: number;
    appInstalled: boolean;
    appVisible: boolean;
    lastRunHasX8664LinuxChecks: boolean | null;
    configSyncError: string | null;
    configSyncErrorAt: string | null;
    defaultBranchRun: DefaultBranchRunSummary | null;
    dispatchInputs: DispatchInputSpecView[];
  }[] = [];
  let problem: string | null = null;
  try {
    const listed = await listProjects();
    invariant(
      listed.length <= PROJECTS_LIMIT,
      `ListProjects returned ${listed.length} projects for limit ${PROJECTS_LIMIT}`,
    );
    const seenProjectIds = new Set<bigint>();
    projects = listed.map((project) => {
      invariant(project.id > 0n, "ListProjects returned non-positive project id");
      invariant(!seenProjectIds.has(project.id), `ListProjects repeated project #${project.id}`);
      seenProjectIds.add(project.id);
      const githubRepoId =
        project.githubRepoId === undefined ? null : project.githubRepoId.toString();
      const appInstalled = project.installationId !== undefined;
      return {
        id: project.id.toString(),
        slug: project.slug,
        repository: `${project.githubOwner}/${project.githubRepo}`,
        githubRepoId,
        defaultBranch: normalizeDefaultBranch(project.defaultBranch),
        visibility: project.visibility === ProjectVisibility.PRIVATE ? "private" : "public",
        mode: projectMode(project.mode),
        labels: project.defaultLabels,
        trustedAuthors: project.trustPolicy?.trustedAuthors ?? [],
        allowForks: project.trustPolicy?.allowForks ?? false,
        enabled: project.enabled,
        managedInGit: project.managedInGit,
        holdBotPullRequests: project.holdBotPullRequests,
        heldRunCount: 0,
        appInstalled,
        appVisible: appInstalled && githubRepoId !== null,
        lastRunHasX8664LinuxChecks: project.lastRunHasX8664LinuxChecks ?? null,
        configSyncError: project.configSyncError ?? null,
        configSyncErrorAt: iso(project.configSyncErrorAt),
        defaultBranchRun: null,
        dispatchInputs: [],
      };
    });
  } catch (caught) {
    console.error("ListProjects failed:", caught);
    problem = grpcProblem(caught);
  }

  const DISPATCH_INPUTS_CONCURRENCY_MAX = 8;
  const loadDispatchInputsForProjects = async (): Promise<DispatchInputSpecView[][]> => {
    const results: DispatchInputSpecView[][] = projects.map(() => []);
    let nextIndex = 0;
    const workerCount = Math.min(DISPATCH_INPUTS_CONCURRENCY_MAX, projects.length);
    const workers = Array.from({ length: workerCount }, async () => {
      while (nextIndex < projects.length) {
        const index = nextIndex;
        nextIndex += 1;
        const project = projects[index];
        if (!project.enabled || !project.appVisible) {
          continue;
        }
        const parsedId = parseId(project.id);
        if (parsedId === null) {
          continue;
        }
        try {
          results[index] = await getDispatchInputs(parsedId, project.defaultBranch);
        } catch (caught) {
          console.warn(`GetDispatchInputs failed for project #${project.id}:`, caught);
        }
      }
    });
    await Promise.all(workers);
    return results;
  };
  const dispatchInputsPromise = loadDispatchInputsForProjects();

  const [recentRuns, heldRunCounts, resolvedDispatchInputs] = await Promise.all([
    recentRunsPromise,
    heldRunCountsPromise,
    dispatchInputsPromise,
  ]);
  const runsProblem = recentRuns.ok ? null : recentRuns.problem;
  const matchedRuns =
    projects.length > 0 && recentRuns.ok && recentRuns.runs.length > 0
      ? matchDefaultBranchRuns(projects, recentRuns.runs)
      : {};
  const fallbackHeldCounts: Record<string, number> = {};
  if (heldRunCounts === null && recentRuns.ok) {
    for (const run of recentRuns.runs) {
      if (run.state === "held") {
        fallbackHeldCounts[run.projectId] = (fallbackHeldCounts[run.projectId] ?? 0) + 1;
      }
    }
  }
  const effectiveHeldCounts = heldRunCounts ?? fallbackHeldCounts;
  if (projects.length > 0) {
    projects = projects.map((project, index) => ({
      ...project,
      heldRunCount: effectiveHeldCounts[project.id] ?? 0,
      defaultBranchRun: matchedRuns[project.id] ?? null,
      dispatchInputs: resolvedDispatchInputs[index] ?? [],
    }));
  }

  return {
    projects,
    problem,
    runsProblem,
    undeclaredState:
      url.searchParams.get("discovery") === "wait" ? await undeclaredState : undeclaredState,
  };
};

type UpsertValues = {
  slug: string;
  owner: string;
  repo: string;
  repoId: string;
  installationId: string;
  defaultBranch: string;
  isPrivate: boolean;
  mode: ProjectModeName;
  createOnly: boolean;
};

type RunValues = {
  branch: string;
  sha: string;
  inputs?: Record<string, string>;
};

function collectDispatchInputs(form: FormData): Record<string, string> {
  const inputs: Record<string, string> = {};
  for (const [key, value] of form.entries()) {
    if (!key.startsWith(DISPATCH_INPUT_FIELD_PREFIX) || typeof value !== "string") {
      continue;
    }
    const name = key.slice(DISPATCH_INPUT_FIELD_PREFIX.length);
    if (name.length > 0) {
      inputs[name] = value;
    }
  }
  return inputs;
}

type RunSubmission = { projectId: string; values: RunValues };

function runFail(status: number, submission: RunSubmission | null, problem: string) {
  return fail(status, {
    action: "run" as const,
    ...(submission ?? { projectId: null, values: null }),
    advancedNeeded: false,
    problem,
  });
}

function upsertFail(status: number, values: UpsertValues, problem: string, advancedNeeded = false) {
  return fail(status, {
    action: "upsert" as const,
    projectId: null,
    values,
    advancedNeeded,
    problem,
  });
}

function text(form: FormData, name: string): string {
  const value = form.get(name);
  return typeof value === "string" ? value : "";
}

export const actions: Actions = {
  run: async ({ request }) => {
    const form = await request.formData();
    const projectId = parseId(text(form, "projectId"));
    if (projectId === null) {
      return runFail(400, null, "Choose a project before starting a run.");
    }
    const inputs = collectDispatchInputs(form);
    const values: RunValues =
      Object.keys(inputs).length > 0
        ? { branch: text(form, "branch"), sha: text(form, "sha"), inputs }
        : { branch: text(form, "branch"), sha: text(form, "sha") };
    const submission: RunSubmission = {
      projectId: projectId.toString(),
      values,
    };
    const branch = parseBranch(submission.values.branch);
    if (branch === null) {
      return runFail(
        400,
        submission,
        "Enter a valid branch name (letters, numbers, dots, underscores, hyphens, " +
          "or slashes, without '..' or leading/trailing slashes).",
      );
    }
    const pasted = submission.values.sha.trim();
    let projects;
    try {
      projects = await listProjects();
    } catch (caught) {
      console.error("ListProjects before TriggerRun failed:", caught);
      return runFail(502, submission, grpcProblem(caught));
    }
    const project = projects.find((candidate) => candidate.id === projectId);
    if (project === undefined) {
      return runFail(404, null, "That project could not be found. Refresh the page and try again.");
    }
    if (project.installationId === undefined || project.githubRepoId === undefined) {
      return runFail(
        400,
        submission,
        `GitHub App cannot see ${project.githubOwner}/${project.githubRepo}; ` +
          "grant App access to run builds.",
      );
    }
    let headSha: string;
    if (pasted.length > 0) {
      const parsed = parseCommit(pasted);
      if (parsed === null) {
        return runFail(
          400,
          submission,
          "Enter a full 40-character hexadecimal commit SHA, " +
            "or leave the commit field blank to use the latest commit on the branch.",
        );
      }
      headSha = parsed;
    } else {
      const resolved = await resolveCommit(project, branch);
      if (!resolved.ok) {
        return runFail(502, submission, resolved.problem);
      }
      headSha = resolved.sha;
    }
    let runId: string;
    try {
      const client = control();
      const response = await unary(client, client.triggerRun, {
        projectId,
        trigger: { oneofKind: "manual", manual: { inputs } },
        refName: `refs/heads/${branch}`,
        headSha,
        actor: runActor(),
        jobs: manualRunJobs(project),
      });
      if (response.run === undefined) {
        console.error("TriggerRun returned no run in response");
        return runFail(
          502,
          submission,
          "The run could not be started because the control plane returned " +
            "an incomplete response. Please try again.",
        );
      }
      runId = response.run.id.toString();
    } catch (caught) {
      console.error("TriggerRun failed:", caught);
      const error = describeGrpcError(caught, { service: "control" });
      return runFail(grpcStatusToHttp(error.code), submission, error.message);
    }
    redirect(303, `/runs/${runId}`);
  },

  upsert: async ({ request }) => {
    const form = await request.formData();
    const slug = text(form, "slug").trim();
    const owner = text(form, "owner").trim();
    const repo = text(form, "repo").trim();
    const repoIdRaw = text(form, "repoId").trim();
    const installationIdRaw = text(form, "installationId").trim();
    const rawDefaultBranch = text(form, "defaultBranch").trim();
    const defaultBranch = form.has("defaultBranch") ? parseBranch(rawDefaultBranch) : undefined;
    const isPrivate = form.get("private") === "on";
    const rawMode = text(form, "mode").trim();
    const mode: ProjectModeName | null =
      !form.has("mode") || rawMode === "gate" ? "gate" : rawMode === "shadow" ? "shadow" : null;
    const values: UpsertValues = {
      slug,
      owner,
      repo,
      repoId: repoIdRaw,
      installationId: installationIdRaw,
      defaultBranch: form.has("defaultBranch") ? rawDefaultBranch : "main",
      createOnly: form.has("createOnly"),
      isPrivate,
      mode: mode ?? "gate",
    };
    if (!SLUG_PATTERN.test(slug) || slug.length > 64) {
      return upsertFail(
        400,
        values,
        "Use lowercase letters, numbers, and single hyphens for the project slug " +
          "(for example, my-service).",
      );
    }
    if (!LOGIN_PATTERN.test(owner) || owner.includes("--")) {
      return upsertFail(
        400,
        values,
        "Enter a valid GitHub username or organization name " +
          "(letters, numbers, and single hyphens, up to 39 characters).",
      );
    }
    if (!REPO_PATTERN.test(repo) || repo === "." || repo === "..") {
      return upsertFail(
        400,
        values,
        "Enter a valid GitHub repository name (letters, numbers, dots, underscores, or hyphens).",
      );
    }
    if (defaultBranch === null) {
      return upsertFail(
        400,
        values,
        "Enter a valid branch name (letters, numbers, dots, underscores, hyphens, " +
          "or slashes, without '..' or leading/trailing slashes).",
      );
    }
    if (mode === null) {
      return upsertFail(400, values, "Pick gate or shadow mode.");
    }

    let repoId: bigint;
    if (repoIdRaw.length > 0) {
      const parsed = parseId(repoIdRaw);
      if (parsed === null) {
        return upsertFail(
          400,
          values,
          "Enter a positive whole number for the repository ID, " +
            "or leave it blank to look it up automatically from GitHub.",
          true,
        );
      }
      repoId = parsed;
    } else {
      const resolved = await resolveGitHubRepoId(owner, repo);
      if (!resolved.ok) {
        return upsertFail(400, values, resolved.problem, true);
      }
      repoId = resolved.repoId;
    }

    let installationId: bigint | null = null;
    if (installationIdRaw.length > 0) {
      installationId = parseId(installationIdRaw);
      if (installationId === null) {
        return upsertFail(
          400,
          values,
          "Enter a positive whole number for the GitHub App installation ID.",
          true,
        );
      }
    } else {
      try {
        const existing = await listProjects();
        const ownerLower = owner.toLowerCase();
        const repoLower = repo.toLowerCase();
        const match = existing.find(
          (candidate) =>
            candidate.githubRepoId === repoId &&
            candidate.githubOwner.toLowerCase() === ownerLower &&
            candidate.githubRepo.toLowerCase() === repoLower,
        );
        installationId = match?.installationId ?? null;
      } catch (caught) {
        return upsertFail(502, values, grpcProblem(caught), true);
      }
      if (installationId === null) {
        return upsertFail(
          400,
          values,
          "Could not determine the GitHub App installation ID automatically. " +
            "Expand Advanced and enter the installation ID for this repository.",
          true,
        );
      }
    }
    try {
      const client = control();
      await unary(client, client.upsertProject, {
        slug,
        githubOwner: owner,
        githubRepo: repo,
        githubRepoId: repoId,
        installationId,
        visibility: isPrivate
          ? { oneofKind: "private", private: {} }
          : { oneofKind: "public", public: {} },
        trustPolicy: {
          oneofKind: "trustedAuthorsOnly",
          trustedAuthorsOnly: { trustedAuthors: [owner], allowForks: false },
        },
        defaultLabels: [],
        enabled: true,
        createOnly: values.createOnly,
        mode: form.has("mode")
          ? mode === "shadow"
            ? ProjectMode.SHADOW
            : ProjectMode.GATE
          : undefined,
        defaultBranch,
      });
    } catch (caught) {
      const error = describeGrpcError(caught, { service: "control" });
      return upsertFail(grpcStatusToHttp(error.code), values, error.message);
    }
    redirect(303, "/projects");
  },
};
