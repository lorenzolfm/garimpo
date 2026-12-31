<script lang="ts">
  import { failureCauseDescription } from "$lib/failures";
  import Timestamp from "$lib/components/Timestamp.svelte";
  import { viewerZone } from "$lib/viewer-zone.svelte";
  import { enhance } from "$app/forms";
  import { afterNavigate, goto, invalidateAll } from "$app/navigation";
  import { page } from "$app/state";
  import { onDestroy, tick, untrack } from "svelte";
  import {
    CargoLog,
    externalWork,
    combineCargoTimings,
    summarizeRunCargoCache,
    type CargoTiming,
  } from "$lib/cargo-log";
  import type { DispatchRunProject } from "$lib/components/DispatchRunModal.svelte";
  import JobRerunActions from "$lib/components/JobRerunActions.svelte";
  import RunArtifactsSection from "$lib/components/RunArtifactsSection.svelte";
  import RunSummaryPanel from "$lib/components/RunSummaryPanel.svelte";
  import RunPipelineSplitView from "$lib/components/RunPipelineSplitView.svelte";
  import type { RerunSubmit, RerunTarget } from "$lib/run-rerun";
  import type { JobTestTimings } from "$lib/proto/garimpo/v1/control";
  import { reportHasContent } from "$lib/junit-report";
  import { createLazyComponentController, type LazyComponentState } from "$lib/lazy-component";
  import JobLogViewer from "$lib/components/JobLogViewer.svelte";
  import { ssrOptionalViewers } from "$lib/runs-ssr-viewers";
  import {
    buildClusterInsightDraft,
    type MutantClusterView,
    type MutationClusterInsightDraft,
  } from "$lib/mutants";
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import CopyButton from "$lib/components/ui/CopyButton.svelte";
  import HiddenInput from "$lib/components/ui/HiddenInput.svelte";
  import LiveRefreshControl from "$lib/components/ui/LiveRefreshControl.svelte";
  import PageHeader from "$lib/components/ui/PageHeader.svelte";
  import StatusBadge from "$lib/components/ui/StatusBadge.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import TextInput from "$lib/components/ui/TextInput.svelte";
  import { itemHref } from "$lib/inbox";
  import {
    jobStateLabel,
    runCancelReasonLabel,
    failureCauseLabel,
    jobRetryLabel,
    runStateLabel,
    runTriggerLabel,
  } from "$lib/labels";
  import {
    LOST_LEASE_REQUEUES_MAX,
    branchFromRefName,
    buildRunsUrl,
    formatDuration,
    formatJobExpectedSize,
    formatJobExpectedSummary,
    formatRunSeconds,
    formatJobMeasuredSize,
    formatJobMeasuredSummary,
    formatWorkerLabel,
    groupWaitReasons,
    hasCodeRuleWaitReason,
    isNetworkOnlyFailure,
    isRecovering,
    isRerunnableJob,
    isTerminalRun,
    jobLostWorkers,
    jobStatusBadge,
    jobWait,
    jobWaitLabel,
    lostLeaseRequeues,
    networkFailureBannerGuidance,
    queuedWaitJobs,
    runPriorityLabel,
    runTimes,
    shortSha,
    stateTone,
    summarizeNetworkFailures,
    deployWaitText,
    waitBannerTitle,
    type JobView,
    type LogChunkView,
    type RunAnnotationView,
    type RunSnapshot,
    type RunView,
  } from "$lib/runs";
  import { buildRunSummaryItems } from "$lib/run-summary";
  import { stripAnsi } from "$lib/ansi";
  import { assertNever } from "$lib/invariant";
  import { hasExternalOpenDialog } from "$lib/keyboard-shortcuts";
  import { formatJobLineHash, type JobLineSelection } from "$lib/log-line-links";
  import {
    appendSegment,
    groupByJob,
    hasJobLogOutput,
    joinJobLogText,
    LogChunkDecoder,
    type JobLog,
  } from "$lib/run-log";
  import {
    buildRunEventsUrl,
    canFollowStream,
    createStreamRetryBudget,
    matchRunDetailShortcut,
    transitionCancelFlow,
    type CancelFlowState,
    type StreamConnection,
  } from "$lib/run-detail-controls";
  import {
    ARTIFACT_REFRESH_THROTTLE_MS,
    countStepArtifactsForJob,
    createStepJobTerminalTracker,
    createTrailingThrottle,
  } from "$lib/run-artifacts";
  import {
    buildWaterfallLiveOverlay,
    buildWaterfallStaticModel,
    evaluateRunTimings,
  } from "$lib/run-waterfall";
  import {
    buildJobSelectionUrl,
    filterJobs,
    isFailingJobState,
    matchesJobQuery,
    nextJobListIndex,
    reconcileSelectedJobId,
    resolvePopStateJobId,
    resolveSelectedJob,
    selectInitialJobId,
    stepVisibleJob,
    type JobListFilter,
  } from "$lib/run-job-selection";
  import {
    flattenGroupedJobs,
    getJobMatrixFamily,
    groupJobsByMatrixPrefix,
    inferMatrixFamilies,
    type GroupedJobEntry,
  } from "$lib/run-matrix-groups";
  import type { ActionData, PageData } from "./$types";

  const PENDING_CHUNKS_MAX = 256;
  const DESKTOP_LAYOUT_MEDIA_QUERY = "(min-width: 64rem)";
  let { data, form }: { data: PageData; form: ActionData } = $props();

  const runId = $derived(data.run.id);
  let live = $state<RunSnapshot | null>(null);
  let liveAnnotations = $state<RunAnnotationView[] | null>(null);
  let liveVersion = 0;
  const run = $derived<RunView>(live?.run ?? data.run);
  const runInputs = $derived(
    Object.entries(run.inputs ?? {}).sort(([a], [b]) => a.localeCompare(b)),
  );
  const jobs = $derived<JobView[]>(live?.jobs ?? data.jobs);
  const annotations = $derived<RunAnnotationView[]>(liveAnnotations ?? data.annotations ?? []);
  const runSummaryItems = $derived(buildRunSummaryItems(jobs, annotations));
  const incomplete = $derived(
    run.state === "succeeded" && jobs.some((job) => job.state === "incomplete"),
  );
  const runTone = $derived(stateTone(incomplete ? "incomplete" : run.state));
  let timings = $state<Record<string, JobTestTimings>>({});
  type LiveLog = JobLog & {
    cargo: CargoLog;
    commands: CargoTiming[];
    activeCommands: readonly CargoTiming[];
  };
  type LineTarget = JobLineSelection & { pending: boolean };
  type LogViewerHandle = {
    focusSearch(): void;
    nextMatch(): void;
    prevMatch(): void;
    nextError(): void;
    prevError(): void;
    jumpToFirstError(): void;
  };
  type ArtifactsSectionHandle = {
    revealJobGroup(jobId: string): Promise<boolean>;
  };
  let logs = $state<Record<string, LiveLog>>({});
  let connection = $state<StreamConnection>("connecting");
  let streamProblem = $state<string | null>(null);
  let now = $state(new Date());
  const times = $derived(runTimes(run, now));
  let paused = $state(false);
  let refreshing = false;
  let pinnedPages = $state<Record<string, number | null>>({});
  let showTimes = $state(false);
  let destroyed = false;
  let statusAnnouncement = $state("");
  let streamGeneration = $state(0);
  type Rerun = RerunTarget;
  let rerunning = $state.raw<Rerun | null>(null);
  let releasing = $state(false);
  let cancelState = $state<CancelFlowState>("idle");
  let cancelTriggerButton = $state<HTMLButtonElement | undefined>(undefined);
  let keepRunningButton = $state<HTMLButtonElement | undefined>(undefined);
  let lineTarget = $state<LineTarget | null>(null);
  let logViewer = $state<LogViewerHandle | undefined>(undefined);
  let artifactsSection = $state<ArtifactsSectionHandle | undefined>(undefined);
  let userSelectedJobId = $state<string | null>(null);
  let jobFilter = $state<JobListFilter>("all");
  let jobSearchQuery = $state("");
  let sidebarGroupOverrides = $state<Record<string, boolean>>({});
  let mobileJobsOpen = $state(false);
  let mobileSelectorTrigger = $state<HTMLButtonElement | undefined>(undefined);
  let insightDraft = $state<MutationClusterInsightDraft | null>(null);
  let resourceDetailsOpen = $state(false);
  let dispatchModalOpen = $state(false);
  let dispatchSubmitting = $state(false);

  const dispatchProject = $derived<DispatchRunProject | null>(
    data.project
      ? {
          id: data.project.id,
          slug: data.project.slug,
          repository: data.project.repository,
          defaultBranch: data.project.defaultBranch,
        }
      : null,
  );
  const dispatchBranch = $derived(branchFromRefName(run.refName));

  const createdInsight = $derived(form && "created" in form && form.created ? form.created : null);

  function openInsightDrawer(cluster: MutantClusterView, target: string): void {
    if (!data.project) {
      return;
    }
    insightDraft = buildClusterInsightDraft(cluster, target);
  }

  $effect(() => {
    if (!data.project) {
      insightDraft = null;
    }
  });

  const matrixFamilies = $derived(inferMatrixFamilies(jobs));
  const deployWait = $derived(deployWaitText(jobs));
  const waitingJobs = $derived(queuedWaitJobs(jobs, now));
  const hasRecoveryWaiting = $derived(waitingJobs.some((job) => isRecovering(job, now)));
  const waitingOnCodeRule = $derived(hasCodeRuleWaitReason(waitingJobs));
  const failingJobs = $derived(jobs.filter((job) => isFailingJobState(job.state)));
  const failingNetworkSummary = $derived(summarizeNetworkFailures(failingJobs));
  const failingNetworkGuidance = $derived(
    networkFailureBannerGuidance(failingNetworkSummary, run.state),
  );
  const failingSummaries = $derived(
    failingJobs.filter((job) => job.summary !== null && job.summary.trim().length > 0),
  );
  const hasActiveJobSearch = $derived(jobSearchQuery.trim().length > 0);
  const visibleJobs = $derived(filterJobs(jobs, jobFilter, jobSearchQuery));
  const groupedVisibleJobs = $derived(groupJobsByMatrixPrefix(visibleJobs, matrixFamilies));
  const orderedVisibleJobs = $derived(flattenGroupedJobs(groupedVisibleJobs));
  const groupedFailingJobs = $derived(groupJobsByMatrixPrefix(failingJobs, matrixFamilies));
  const hasGroupedFailingBanner = $derived(
    failingJobs.length > 6 && groupedFailingJobs.some((entry) => entry.kind === "group"),
  );
  const selectedJobId = $derived(
    userSelectedJobId !== null && jobs.some((job) => job.id === userSelectedJobId)
      ? userSelectedJobId
      : selectInitialJobId(jobs, data.initialJobId ?? null, null),
  );
  const selectedJobEntry = $derived(resolveSelectedJob(jobs, selectedJobId));
  const selectedWait = $derived(selectedJobEntry ? jobWait(selectedJobEntry.job, now) : null);
  const selectedRetryCountdown = $derived(
    selectedWait?.kind === "backoff" ? selectedWait.countdown : null,
  );
  const selectedLostWorkers = $derived(
    selectedJobEntry ? jobLostWorkers(selectedJobEntry.job) : [],
  );
  const showRecoveryStrip = $derived(
    selectedRetryCountdown !== null ||
      selectedLostWorkers.length > 0 ||
      selectedJobEntry?.job.lostLeaseTerminal === true,
  );

  const failedJob = $derived(failingJobs[0] ?? null);
  const waterfallStatic = $derived(buildWaterfallStaticModel(run, jobs, matrixFamilies));
  const liveTimings = $derived(evaluateRunTimings(waterfallStatic, now));
  const waterfallOverlay = $derived(buildWaterfallLiveOverlay(waterfallStatic, liveTimings));

  const cargoTimingsByJob = $derived.by(() => {
    const byJob: Record<string, CargoTiming[]> = {};
    for (const job of jobs) {
      const log = logs[job.id];
      if (!log) {
        continue;
      }
      const combined = combineCargoTimings(job.state, log.commands, log.activeCommands);
      if (combined.length > 0) {
        byJob[job.id] = combined;
      }
    }
    return byJob;
  });

  const cargoCacheSummary = $derived(summarizeRunCargoCache(jobs, cargoTimingsByJob));

  function createReactiveLazyComponent<T>(
    label: string,
    load: () => Promise<{ readonly default: T }>,
    initial: T | null = null,
  ) {
    let state = $state.raw<LazyComponentState<T>>(
      initial !== null ? { kind: "loaded", component: initial } : { kind: "idle" },
    );
    const controller = createLazyComponentController<T>({
      label,
      load,
      initial,
      onStateChange: (next) => {
        state = next;
      },
    });

    return {
      get state() {
        return state;
      },
      ensure: controller.ensure,
      retry: controller.retry,
      resetFailed: controller.resetFailed,
      seed: controller.seed,
      dispose: controller.dispose,
    };
  }

  const initialOptionalViewers = untrack(() => data.preloadedViewers ?? ssrOptionalViewers);
  const markdownSummaryLoader = createReactiveLazyComponent(
    "job summary",
    () => import("$lib/components/MarkdownSummary.svelte"),
    initialOptionalViewers.markdownSummary,
  );
  const mutationReportLoader = createReactiveLazyComponent(
    "mutation report",
    () => import("$lib/components/MutationReport.svelte"),
    initialOptionalViewers.mutationReport,
  );
  const fuzzJobSummaryLoader = createReactiveLazyComponent(
    "fuzz summary",
    () => import("$lib/components/FuzzJobSummaryCard.svelte"),
    initialOptionalViewers.fuzzJobSummary,
  );
  const testReportLoader = createReactiveLazyComponent(
    "test report",
    () => import("$lib/components/TestReport.svelte"),
  );
  const testTimingsLoader = createReactiveLazyComponent(
    "test timings",
    () => import("$lib/components/TestTimings.svelte"),
  );
  const cargoTimingsLoader = createReactiveLazyComponent(
    "cargo timings",
    () => import("$lib/components/CargoTimings.svelte"),
  );
  const createInsightDrawerLoader = createReactiveLazyComponent(
    "insight drawer",
    () => import("$lib/components/performance/CreateInsightDrawer.svelte"),
  );
  const dispatchRunModalLoader = createReactiveLazyComponent(
    "dispatch modal",
    () => import("$lib/components/DispatchRunModal.svelte"),
  );

  const allLazyLoaders = [
    markdownSummaryLoader,
    mutationReportLoader,
    fuzzJobSummaryLoader,
    testReportLoader,
    testTimingsLoader,
    cargoTimingsLoader,
    createInsightDrawerLoader,
    dispatchRunModalLoader,
  ] as const;

  const activeSelectedJob = $derived(selectedJobEntry?.job ?? null);
  const selectedJobReport = $derived(activeSelectedJob ? timings[activeSelectedJob.id] : undefined);
  const selectedJobMutation = $derived(
    activeSelectedJob
      ? data.mutations?.find((item) => item.jobId === activeSelectedJob.id)
      : undefined,
  );
  const selectedJobFuzzSummary = $derived(
    activeSelectedJob ? data.fuzzSummaries?.[activeSelectedJob.id] : undefined,
  );
  const selectedJobCargoTimings = $derived(
    activeSelectedJob ? (cargoTimingsByJob[activeSelectedJob.id] ?? []) : [],
  );
  const showSelectedJobSummary = $derived(
    Boolean(
      activeSelectedJob &&
      !activeSelectedJob.replacedByRunId &&
      !activeSelectedJob.reusedFromRunId &&
      activeSelectedJob.summary,
    ),
  );
  const showSelectedJobTimingsSection = $derived(
    Boolean(
      activeSelectedJob?.finishedAt && selectedJobReport?.attempt === activeSelectedJob.attempt,
    ),
  );
  const selectedJobJunit = $derived(
    showSelectedJobTimingsSection && selectedJobReport && reportHasContent(selectedJobReport.junit)
      ? selectedJobReport.junit
      : null,
  );
  const showSelectedJobTestTimings = $derived(
    Boolean(
      showSelectedJobTimingsSection && selectedJobReport && selectedJobReport.suites.length > 0,
    ),
  );

  function closeInsightDrawer(): void {
    insightDraft = null;
    createInsightDrawerLoader.resetFailed();
  }

  function closeDispatchModal(): void {
    dispatchModalOpen = false;
    dispatchRunModalLoader.resetFailed();
  }

  function focusDialogOnMount(node: HTMLElement) {
    node.focus();
  }

  $effect(() => {
    const preloaded = data.preloadedViewers;
    if (preloaded === undefined) {
      return;
    }
    markdownSummaryLoader.seed(preloaded.markdownSummary);
    mutationReportLoader.seed(preloaded.mutationReport);
    fuzzJobSummaryLoader.seed(preloaded.fuzzJobSummary);
  });

  $effect(() => {
    void runId;
    if (showSelectedJobSummary) {
      markdownSummaryLoader.ensure();
    }
  });
  $effect(() => {
    void runId;
    if (selectedJobMutation !== undefined) {
      mutationReportLoader.ensure();
    }
  });
  $effect(() => {
    void runId;
    if (selectedJobFuzzSummary !== undefined) {
      fuzzJobSummaryLoader.ensure();
    }
  });
  $effect(() => {
    void runId;
    if (selectedJobJunit !== null) {
      testReportLoader.ensure();
    }
  });
  $effect(() => {
    void runId;
    if (showSelectedJobTestTimings) {
      testTimingsLoader.ensure();
    }
  });
  $effect(() => {
    void runId;
    if (selectedJobCargoTimings.length > 0) {
      cargoTimingsLoader.ensure();
    }
  });
  $effect(() => {
    if (insightDraft !== null && data.project !== null) {
      createInsightDrawerLoader.ensure();
    }
  });
  $effect(() => {
    if (dispatchModalOpen && dispatchProject !== null && dispatchBranch !== null) {
      dispatchRunModalLoader.ensure();
    }
  });

  const decoder = new LogChunkDecoder();
  const lastSeq = new Map<string, bigint>();
  const stepJobTerminalTracker = createStepJobTerminalTracker();
  const artifactRefreshThrottle = createTrailingThrottle(() => {
    if (!destroyed) {
      void invalidateAll().catch((caught) => {
        console.error("Refreshing run artifacts failed:", caught);
      });
    }
  }, ARTIFACT_REFRESH_THROTTLE_MS);
  let pending: LogChunkView[] = [];
  let frame: number | undefined;

  onDestroy(() => {
    destroyed = true;
    artifactRefreshThrottle.cancel();
    for (const loader of allLazyLoaders) {
      loader.dispose();
    }
  });

  $effect(() => {
    if (isTerminalRun(run.state)) {
      cancelState = transitionCancelFlow(cancelState, { kind: "run_terminal" });
    }
  });

  function cancelFrame() {
    if (frame !== undefined) {
      cancelAnimationFrame(frame);
      frame = undefined;
    }
  }

  function flush() {
    cancelFrame();
    const batch = pending;
    pending = [];
    for (const [jobId, delta] of groupByJob(batch.map((chunk) => decoder.decode(chunk)))) {
      if (logs[jobId] === undefined) {
        logs[jobId] = {
          segments: [],
          bytes: 0,
          cargo: new CargoLog(),
          commands: [],
          activeCommands: [],
        };
      }
      const log = logs[jobId];
      for (const segment of delta.segments) {
        log.commands.push(...log.cargo.append({ ...segment, text: stripAnsi(segment.text) }));
        appendSegment(log.segments, segment.stream, segment.text, undefined, segment.receivedAt);
      }
      log.activeCommands = log.cargo.activeTimings();
      log.bytes += delta.bytes;
    }
  }

  function enqueue(chunk: LogChunkView) {
    const seq = BigInt(chunk.seq);
    const previous = lastSeq.get(chunk.jobId);
    if (previous !== undefined && seq <= previous) {
      return;
    }
    lastSeq.set(chunk.jobId, seq);
    pending.push(chunk);
    if (pending.length < PENDING_CHUNKS_MAX) {
      frame ??= requestAnimationFrame(flush);
    } else {
      flush();
    }
  }

  function discardPending() {
    pending = [];
    cancelFrame();
  }

  $effect(() => {
    void runId;
    stepJobTerminalTracker.reset(untrack(() => data.jobs));
    return () => {
      artifactRefreshThrottle.reset();
      live = null;
      liveAnnotations = null;
      liveVersion += 1;
      logs = {};
      timings = {};
      pinnedPages = {};
      streamProblem = null;
      decoder.clear();
      lastSeq.clear();
      discardPending();
      paused = false;
      connection = "connecting";
      rerunning = null;
      lineTarget = null;
      cancelState = transitionCancelFlow(cancelState, { kind: "run_changed" });
      statusAnnouncement = "";
      userSelectedJobId = null;
      jobFilter = "all";
      jobSearchQuery = "";
      sidebarGroupOverrides = {};
      mobileJobsOpen = false;
      closeInsightDrawer();
      closeDispatchModal();
      dispatchSubmitting = false;
      for (const loader of allLazyLoaders) {
        loader.resetFailed();
      }
    };
  });

  $effect(() => {
    void runId;
    if (typeof window === "undefined" || jobs.length === 0 || userSelectedJobId !== null) {
      return;
    }
    const { search, hash } = window.location;
    const resolution = resolvePopStateJobId(jobs, search, hash);
    lineTarget =
      resolution.kind === "line"
        ? {
            jobId: resolution.jobId,
            startLine: resolution.line,
            endLine: resolution.endLine ?? resolution.line,
            pending: true,
          }
        : null;
    userSelectedJobId =
      resolution.kind === "line" || resolution.kind === "select"
        ? resolution.jobId
        : selectInitialJobId(jobs, data.initialJobId, null);
  });

  $effect(() => {
    if (typeof window === "undefined" || typeof window.matchMedia !== "function") {
      return;
    }
    const mediaQuery = window.matchMedia(DESKTOP_LAYOUT_MEDIA_QUERY);
    if (mediaQuery.matches) {
      mobileJobsOpen = false;
    }
    const handleViewportChange = (event: MediaQueryListEvent) => {
      if (event.matches) {
        mobileJobsOpen = false;
      }
    };
    mediaQuery.addEventListener("change", handleViewportChange);
    return () => {
      mediaQuery.removeEventListener("change", handleViewportChange);
    };
  });

  $effect(() => {
    const currentRunId = runId;
    void streamGeneration;
    if (paused) {
      connection = "paused";
      return;
    }
    connection = "connecting";
    now = new Date();
    let active = true;
    const retries = createStreamRetryBudget();
    const source = new EventSource(buildRunEventsUrl(currentRunId, lastSeq));
    const timer = setInterval(() => {
      now = new Date();
    }, 1_000);
    source.addEventListener("open", () => {
      if (!active) {
        return;
      }
      retries.open(performance.now());
      connection = "live";
    });
    source.addEventListener("reset", () => {
      if (!active) {
        return;
      }
      discardPending();
      logs = {};
      timings = {};
      pinnedPages = {};
      decoder.clear();
      lastSeq.clear();
      if (lineTarget !== null) {
        lineTarget.pending = true;
      }
      streamProblem = null;
    });
    source.addEventListener("run", (event) => {
      if (!active) {
        return;
      }
      const snapshot = JSON.parse((event as MessageEvent<string>).data) as RunSnapshot;
      streamProblem = null;
      live = snapshot;
      liveVersion += 1;
      const newlyTerminalStepJobs = stepJobTerminalTracker.observe(snapshot.jobs);
      if (newlyTerminalStepJobs.length > 0 && !isTerminalRun(snapshot.run.state)) {
        artifactRefreshThrottle.trigger();
      }
    });
    source.addEventListener("annotations", (event) => {
      if (!active) {
        return;
      }
      const payload = JSON.parse((event as MessageEvent<string>).data) as {
        annotations: RunAnnotationView[];
      };
      liveAnnotations = payload.annotations;
      liveVersion += 1;
    });
    source.addEventListener("log", (event) => {
      if (!active) {
        return;
      }
      enqueue(JSON.parse((event as MessageEvent<string>).data) as LogChunkView);
    });
    source.addEventListener("test-timings", (event) => {
      if (active) {
        const { jobId, report } = JSON.parse((event as MessageEvent<string>).data) as {
          jobId: string;
          report: JobTestTimings;
        };
        timings[jobId] = report;
      }
    });
    source.addEventListener("problem", (event) => {
      if (!active) {
        return;
      }
      const { message } = JSON.parse((event as MessageEvent<string>).data) as { message: string };
      streamProblem = message;
    });
    source.addEventListener("end", () => {
      if (!active) {
        return;
      }
      if (pending.length > 0) {
        flush();
      }
      active = false;
      connection = "ended";
      statusAnnouncement = "Stream ended.";
      source.close();
      clearInterval(timer);
      artifactRefreshThrottle.cancel();
      if (
        jobs.some((job) => job.kind === "step" || job.kind === "fuzz" || job.kind === "mutation")
      ) {
        void invalidateAll();
      }
    });
    source.addEventListener("error", () => {
      if (!active) {
        return;
      }
      connection = retries.error(source.readyState === EventSource.CLOSED, performance.now());
      if (connection === "disconnected") {
        if (pending.length > 0) {
          flush();
        }
        active = false;
        source.close();
        clearInterval(timer);
        statusAnnouncement = "Stream disconnected.";
      }
    });
    return () => {
      active = false;
      source.close();
      clearInterval(timer);
      artifactRefreshThrottle.cancel();
      if (pending.length > 0) {
        flush();
      } else {
        discardPending();
      }
    };
  });

  function togglePause() {
    if (connection === "ended" || connection === "disconnected") {
      return;
    }
    if (!paused && pending.length > 0) {
      flush();
    }
    paused = !paused;
    connection = paused ? "paused" : "connecting";
  }

  async function refresh() {
    if (refreshing) {
      return;
    }
    const startedRunId = runId;
    const versionBeforeRefresh = liveVersion;
    now = new Date();
    refreshing = true;
    try {
      await invalidateAll();
      if (!destroyed && runId === startedRunId && liveVersion === versionBeforeRefresh) {
        live = null;
        liveAnnotations = null;
      }
    } catch (caught) {
      console.error("Refreshing run failed:", caught);
    } finally {
      refreshing = false;
    }
  }

  function setPinnedPage(job: JobView, index: number | null) {
    const wasPinned = pinnedPages[job.id] != null;
    pinnedPages[job.id] = index;
    if (!canFollowStream(connection) || wasPinned === (index !== null)) {
      return;
    }
    statusAnnouncement =
      index !== null
        ? `Auto-scroll paused for ${job.name}.`
        : `Following live logs for ${job.name}.`;
  }

  function submitRerun(getTarget: () => Rerun): RerunSubmit {
    return ({ cancel }) => {
      if (rerunning !== null) {
        cancel();
        return;
      }
      const target = getTarget();
      const submittedRunId = runId;
      const versionBeforeRerun = liveVersion;
      rerunning = target;
      return async ({ result, update }) => {
        try {
          if (destroyed || rerunning !== target || runId !== submittedRunId) return;
          await update({ reset: false });
          if (destroyed || rerunning !== target || runId !== submittedRunId) return;
          if (result.type !== "success") return;
          if (liveVersion === versionBeforeRerun) {
            live = null;
            liveAnnotations = null;
          }
          paused = false;
          streamGeneration += 1;
          statusAnnouncement =
            target.kind === "job"
              ? target.includeDownstream
                ? `Rerunning ${target.name} and downstream jobs.`
                : `Rerunning ${target.name}.`
              : `Rerunning ${target.kind === "all" ? "all" : "failed"} jobs for run #${runId}.`;
        } finally {
          if (rerunning === target) rerunning = null;
        }
      };
    };
  }

  async function openCancelConfirmation() {
    cancelState = transitionCancelFlow(cancelState, { kind: "request" });
    statusAnnouncement = `Confirm cancellation for run #${run.id}.`;
    await tick();
    if (!destroyed && cancelState === "confirming") {
      keepRunningButton?.focus();
    }
  }

  async function dismissCancelConfirmation() {
    if (cancelState !== "confirming") {
      return;
    }
    cancelState = transitionCancelFlow(cancelState, { kind: "dismiss" });
    statusAnnouncement = `Kept run #${run.id} running.`;
    await tick();
    if (!destroyed && cancelState === "idle") {
      cancelTriggerButton?.focus();
    }
  }

  function jumpAnnouncement(
    jobName: string,
    reason: "failure" | "waterfall" | "cache" | "summary" | "artifact",
  ): string {
    switch (reason) {
      case "failure":
        return `Jumped to first failed job ${jobName}.`;
      case "cache":
        return `Jumped to job ${jobName} with Cargo cache rebuilds.`;
      case "summary":
        return `Jumped to job ${jobName} from Run Summary.`;
      case "artifact":
        return `Jumped to job ${jobName} from Artifacts.`;
      case "waterfall":
        return `Jumped to job ${jobName}.`;
    }
  }

  async function jumpToJob(
    job: JobView,
    reason: "failure" | "waterfall" | "cache" | "summary" | "artifact",
  ) {
    selectJob(job, {
      syncUrl: true,
      closeMobile: true,
      announce: false,
    });
    statusAnnouncement = jumpAnnouncement(job.name, reason);
    await tick();
    if (destroyed || typeof document === "undefined") {
      return;
    }
    const prefersReduced =
      typeof window !== "undefined" &&
      typeof window.matchMedia === "function" &&
      window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    const card = document.getElementById(`job-${job.id}`);
    card?.scrollIntoView({ behavior: prefersReduced ? "auto" : "smooth", block: "start" });
    const heading = document.getElementById(`job-heading-${job.id}`);
    heading?.focus({ preventScroll: true });
  }

  async function jumpToJobArtifacts(job: JobView) {
    const startedRunId = runId;
    const revealed = await artifactsSection?.revealJobGroup(job.id);
    if (!destroyed && runId === startedRunId && revealed) {
      statusAnnouncement = `Jumped to artifacts for ${job.name}.`;
    }
  }

  function selectLines(selection: JobLineSelection) {
    lineTarget = { ...selection, pending: false };
    syncJobUrl(
      selection.jobId,
      formatJobLineHash(selection.jobId, selection.startLine, selection.endLine),
    );
  }

  function clearRevealedLine(jobId: string, line: number) {
    if (lineTarget?.jobId === jobId && lineTarget.startLine === line) {
      lineTarget.pending = false;
    }
  }

  function syncJobUrl(jobId: string, fragment?: string) {
    if (typeof window === "undefined") {
      return;
    }
    const url = new URL(buildJobSelectionUrl(window.location.href, jobId), window.location.href);
    if (fragment !== undefined) {
      url.hash = fragment;
    }
    if (url.href === window.location.href) {
      return;
    }
    void goto(url, { shallow: true, replace: fragment !== undefined, state: page.state }).catch(
      (caught) => console.error("Failed to sync selected job to URL:", caught),
    );
  }

  type SidebarGroupEntry = Extract<GroupedJobEntry, { kind: "group" }>;

  function groupedEntryKey(entry: GroupedJobEntry, prefix: string): string {
    return entry.kind === "group" ? `${prefix}-group:${entry.family}` : `${prefix}:${entry.job.id}`;
  }

  function isSidebarGroupExpanded(entry: SidebarGroupEntry): boolean {
    if (hasActiveJobSearch) {
      return true;
    }
    if (Object.hasOwn(sidebarGroupOverrides, entry.family)) {
      return sidebarGroupOverrides[entry.family];
    }
    return (
      entry.rollup.failedCount > 0 || entry.items.some((item) => item.job.id === selectedJobId)
    );
  }

  function toggleSidebarGroup(entry: SidebarGroupEntry) {
    const next = !isSidebarGroupExpanded(entry);
    sidebarGroupOverrides = { ...sidebarGroupOverrides, [entry.family]: next };
    statusAnnouncement = `${entry.family} group ${next ? "expanded" : "collapsed"}.`;
  }

  function ensureJobGroupExpanded(jobName: string) {
    const family = getJobMatrixFamily(jobName, matrixFamilies);
    if (family !== null && sidebarGroupOverrides[family] === false) {
      sidebarGroupOverrides = { ...sidebarGroupOverrides, [family]: true };
    }
  }

  function selectJob(
    job: JobView,
    options: {
      syncUrl?: boolean;
      closeMobile?: boolean;
      announce?: boolean;
    } = {},
  ) {
    const { syncUrl = true, closeMobile = true, announce = true } = options;
    userSelectedJobId = job.id;
    ensureJobGroupExpanded(job.name);
    if (syncUrl || lineTarget?.jobId !== job.id) {
      lineTarget = null;
    }
    if (jobFilter === "failed" && !isFailingJobState(job.state)) {
      jobFilter = "all";
    }
    if (hasActiveJobSearch && !matchesJobQuery(job, jobSearchQuery)) {
      jobSearchQuery = "";
    }
    if (closeMobile && mobileJobsOpen) {
      mobileJobsOpen = false;
      mobileSelectorTrigger?.focus();
    }
    if (syncUrl) {
      syncJobUrl(job.id);
    }
    if (announce) {
      statusAnnouncement = `Selected job ${job.name} (${jobStatusBadge(job).label}).`;
    }
  }

  function setJobFilter(nextFilter: JobListFilter) {
    if (jobFilter === nextFilter) {
      return;
    }
    jobFilter = nextFilter;
    const nextId = reconcileSelectedJobId(jobs, selectedJobId, nextFilter, jobSearchQuery);
    if (nextId !== null && nextId !== selectedJobId) {
      const nextJob = jobs.find((job) => job.id === nextId);
      if (nextJob !== undefined) {
        selectJob(nextJob, { syncUrl: true, closeMobile: false, announce: false });
      }
    }
    const count = filterJobs(jobs, nextFilter, jobSearchQuery).length;
    statusAnnouncement =
      nextFilter === "failed"
        ? `Showing ${count} failing ${count === 1 ? "job" : "jobs"}.`
        : `Showing ${count} ${count === 1 ? "job" : "jobs"}.`;
  }

  function clearJobSearch() {
    jobSearchQuery = "";
    statusAnnouncement = "Cleared job search filter.";
  }

  function resetJobFilters() {
    jobSearchQuery = "";
    if (jobFilter !== "all") {
      setJobFilter("all");
    } else {
      statusAnnouncement = `Showing all ${jobs.length} ${jobs.length === 1 ? "job" : "jobs"}.`;
    }
  }

  function applyJobSelectionFromUrl(
    search: string,
    hash: string,
    options: { announce: boolean; hashOnly?: boolean },
  ) {
    const resolution = resolvePopStateJobId(jobs, search, hash, options.hashOnly);
    lineTarget =
      resolution.kind === "line"
        ? {
            jobId: resolution.jobId,
            startLine: resolution.line,
            endLine: resolution.endLine ?? resolution.line,
            pending: true,
          }
        : null;
    if (resolution.kind === "keep") {
      return;
    }
    if (resolution.kind === "none") {
      userSelectedJobId = null;
      return;
    }
    const matched = jobs.find((job) => job.id === resolution.jobId);
    if (matched === undefined) {
      return;
    }
    const filterConflict = jobFilter === "failed" && !isFailingJobState(matched.state);
    if (matched.id === selectedJobEntry?.job.id && !filterConflict) {
      return;
    }
    selectJob(matched, {
      syncUrl: false,
      closeMobile: true,
      announce: options.announce,
    });
  }

  afterNavigate(({ from, to, type, shallow }) => {
    if (type === "enter" || (type === "goto" && shallow)) {
      if (from?.params?.id !== to?.params?.id) {
        closeInsightDrawer();
      }
      return;
    }
    closeInsightDrawer();
    if (to === null || from?.params?.id !== to?.params?.id) {
      return;
    }
    applyJobSelectionFromUrl(to.url.search, to.url.hash, { announce: false });
  });

  function handlePopState() {
    if (typeof window === "undefined") {
      return;
    }
    applyJobSelectionFromUrl(window.location.search, window.location.hash, { announce: true });
  }

  function handleHashChange() {
    applyJobSelectionFromUrl(window.location.search, window.location.hash, {
      announce: true,
      hashOnly: true,
    });
  }

  function handleJobListKeydown(event: KeyboardEvent) {
    if (event.altKey || event.ctrlKey || event.metaKey) {
      return;
    }
    const button = event.currentTarget as HTMLButtonElement | null;
    const container = button?.closest("[data-job-list]");
    if (container === null || container === undefined) {
      return;
    }
    const items = Array.from(
      container.querySelectorAll<HTMLButtonElement>("button[data-job-item]:enabled"),
    );
    if (items.length === 0) {
      return;
    }
    const currentIndex = button !== null ? items.indexOf(button) : -1;
    if (currentIndex < 0 || currentIndex >= items.length) {
      return;
    }
    const nextIndex = nextJobListIndex(currentIndex, items.length, event.key);
    if (nextIndex !== null) {
      event.preventDefault();
      items[nextIndex]?.focus();
    }
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if (event.defaultPrevented) {
      return;
    }
    if (insightDraft !== null) {
      if (event.key === "Escape" && createInsightDrawerLoader.state.kind !== "loaded") {
        event.preventDefault();
        closeInsightDrawer();
      }
      return;
    }
    if (dispatchModalOpen) {
      if (event.key === "Escape" && dispatchRunModalLoader.state.kind !== "loaded") {
        event.preventDefault();
        closeDispatchModal();
      }
      return;
    }
    if (event.key === "Escape") {
      if (cancelState === "confirming") {
        event.preventDefault();
        void dismissCancelConfirmation();
      } else if (mobileJobsOpen) {
        event.preventDefault();
        mobileJobsOpen = false;
        mobileSelectorTrigger?.focus();
      }
      return;
    }
    if (cancelState !== "idle") {
      return;
    }
    if (typeof document !== "undefined" && hasExternalOpenDialog(document, null)) {
      return;
    }
    const shortcut = matchRunDetailShortcut(event);
    if (shortcut === null) {
      return;
    }
    switch (shortcut) {
      case "first_failure":
        if (failedJob !== null) {
          event.preventDefault();
          void jumpToJob(failedJob, "failure");
        }
        return;
      case "next_job":
      case "prev_job": {
        const next = stepVisibleJob(orderedVisibleJobs, selectedJobId, shortcut);
        if (next !== null) {
          event.preventDefault();
          selectJob(next);
        }
        return;
      }
      case "focus_search":
        if (selectedJobEntry !== null) {
          event.preventDefault();
          logViewer?.focusSearch();
        }
        return;
      case "next_match":
        if (selectedJobEntry !== null) {
          event.preventDefault();
          logViewer?.nextMatch();
        }
        return;
      case "prev_match":
        if (selectedJobEntry !== null) {
          event.preventDefault();
          logViewer?.prevMatch();
        }
        return;
      case "next_error":
        if (selectedJobEntry !== null) {
          event.preventDefault();
          logViewer?.nextError();
        }
        return;
      case "prev_error":
        if (selectedJobEntry !== null) {
          event.preventDefault();
          logViewer?.prevError();
        }
        return;
      default:
        return assertNever(shortcut, "run detail shortcut");
    }
  }
