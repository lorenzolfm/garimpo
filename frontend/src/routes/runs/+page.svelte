<script lang="ts">
  import { invalidate } from "$app/navigation";
  import { AlertBanner, Button, PageHeader, StatusBadge, SurfaceCard } from "$lib/components/ui";
  import { formatDuration, formatTime, isTerminalRun, shortSha, stateTone } from "$lib/runs";
  import type { PageData } from "./$types";

  const REFRESH_MS = 5_000;

  let { data }: { data: PageData } = $props();

  let now = $state(new Date());

  $effect(() => {
    const timer = setInterval(() => {
      now = new Date();
      if (data.runs.some((run) => !isTerminalRun(run.state))) {
        void invalidate("garimpo:runs");
      }
    }, REFRESH_MS);
    return () => clearInterval(timer);
  });
</script>

<div class="space-y-6">
  <PageHeader title="Runs">
    The latest runs, newest first.
    {#snippet status()}
      <Button href="/projects" variant="primary" size="sm">Run a project</Button>
    {/snippet}
  </PageHeader>

  {#if data.problem}
    <AlertBanner tone="error">Could not list runs: {data.problem}</AlertBanner>
  {:else if data.runs.length === 0}
    <SurfaceCard>
      <p class="text-sm text-fg-secondary">No runs yet.</p>
    </SurfaceCard>
  {:else}
    <SurfaceCard as="section" padding="none" class="overflow-hidden">
      <div class="overflow-x-auto">
        <table class="w-full text-left text-sm">
          <thead
            class="border-b border-border-subtle bg-surface-elevated/60 font-mono text-[11px]
                   uppercase tracking-wider text-fg-muted"
          >
            <tr>
              <th class="px-4 py-3">run</th>
              <th class="px-4 py-3">state</th>
              <th class="px-4 py-3">project</th>
              <th class="px-4 py-3">ref</th>
              <th class="px-4 py-3">commit</th>
              <th class="px-4 py-3">trigger</th>
              <th class="px-4 py-3">created</th>
              <th class="px-4 py-3">took</th>
            </tr>
          </thead>
          <tbody class="divide-y divide-border-subtle">
            {#each data.runs as run (run.id)}
              <tr class="transition-colors hover:bg-surface-subtle">
                <td class="px-4 py-3 font-mono">
                  <a
                    href={`/runs/${run.id}`}
                    class="text-accent transition-colors hover:text-accent-hover"
                  >
                    #{run.id}
                  </a>
                </td>
                <td class="px-4 py-3">
                  <StatusBadge
                    tone={stateTone(run.state)}
                    label={run.state}
                    size="sm"
                    live={false}
                  />
                </td>
                <td class="px-4 py-3 font-mono text-xs text-fg-primary">
                  {data.slugs[run.projectId] ?? run.projectId}
                </td>
                <td class="px-4 py-3 font-mono text-xs text-fg-primary">
                  {run.refName.replace(/^refs\/heads\//, "")}
                </td>
                <td class="px-4 py-3 font-mono text-xs text-fg-secondary">
                  {shortSha(run.headSha)}
                </td>
                <td class="px-4 py-3 text-xs text-fg-secondary">{run.trigger} · {run.actor}</td>
                <td class="px-4 py-3 text-xs text-fg-secondary">{formatTime(run.createdAt)}</td>
                <td class="px-4 py-3 font-mono text-xs text-fg-secondary">
                  {formatDuration(run.startedAt, run.finishedAt, now)}
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    </SurfaceCard>
  {/if}
</div>
