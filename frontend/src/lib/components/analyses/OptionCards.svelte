<script lang="ts">
  import ChoiceInput from "$lib/components/ui/ChoiceInput.svelte";
  import SectionHeading from "$lib/components/ui/SectionHeading.svelte";
  import StatusBadge from "$lib/components/ui/StatusBadge.svelte";
  import { hasExternalOpenDialog, isEditableTarget } from "$lib/keyboard-shortcuts";
  import { optionOfKey, type SolutionOptionView } from "$lib/solutions";

  interface Props {
    options: readonly SolutionOptionView[];
    recommended: number | null;
    chosen: number | null;
    selected: number;
    chosenLabel?: string;
    onchoose?: (option: number) => void;
    disabled?: boolean;
  }

  let {
    options,
    recommended,
    chosen,
    selected,
    chosenLabel = "Started",
    onchoose,
    disabled = false,
  }: Props = $props();

  function chooseByKey(event: KeyboardEvent) {
    if (
      onchoose === undefined ||
      disabled ||
      event.defaultPrevented ||
      event.ctrlKey ||
      event.metaKey ||
      event.altKey ||
      hasExternalOpenDialog(document, null)
    ) {
      return;
    }
    const target = event.target;
    const isChoice = target instanceof HTMLInputElement && target.type === "radio";
    if (!isChoice && isEditableTarget(target)) {
      return;
    }
    const option = optionOfKey(event.key, options.length);
    if (option !== null) {
      event.preventDefault();
      onchoose(option);
    }
  }
</script>

<svelte:window onkeydown={chooseByKey} />

<section aria-labelledby="options" class="space-y-4">
  <SectionHeading id="options" title="Options" />
  <div
    class={["grid gap-4", options.length === 3 ? "lg:grid-cols-3" : "lg:grid-cols-2"]}
    role={onchoose ? "radiogroup" : undefined}
    aria-labelledby={onchoose ? "options" : undefined}
  >
    {#each options as option, index}
      <div
        class={[
          "surface-card flex min-w-0 flex-col gap-4 rounded-card border p-5",
          index === selected ? "border-fg-primary" : "border-border-subtle",
        ]}
      >
        <div class="flex flex-wrap gap-2">
          {#if index === recommended}
            <StatusBadge tone="info" label="Recommended" size="sm" live={false} />
          {/if}
          {#if index === chosen}
            <StatusBadge tone="ok" label={chosenLabel} size="sm" live={false} />
          {/if}
          <StatusBadge
            tone={option.riskLevel === "high"
              ? "error"
              : option.riskLevel === "medium"
                ? "warning"
                : "neutral"}
            label={`${option.riskLevel} risk`}
            size="sm"
            live={false}
          />
        </div>
        <h3 class="font-semibold wrap-anywhere">{option.title}</h3>
        <p class="text-sm whitespace-pre-wrap wrap-anywhere">{option.summary}</p>
        <dl class="space-y-3 text-sm">
          <div>
            <dt class="text-xs font-semibold text-fg-secondary">Impact</dt>
            <dd class="wrap-anywhere">{option.impact}</dd>
          </div>
          <div>
            <dt class="text-xs font-semibold text-fg-secondary">Scope</dt>
            <dd class="wrap-anywhere">{option.scope}</dd>
          </div>
          <div>
            <dt class="text-xs font-semibold text-fg-secondary">Risk</dt>
            <dd class="wrap-anywhere">{option.risk}</dd>
          </div>
        </dl>
        {#if onchoose}
          <ChoiceInput
            name="choice"
            value={String(index)}
            checked={index === selected}
            onchange={() => onchoose(index)}
            {disabled}
            aria-label={`Choose option ${index + 1}: ${option.title}`}
            class="mt-auto min-h-11"
          >
            {index === selected ? "Chosen" : "Choose"}
            <kbd class="hidden font-mono text-fg-secondary sm:inline">{index + 1}</kbd>
          </ChoiceInput>
        {/if}
      </div>
    {/each}
  </div>
</section>
