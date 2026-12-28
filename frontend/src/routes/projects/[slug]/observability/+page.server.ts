import { parseAnalysisKind, type ProbeReviewView, type ProjectAnalysesView } from "$lib/analyses";
import { isValidProjectSlug } from "$lib/fuzz";
import {
  feedsOfSources,
  isValidKubernetesNamespace,
  isValidLokiSelector,
  isValidProbeName,
  isValidServiceName,
  isValidUuid,
  normalizeProbeQueryInput,
  parseServiceNamesInput,
  type ProbeFeedView,
} from "$lib/observability";
import {
  PROJECT_OBSERVABILITY_DEPENDENCY,
  parseCheckName,
  parseWindowDays,
  resolveServerSelectedCheck,
  type ProjectPerformanceView,
  type WindowDays,
} from "$lib/performance";
import {
  acceptProbe,
  listProjectAnalyses,
  rejectProbe,
  requestAnalysis,
  setAnalysisEnabled,
  tryProbe,
  type EditedProbe,
} from "$lib/server/analyses";
import { readFormString, requireAuthenticatedSession } from "$lib/server/auth";
import { getProjectPerformance, grpcCode, grpcProblem } from "$lib/server/ci";
import { handleCreateInsightAction } from "$lib/server/insights";
import { dataSourcesProblem, listDataSources, suggestMapping } from "$lib/server/data-sources";
import {
  deleteProjectProbe,
  getProjectObservabilityBySlug,
  observabilityProblem,
  setProjectObservability,
  setProjectProbeEnabled,
  upsertProjectProbe,
} from "$lib/server/observability";
import { parseProbeKind, parseSeverity, readEditedProbe } from "$lib/server/probe-form";
import { status as GrpcStatus } from "@grpc/grpc-js";
import { error, fail } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

const PROBE_NAME_PROBLEM =
  "Probe name must start with a lowercase letter and use only lowercase letters, digits, " +
  "or '-' (max 64 bytes).";

interface ConnectedFeeds {
  dataSources: number | null;
  feeds: ProbeFeedView[];
  feedsProblem: string | null;
}

async function connectedFeeds(session: App.Locals["session"]): Promise<ConnectedFeeds> {
  if (session?.status !== "authenticated") {
    return { dataSources: null, feeds: [], feedsProblem: null };
  }
  try {
    const sources = await listDataSources(session.token);
    return { dataSources: sources.length, feeds: feedsOfSources(sources), feedsProblem: null };
  } catch (caught) {
    const feedsProblem = dataSourcesProblem(caught).message;
    return { dataSources: null, feeds: [], feedsProblem };
  }
}

interface ProjectAnalysisState {
  analysis: ProjectAnalysesView | null;
  analysisProblem: string | null;
}

async function projectAnalysis(
  session: App.Locals["session"],
  observability: Promise<{ projectPublicId: string }>,
): Promise<ProjectAnalysisState> {
  if (session?.status !== "authenticated") {
    return { analysis: null, analysisProblem: null };
  }
  const { projectPublicId } = await observability;
  try {
    const analysis = await listProjectAnalyses(session.token, projectPublicId);
    return { analysis, analysisProblem: null };
  } catch (caught) {
    return { analysis: null, analysisProblem: observabilityProblem(caught).message };
  }
}

function nonEmptyProblem(caught: unknown): string {
  const message = grpcProblem(caught).trim();
  return message.length > 0 ? message : "unexpected error";
}

export type ProjectObservabilityState =
  | {
      kind: "ready";
      selectedCheck: string | null;
      performance: ProjectPerformanceView;
    }
  | {
      kind: "performance_error";
      selectedCheck: string | null;
      problem: string;
    };

