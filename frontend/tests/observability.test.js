import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("../src/lib/observability")} */
let obs;
/** @type {import("svelte").Component<any>} */
let observabilityPage;

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false, ws: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  obs = /** @type {typeof obs} */ (await vite.ssrLoadModule("/src/lib/observability.ts"));
  observabilityPage = (
    await vite.ssrLoadModule("/src/routes/projects/[slug]/observability/+page.svelte")
  ).default;
});

after(async () => {
  await vite.close();
});

/**
 * @param {import("../src/lib/data-sources").FeedTypeName} type
 * @param {Partial<import("../src/lib/observability").ProbeFeedView>} [over]
 * @returns {import("../src/lib/observability").ProbeFeedView}
 */
function feed(type, over = {}) {
  const [uid, last] = {
    prometheus: ["mimir", "1"],
    loki: ["loki", "2"],
    tempo: ["tempo", "3"],
  }[type];
  const publicId = `01900000-0000-7000-8000-0000000000a${last}`;
  return { publicId, uid, name: uid, type, dataSourceName: "homelab", usable: true, ...over };
}

describe("observability client validation and previews", () => {
  it("validates namespaces, service names, Loki selectors, and probe drafts", () => {
    assert.equal(obs.isValidKubernetesNamespace("default"), true);
    assert.equal(obs.isValidKubernetesNamespace("prod-eu-1"), true);
    assert.equal(obs.isValidKubernetesNamespace("BadUpper"), false);
    assert.equal(obs.isValidKubernetesNamespace("-leading"), false);

    assert.deepEqual(obs.parseServiceNamesInput("garimpo, garimpo-web\napi.v1"), {
      names: ["garimpo", "garimpo-web", "api.v1"],
      error: null,
    });
    assert.notEqual(obs.parseServiceNamesInput("dup, dup").error, null);
    assert.notEqual(obs.parseServiceNamesInput("BadUpper").error, null);

    assert.equal(obs.isValidLokiSelector('{namespace="default"}'), true);
    assert.equal(obs.isValidLokiSelector("{}"), false);
    assert.equal(obs.isValidLokiSelector('namespace="default"'), false);

    const normalizedMultiline = obs.normalizeProbeQueryInput(
      "  sum(\r\n  rate(http_5xx[5m])\r\n)\r\n",
    );
    assert.equal(normalizedMultiline, "sum(\n  rate(http_5xx[5m])\n)");
    assert.equal(obs.isValidProbeQuery(normalizedMultiline), true);
    assert.equal(obs.isValidProbeQuery("sum(\r\n  rate(http_5xx[5m])\r\n)"), false);

    const defaultThresholdProbe = obs.validateProbeDraft({
      name: "http-5xx-rate",
      kind: "metrics",
      feed: feed("prometheus"),
      query: "sum(rate(http_5xx[5m]))",
      thresholdComparator: "",
      thresholdValue: "",
      windowSeconds: "900",
      severity: "warning",
      enabled: true,
    });
    assert.equal(defaultThresholdProbe.valid, true);
    assert.match(defaultThresholdProbe.summary, /default \(> 0\)/);

    assert.equal(
      obs.buildEffectiveLokiSelector("prod", ["api.v1", "worker"], null),
      '{namespace="prod", service_name=~"api\\.v1|worker"}',
    );
    assert.equal(
      obs.buildEffectiveLokiSelector("prod", ["api"], '{namespace="prod", app="custom"}'),
      '{namespace="prod", app="custom"}',
    );
  });

  it("validates probe drafts and rejects incompatible feed or log thresholds", () => {
    const validMetrics = obs.validateProbeDraft({
      name: "http-5xx-rate",
      kind: "metrics",
      feed: feed("prometheus"),
      query: "sum(rate(http_5xx[5m]))",
      thresholdComparator: "gt",
      thresholdValue: "0.05",
      windowSeconds: "900",
      severity: "high",
      enabled: true,
    });
    assert.equal(validMetrics.valid, true);
    assert.deepEqual(validMetrics.errors, []);
    assert.match(validMetrics.summary, /http-5xx-rate/);
    assert.match(validMetrics.summary, /> 0.05/);
    assert.match(validMetrics.summary, /15m/);

    const badFeed = obs.validateProbeDraft({
      name: "http-5xx-rate",
      kind: "metrics",
      feed: feed("loki"),
      query: "up",
      thresholdComparator: "gt",
      thresholdValue: "0",
      windowSeconds: "300",
      severity: "warning",
      enabled: true,
    });
    assert.equal(badFeed.valid, false);
    assert.ok(badFeed.errors.some((msg) => msg.includes("require a Prometheus feed")));

    const badLogThreshold = obs.validateProbeDraft({
      name: "error-logs",
      kind: "logs",
      feed: feed("loki"),
      query: '{namespace="default"}',
      thresholdComparator: "gt",
      thresholdValue: "10",
      windowSeconds: "3600",
      severity: "warning",
      enabled: true,
    });
    assert.equal(badLogThreshold.valid, false);
    assert.ok(badLogThreshold.errors.some((msg) => msg.includes("do not accept a numeric")));
  });
});

