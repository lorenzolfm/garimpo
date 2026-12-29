import { itemHref, parseInboxQuery, type InboxKindName } from "$lib/inbox";
import { loopCardHref } from "$lib/loops-home";
import {
  QUICK_JUMP_CATEGORY_CAP,
  QUICK_JUMP_QUERY_MAX_LENGTH,
  parseNumericQuickJumpQuery,
  quickJumpCategoryLabel,
  quickJumpMatchesText,
  type QuickJumpItem,
  type QuickJumpResponse,
} from "$lib/quick-jump";
import { requireAuthenticatedSession } from "$lib/server/auth";
import { listProjects, parseId } from "$lib/server/ci";
import { control, unary } from "$lib/server/grpc";
import { listInbox } from "$lib/server/inbox";
import { listLoopsHome } from "$lib/server/loops-home";
import { json } from "@sveltejs/kit";
import type { RequestHandler } from "./$types";

const RUNS_SEARCH_LIMIT = 25;

function cap<T>(items: T[], max = QUICK_JUMP_CATEGORY_CAP): T[] {
  return items.slice(0, max);
}

function inboxCategory(kind: InboxKindName): "suggestion" | "finding" | "insight" {
  return kind;
}

export const GET: RequestHandler = async ({ locals, url }) => {
  const { token } = requireAuthenticatedSession(locals);
  const rawQuery = (url.searchParams.get("q") ?? "").trim().slice(0, QUICK_JUMP_QUERY_MAX_LENGTH);
  if (!rawQuery) {
    return json({ query: "", items: [] } satisfies QuickJumpResponse);
  }

  const numericId = parseNumericQuickJumpQuery(rawQuery);
  const numericBigInt = numericId ? parseId(numericId) : null;
  const inboxQuery = { ...parseInboxQuery(new URLSearchParams()), search: rawQuery };
  const controlClient = control();

  const [loopsResult, inboxResult, projectsResult, runsResult, exactRunResult] =
    await Promise.allSettled([
      listLoopsHome(token),
      listInbox(token, inboxQuery, "goal"),
      listProjects(),
      unary(controlClient, controlClient.listRuns, { limit: RUNS_SEARCH_LIMIT }),
      numericBigInt !== null
        ? unary(controlClient, controlClient.getRun, { runId: numericBigInt })
        : Promise.resolve(null),
    ]);

  const results: QuickJumpItem[] = [];

  if (loopsResult.status === "fulfilled") {
    const matchingLoops = loopsResult.value.loops
      .filter((card) => quickJumpMatchesText(rawQuery, card.name, card.projectSlug, card.id))
      .map((card): QuickJumpItem => ({
        id: `loop:${card.id}`,
        category: "loop",
        label: card.name,
        subtitle: card.projectSlug,
        href: loopCardHref(card),
        badge: quickJumpCategoryLabel("loop"),
      }));
    results.push(...cap(matchingLoops));
  }

  if (inboxResult.status === "fulfilled") {
    const inbox = inboxResult.value;
    const allRows = [
      ...inbox.actNow,
      ...inbox.groups.flatMap((group) => group.rows),
      ...inbox.stopped,
    ];
    const seen = new Set<string>();
    const byKind: Record<InboxKindName, QuickJumpItem[]> = {
      suggestion: [],
      finding: [],
      insight: [],
    };
    for (const row of allRows) {
      const head = row.members[0];
      const key = `${head.kind}:${head.id}`;
      if (seen.has(key)) {
        continue;
      }
      seen.add(key);
      if (
        !quickJumpMatchesText(
          rawQuery,
          row.title,
          head.id,
          head.projectSlug,
          head.loopName,
          head.subject,
        )
      ) {
        continue;
      }
      const category = inboxCategory(head.kind);
      byKind[head.kind].push({
        id: key,
        category,
        label: row.title,
        subtitle: head.projectSlug ?? head.subject ?? head.id,
        href: itemHref(head),
        badge: quickJumpCategoryLabel(category),
      });
    }
    results.push(...cap(byKind.suggestion), ...cap(byKind.finding), ...cap(byKind.insight));
  }

  const runItems: QuickJumpItem[] = [];
  const seenRuns = new Set<string>();
  if (exactRunResult.status === "fulfilled" && exactRunResult.value?.run) {
    const run = exactRunResult.value.run;
    const id = String(run.id);
    seenRuns.add(id);
    runItems.push({
      id: `run:${id}`,
      category: "run",
      label: `Run #${id}`,
      subtitle: [run.refName, run.headSha ? run.headSha.slice(0, 8) : null]
        .filter(Boolean)
        .join(" · "),
      href: `/runs/${id}`,
      badge: quickJumpCategoryLabel("run"),
    });
  }
  if (runsResult.status === "fulfilled") {
    for (const run of runsResult.value.runs) {
      const id = String(run.id);
      if (seenRuns.has(id)) {
        continue;
      }
      if (!quickJumpMatchesText(rawQuery, id, `#${id}`, run.refName, run.headSha, run.actor)) {
        continue;
      }
      seenRuns.add(id);
      runItems.push({
        id: `run:${id}`,
        category: "run",
        label: `Run #${id}`,
        subtitle: [run.refName, run.headSha ? run.headSha.slice(0, 8) : null]
          .filter(Boolean)
          .join(" · "),
        href: `/runs/${id}`,
        badge: quickJumpCategoryLabel("run"),
      });
    }
  }
  results.push(...cap(runItems));

  if (projectsResult.status === "fulfilled") {
    const matchingProjects = projectsResult.value
      .filter((project) =>
        quickJumpMatchesText(
          rawQuery,
          project.slug,
          String(project.id),
          project.githubOwner,
          project.githubRepo,
        ),
      )
      .map((project): QuickJumpItem => ({
        id: `project:${project.slug}`,
        category: "project",
        label: project.slug,
        subtitle:
          project.githubOwner && project.githubRepo
            ? `${project.githubOwner}/${project.githubRepo}`
            : null,
        href: `/projects/${encodeURIComponent(project.slug)}`,
        badge: quickJumpCategoryLabel("project"),
      }));
    results.push(...cap(matchingProjects));
  }

  return json({ query: rawQuery, items: results } satisfies QuickJumpResponse);
};
