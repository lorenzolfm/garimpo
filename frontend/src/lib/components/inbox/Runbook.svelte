<script lang="ts">
  import InlineCode from "$lib/components/InlineCode.svelte";
  import CopyButton from "$lib/components/ui/CopyButton.svelte";
  import { isCommand, runbookSteps, stepLink, textParts } from "$lib/inbox-item";

  let { text }: { text: string } = $props();

  const steps = $derived(
    runbookSteps(text).map((step) =>
      step.kind === "command"
        ? { note: step.note, commands: [step.command] }
        : {
            note: step.text,
            commands: textParts(step.text)
              .filter((part) => part.isCode && isCommand(part.text))
              .map((part) => part.text),
          },
    ),
  );
</script>

<ol class="space-y-4">
  {#each steps as { note, commands }, index}
    {@const link = note === null ? null : stepLink(note)}
    <li class="grid grid-cols-[1.75rem_minmax(0,1fr)] gap-x-3">
      <span
        aria-hidden="true"
        class="inline-flex h-7 w-7 items-center justify-center rounded-full border
               border-border-default font-mono text-xs text-fg-secondary">{index + 1}</span
      >
      <div class="min-w-0 space-y-2 pt-1">
        {#if link}
          <p class="text-sm wrap-anywhere">
            Open
            <a
              class="text-fg-primary underline underline-offset-2 hover:decoration-2"
              href={link}
              rel="noopener noreferrer">{link}</a
            >
          </p>
        {:else if note}
          <p class="text-sm wrap-anywhere"><InlineCode text={note} /></p>
        {/if}
        {#each commands as command}
          <div class="flex items-start gap-2 rounded-control bg-canvas p-2 pl-3">
            <code
              class="min-w-0 flex-1 self-center font-mono text-xs whitespace-pre-wrap
                     wrap-anywhere">{command}</code
            >
            <CopyButton
              value={command}
              label="Copy"
              statusMessage="Command copied to clipboard"
              ariaLabels={{
                idle: `Copy the command: ${command}`,
                copied: "Copied",
                failed: "Copy failed",
              }}
            />
          </div>
        {/each}
      </div>
    </li>
  {/each}
</ol>