describe("feeds and setup steps", () => {
  it("offers usable feeds of the kind, and keeps the one a probe already has", () => {
    const off = feed("loki", { publicId: "off", usable: false });
    const feeds = [feed("prometheus"), feed("loki"), off, feed("tempo")];
    assert.deepEqual(obs.feedsForKind("logs", feeds), [feed("loki")]);
    assert.deepEqual(obs.feedsForKind("logs", feeds, off), [feed("loki"), off]);
    assert.deepEqual(obs.feedsForKind("logs", [], off), [off]);
    assert.deepEqual(obs.feedsForKind("traces", feeds), [feed("tempo"), feed("prometheus")]);
    assert.match(obs.feedLabel(off), /^homelab \/ loki \(Loki\) · not in use$/);
  });

  it("names the first step that is missing", () => {
    const step = obs.missingSetupStep;
    assert.equal(step({ dataSources: 0, mapped: true, probes: 1 }), "data-source");
    assert.equal(step({ dataSources: 1, mapped: false, probes: 0 }), "mapping");
    assert.equal(step({ dataSources: null, mapped: false, probes: 0 }), "mapping");
    assert.equal(step({ dataSources: 1, mapped: true, probes: 0 }), "probe");
    assert.equal(step({ dataSources: 1, mapped: true, probes: 1 }), null);
  });
});