export const load: PageServerLoad = async ({ params, parent, locals, url, depends }) => {
  const session = requireAuthenticatedSession(locals);
  const slug = params.slug;
  if (!isValidProjectSlug(slug)) {
    error(404, "No such project.");
  }
  depends(PROJECT_OBSERVABILITY_DEPENDENCY);
  const { project } = await parent();
  const windowDays: WindowDays = parseWindowDays(url.searchParams.get("days"));
  const requestedCheck = parseCheckName(url.searchParams.get("check"));

  const observabilityPromise = getProjectObservabilityBySlug(slug);
  const performancePromise: Promise<ProjectObservabilityState> = getProjectPerformance(
    session.token,
    BigInt(project.id),
    windowDays,
  )
    .then((performance): ProjectObservabilityState => ({
      kind: "ready",
      selectedCheck: resolveServerSelectedCheck(performance.checkDurationSeries, requestedCheck),
      performance,
    }))
    .catch((caught): ProjectObservabilityState => {
      console.error("GetProjectPerformance failed:", caught);
      return {
        kind: "performance_error",
        selectedCheck: requestedCheck,
        problem: nonEmptyProblem(caught),
      };
    });

  let obsData;
  let connected: ConnectedFeeds;
  let analysed: ProjectAnalysisState;
  try {
    [obsData, connected, analysed] = await Promise.all([
      observabilityPromise,
      connectedFeeds(locals.session),
      projectAnalysis(locals.session, observabilityPromise),
    ]);
  } catch (caught) {
    if (grpcCode(caught) === GrpcStatus.NOT_FOUND) {
      error(404, "No such project.");
    }
    if (grpcCode(caught) === null) {
      throw caught;
    }
    console.error("GetProjectObservability failed:", caught);
    error(502, grpcProblem(caught));
  }

  const state = await performancePromise;
  return {
    ...connected,
    ...analysed,
    pageTitle: `${slug} · Observability`,
    canManage: locals.session !== null,
    observability: obsData.observability,
    probes: obsData.probes,
    windowDays,
    state,
  };
};

function readProposal(form: FormData): string | null {
  const proposalPublicId = readFormString(form, "proposalPublicId").trim();
  return isValidUuid(proposalPublicId) ? proposalPublicId : null;
}

function readReviewedProbe(form: FormData): EditedProbe | string {
  const kind = parseProbeKind(readFormString(form, "kind").trim());
  return kind === null ? "Kind must be metrics, logs, or traces." : readEditedProbe(form, kind);
}

function reviewFailure(status: number, proposalPublicId: string, problem: string) {
  const review: ProbeReviewView = { proposalPublicId, problem, tried: null };
  return fail(status, { review });
}