</script>

<svelte:window
  onkeydown={handleWindowKeydown}
  onpopstate={handlePopState}
  onhashchange={handleHashChange}
/>

<div class="space-y-6">
  <span class="sr-only" role="status" aria-live="polite" aria-atomic="true">
    {statusAnnouncement}
  </span>

  <PageHeader title={`Run #${run.id}`}>
    {#snippet eyebrow()}
      <a
        href="/runs"
        class="-ml-2 inline-flex min-h-9 items-center gap-1.5 rounded-control px-2 font-mono
               text-xs font-medium text-fg-secondary transition-colors hover:bg-surface-elevated
               hover:text-fg-primary"
      >
        ← Runs
      </a>
    {/snippet}

    <span class="block font-mono text-xs text-fg-secondary">
      {#if data.project}
        <a
          href={`/projects/${data.project.slug}`}
          class="rounded-sm underline-offset-2 transition-colors hover:text-fg-primary
                 hover:underline">{data.project.slug}</a
        >
      {:else}
        project {run.projectId}
      {/if}
      ·
      {run.refName.replace(/^refs\/heads\//, "")} ·
      {#if data.project}
        <a
          href={`https://github.com/${data.project.repository}/commit/${run.headSha}`}
          class="rounded-sm text-fg-primary underline underline-offset-2 hover:decoration-2"
          rel="noreferrer"
          target="_blank">{shortSha(run.headSha)}</a
        >
      {:else}
        {shortSha(run.headSha)}
      {/if}
      · {runTriggerLabel(run.trigger)}{#if run.ciSchedule}
        {" "}<span class="font-medium text-fg-primary" title={run.ciSchedule.cronExpression}
          >{run.ciSchedule.name ?? run.ciSchedule.cronExpression}</span
        >{/if} by {run.actor}{#if run.priority}
        · {runPriorityLabel(run)}{/if}
    </span>
    {#if runInputs.length > 0}
      <span class="mt-2 flex flex-wrap items-center gap-1.5" aria-label="Dispatch inputs">
        <span class="font-mono text-[11px] font-semibold uppercase tracking-wider text-fg-muted">
          Inputs
        </span>
        {#each runInputs as [key, value] (key)}
          <span
            class="inline-flex items-center gap-1 rounded-control border border-border-default
                   bg-surface-subtle px-2 py-0.5 font-mono text-[11px] text-fg-secondary"
          >
            <span class="text-fg-muted">{key}=</span><span class="text-fg-primary">{value}</span>
          </span>
        {/each}
      </span>
    {/if}
    <span class="mt-1 block font-mono text-xs text-fg-muted tabular-nums">
      created <Timestamp iso={run.createdAt} />
      {#if times !== null && times.held > 0}
        · held {formatRunSeconds(times.held)}
      {/if}
      · waiting {formatRunSeconds(times?.waiting)} · running {formatRunSeconds(times?.running)}
      · wall {formatDuration(run.createdAt, run.finishedAt, now)}
      {#if run.cancelReason}
        · cancel reason: {runCancelReasonLabel(run.cancelReason)}
        {#if run.cancelReason === "superseded"}
          {#if run.supersededByRunId}
            <a
              href={`/runs/${run.supersededByRunId}`}
              class="ml-1 inline-flex items-center gap-0.5 rounded-sm font-medium
                     text-fg-primary underline underline-offset-2 hover:decoration-2"
            >
              Superseded by #{run.supersededByRunId} →
            </a>
          {:else}
            {@const branch = run.refName.replace(/^refs\/heads\//, "")}
            <a
              href={buildRunsUrl({ projectId: run.projectId, branch })}
              class="ml-1 inline-flex items-center gap-0.5 rounded-sm font-medium
                     text-fg-primary underline underline-offset-2 hover:decoration-2"
            >
              View newer runs on {branch} →
            </a>
          {/if}
        {/if}
      {/if}
    </span>
    {#if run.state === "held"}
      <span class="mt-1 block text-xs text-fg-secondary">
        A bot pushed this commit, so the run waits for a person to ask for it.
      </span>
    {/if}
    {#each data.mcpActions as action}
      {@const label =
        {
          trigger_run: "triggered",
          rerun_job: "rerun",
          cancel_run: "cancelled",
          acknowledge_crash: "crash acknowledged",
        }[action.tool] ?? action.tool}
      <span class="mt-1 block font-mono text-xs text-fg-muted">
        {label} by mcp:{action.name} · <Timestamp iso={action.at} />
      </span>
    {/each}
    {#if data.project?.mode === "shadow"}
      <span
        class="mt-2 inline-block rounded-control border border-status-info-border
               bg-status-info-bg px-2.5 py-1 text-xs text-status-info-text"
      >
        Shadow mode: posts neutral GitHub checks immediately and yields worker priority to gating
        projects.
      </span>
    {/if}

    {#snippet status()}
      <div class="flex flex-wrap items-center gap-3">
        <StatusBadge
          tone={runTone}
          label={incomplete ? jobStateLabel("incomplete") : runStateLabel(run.state)}
          size="sm"
        />
        {#if run.failureCause}
          <span class="text-xs text-fg-secondary" title={failureCauseDescription(run.failureCause)}>
            Cause: {failureCauseLabel(run.failureCause)}
          </span>
        {/if}
        {#if data.project?.mode === "shadow"}
          <StatusBadge tone="info" label="shadow" size="sm" live={false} />
        {/if}
        {#if connection === "ended"}
          <span class="font-mono text-xs text-fg-muted">stream ended</span>
        {:else if connection === "disconnected"}
          <span class="font-mono text-xs text-fg-muted" aria-live="polite">
            <span class="text-status-error-dot">●</span> disconnected
          </span>
          <div class="flex items-center gap-2">
            <Button
              href={`/login?next=${encodeURIComponent(`/runs/${data.run.id}`)}`}
              variant="secondary"
              size="sm"
              class="min-h-9"
            >
              Sign in again
            </Button>
            <Button
              type="button"
              variant="secondary"
              size="sm"
              class="min-h-9"
              onclick={() => {
                statusAnnouncement = "Reloading stream.";
                streamGeneration += 1;
              }}
            >
              Reload stream
            </Button>
          </div>
        {:else}
          <LiveRefreshControl
            paused={connection === "paused"}
            status={connection === "paused" ? "live" : connection}
            onToggle={togglePause}
            onRefresh={() => void refresh()}
          />
        {/if}
        {#if run.state === "held"}
          <form
            method="POST"
            action="?/release"
            use:enhance={() => {
              releasing = true;
              return async ({ update }) => {
                try {
                  await update();
                } finally {
                  releasing = false;
                }
              };
            }}
          >
            <Button type="submit" variant="primary" size="sm" class="min-h-9" disabled={releasing}>
              {releasing ? "Starting…" : "Run now"}
            </Button>
          </form>
        {/if}
        {#if !isTerminalRun(run.state)}
          {#if cancelState !== "idle"}
            {@const submittingCancel = cancelState === "submitting"}
            <div
              role="group"
              aria-label={`Confirm cancellation for run #${run.id}`}
              class="flex flex-wrap items-center gap-2"
            >
              <form
                method="POST"
                action="?/cancel"
                use:enhance={() => {
                  const submittedRunId = data.run.id;
                  cancelState = transitionCancelFlow(cancelState, { kind: "submit" });
                  return async ({ update }) => {
                    try {
                      await update();
                    } finally {
                      if (data.run.id === submittedRunId) {
                        cancelState = transitionCancelFlow(cancelState, { kind: "settled" });
                      }
                    }
                  };
                }}
              >
                <Button
                  type="submit"
                  variant="danger"
                  size="sm"
                  class="min-h-9"
                  disabled={submittingCancel}
                >
                  {submittingCancel ? "Cancelling…" : "Confirm cancel"}
                </Button>
              </form>
              <Button
                bind:element={keepRunningButton}
                type="button"
                variant="secondary"
                size="sm"
                disabled={submittingCancel}
                onclick={() => void dismissCancelConfirmation()}
                class="min-h-9"
              >
                Keep running
              </Button>
            </div>
          {:else}
            <Button
              bind:element={cancelTriggerButton}
              type="button"
              variant="secondary"
              size="sm"
              onclick={() => void openCancelConfirmation()}
              class="min-h-9 hover:border-status-error-dot hover:text-status-error-text"
            >
              Cancel run
            </Button>
          {/if}
        {:else}
          <div class="flex flex-wrap items-center gap-2">
            {#if run.state === "failed" || run.state === "cancelled"}
              <form
                method="POST"
                action="?/rerunRun"
                use:enhance={submitRerun(() => ({ kind: "failed_only" }))}
              >
                <HiddenInput name="mode" value="failed_only" />
                <Button
                  type="submit"
                  variant="warning"
                  size="sm"
                  disabled={rerunning !== null}
                  class="min-h-9"
                >
                  {rerunning?.kind === "failed_only" ? "Rerunning failed…" : "Rerun failed jobs"}
                </Button>
              </form>
            {/if}
            <form
              method="POST"
              action="?/rerunRun"
              use:enhance={submitRerun(() => ({ kind: "all" }))}
            >
              <HiddenInput name="mode" value="all" />
              <Button
                type="submit"
                variant="secondary"
                size="sm"
                disabled={rerunning !== null}
                class="min-h-9"
              >
                {rerunning?.kind === "all" ? "Rerunning all…" : "Rerun all jobs"}
              </Button>
            </form>
          </div>
        {/if}
        {#if dispatchProject && dispatchBranch !== null}
          <Button
            type="button"
            variant="secondary"
            size="sm"
            class="min-h-9"
            disabled={data.project?.enabled === false || dispatchSubmitting}
            onclick={() => (dispatchModalOpen = true)}
          >
            Edit and re-dispatch
          </Button>
        {/if}
      </div>
    {/snippet}
  </PageHeader>

  {#if form?.problem}
    <AlertBanner tone="error">{form.problem}</AlertBanner>
  {/if}
  {#if createdInsight}
    <AlertBanner tone="ok" title="Insight added">
      {#snippet action()}
        <Button
          href={itemHref({ kind: "insight", id: createdInsight.id })}
          variant="secondary"
          size="sm"
        >
          Open the insight →
        </Button>
      {/snippet}
      <p class="text-xs text-fg-secondary">
        Created <span class="font-mono text-fg-primary">{createdInsight.title}</span
        >{#if data.project}
          {" "}for <span class="font-mono text-fg-primary">{data.project.slug}</span>{/if}.
      </p>
    </AlertBanner>
  {/if}
  {#if streamProblem}
    <AlertBanner tone="error">{streamProblem}</AlertBanner>
  {/if}
  {#if deployWait !== null}
    <AlertBanner tone="status" title={deployWait} class="wrap-anywhere">
      <p>A step with secrets runs only on a deploy worker. It stays queued until one is free.</p>
      {#snippet action()}
        <Button href="/machines?pair=1&preset=deploy" variant="secondary" size="sm" class="min-h-9">
          Pair deploy worker
        </Button>
      {/snippet}
    </AlertBanner>
  {/if}
  {#snippet manageMachinesAction()}
    <Button href="/machines" variant="secondary" size="sm" class="min-h-9">Manage machines</Button>
  {/snippet}
  {#if waitingJobs.length > 0}
    <AlertBanner
      tone="warning"
      title={waitBannerTitle(waitingJobs, now)}
      action={waitingOnCodeRule ? manageMachinesAction : undefined}
      class="wrap-anywhere"
    >
      {#if hasRecoveryWaiting}
        <ul aria-live="off" class="space-y-1 font-mono text-xs tabular-nums">
          {#each groupWaitReasons(waitingJobs, now) as group (group.names[0])}
            <li>
              <span class="font-semibold text-fg-primary">{group.names.join(", ")}:</span>
              {" "}{group.reason}
            </li>
          {/each}
        </ul>
      {:else}
        <p class="text-xs text-fg-secondary">
          {#if waitingJobs.length === 1}
            Queued job <span class="font-mono text-fg-primary">{waitingJobs[0].name}</span>.
            {#if selectedJobEntry?.job.id === waitingJobs[0].id}
              See the job header below for wait details.
            {:else}
              Select it below to view wait details.
            {/if}
          {:else}
            Queued jobs:
            <span class="font-mono text-fg-primary"
              >{waitingJobs.map((job) => job.name).join(", ")}</span
            >. Select a queued job below to view its wait details.
          {/if}
        </p>
      {/if}
    </AlertBanner>
  {/if}
  {#if cargoCacheSummary}
    {@const firstCacheJob = cargoCacheSummary.jobs[0].job}
    {@const work = externalWork(cargoCacheSummary.totalExternal)}
    {@const extra = cargoCacheSummary.extraCratesCount}
    {@const affectedJobsText = cargoCacheSummary.jobs
      .map((item) => `${item.job.name} (${item.external})`)
      .join(", ")}
    <AlertBanner tone="warning" title="Possible Cargo dependency cache miss" class="wrap-anywhere">
      <p>
        Logs show {work} after a cache restore across {affectedJobsText}.
      </p>
      {#if cargoCacheSummary.crates.length > 0}
        <p class="mt-1 font-mono text-xs text-fg-secondary">
          Crates: {cargoCacheSummary.crates.join(", ")}{#if extra === null}…{:else if extra > 0}
            {" "}(+{extra} more){/if}
        </p>
      {/if}
      {#snippet action()}
        <Button
          type="button"
          variant="secondary"
          size="sm"
          class="min-h-9"
          aria-label={`Jump to ${firstCacheJob.name}`}
          onclick={() => void jumpToJob(firstCacheJob, "cache")}
        >
          <span class="max-w-40 truncate">Jump to {firstCacheJob.name}</span>
        </Button>
      {/snippet}
    </AlertBanner>
  {/if}

  {#if jobs.length > 0}
    <RunPipelineSplitView
      {run}
      {jobs}
      {waterfallStatic}
      {liveTimings}
      {waterfallOverlay}
      {failedJob}
      selectedJobId={selectedJobEntry?.job.id ?? null}
      {rerunning}
      {submitRerun}
      onSelectJob={(job) => selectJob(job)}
      onJumpToJob={(job, reason) => void jumpToJob(job, reason)}
      onAnnounce={(message) => {
        statusAnnouncement = message;
      }}
    />
  {/if}

  {#if runSummaryItems.length > 0}
    <RunSummaryPanel
      {runId}
      items={runSummaryItems}
      selectedJobId={selectedJobEntry?.job.id ?? null}
      initialMarkdownSummary={data.preloadedViewers !== undefined
        ? data.preloadedViewers.markdownSummary
        : ssrOptionalViewers.markdownSummary}
      onSelectJob={(job) => void jumpToJob(job, "summary")}
    />
  {/if}

  {#if (data.stepArtifacts?.length ?? 0) > 0}
    <RunArtifactsSection
      bind:this={artifactsSection}
      {runId}
      artifacts={data.stepArtifacts ?? []}
      {jobs}
      selectedJobId={selectedJobEntry?.job.id ?? null}
      hasFailingJobs={failingJobs.length > 0}
      isLive={!isTerminalRun(run.state) && canFollowStream(connection)}
      onSelectJob={(job) => void jumpToJob(job, "artifact")}
    />
  {/if}

  {#snippet networkFailureTag()}
    <span
      class="shrink-0 rounded border border-status-warning-border bg-status-warning-bg
             px-1.5 py-0.5 font-mono text-[11px] leading-none font-medium
             text-status-warning-text"
    >
      network
    </span>
  {/snippet}

  {#if failingJobs.length > 0}
    <section
      aria-label="Failing jobs summary"
      class="rounded-control border border-status-error-border bg-status-error-bg px-4 py-3"
    >
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex items-center gap-2">
          <span aria-hidden="true" class="h-2 w-2 shrink-0 rounded-full bg-status-error-dot"></span>
          <p class="font-mono text-xs font-semibold text-status-error-text tabular-nums">
            <span>{failingJobs.length} failing {failingJobs.length === 1 ? "job" : "jobs"}</span>
            {#if failingNetworkSummary.kind !== "none"}
              <span>· {failingNetworkSummary.networkOnlyCount} network only</span>
            {/if}
          </p>
        </div>
        {#if failingNetworkGuidance !== null}
          <span class="font-mono text-xs font-medium text-status-warning-text">
            {failingNetworkGuidance}
          </span>
        {:else}
          <span class="font-mono text-xs text-fg-secondary">Select a job to inspect its logs</span>
        {/if}
      </div>
      {#if hasGroupedFailingBanner}
        <div class="mt-2.5 space-y-2.5" data-failing-groups>
          {#each groupedFailingJobs as entry (groupedEntryKey(entry, "fail"))}
            {#if entry.kind === "group"}
              <div
                class="rounded-control border border-status-error-border/70 bg-surface/50 px-3 py-2"
              >
                <div class="flex flex-wrap items-center gap-2">
                  <span class="font-mono text-xs font-semibold text-fg-primary">
                    {entry.family}
                  </span>
                  <StatusBadge
                    tone="error"
                    label={entry.rollup.shortLabel}
                    size="sm"
                    live={false}
                  />
                </div>
                <div class="mt-2 flex flex-wrap gap-1.5">
                  {#each entry.items as item (item.job.id)}
                    {@const active = selectedJobEntry?.job.id === item.job.id}
                    <Button
                      type="button"
                      variant="plain"
                      aria-current={active ? "true" : undefined}
                      title={item.job.name}
                      onclick={() => selectJob(item.job)}
                      class={[
                        "inline-flex min-h-9 max-w-full items-center gap-2 rounded-control " +
                          "border px-2.5 font-mono text-xs font-medium",
                        active
                          ? "border-fg-primary bg-surface-elevated text-fg-primary"
                          : "border-status-error-dot bg-surface/80 text-status-error-text " +
                            "hover:border-fg-primary hover:bg-surface-elevated " +
                            "hover:text-fg-primary",
                      ]}
                    >
                      <span class="truncate">{item.displayName}</span>
                      <span class="shrink-0 text-[11px] text-fg-secondary">
                        {jobStateLabel(item.job.state)}
                      </span>
                      {#if item.job.exitCode !== null}
                        <span class="shrink-0 text-[11px] text-fg-muted">
                          exit {item.job.exitCode}
                        </span>
                      {/if}
                      {#if isNetworkOnlyFailure(item.job)}
                        {@render networkFailureTag()}
                      {/if}
                    </Button>
                  {/each}
                </div>
              </div>
            {:else}
              {@const active = selectedJobEntry?.job.id === entry.job.id}
              <Button
                type="button"
                variant="plain"
                aria-current={active ? "true" : undefined}
                onclick={() => selectJob(entry.job)}
                class={[
                  "inline-flex min-h-9 max-w-full items-center gap-2 rounded-control border px-3 " +
                    "font-mono text-xs font-medium",
                  active
                    ? "border-fg-primary bg-surface-elevated text-fg-primary"
                    : "border-status-error-dot bg-surface/80 text-status-error-text " +
                      "hover:border-fg-primary hover:bg-surface-elevated hover:text-fg-primary",
                ]}
              >
                <span class="truncate">{entry.job.name}</span>
                <span class="shrink-0 text-[11px] text-fg-secondary">
                  {jobStateLabel(entry.job.state)}
                </span>
                {#if entry.job.exitCode !== null}
                  <span class="shrink-0 text-[11px] text-fg-muted">exit {entry.job.exitCode}</span>
                {/if}
                {#if isNetworkOnlyFailure(entry.job)}
                  {@render networkFailureTag()}
                {/if}
              </Button>
            {/if}
          {/each}
        </div>
      {:else}
        <div class="mt-2.5 flex flex-wrap gap-2">
          {#each failingJobs as job (job.id)}
            {@const active = selectedJobEntry?.job.id === job.id}
            <Button
              type="button"
              variant="plain"
              aria-current={active ? "true" : undefined}
              onclick={() => selectJob(job)}
              class={[
                "inline-flex min-h-9 max-w-full items-center gap-2 rounded-control border px-3 " +
                  "font-mono text-xs font-medium",
                active
                  ? "border-fg-primary bg-surface-elevated text-fg-primary"
                  : "border-status-error-dot bg-surface/80 text-status-error-text " +
                    "hover:border-fg-primary hover:bg-surface-elevated hover:text-fg-primary",
              ]}
            >
              <span class="truncate">{job.name}</span>
              <span class="shrink-0 text-[11px] text-fg-secondary">{jobStateLabel(job.state)}</span>
              {#if job.exitCode !== null}
                <span class="shrink-0 text-[11px] text-fg-muted">exit {job.exitCode}</span>
              {/if}
              {#if isNetworkOnlyFailure(job)}
                {@render networkFailureTag()}
              {/if}
            </Button>
          {/each}
        </div>
      {/if}
      {#if failingSummaries.length > 0}
        <ul class="mt-2.5 space-y-1 border-t border-status-error-border/50 pt-2 text-xs">
          {#each failingSummaries as job (job.id)}
            <li class="wrap-anywhere text-fg-primary">
              <span class="font-mono font-semibold text-status-error-text">{job.name}:</span>
              {" "}{job.summary?.trim().split("\n")[0]}
            </li>
          {/each}
        </ul>
      {/if}
    </section>
  {/if}

  {#snippet jobFilterToggle()}
    <div class="space-y-2">
      <div class="flex items-center gap-1.5">
        <TextInput
          type="search"
          size="sm"
          mono
          bind:value={jobSearchQuery}
          maxlength={256}
          placeholder="Filter jobs…"
          aria-label="Search jobs by name or matrix axis"
          class="min-h-9 flex-1"
          onkeydown={(event: KeyboardEvent) => {
            if (event.key === "Escape" && jobSearchQuery.length > 0) {
              event.preventDefault();
              event.stopPropagation();
              clearJobSearch();
            }
          }}
        />
        {#if jobSearchQuery.length > 0}
          <Button
            type="button"
            variant="secondary"
            size="sm"
            aria-label="Clear job search"
            onclick={clearJobSearch}
            class="min-h-9 shrink-0 px-2.5 font-mono"
          >
            Clear
          </Button>
        {/if}
      </div>
      <div
        role="group"
        aria-label="Filter jobs"
        class="grid w-full grid-cols-2 rounded-control border border-border-control bg-surface
               p-0.5"
      >
        <Button
          type="button"
          variant="plain"
          aria-pressed={jobFilter === "all"}
          onclick={() => setJobFilter("all")}
          class={[
            "inline-flex min-h-9 items-center justify-center rounded-sm border px-2 font-mono " +
              "text-xs font-medium",
            jobFilter === "all"
              ? "border-fg-primary bg-surface-elevated text-fg-primary"
              : "border-transparent text-fg-secondary hover:text-fg-primary",
          ]}
        >
          All ({jobs.length})
        </Button>
        <Button
          type="button"
          variant="plain"
          aria-pressed={jobFilter === "failed"}
          onclick={() => setJobFilter("failed")}
          class={[
            "inline-flex min-h-9 items-center justify-center rounded-sm border px-2 font-mono " +
              "text-xs font-medium",
            jobFilter === "failed"
              ? "border-fg-primary bg-surface-elevated text-fg-primary"
              : "border-transparent text-fg-secondary hover:text-fg-primary",
          ]}
        >
          Failed ({failingJobs.length})
        </Button>
      </div>
    </div>
  {/snippet}

  {#snippet jobRowButton(
    job: JobView,
    displayName: string,
    closeOnSelect: boolean,
    indented: boolean,
  )}
    {@const active = selectedJobEntry?.job.id === job.id}
    {@const sidebarWorker = formatWorkerLabel(job.workerId, data.workerNames)}
    {@const sidebarWait = jobWait(job, now)}
    {@const sidebarLost = jobLostWorkers(job)}
    {@const jobBadge = jobStatusBadge(job)}
    <Button
      type="button"
      variant="plain"
      fullWidth
      data-job-item
      title={job.name}
      aria-current={active ? "true" : undefined}
      onclick={() => selectJob(job, { closeMobile: closeOnSelect })}
      onkeydown={handleJobListKeydown}
      class={[
        "flex min-h-11 flex-col gap-1.5 border-l-2 py-2.5 pr-3.5 text-left",
        indented ? "pl-7" : "pl-3.5",
        active
          ? "border-l-fg-primary bg-surface-elevated text-fg-primary"
          : "border-l-transparent text-fg-secondary hover:bg-surface-subtle " +
            "hover:text-fg-primary",
      ]}
    >
      <div class="flex min-w-0 items-center justify-between gap-2">
        <span class="min-w-0 truncate font-mono text-xs font-medium text-fg-primary">
          {displayName}
        </span>
        <div class="flex shrink-0 items-center gap-1.5">
          {#if sidebarWait?.kind === "backoff"}
            <StatusBadge
              tone="warning"
              label={`retry ${sidebarWait.countdown}`}
              size="sm"
              live={false}
            />
          {:else if job.lostLeaseTerminal}
            <StatusBadge tone="error" label="lost lease" size="sm" live={false} />
          {:else if sidebarWait?.kind === "lost_lease"}
            <StatusBadge
              tone="warning"
              label={`requeued ${lostLeaseRequeues(job)}/${LOST_LEASE_REQUEUES_MAX}`}
              size="sm"
              live={false}
            />
          {:else}
            <StatusBadge tone={jobBadge.tone} label={jobBadge.label} size="sm" live={false} />
          {/if}
          {#if isNetworkOnlyFailure(job)}
            {@render networkFailureTag()}
          {/if}
        </div>
      </div>
      <div
        class="flex flex-wrap items-center gap-x-2 gap-y-0.5 font-mono text-xs
               text-fg-muted tabular-nums"
      >
        <span>{formatDuration(job.startedAt, job.finishedAt, now)}</span>
        {#if job.replacedByRunId}
          <span>· replaced by #{job.replacedByRunId}</span>
        {/if}
        {#if job.reusedFromRunId}
          <span>· reused from #{job.reusedFromRunId}</span>
        {/if}
        {#if job.exitCode !== null}
          <span>· exit {job.exitCode}</span>
        {/if}
        {#if job.failureCause}
          <span>· {failureCauseLabel(job.failureCause).toLowerCase()}</span>
        {/if}
        {#if job.earlierAttempts && job.earlierAttempts.length > 0}
          <span>· attempt {job.attempt}</span>
        {/if}
        {#if sidebarWorker !== null}
          <span class="truncate">· {sidebarWorker}</span>
        {/if}
      </div>
      {#if sidebarWait?.kind === "backoff"}
        <p class="truncate font-mono text-[11px] text-status-warning-text tabular-nums">
          Retry in {sidebarWait.countdown}
          {#if sidebarLost.length > 0}
            · lost lease on {sidebarLost.join(", ")}
          {/if}
        </p>
      {:else if sidebarWait?.kind === "lost_lease"}
        <p
          class="truncate font-mono text-[11px] text-fg-secondary"
          title={`Lost lease on ${sidebarLost.join(", ")} · fallback preferred`}
        >
          Lost lease on {sidebarLost.join(", ")} · fallback preferred
        </p>
      {:else if sidebarWait?.kind === "worker"}
        <p class="truncate text-[11px] text-status-warning-text">
          {jobWaitLabel(sidebarWait.reason)}
        </p>
      {/if}
    </Button>
  {/snippet}

  {#snippet jobListItems(closeOnSelect: boolean, idPrefix: string)}
    {#if visibleJobs.length === 0}
      <div class="px-3.5 py-6 text-center">
        <p class="font-mono text-xs text-fg-muted">
          {#if hasActiveJobSearch && jobFilter === "failed"}
            No failing jobs match "{jobSearchQuery.trim()}".
          {:else if hasActiveJobSearch}
            No jobs match "{jobSearchQuery.trim()}".
          {:else}
            No failing jobs in this run.
          {/if}
        </p>
        <Button
          type="button"
          variant="secondary"
          size="sm"
          onclick={resetJobFilters}
          class="mt-2.5 min-h-9 font-mono"
        >
          {#if hasActiveJobSearch && jobFilter === "failed"}
            Clear filters
          {:else if hasActiveJobSearch}
            Clear search
          {:else}
            Show all jobs
          {/if}
        </Button>
      </div>
    {:else}
      <div data-job-list class="divide-y divide-border-subtle">
        {#each groupedVisibleJobs as entry (groupedEntryKey(entry, "job"))}
          {#if entry.kind === "single"}
            {@render jobRowButton(entry.job, entry.job.name, closeOnSelect, false)}
          {:else}
            {@const expanded = isSidebarGroupExpanded(entry)}
            {@const panelId = `${idPrefix}-group-${entry.family}`}
            <div data-matrix-group={entry.family}>
              <Button
                type="button"
                variant="plain"
                fullWidth
                aria-expanded={expanded}
                aria-controls={expanded ? panelId : undefined}
                data-job-item
                onkeydown={handleJobListKeydown}
                disabled={hasActiveJobSearch}
                onclick={() => toggleSidebarGroup(entry)}
                class="flex min-h-10 items-center justify-between gap-2 bg-surface-header/40
                       px-3.5 py-2 text-left hover:bg-surface-elevated"
              >
                <span class="flex min-w-0 items-center gap-1.5">
                  <svg
                    aria-hidden="true"
                    viewBox="0 0 16 16"
                    fill="none"
                    stroke="currentColor"
                    stroke-width="1.75"
                    class={[
                      "h-3.5 w-3.5 shrink-0 text-fg-secondary transition-transform",
                      expanded && "rotate-90",
                    ]}
                  >
                    <path d="M6 3.5L10.5 8L6 12.5" stroke-linecap="round" stroke-linejoin="round" />
                  </svg>
                  <span class="truncate font-mono text-xs font-semibold text-fg-primary">
                    {entry.family}
                  </span>
                  <span class="shrink-0 font-mono text-xs text-fg-muted">
                    ({entry.items.length})
                  </span>
                </span>
                <StatusBadge
                  tone={entry.rollup.tone}
                  label={entry.rollup.label}
                  size="sm"
                  live={false}
                />
              </Button>
              {#if expanded}
                <div
                  id={panelId}
                  class="divide-y divide-border-subtle border-t border-border-subtle
                         bg-surface-subtle"
                >
                  {#each entry.items as item (item.job.id)}
                    {@render jobRowButton(item.job, item.displayName, closeOnSelect, true)}
                  {/each}
                </div>
              {/if}
            </div>
          {/if}
        {/each}
      </div>
    {/if}
  {/snippet}

  {#if selectedJobEntry !== null}
    {@const selectedJob = selectedJobEntry.job}
    {@const log = logs[selectedJob.id]}
    {@const jobCargoTimings = selectedJobCargoTimings}
    {@const report = selectedJobReport}
    {@const mutation = selectedJobMutation}
    {@const fuzzSummary = selectedJobFuzzSummary}
    {@const hasOutput = hasJobLogOutput(log)}
    {@const workerLabel = formatWorkerLabel(selectedJob.workerId, data.workerNames)}
    {@const selectedJobArtifactCount = countStepArtifactsForJob(
      data.stepArtifacts ?? [],
      selectedJob.id,
    )}
    {@const row = waterfallOverlay.rowByJobId.get(selectedJob.id)}
    {@const selectedJobBadge = jobStatusBadge(selectedJob)}
    {@const selectedNetworkOnly = isNetworkOnlyFailure(selectedJob)}
    {@const selectedCanRerun = run.state !== "succeeded" && isRerunnableJob(selectedJob.state)}

    <div class="lg:hidden">
      <SurfaceCard padding="none" class="overflow-hidden">
        <Button
          bind:element={mobileSelectorTrigger}
          type="button"
          variant="plain"
          fullWidth
          aria-expanded={mobileJobsOpen}
          aria-controls="mobile-job-drawer"
          onclick={() => (mobileJobsOpen = !mobileJobsOpen)}
          class="flex min-h-11 items-center justify-between gap-3 bg-surface-header/60 px-4 py-2.5
                 text-left hover:bg-surface-elevated"
        >
          <div class="min-w-0 flex-1">
            <span class="block font-mono text-xs text-fg-muted">
              Job {selectedJobEntry.index + 1} of {jobs.length}
            </span>
            <span class="mt-0.5 block truncate font-mono text-sm font-semibold text-fg-primary">
              {selectedJob.name}
            </span>
          </div>
          <div class="flex shrink-0 items-center gap-2">
            <StatusBadge
              tone={selectedJobBadge.tone}
              label={selectedJobBadge.label}
              size="sm"
              live={false}
            />
            <span aria-hidden="true" class="font-mono text-xs text-fg-secondary">
              {mobileJobsOpen ? "▲" : "▼"}
            </span>
          </div>
        </Button>
        {#if mobileJobsOpen}
          <div id="mobile-job-drawer" class="border-t border-border-subtle">
            <div class="border-b border-border-subtle bg-surface-header/40 px-3.5 py-2.5">
              {@render jobFilterToggle()}
            </div>
            <nav aria-label="Mobile job list" class="max-h-72 overflow-y-auto">
              {@render jobListItems(true, "mobile")}
            </nav>
          </div>
        {/if}
      </SurfaceCard>
    </div>

    <div class="grid grid-cols-1 gap-6 lg:grid-cols-[17.5rem_minmax(0,1fr)] lg:items-start">
      <aside aria-label="Run jobs" class="hidden lg:sticky lg:top-20 lg:block">
        <SurfaceCard padding="none" class="flex max-h-[calc(100vh-6rem)] flex-col overflow-hidden">
          <div
            class="shrink-0 space-y-2.5 border-b border-border-subtle bg-surface-header/60 p-3.5"
          >
            <div class="flex items-center justify-between gap-2">
              <span class="font-mono text-xs font-semibold tracking-wide text-fg-primary uppercase">
                Jobs
              </span>
              <span class="font-mono text-xs text-fg-muted">{visibleJobs.length}/{jobs.length}</span
              >
            </div>
            {@render jobFilterToggle()}
          </div>
          <nav aria-label="Job list" class="min-h-0 flex-1 overflow-y-auto">
            {@render jobListItems(false, "desktop")}
          </nav>
        </SurfaceCard>
      </aside>

      <div class="min-w-0">
        <SurfaceCard
          as="article"
          id={`job-${selectedJob.id}`}
          padding="none"
          class="scroll-mt-20 overflow-hidden"
        >
          <header
            class="flex flex-wrap items-center justify-between gap-3 border-b border-border-subtle
                   bg-surface-header/60 px-5 py-3"
          >
            <div class="flex min-w-0 flex-wrap items-center gap-2.5">
              <h2
                id={`job-heading-${selectedJob.id}`}
                tabindex="-1"
                class="rounded-sm font-mono text-sm font-semibold wrap-anywhere text-fg-primary"
              >
                {selectedJob.name}
              </h2>
              <StatusBadge
                tone={selectedJobBadge.tone}
                label={selectedJobBadge.label}
                size="sm"
                live={false}
              />
              {#if selectedNetworkOnly}
                <StatusBadge tone="warning" label="network fetch" size="sm" live={false} />
              {/if}
              {#if selectedRetryCountdown !== null}
                <StatusBadge tone="warning" label="retry backoff" size="sm" live={false} />
              {:else if selectedJob.lostLeaseTerminal}
                <StatusBadge tone="error" label="lost lease" size="sm" live={false} />
              {:else if selectedLostWorkers.length > 0}
                <StatusBadge
                  tone="warning"
                  label={`requeued ${lostLeaseRequeues(selectedJob)}/${LOST_LEASE_REQUEUES_MAX}`}
                  size="sm"
                  live={false}
                />
              {/if}
              {#if selectedJob.exitCode !== null}
                <span class="font-mono text-xs text-fg-secondary">exit {selectedJob.exitCode}</span>
              {/if}
              {#if pinnedPages[selectedJob.id] != null && canFollowStream(connection)}
                <StatusBadge tone="warning" label="Auto-scroll paused" size="sm" live={false} />
              {/if}
            </div>
            <div class="flex flex-wrap items-center gap-3">
              <div class="font-mono text-xs text-fg-muted tabular-nums">
                attempt {selectedJob.attempt}/{selectedJob.maxAttempts}
                {#if workerLabel !== null}· {workerLabel}{/if}
                · wait {row?.wait?.label ?? "—"} · exec {row?.exec?.label ?? "—"}
                {#if log}· {(log.bytes / 1024).toFixed(1)} KiB{/if}
              </div>
              {#if selectedJobArtifactCount > 0}
                {@const artifactCountLabel =
                  selectedJobArtifactCount === 1
                    ? "1 artifact"
                    : `${selectedJobArtifactCount} artifacts`}
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  aria-label={`Jump to ${artifactCountLabel} for ${selectedJob.name}`}
                  onclick={() => void jumpToJobArtifacts(selectedJob)}
                  class="min-h-9 font-mono"
                >
                  {artifactCountLabel} <span aria-hidden="true">↑</span>
                </Button>
              {/if}
              <CopyButton
                value={() =>
                  joinJobLogText(
                    logs[selectedJob.id],
                    showTimes
                      ? { startedAt: selectedJob.startedAt, zone: viewerZone.current }
                      : null,
                  )}
                resetKey={`${runId}:${selectedJob.id}`}
                disabled={!hasOutput}
                label="Copy logs"
                ariaLabels={{
                  idle: `Copy logs for ${selectedJob.name}`,
                  copied: `Copied logs for ${selectedJob.name}`,
                  failed: `Copy failed for ${selectedJob.name} logs`,
                }}
                statusMessage={`Copied logs for ${selectedJob.name}.`}
                errorMessage={`Could not copy logs for ${selectedJob.name}.`}
                variant="secondary"
                size="sm"
              />
              {#if selectedCanRerun}
                <JobRerunActions
                  job={selectedJob}
                  hasDownstream={jobs.some((job) => job.dependsOn?.includes(selectedJob.name))}
                  {rerunning}
                  {submitRerun}
                />
              {/if}
            </div>
          </header>
          {#if selectedNetworkOnly}
            <div
              data-network-failure-callout
              class="flex items-center gap-2.5 border-b border-status-warning-border
                     bg-status-warning-bg px-5 py-2.5 text-xs text-status-warning-text"
            >
              <span aria-hidden="true" class="h-2 w-2 shrink-0 rounded-full bg-status-warning-dot"
              ></span>
              <p>
                <span class="font-semibold">Network-only failure:</span>
                This job failed only on a network fetch.{selectedCanRerun
                  ? " Safe to retry without code changes."
                  : ""}
              </p>
            </div>
          {/if}
          {#if selectedJob.failureCause}
            <div
              class="border-b border-border-subtle bg-surface-subtle/60 px-5 py-2 text-[11px]
                     text-fg-secondary"
              data-failure-cause={selectedJob.failureCause}
            >
              <p>
                <span class="font-medium text-fg-primary">
                  Cause: {failureCauseLabel(selectedJob.failureCause)}.
                </span>
                {failureCauseDescription(selectedJob.failureCause)}
              </p>
              {#if selectedJob.failureLine}
                <p class="mt-1 font-mono wrap-anywhere">{selectedJob.failureLine}</p>
              {/if}
            </div>
          {/if}
          {#if selectedJob.earlierAttempts && selectedJob.earlierAttempts.length > 0}
            <div
              class="border-b border-border-subtle bg-surface-subtle/60 px-5 py-2 text-[11px]
                     text-fg-secondary"
            >
              <h3 id="earlier-attempts-heading" class="font-medium text-fg-primary">
                Earlier attempts
              </h3>
              <ol aria-labelledby="earlier-attempts-heading" class="mt-1 space-y-1.5">
                {#each selectedJob.earlierAttempts as earlier (earlier.attempt)}
                  <li>
                    <p>
                      Attempt {earlier.attempt} on
                      <span class="font-mono text-fg-primary">{earlier.workerName}</span>:
                      <span title={failureCauseDescription(earlier.cause)}>
                        {failureCauseLabel(earlier.cause).toLowerCase()}.
                      </span>
                      {jobRetryLabel(earlier.retry)}, <Timestamp iso={earlier.retriedAt} />
                    </p>
                    {#if earlier.line}
                      <p class="font-mono wrap-anywhere">{earlier.line}</p>
                    {/if}
                  </li>
                {/each}
              </ol>
            </div>
          {/if}
          {@const measuredSummary = formatJobMeasuredSummary(selectedJob.measuredSize)}
          {@const expectedSummary = formatJobExpectedSummary(selectedJob.expectedSize)}
          {@const measuredDetails = formatJobMeasuredSize(selectedJob.measuredSize)}
          {@const expectedDetails = formatJobExpectedSize(selectedJob.expectedSize)}
          {@const hasResourceInfo =
            measuredSummary !== null || expectedSummary !== null || Boolean(selectedJob.placement)}
          {@const placementOnly =
            measuredSummary === null && expectedSummary === null && Boolean(selectedJob.placement)}
          {#if hasResourceInfo}
            <div class="border-b border-border-subtle bg-surface-subtle/60 px-5 py-2">
              <div class="flex flex-wrap items-center justify-between gap-x-4 gap-y-1.5">
                <div class="flex flex-wrap items-center gap-x-5 gap-y-1 text-xs text-fg-secondary">
                  {#if measuredSummary !== null}
                    <span>
                      <span class="text-fg-muted">Measured:</span>
                      {" "}<span class="font-mono text-fg-primary tabular-nums"
                        >{measuredSummary}</span
                      >
                    </span>
                  {/if}
                  {#if expectedSummary !== null}
                    <span>
                      <span class="text-fg-muted">Expected:</span>
                      {" "}<span class="font-mono text-fg-primary tabular-nums"
                        >{expectedSummary}</span
                      >
                    </span>
                  {/if}
                  {#if placementOnly}
                    <span class="text-fg-secondary">Placement recorded</span>
                  {/if}
                </div>
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  aria-expanded={resourceDetailsOpen}
                  aria-controls="selected-job-resource-details"
                  onclick={() => {
                    resourceDetailsOpen = !resourceDetailsOpen;
                  }}
                  class="font-mono text-[11px]"
                >
                  {resourceDetailsOpen ? "Hide resource details" : "Resource details"}
                </Button>
              </div>
              <div
                id="selected-job-resource-details"
                hidden={!resourceDetailsOpen}
                class="mt-2.5 space-y-1.5 border-t border-border-subtle pt-2.5 text-xs
                       text-fg-secondary"
              >
                {#if measuredDetails !== null}
                  <div>
                    <span class="text-fg-muted">Measured usage:</span>
                    {" "}<span class="font-mono text-fg-primary tabular-nums"
                      >{measuredDetails}</span
                    >
                  </div>
                {/if}
                {#if expectedDetails !== null}
                  <div>
                    <span class="text-fg-muted">Expected sizing:</span>
                    {" "}<span class="font-mono text-fg-primary tabular-nums"
                      >{expectedDetails}</span
                    >
                  </div>
                {/if}
                {#if selectedJob.placement}
                  <div>
                    <span class="text-fg-muted">Placement:</span>
                    {" "}<span class="font-mono text-fg-primary">{selectedJob.placement}</span>
                  </div>
                {/if}
              </div>
            </div>
          {/if}
          {#if showRecoveryStrip}
            <div
              data-recovery-strip
              class="flex flex-wrap items-center gap-x-3 gap-y-1 border-b border-border-subtle
                     bg-surface-subtle/60 px-5 py-2 font-mono text-[11px] text-fg-secondary
                     tabular-nums"
            >
              {#if selectedRetryCountdown !== null}
                <span>
                  Next retry:
                  <strong class="font-medium text-status-warning-text">
                    in {selectedRetryCountdown}
                  </strong>
                </span>
              {/if}
              {#if selectedLostWorkers.length > 0}
                {#if selectedRetryCountdown !== null}
                  <span aria-hidden="true" class="text-border-default">|</span>
                {/if}
                <span>
                  Prior lost leases:
                  <span class="text-fg-primary">
                    {selectedLostWorkers.join(", ")}
                    (requeued {lostLeaseRequeues(selectedJob)}/{LOST_LEASE_REQUEUES_MAX})
                  </span>
                </span>
              {/if}
              {#if selectedJob.lostLeaseTerminal}
                {#if selectedRetryCountdown !== null || selectedLostWorkers.length > 0}
                  <span aria-hidden="true" class="text-border-default">|</span>
                {/if}
                <span>
                  Status:
                  <span class="text-status-error-text">ended by a lost lease</span>
                </span>
              {:else if selectedJob.state === "queued" && selectedLostWorkers.length > 0}
                <span aria-hidden="true" class="text-border-default">|</span>
                <span>
                  Routing: <span class="text-fg-primary">fallback workers preferred</span>
                </span>
              {/if}
            </div>
          {/if}
          {#if selectedWait?.kind === "worker"}
            <div
              class="border-b border-status-warning-border bg-status-warning-bg px-5 py-2.5
                     text-xs text-status-warning-text"
            >
              <span class="font-semibold">{jobWaitLabel(selectedWait.reason)}:</span>
              {" "}{selectedWait.reason}
            </div>
          {/if}
          {#if selectedJob.replacedByRunId}
            <a
              class="block px-4 py-3 text-xs text-fg-primary underline underline-offset-2
                     hover:decoration-2"
              href={`/runs/${selectedJob.replacedByRunId}`}
            >
              Replaced by run #{selectedJob.replacedByRunId} →
            </a>
          {:else if selectedJob.reusedFromRunId}
            <a
              class="block px-4 py-3 text-xs text-fg-primary underline underline-offset-2
                     hover:decoration-2"
              href={`/runs/${selectedJob.reusedFromRunId}`}
            >
              Reused from run #{selectedJob.reusedFromRunId}, which passed on the same tree →
            </a>
          {:else if showSelectedJobSummary && selectedJob.summary}
            {#if markdownSummaryLoader.state.kind === "loaded"}
              {@const MarkdownSummaryView = markdownSummaryLoader.state.component}
              <MarkdownSummaryView content={selectedJob.summary} />
            {:else if markdownSummaryLoader.state.kind === "failed"}
              {@render lazyViewerError("job summary", markdownSummaryLoader.retry)}
            {:else}
              {@render lazyViewerPlaceholder("Loading job summary…")}
            {/if}
          {/if}
          {#if mutation}
            {#if mutationReportLoader.state.kind === "loaded"}
              {@const MutationReportView = mutationReportLoader.state.component}
              <MutationReportView
                report={mutation}
                onCreateInsight={data.project ? openInsightDrawer : undefined}
              />
            {:else if mutationReportLoader.state.kind === "failed"}
              {@render lazyViewerError("mutation report", mutationReportLoader.retry)}
            {:else}
              {@render lazyViewerPlaceholder("Loading mutation report…")}
            {/if}
          {/if}
          {#if fuzzSummary}
            {#if fuzzJobSummaryLoader.state.kind === "loaded"}
              {@const FuzzJobSummaryView = fuzzJobSummaryLoader.state.component}
              <FuzzJobSummaryView summary={fuzzSummary} projectSlug={data.project?.slug ?? null} />
            {:else if fuzzJobSummaryLoader.state.kind === "failed"}
              {@render lazyViewerError("fuzz summary", fuzzJobSummaryLoader.retry)}
            {:else}
              {@render lazyViewerPlaceholder("Loading fuzz summary…")}
            {/if}
          {/if}
          {#if showSelectedJobTimingsSection && report}
            {#if selectedJobJunit !== null}
              {#if testReportLoader.state.kind === "loaded"}
                {@const TestReportView = testReportLoader.state.component}
                {#key `${selectedJob.id}:${report.attempt}`}
                  <TestReportView report={selectedJobJunit} />
                {/key}
              {:else if testReportLoader.state.kind === "failed"}
                {@render lazyViewerError("test report", testReportLoader.retry)}
              {:else}
                {@render lazyViewerPlaceholder("Loading test report…")}
              {/if}
            {/if}
            {#if showSelectedJobTestTimings}
              {#if testTimingsLoader.state.kind === "loaded"}
                {@const TestTimingsView = testTimingsLoader.state.component}
                <TestTimingsView suites={report.suites} />
              {:else if testTimingsLoader.state.kind === "failed"}
                {@render lazyViewerError("test timings", testTimingsLoader.retry)}
              {:else}
                {@render lazyViewerPlaceholder("Loading test timings…")}
              {/if}
            {/if}
          {/if}
          {#if jobCargoTimings.length > 0}
            {#if cargoTimingsLoader.state.kind === "loaded"}
              {@const CargoTimingsView = cargoTimingsLoader.state.component}
              {#key `${selectedJob.id}:${selectedJob.attempt}`}
                <CargoTimingsView timings={jobCargoTimings} />
              {/key}
            {:else if cargoTimingsLoader.state.kind === "failed"}
              {@render lazyViewerError("cargo timings", cargoTimingsLoader.retry)}
            {:else}
              {@render lazyViewerPlaceholder("Loading cargo timings…")}
            {/if}
          {/if}
          {#key selectedJob.id}
            <JobLogViewer
              bind:this={logViewer}
              runId={run.id}
              job={selectedJob}
              {log}
              {connection}
              {now}
              pinnedPage={pinnedPages[selectedJob.id] ?? null}
              bind:showTimes
              selectedLines={lineTarget?.jobId === selectedJob.id
                ? {
                    jobId: lineTarget.jobId,
                    startLine: lineTarget.startLine,
                    endLine: lineTarget.endLine,
                  }
                : null}
              pendingScrollLine={lineTarget?.jobId === selectedJob.id && lineTarget.pending
                ? lineTarget.startLine
                : null}
              onPinnedPageChange={(index) => setPinnedPage(selectedJob, index)}
              onSelectLines={selectLines}
              onLineRevealed={(line) => clearRevealedLine(selectedJob.id, line)}
              onAnnounce={(message) => {
                statusAnnouncement = message;
              }}
            />
          {/key}
        </SurfaceCard>
      </div>
    </div>
  {/if}

  {#snippet lazyViewerPlaceholder(label: string)}
    <div role="status" class="border-b border-border-default px-4 py-3 text-xs text-fg-muted">
      {label}
    </div>
  {/snippet}

  {#snippet lazyViewerError(label: string, onRetry: () => void)}
    <div class="border-b border-border-default px-4 py-3">
      <AlertBanner tone="error" title={`Could not load ${label}`}>
        {#snippet action()}
          <Button type="button" size="sm" variant="secondary" onclick={onRetry}>Retry</Button>
        {/snippet}
        <p>The viewer failed to load. Check your connection and try again.</p>
      </AlertBanner>
    </div>
  {/snippet}

  {#snippet lazyOverlayModal(options: {
    titleId: string;
    label: string;
    noun: string;
    failed: boolean;
    onRetry: () => void;
    onClose: () => void;
  })}
    <div
      role="presentation"
      class="fixed inset-0 z-50 flex items-center justify-center bg-surface-overlay p-4
             backdrop-blur-xs"
      onclick={(event) => {
        if (event.target === event.currentTarget) {
          options.onClose();
        }
      }}
    >
      <div
        use:focusDialogOnMount
        role="dialog"
        aria-modal="true"
        aria-labelledby={options.titleId}
        tabindex="-1"
        class="surface-card w-full max-w-md rounded-card border border-border-default p-5
               shadow-2xl"
      >
        <div class="flex items-start justify-between gap-3">
          <h2 id={options.titleId} class="text-base font-semibold text-fg-primary">
            {options.failed ? `Could not load ${options.label}` : `Loading ${options.label}…`}
          </h2>
          <Button
            type="button"
            variant="secondary"
            size="sm"
            aria-label={`Close ${options.label}`}
            onclick={options.onClose}
          >
            <span aria-hidden="true" class="text-base leading-none">×</span>
          </Button>
        </div>
        {#if options.failed}
          <div class="mt-3">
            <AlertBanner tone="error">
              <p>The {options.noun} failed to load. Check your connection and try again.</p>
            </AlertBanner>
          </div>
          <div class="mt-4 flex items-center justify-end gap-2">
            <Button type="button" size="sm" variant="secondary" onclick={options.onClose}>
              Close
            </Button>
            <Button type="button" size="sm" variant="primary" onclick={options.onRetry}>
              Retry
            </Button>
          </div>
        {:else}
          <p role="status" class="mt-3 text-xs text-fg-secondary">
            Loading {options.label}…
          </p>
        {/if}
      </div>
    </div>
  {/snippet}

  {#if insightDraft && data.project}
    {#if createInsightDrawerLoader.state.kind === "loaded"}
      {@const CreateInsightDrawerView = createInsightDrawerLoader.state.component}
      <CreateInsightDrawerView
        projectSlug={data.project.slug}
        checkNames={[]}
        machineNames={[]}
        allowedMetrics={["mutation_cluster_survivors"]}
        initialMetric={insightDraft.metric}
        initialScope={insightDraft.scope}
        initialTitle={insightDraft.title}
        initialAction={insightDraft.action}
        formAction="?/createInsight"
        onclose={closeInsightDrawer}
      />
    {:else}
      {@render lazyOverlayModal({
        titleId: "lazy-insight-drawer-title",
        label: "insight drawer",
        noun: "drawer",
        failed: createInsightDrawerLoader.state.kind === "failed",
        onRetry: createInsightDrawerLoader.retry,
        onClose: closeInsightDrawer,
      })}
    {/if}
  {/if}

  {#if dispatchProject && dispatchBranch !== null}
    {#if dispatchRunModalLoader.state.kind === "loaded"}
      {@const DispatchRunModalView = dispatchRunModalLoader.state.component}
      <DispatchRunModalView
        open={dispatchModalOpen}
        project={dispatchProject}
        initialBranch={dispatchBranch}
        initialSha={run.headSha}
        initialInputs={run.inputs ?? null}
        submitting={dispatchSubmitting}
        onSubmitStart={() => {
          if (dispatchSubmitting) {
            return false;
          }
          dispatchSubmitting = true;
          return true;
        }}
        onSubmitEnd={() => {
          dispatchSubmitting = false;
        }}
        onClose={closeDispatchModal}
      />
    {:else if dispatchModalOpen}
      {@render lazyOverlayModal({
        titleId: "lazy-dispatch-modal-title",
        label: "dispatch modal",
        noun: "dispatch modal",
        failed: dispatchRunModalLoader.state.kind === "failed",
        onRetry: dispatchRunModalLoader.retry,
        onClose: closeDispatchModal,
      })}
    {/if}
  {/if}
</div>