describe("/projects/[slug]/observability SSR rendering", () => {
  const baseData = {
    dataSources: 1,
    feeds: [feed("prometheus"), feed("loki"), feed("tempo")],
    feedsProblem: null,
    analysis: null,
    analysisProblem: null,
    pageTitle: "garimpo · Observability",
    canManage: true,
    project: {
      publicId: "01900000-0000-7000-8000-000000000001",
      slug: "garimpo",
      repository: "lorenzolfm/garimpo",
      defaultBranch: "main",
      visibility: "public",
      enabled: true,
      mode: "gate",
    },
    fuzzTargetCount: 0,
    unacknowledgedCrashCount: 0,
    windowDays: 30,
    state: { kind: "performance_error", selectedCheck: null, problem: "timeout" },
    observability: {
      projectPublicId: "01900000-0000-7000-8000-000000000001",
      projectSlug: "garimpo",
      namespace: "prod-ci",
      serviceNames: ["garimpo", "garimpo-web"],
      lokiSelector: null,
      effectiveLokiSelector: '{namespace="prod-ci", service_name=~"garimpo|garimpo-web"}',
      tempoService: "garimpo",
      enabled: true,
      createdAt: "2026-12-17T00:00:00.000Z",
      updatedAt: "2026-12-17T00:00:00.000Z",
    },
    probes: [
      {
        publicId: "01900000-0000-7000-8000-000000000091",
        projectPublicId: "01900000-0000-7000-8000-000000000001",
        name: "outbox-dead",
        kind: "metrics",
        feed: feed("prometheus"),
        query: 'garimpo_outbox{message_state="dead"}',
        threshold: { comparator: "gt", value: 0 },
        windowSeconds: 900,
        severity: "critical",
        enabled: true,
        createdAt: "2026-12-17T00:00:00.000Z",
        updatedAt: "2026-12-17T00:00:00.000Z",
      },
      {
        publicId: "01900000-0000-7000-8000-000000000092",
        projectPublicId: "01900000-0000-7000-8000-000000000001",
        name: "http-5xx-rate",
        kind: "metrics",
        feed: feed("prometheus"),
        query: 'sum(rate(http_requests_total{status=~"5.."}[5m]))',
        threshold: { comparator: "gt", value: 0.05 },
        windowSeconds: 300,
        severity: "warning",
        enabled: false,
        createdAt: "2026-12-17T00:00:00.000Z",
        updatedAt: "2026-12-17T00:00:00.000Z",
      },
    ],
  };

  /**
   * @param {object} [over]
   * @param {object | null} [form]
   */
  function page(over = {}, form = null) {
    return render(observabilityPage, {
      props: { data: { ...baseData, ...over }, form },
    }).body;
  }

  it(
    "renders DataTable caption, probe-specific labels, deferred delete, semantic warning, " +
      "and clean copy",
    () => {
      const body = page();

      assert.match(body, /Could not load performance data: timeout/);
      assert.match(body, /Runtime LGTM Scope/);
      assert.match(body, /Effective Loki Selector Preview/);
      assert.match(body, /value="prod-ci"/);
      assert.match(body, /value="garimpo, garimpo-web"/);
      assert.match(body, /service_name=~.*garimpo\|garimpo-web/);
      assert.match(body, /outbox-dead/);
      assert.match(body, /garimpo_outbox/);
      assert.match(body, /Probe Preview/);
      assert.doesNotMatch(body, /Set both threshold comparator and numeric value/);

      assert.match(
        body,
        /<caption\b[^>]*>\s*Configured observability probes for garimpo\s*<\/caption>/,
      );
      const thTags = body.match(/<th\b[^>]*>/g) ?? [];
      assert.equal(thTags.length, 7, "expected 7 table headers when canManage is true");
      for (const tag of thTags) {
        assert.match(tag, /scope="col"/, `expected scope="col" on ${tag}`);
      }

      assert.match(body, /aria-label="Edit probe outbox-dead"/);
      assert.match(body, /aria-label="Pause probe outbox-dead"/);
      assert.match(body, /aria-label="Delete probe outbox-dead"/);
      assert.match(body, /aria-label="Enable probe http-5xx-rate"/);
      const outboxDeletePanelId = "delete-probe-01900000-0000-7000-8000-000000000091";
      assert.match(
        body,
        new RegExp(`aria-expanded="false"[^>]*aria-controls="${outboxDeletePanelId}"`),
      );

      assert.doesNotMatch(body, /action="\?\/deleteProbe"/);
      assert.doesNotMatch(body, /Confirm delete/);

      assert.match(body, /text-status-warning-text/);
      assert.doesNotMatch(body, /text-amber-200/);

      assert.match(body, /Validate and preview your probe definition before saving\./);
      assert.doesNotMatch(body, /Postgres/);
      assert.match(body, /id="probe-editor"/);
    },
  );

  it("omits Actions column and mutation controls when canManage is false", () => {
    const body = page({ canManage: false });
    const thTags = body.match(/<th\b[^>]*>/g) ?? [];
    assert.equal(thTags.length, 6, "expected 6 table headers when canManage is false");
    assert.doesNotMatch(body, />\s*Actions\s*<\/th>/);
    assert.doesNotMatch(body, /aria-label="Edit probe outbox-dead"/);
    assert.doesNotMatch(body, /aria-label="Delete probe outbox-dead"/);
    assert.doesNotMatch(body, /action="\?\/deleteProbe"/);
  });

  it("shows each feed by its data source and offers a suggested scope", () => {
    const body = page();
    assert.match(body, /homelab \/ mimir \(Prometheus\)/);
    assert.match(body, /action="\?\/suggestScope"/);
    assert.doesNotMatch(body, /Step \d of 3/);
    assert.doesNotMatch(page({ canManage: false }), /suggestScope/);
  });

  it("says which setup step is missing", () => {
    const unconnected = page({ dataSources: 0, feeds: [], observability: null, probes: [] });
    assert.match(unconnected, /Step 1 of 3: no data source is connected/);
    assert.match(unconnected, /href="\/data-sources"/);
    assert.match(unconnected, /No connected feed fits/);
    assert.match(page({ observability: null, probes: [] }), /Step 2 of 3: no mapping yet/);
    assert.match(page({ probes: [] }), /Step 3 of 3: no probes yet/);
  });

  it("says when the data sources did not load", () => {
    const body = page({ dataSources: null, feeds: [], feedsProblem: "Control is unavailable." });
    assert.match(body, /Control is unavailable\./);
    assert.doesNotMatch(body, /no data source is connected/);
  });

  it("wires CheckboxInput enabled checkboxes, delete trigger IDs, and the insight banner", () => {
    const body = page(
      {
        analysis: {
          enabled: true,
          budgets: {
            usedToday: 5,
            perDayMax: 20,
            usedTodayByProject: 2,
            perProjectPerDayMax: 4,
            resetsAt: "2026-12-20T00:00:00.000Z",
            spent: null,
          },
          analyses: [
            {
              publicId: "01900000-0000-7000-8000-0000000000b1",
              kind: "observe",
              trigger: "manual",
              state: "completed",
              findingFingerprint: null,
              attempts: 1,
              attemptsMax: 3,
              harness: "claude",
              model: "sonnet",
              inputTokens: 1000,
              outputTokens: 200,
              lastFailure: null,
              summary: "Proposed one probe.",
              requestedAt: "2026-12-19T10:00:00.000Z",
              finishedAt: "2026-12-19T10:00:18.000Z",
              proposedProbes: [
                {
                  publicId: "01900000-0000-7000-8000-0000000000d1",
                  name: "http-5xx-rate",
                  kind: "metrics",
                  query: 'sum(rate(http_requests_total{status=~"5.."}[5m]))',
                  threshold: { comparator: "gt", value: 0.05 },
                  windowSeconds: 300,
                  severity: "warning",
                  rationale: "Watches sustained 5xx errors.",
                  pointsEvaluated: 168,
                  pointsFired: 3,
                  points: [],
                  state: "open",
                },
              ],
              insights: [
                {
                  publicId: "01900000-0000-7000-8000-0000000000c1",
                  severity: "high",
                  title: "Elevated 5xx responses",
                  summary: "Three 5m windows exceeded 6%.",
                  action: "Increase DB_POOL_MAX_CONNS to 32.",
                  evidence: [],
                  databaseEvidence: [],
                  state: "open",
                },
              ],
              rejections: [],
            },
          ],
          openProbes: [],
          insights: [],
          runnerLastSeenAt: null,
          runnerOnline: true,
        },
      },
      {
        action: "createInsight",
        created: {
          id: "77",
          title: "Elevated 5xx responses",
        },
      },
    );

    const enabledCheckboxes = body.match(/type="checkbox"[^>]*name="enabled"/g) ?? [];
    assert.equal(enabledCheckboxes.length, 2, "expected 2 enabled checkboxes via CheckboxInput");
    assert.match(body, /id="delete-probe-trigger-01900000-0000-7000-8000-000000000091"/);
    assert.match(body, /Insight added/);
    assert.match(body, /Open the insight →/);
    assert.match(body, /href="\/inbox\/insight\/77"/);
    assert.match(body, /http-5xx-rate<\/span>:\s+waits for you/);
    assert.match(body, /href="\/projects\/garimpo\/observability\/insights\/[^"]*"/);
  });
});