export const actions: Actions = {
  createInsight: async ({ locals, request, params }) => {
    const session = requireAuthenticatedSession(locals);
    return handleCreateInsightAction(session.token, request, { pinnedProjectSlug: params.slug });
  },

  setAnalysisEnabled: async (event) => {
    const session = requireAuthenticatedSession(event.locals);
    const slug = event.params.slug;
    if (!isValidProjectSlug(slug)) {
      return fail(404, { analysisError: "Unknown project." });
    }
    const form = await event.request.formData();
    const enabledRaw = readFormString(form, "enabled").trim();
    if (enabledRaw !== "true" && enabledRaw !== "false") {
      return fail(400, { analysisError: "Invalid request." });
    }
    try {
      const { projectPublicId } = await getProjectObservabilityBySlug(slug);
      const saved = await setAnalysisEnabled(session.token, projectPublicId, enabledRaw === "true");
      if (saved.enabled) {
        return { analysisMessage: `Analysis is on for ${slug}.` };
      }
      const cancelled = saved.cancelled > 0 ? ` Cancelled ${saved.cancelled} that were open.` : "";
      return { analysisMessage: `Analysis is off for ${slug}.${cancelled}` };
    } catch (caught) {
      const problem = observabilityProblem(caught);
      return fail(problem.status, { analysisError: problem.message });
    }
  },

  requestAnalysis: async (event) => {
    const session = requireAuthenticatedSession(event.locals);
    const slug = event.params.slug;
    if (!isValidProjectSlug(slug)) {
      return fail(404, { analysisError: "Unknown project." });
    }
    const form = await event.request.formData();
    const kind = parseAnalysisKind(readFormString(form, "kind").trim());
    if (kind === null) {
      return fail(400, { analysisError: "Choose what to analyze." });
    }
    try {
      const { projectPublicId } = await getProjectObservabilityBySlug(slug);
      const asked = await requestAnalysis(session.token, projectPublicId, kind);
      return {
        analysisMessage: asked.alreadyOpen
          ? "One is open already, so no other was queued."
          : "Queued. It starts when a runner is free.",
      };
    } catch (caught) {
      const problem = observabilityProblem(caught);
      return fail(problem.status, { analysisError: problem.message });
    }
  },

  tryProbe: async (event) => {
    const session = requireAuthenticatedSession(event.locals);
    const form = await event.request.formData();
    const proposalPublicId = readProposal(form);
    if (proposalPublicId === null) {
      return fail(400, { analysisError: "No such proposed probe." });
    }
    const edited = readReviewedProbe(form);
    if (typeof edited === "string") {
      return reviewFailure(400, proposalPublicId, edited);
    }
    try {
      const tried = await tryProbe(session.token, proposalPublicId, edited);
      const review: ProbeReviewView = { proposalPublicId, problem: null, tried };
      return { review };
    } catch (caught) {
      const problem = observabilityProblem(caught);
      return reviewFailure(problem.status, proposalPublicId, problem.message);
    }
  },

  acceptProbe: async (event) => {
    const session = requireAuthenticatedSession(event.locals);
    const form = await event.request.formData();
    const proposalPublicId = readProposal(form);
    if (proposalPublicId === null) {
      return fail(400, { analysisError: "No such proposed probe." });
    }
    const name = readFormString(form, "name").trim();
    if (!isValidProbeName(name)) {
      return reviewFailure(400, proposalPublicId, PROBE_NAME_PROBLEM);
    }
    const severity = parseSeverity(readFormString(form, "severity").trim());
    if (severity === null) {
      const problem = "Priority must be Low, Medium, High, or Critical.";
      return reviewFailure(400, proposalPublicId, problem);
    }
    const edited = readReviewedProbe(form);
    if (typeof edited === "string") {
      return reviewFailure(400, proposalPublicId, edited);
    }
    try {
      const accepted = { ...edited, name, severity };
      const probe = await acceptProbe(session.token, proposalPublicId, accepted);
      return {
        analysisMessage: `Accepted. The probe ${probe.name} runs from the next Sentinel sweep.`,
      };
    } catch (caught) {
      const problem = observabilityProblem(caught);
      return reviewFailure(problem.status, proposalPublicId, problem.message);
    }
  },

  rejectProbe: async (event) => {
    const session = requireAuthenticatedSession(event.locals);
    const form = await event.request.formData();
    const proposalPublicId = readProposal(form);
    if (proposalPublicId === null) {
      return fail(400, { analysisError: "No such proposed probe." });
    }
    const reason = readFormString(form, "reason").trim();
    if (reason === "") {
      const problem = "Say why, so the next proposals learn from it.";
      return reviewFailure(400, proposalPublicId, problem);
    }
    try {
      await rejectProbe(session.token, proposalPublicId, reason);
      return { analysisMessage: "Rejected. The next analysis reads your reason." };
    } catch (caught) {
      const problem = observabilityProblem(caught);
      return reviewFailure(problem.status, proposalPublicId, problem.message);
    }
  },

  saveScope: async (event) => {
    const session = requireAuthenticatedSession(event.locals);
    const slug = event.params.slug;
    if (!isValidProjectSlug(slug)) {
      return fail(404, { scopeError: "Unknown project." });
    }
    const form = await event.request.formData();
    const namespace = readFormString(form, "namespace").trim();
    const serviceNamesRaw = readFormString(form, "serviceNames");
    const lokiSelectorRaw = readFormString(form, "lokiSelector").trim();
    const tempoServiceRaw = readFormString(form, "tempoService").trim();
    const enabled = form.get("enabled") === "on";

    const values = {
      namespace,
      serviceNames: serviceNamesRaw,
      lokiSelector: lokiSelectorRaw,
      tempoService: tempoServiceRaw,
      enabled,
    };

    if (!isValidKubernetesNamespace(namespace)) {
      return fail(400, {
        scopeError:
          "Namespace must be 1..=63 lowercase letters, digits, or '-', starting and ending " +
          "with a letter or digit.",
        scopeValues: values,
      });
    }
    const parsedServices = parseServiceNamesInput(serviceNamesRaw);
    if (parsedServices.error !== null) {
      return fail(400, {
        scopeError: parsedServices.error,
        scopeValues: values,
      });
    }
    if (lokiSelectorRaw.length > 0 && !isValidLokiSelector(lokiSelectorRaw)) {
      return fail(400, {
        scopeError:
          "Loki selector override must be wrapped in '{...}' with at least one matcher and at " +
          "most 1024 bytes.",
        scopeValues: values,
      });
    }
    if (tempoServiceRaw.length > 0 && !isValidServiceName(tempoServiceRaw)) {
      return fail(400, {
        scopeError:
          "Tempo service must use lowercase letters, digits, '.', '_', or '-', starting and " +
          "ending with a letter or digit.",
        scopeValues: values,
      });
    }

    try {
      const saved = await setProjectObservability(session.token, {
        projectSlug: slug,
        namespace,
        serviceNames: parsedServices.names,
        lokiSelector: lokiSelectorRaw.length > 0 ? lokiSelectorRaw : null,
        tempoService: tempoServiceRaw.length > 0 ? tempoServiceRaw : null,
        enabled,
      });
      return {
        scopeSaved: true,
        scopeMessage: `Saved observability scope for ${saved.namespace}.`,
      };
    } catch (caught) {
      const problem = observabilityProblem(caught);
      return fail(problem.status, { scopeError: problem.message, scopeValues: values });
    }
  },

  suggestScope: async (event) => {
    const session = requireAuthenticatedSession(event.locals);
    const slug = event.params.slug;
    if (!isValidProjectSlug(slug)) {
      return fail(404, { scopeError: "Unknown project." });
    }
    const form = await event.request.formData();
    const feeds = [
      readFormString(form, "serviceFeed").trim(),
      readFormString(form, "traceFeed").trim(),
    ].filter((feed) => feed.length > 0);
    if (feeds.length === 0 || !feeds.every(isValidUuid)) {
      return fail(400, { scopeError: "Choose a feed to read the labels of." });
    }
    try {
      const current = await getProjectObservabilityBySlug(slug);
      const found = await suggestMapping(session.token, current.projectPublicId, feeds);
      if (found.serviceNames.length === 0 && found.tempoServices.length === 0) {
        return fail(404, {
          scopeError:
            `No service in these feeds is named ${slug} or starts with ${slug}-. ` +
            "Fill in the scope by hand.",
        });
      }
      const saved = current.observability;
      const tempoService = found.tempoServices.includes(slug) ? slug : found.tempoServices[0];
      const others = found.namespaces.slice(1);
      return {
        scopeSuggestion:
          "Suggested from the labels. Nothing is saved until you check it and choose Save scope." +
          (others.length > 0 ? ` The services also run in ${others.join(", ")}.` : ""),
        scopeValues: {
          namespace: found.namespaces[0] ?? saved?.namespace ?? "default",
          serviceNames: (found.serviceNames.length > 0
            ? found.serviceNames
            : (saved?.serviceNames ?? [])
          ).join(", "),
          lokiSelector: saved?.lokiSelector ?? "",
          tempoService: tempoService ?? saved?.tempoService ?? "",
          enabled: saved?.enabled ?? true,
        },
      };
    } catch (caught) {
      const problem = dataSourcesProblem(caught);
      return fail(problem.status, { scopeError: problem.message });
    }
  },

  saveProbe: async (event) => {
    const session = requireAuthenticatedSession(event.locals);
    const slug = event.params.slug;
    if (!isValidProjectSlug(slug)) {
      return fail(404, { probeError: "Unknown project." });
    }
    const form = await event.request.formData();
    const probePublicIdRaw = readFormString(form, "probePublicId").trim();
    const name = readFormString(form, "name").trim();
    const kindRaw = readFormString(form, "kind").trim();
    const feedPublicId = readFormString(form, "feedPublicId").trim();
    const query = normalizeProbeQueryInput(readFormString(form, "query"));
    const comparatorRaw = readFormString(form, "thresholdComparator").trim();
    const thresholdValueRaw = readFormString(form, "thresholdValue").trim();
    const windowRaw = readFormString(form, "windowSeconds").trim();
    const severityRaw = readFormString(form, "severity").trim();
    const enabled = form.get("enabled") === "on";

    const probeValues = {
      probePublicId: probePublicIdRaw,
      name,
      kind: kindRaw,
      feedPublicId,
      query,
      thresholdComparator: comparatorRaw,
      thresholdValue: thresholdValueRaw,
      windowSeconds: windowRaw,
      severity: severityRaw,
      enabled,
    };

    if (probePublicIdRaw.length > 0 && !isValidUuid(probePublicIdRaw)) {
      return fail(400, { probeError: "Invalid probe identifier.", probeValues });
    }
    if (!isValidProbeName(name)) {
      return fail(400, {
        probeError: PROBE_NAME_PROBLEM,
        probeValues,
      });
    }
    const kind = parseProbeKind(kindRaw);
    if (!kind) {
      return fail(400, { probeError: "Kind must be metrics, logs, or traces.", probeValues });
    }
    if (!isValidUuid(feedPublicId)) {
      return fail(400, { probeError: "Choose a feed of a connected data source.", probeValues });
    }
    const edited = readEditedProbe(form, kind);
    if (typeof edited === "string") {
      return fail(400, { probeError: edited, probeValues });
    }
    const severity = parseSeverity(severityRaw);
    if (!severity) {
      return fail(400, {
        probeError: "Priority must be Low, Medium, High, or Critical.",
        probeValues,
      });
    }

    try {
      const result = await upsertProjectProbe(session.token, {
        projectSlug: slug,
        probePublicId: probePublicIdRaw.length > 0 ? probePublicIdRaw : null,
        name,
        kind,
        feedPublicId,
        ...edited,
        severity,
        enabled,
      });
      return {
        probeSaved: true,
        probeMessage: result.created
          ? `Created probe "${result.probe.name}".`
          : `Updated probe "${result.probe.name}".`,
      };
    } catch (caught) {
      const problem = observabilityProblem(caught);
      return fail(problem.status, { probeError: problem.message, probeValues });
    }
  },

  toggleProbe: async (event) => {
    const session = requireAuthenticatedSession(event.locals);
    const slug = event.params.slug;
    if (!isValidProjectSlug(slug)) {
      return fail(404, { probeListError: "Unknown project." });
    }
    const form = await event.request.formData();
    const probePublicId = readFormString(form, "probePublicId").trim();
    const enabledRaw = readFormString(form, "enabled").trim();
    if (!isValidUuid(probePublicId) || (enabledRaw !== "true" && enabledRaw !== "false")) {
      return fail(400, { probeListError: "Invalid toggle request." });
    }
    try {
      const current = await getProjectObservabilityBySlug(slug);
      if (!current.probes.some((probe) => probe.publicId === probePublicId)) {
        return fail(404, { probeListError: "Probe not found in this project." });
      }
      const updated = await setProjectProbeEnabled(
        session.token,
        probePublicId,
        enabledRaw === "true",
      );
      return {
        probeListMessage: updated.enabled
          ? `Enabled probe "${updated.name}".`
          : `Paused probe "${updated.name}".`,
      };
    } catch (caught) {
      const problem = observabilityProblem(caught);
      return fail(problem.status, { probeListError: problem.message });
    }
  },

  deleteProbe: async (event) => {
    const session = requireAuthenticatedSession(event.locals);
    const slug = event.params.slug;
    if (!isValidProjectSlug(slug)) {
      return fail(404, { probeListError: "Unknown project." });
    }
    const form = await event.request.formData();
    const probePublicId = readFormString(form, "probePublicId").trim();
    if (!isValidUuid(probePublicId)) {
      return fail(400, { probeListError: "Invalid probe identifier." });
    }
    try {
      const current = await getProjectObservabilityBySlug(slug);
      if (!current.probes.some((probe) => probe.publicId === probePublicId)) {
        return fail(404, { probeListError: "Probe not found in this project." });
      }
      const deleted = await deleteProjectProbe(session.token, probePublicId);
      return {
        probeListMessage: `Deleted probe "${deleted.name}".`,
      };
    } catch (caught) {
      const problem = observabilityProblem(caught);
      return fail(problem.status, { probeListError: problem.message });
    }
  },
};
