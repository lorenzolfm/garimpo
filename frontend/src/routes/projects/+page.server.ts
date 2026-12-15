import {
  MANUAL_JOB_NAME,
  grpcProblem,
  listProjects,
  listUndeclaredRepos,
  parseBranch,
  parseCommit,
  parseId,
  projectMode,
  resolveCommit,
  runActor,
  type ProjectModeName,
} from "$lib/server/ci";
import { ProjectMode, ProjectVisibility } from "$lib/proto/garimpo/v1/types";
import { control, unary } from "$lib/server/grpc";
import { fail, redirect } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

const SLUG_PATTERN = /^[a-z0-9]+(-[a-z0-9]+)*$/;
const LOGIN_PATTERN = /^[A-Za-z0-9]([A-Za-z0-9-]{0,37}[A-Za-z0-9])?$/;
const REPO_PATTERN = /^[A-Za-z0-9._-]{1,100}$/;

export const load: PageServerLoad = async () => {
  const [projectsResult, undeclaredResult] = await Promise.allSettled([
    listProjects(),
    listUndeclaredRepos(),
  ]);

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
    appInstalled: boolean;
    appVisible: boolean;
    lastRunHasX8664LinuxChecks: boolean | null;
  }[] = [];
  let problem: string | null = null;
  if (projectsResult.status === "fulfilled") {
    projects = projectsResult.value.map((project) => {
      const githubRepoId =
        project.githubRepoId === undefined ? null : project.githubRepoId.toString();
      const appInstalled = project.installationId !== undefined;
      return {
        id: project.id.toString(),
        slug: project.slug,
        repository: `${project.githubOwner}/${project.githubRepo}`,
        githubRepoId,
        defaultBranch: project.defaultBranch || "main",
        visibility: project.visibility === ProjectVisibility.PRIVATE ? "private" : "public",
        mode: projectMode(project.mode),
        labels: project.defaultLabels,
        trustedAuthors: project.trustPolicy?.trustedAuthors ?? [],
        allowForks: project.trustPolicy?.allowForks ?? false,
        enabled: project.enabled,
        managedInGit: project.managedInGit,
        appInstalled,
        appVisible: appInstalled && githubRepoId !== null,
        lastRunHasX8664LinuxChecks: project.lastRunHasX8664LinuxChecks ?? null,
      };
    });
  } else {
    console.error("ListProjects failed:", projectsResult.reason);
    problem = grpcProblem(projectsResult.reason);
  }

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

  let undeclaredState: UndeclaredState;
  if (undeclaredResult.status === "fulfilled") {
    const outcome = undeclaredResult.value.outcome;
    switch (outcome.oneofKind) {
      case "notConfigured":
        undeclaredState = { kind: "not_configured" };
        break;
      case "listed":
        undeclaredState = {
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
        break;
      case "error":
        undeclaredState = { kind: "error", problem: outcome.error };
        break;
      case undefined:
        undeclaredState = {
          kind: "error",
          problem: "ListUndeclaredRepos returned an empty response.",
        };
        break;
    }
  } else {
    console.error("ListUndeclaredRepos failed:", undeclaredResult.reason);
    undeclaredState = { kind: "error", problem: grpcProblem(undeclaredResult.reason) };
  }

  return {
    pageTitle: "Projects",
    projects,
    problem,
    undeclaredState,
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
};

function runFail(status: number, projectId: bigint | null, problem: string) {
  return fail(status, {
    action: "run" as const,
    projectId: projectId === null ? null : projectId.toString(),
    values: null,
    problem,
  });
}

function upsertFail(status: number, values: UpsertValues, problem: string) {
  return fail(status, { action: "upsert" as const, projectId: null, values, problem });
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
      return runFail(400, null, "Pick a project.");
    }
    const branch = parseBranch(text(form, "branch"));
    if (branch === null) {
      return runFail(400, projectId, "Not a branch name.");
    }
    const pasted = text(form, "sha").trim();
    let projects;
    try {
      projects = await listProjects();
    } catch (caught) {
      return runFail(502, projectId, grpcProblem(caught));
    }
    const project = projects.find((candidate) => candidate.id === projectId);
    if (project === undefined) {
      return runFail(404, null, "No such project.");
    }
    if (project.installationId === undefined || project.githubRepoId === undefined) {
      return runFail(
        400,
        projectId,
        `GitHub App cannot see ${project.githubOwner}/${project.githubRepo}; ` +
          "grant App access to run builds.",
      );
    }
    let headSha: string;
    if (pasted.length > 0) {
      const parsed = parseCommit(pasted);
      if (parsed === null) {
        return runFail(400, projectId, "A commit SHA is 40 hex digits.");
      }
      headSha = parsed;
    } else {
      const resolved = await resolveCommit(project, branch);
      if (!resolved.ok) {
        return runFail(502, projectId, resolved.problem);
      }
      headSha = resolved.sha;
    }
    let runId: string;
    try {
      const client = control();
      const response = await unary(client, client.triggerRun, {
        projectId,
        trigger: { oneofKind: "manual", manual: {} },
        refName: `refs/heads/${branch}`,
        headSha,
        actor: runActor(),
        jobs: [
          {
            name: MANUAL_JOB_NAME,
            kind: { kind: { oneofKind: "nixEval", nixEval: {} } },
            dependsOn: [],
            requiredArch: { arch: { oneofKind: "x8664", x8664: {} } },
            requiredLabels: project.defaultLabels,
            specJson: "{}",
            maxAttempts: 1,
          },
        ],
      });
      if (response.run === undefined) {
        return runFail(502, projectId, "TriggerRun returned no run.");
      }
      runId = response.run.id.toString();
    } catch (caught) {
      console.error("TriggerRun failed:", caught);
      return runFail(502, projectId, grpcProblem(caught));
    }
    redirect(303, `/runs/${runId}`);
  },

  upsert: async ({ request }) => {
    const form = await request.formData();
    const slug = text(form, "slug").trim();
    const owner = text(form, "owner").trim();
    const repo = text(form, "repo").trim();
    const repoId = parseId(text(form, "repoId").trim());
    const installationId = parseId(text(form, "installationId").trim());
    const rawDefaultBranch = text(form, "defaultBranch").trim();
    const defaultBranch = rawDefaultBranch.length === 0 ? "main" : parseBranch(rawDefaultBranch);
    const isPrivate = form.get("private") === "on";
    const rawMode = text(form, "mode").trim();
    const mode: ProjectModeName | null =
      rawMode === "" || rawMode === "gate" ? "gate" : rawMode === "shadow" ? "shadow" : null;
    const values: UpsertValues = {
      slug,
      owner,
      repo,
      repoId: text(form, "repoId"),
      installationId: text(form, "installationId"),
      defaultBranch: rawDefaultBranch || "main",
      isPrivate,
      mode: mode ?? "gate",
    };
    if (!SLUG_PATTERN.test(slug) || slug.length > 64) {
      return upsertFail(400, values, "A slug is lowercase words joined by '-'.");
    }
    if (!LOGIN_PATTERN.test(owner) || owner.includes("--")) {
      return upsertFail(400, values, "The owner is a GitHub login.");
    }
    if (!REPO_PATTERN.test(repo) || repo === "." || repo === "..") {
      return upsertFail(400, values, "Not a GitHub repository name.");
    }
    if (repoId === null || installationId === null) {
      return upsertFail(
        400,
        values,
        "The repository id and the GitHub App installation id are positive integers.",
      );
    }
    if (defaultBranch === null) {
      return upsertFail(400, values, "Not a branch name.");
    }
    if (mode === null) {
      return upsertFail(400, values, "Pick gate or shadow mode.");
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
        mode: mode === "shadow" ? ProjectMode.SHADOW : ProjectMode.GATE,
        defaultBranch,
      });
    } catch (caught) {
      console.error("UpsertProject failed:", caught);
      return upsertFail(502, values, grpcProblem(caught));
    }
    redirect(303, "/projects");
  },
};
