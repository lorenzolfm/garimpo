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
      datasourceUid: "mimir",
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

  it("validates probe drafts and rejects incompatible datasource or log thresholds", () => {
    const validMetrics = obs.validateProbeDraft({
      name: "http-5xx-rate",
      kind: "metrics",
      datasourceUid: "mimir",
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

    const badDatasource = obs.validateProbeDraft({
      name: "http-5xx-rate",
      kind: "metrics",
      datasourceUid: "loki",
      query: "up",
      thresholdComparator: "gt",
      thresholdValue: "0",
      windowSeconds: "300",
      severity: "warning",
      enabled: true,
    });
    assert.equal(badDatasource.valid, false);
    assert.ok(badDatasource.errors.some((msg) => msg.includes("require datasource mimir")));

    const badLogThreshold = obs.validateProbeDraft({
      name: "error-logs",
      kind: "logs",
      datasourceUid: "loki",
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

describe("/projects/[slug]/observability SSR rendering", () => {
  it("renders scope form, effective Loki preview, probe table with scope='col', and editor", () => {
    const { body } = render(observabilityPage, {
      props: {
        data: {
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
          fuzzing: { unacknowledgedCrashes: [] },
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
              datasourceUid: "mimir",
              query: 'garimpo_outbox{message_state="dead"}',
              threshold: { comparator: "gt", value: 0 },
              windowSeconds: 900,
              severity: "critical",
              enabled: true,
              createdAt: "2026-12-17T00:00:00.000Z",
              updatedAt: "2026-12-17T00:00:00.000Z",
            },
          ],
        },
        form: null,
      },
    });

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
    const thTags = body.match(/<th\b[^>]*>/g) ?? [];
    assert.ok(thTags.length >= 6, "expected table headers");
    for (const tag of thTags) {
      assert.match(tag, /scope="col"/, `expected scope="col" on ${tag}`);
    }
  });
});
