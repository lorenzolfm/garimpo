<script lang="ts">
  import { enhance } from "$app/forms";
  import { invalidate } from "$app/navigation";
  import type { SubmitFunction } from "@sveltejs/kit";
  import { AlertBanner, PageHeader, SurfaceCard } from "$lib/components/ui";
  import { formatTimestamp } from "$lib/format";
  import { getStepUpAssertion, isWebAuthnSupported } from "$lib/webauthn";
  import { onMount } from "svelte";
  import type { PageProps } from "./$types";

  let { data, form }: PageProps = $props();
  const finding = $derived(data.finding);
  const pending = $derived(data.filing?.status === "enqueued");
  const issueUrl = $derived(data.filing?.issueUrl ?? finding.issueUrl);
  let busy = $state(false);
  let passkeySupported = $state(false);
  let passkeyError = $state("");
  const link = "text-accent underline underline-offset-2 hover:text-accent-hover";

  const input = "w-full rounded-control border border-border-strong bg-canvas px-3 py-2 text-sm";

  const verifyAndFile: SubmitFunction = async ({ formData, submitter, cancel }) => {
    if (busy) return cancel();
    busy = true;
    passkeyError = "";
    if (submitter?.getAttribute("name") === "passkey") {
      try {
        formData.set("assertion", JSON.stringify(await getStepUpAssertion()));
        formData.delete("password");
        formData.delete("secondFactorCode");
      } catch (caught) {
        passkeyError = caught instanceof Error ? caught.message : "Passkey verification failed.";
        busy = false;
        return cancel();
      }
    }
    return async ({ update }) => {
      try {
        await update();
      } finally {
        busy = false;
      }
    };
  };

  onMount(() => {
    passkeySupported = isWebAuthnSupported();
  });

  $effect(() => {
    if (!pending) return;
    let active = true;
    let timer: ReturnType<typeof setTimeout>;
    async function refresh() {
      try {
        await invalidate("garimpo:sentinel-finding");
      } finally {
        if (active) timer = setTimeout(refresh, 3000);
      }
    }
    timer = setTimeout(refresh, 3000);
    return () => {
      active = false;
      clearTimeout(timer);
    };
  });
</script>

<div class="space-y-6">
  <a href="/sentinel" class={link}>← Sentinel inbox</a>
  <PageHeader title={finding.title}>
    {finding.subject} · {finding.probe} · {finding.severity} · {finding.state}
  </PageHeader>
  {#if form?.problem || passkeyError}
    <AlertBanner>{passkeyError || form?.problem}</AlertBanner>
  {/if}

  {#if pending}
    <AlertBanner tone="status">
      Queued for GitHub. The issue link will appear here when filing completes.
      <a href={`?action=${data.filing?.id}`} class={link} data-sveltekit-reload>Check status</a>
    </AlertBanner>
  {:else if data.filing?.status === "failed"}
    <AlertBanner>GitHub issue filing failed.</AlertBanner>
  {/if}
  {#if issueUrl}
    <AlertBanner tone="ok">
      GitHub issue <a class={link} href={issueUrl}>{finding.issueLabel}</a>
    </AlertBanner>
  {/if}

  <SurfaceCard as="section" ariaLabelledby="evidence" class="space-y-3">
    <h2 id="evidence" class="text-lg font-semibold">Evidence</h2>
    <p class="text-sm text-fg-secondary">Last seen {formatTimestamp(finding.lastSeen)}</p>
    <pre class="rounded-control bg-canvas p-4 text-sm whitespace-pre-wrap wrap-anywhere">
      {finding.evidence}</pre>
    {#each finding.links as item}
      <a href={item.href} class={[link, "block"]}>{item.label}</a>
    {/each}
    {#if finding.runbook}<p>{finding.runbook}</p>{/if}
    {#if finding.holdReason}<p>Held because {finding.holdReason}</p>{/if}
    {#if finding.muteReason}<p>Muted because {finding.muteReason}</p>{/if}
  </SurfaceCard>

  {#if finding.state === "held" && !pending}
    <SurfaceCard as="section" ariaLabelledby="file-issue" class="space-y-4">
      <h2 id="file-issue" class="scroll-mt-20 text-lg font-semibold">File issue</h2>
      <p class="text-sm text-fg-secondary">
        Verify your admin account to file this finding on GitHub.
      </p>
      <form method="POST" class="max-w-md space-y-4" use:enhance={verifyAndFile}>
        <label class="grid gap-1 text-sm">
          Current password
          <input
            name="password"
            type="password"
            autocomplete="current-password"
            required
            class={input}
          />
        </label>
        <div class="flex flex-wrap gap-3">
          <label class="grid gap-1 text-sm">
            Second factor
            <select name="secondFactorKind" class={input}>
              <option value="none">None</option>
              <option value="totp">Authenticator code (TOTP)</option>
              <option value="recovery">Recovery code</option>
            </select>
          </label>
          <label class="grid gap-1 text-sm">
            Code (if enabled)
            <input name="secondFactorCode" autocomplete="one-time-code" class={input} />
          </label>
        </div>
        <div class="flex flex-wrap gap-3">
          <button
            disabled={busy}
            class="rounded-control bg-accent px-4 py-2 text-sm font-semibold text-canvas
                   hover:bg-accent-hover disabled:opacity-60">▶ File issue</button
          >
          {#if passkeySupported}
            <button
              name="passkey"
              formnovalidate
              disabled={busy}
              class="rounded-control border border-border-strong px-4 py-2 text-sm"
              >File with passkey</button
            >
          {/if}
        </div>
      </form>
    </SurfaceCard>
  {/if}
</div>
