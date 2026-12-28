<script lang="ts" generics="Kind extends 'none' | 'totp' | 'recovery' = 'totp' | 'recovery'">
  import { FormField, HiddenInput, SelectInput, TextInput } from "$lib/components/ui";

  type SecondFactorLayout = "stacked" | "grid" | "inline";

  interface Props {
    kind?: Kind;
    code?: string;
    enabled?: boolean;
    hiddenFallback?: boolean;
    allowNone?: boolean;
    size?: "md" | "sm";
    disabled?: boolean;
    layout?: SecondFactorLayout;
    kindId: string;
    codeId: string;
    kindName?: string;
    codeName?: string;
    kindLabel?: string;
    noneOptionLabel?: string;
    totpOptionLabel?: string;
    recoveryOptionLabel?: string;
    totpLabel?: string;
    recoveryLabel?: string;
    totpPlaceholder?: string;
    recoveryPlaceholder?: string;
    onKindChange?: (nextKind: Kind) => void;
  }

  let {
    kind = $bindable("totp" as Kind),
    code = $bindable(),
    enabled = true,
    hiddenFallback = false,
    allowNone = false,
    size = "md",
    disabled = false,
    layout = "stacked",
    kindId,
    codeId,
    kindName,
    codeName,
    kindLabel = "Second Factor",
    noneOptionLabel = "None",
    totpOptionLabel = "Authenticator code (TOTP)",
    recoveryOptionLabel = "One-time recovery code",
    totpLabel = "6-digit TOTP code",
    recoveryLabel = "Recovery code",
    totpPlaceholder = "123456",
    recoveryPlaceholder = "XXXX-XXXX-XXXX-XXXX",
    onKindChange,
  }: Props = $props();

  const isTotp = $derived(kind === "totp");
  const showCode = $derived(!allowNone || kind !== "none");
  const codeLabel = $derived(isTotp ? totpLabel : recoveryLabel);
  const codeAutocomplete = $derived<"one-time-code" | "off">(isTotp ? "one-time-code" : "off");
  const codeInputMode = $derived<"numeric" | "text">(isTotp ? "numeric" : "text");
  const codePlaceholder = $derived(isTotp ? totpPlaceholder : recoveryPlaceholder);
  const containerClass = $derived(
    layout === "stacked"
      ? "space-y-2 border-t border-border-subtle pt-4"
      : size === "sm"
        ? "grid gap-3 sm:grid-cols-2"
        : "grid gap-4 sm:grid-cols-2",
  );
</script>

{#snippet kindSelect(inlineLabel?: string)}
  <SelectInput
    id={kindId}
    name={kindName}
    label={inlineLabel}
    {size}
    {disabled}
    bind:value={kind}
    onchange={onKindChange ? (event) => onKindChange(event.currentTarget.value as Kind) : undefined}
  >
    {#if allowNone}
      <option value="none">{noneOptionLabel}</option>
    {/if}
    <option value="totp">{totpOptionLabel}</option>
    <option value="recovery">{recoveryOptionLabel}</option>
  </SelectInput>
{/snippet}

{#snippet codeInput(inlineLabel?: string)}
  <TextInput
    id={codeId}
    name={codeName}
    label={inlineLabel}
    type="text"
    required
    {size}
    mono
    {disabled}
    autocomplete={codeAutocomplete}
    inputmode={codeInputMode}
    placeholder={codePlaceholder}
    bind:value={code}
  />
{/snippet}

{#if enabled}
  {#if layout === "inline"}
    {@render kindSelect(kindLabel)}
    {#if showCode}
      {@render codeInput(codeLabel)}
    {/if}
  {:else}
    <div class={containerClass}>
      <FormField for={kindId} label={kindLabel} density={size}>
        {@render kindSelect()}
      </FormField>

      {#if showCode}
        <FormField
          for={codeId}
          label={codeLabel}
          density={size}
          class={layout === "stacked" ? "pt-1" : ""}
        >
          {@render codeInput()}
        </FormField>
      {/if}
    </div>
  {/if}
{:else if hiddenFallback}
  <HiddenInput name={kindName ?? "secondFactorKind"} value="none" />
{/if}
