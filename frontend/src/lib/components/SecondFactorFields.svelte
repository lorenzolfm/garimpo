<script lang="ts">
  import FormField from "$lib/components/ui/FormField.svelte";
  import HiddenInput from "$lib/components/ui/HiddenInput.svelte";
  import SelectInput from "$lib/components/ui/SelectInput.svelte";
  import TextInput from "$lib/components/ui/TextInput.svelte";
  import type { FormControlSize } from "$lib/components/ui/form-control";
  import {
    parseSecondFactorKind,
    resolveSecondFactorFieldsState,
    type OptionalSecondFactorKind,
    type RequiredSecondFactorKind,
    type SecondFactorCodeFieldState,
    type SecondFactorLayout,
  } from "./second-factor-fields";

  type BaseProps = {
    code?: string;
    enabled?: boolean;
    size?: FormControlSize;
    disabled?: boolean;
    layout?: SecondFactorLayout;
    kindId: string;
    codeId: string;
    kindLabel?: string;
    totpOptionLabel?: string;
    recoveryOptionLabel?: string;
    totpLabel?: string;
    recoveryLabel?: string;
    totpPlaceholder?: string;
    recoveryPlaceholder?: string;
  };

  type FormNamingProps =
    | {
        kindName: string;
        codeName: string;
        hiddenFallback?: boolean;
      }
    | {
        kindName?: undefined;
        codeName?: undefined;
        hiddenFallback?: false;
      };

  type RequiredKindProps = {
    allowNone?: false;
    kind?: RequiredSecondFactorKind;
    noneOptionLabel?: never;
    onKindChange?: (nextKind: RequiredSecondFactorKind) => void;
  };

  type OptionalKindProps = {
    allowNone: true;
    kind?: OptionalSecondFactorKind;
    noneOptionLabel?: string;
    onKindChange?: (nextKind: OptionalSecondFactorKind) => void;
  };

  type Props =
    | (BaseProps & FormNamingProps & RequiredKindProps)
    | (BaseProps & FormNamingProps & OptionalKindProps);

  let { kind = $bindable(), code = $bindable(), ...rest }: Props = $props();

  const resolved = $derived(
    resolveSecondFactorFieldsState({
      kind,
      code,
      enabled: rest.enabled,
      hiddenFallback: rest.hiddenFallback,
      allowNone: rest.allowNone,
      size: rest.size,
      disabled: rest.disabled,
      layout: rest.layout,
      kindId: rest.kindId,
      codeId: rest.codeId,
      kindName: rest.kindName,
      codeName: rest.codeName,
      kindLabel: rest.kindLabel,
      noneOptionLabel: rest.noneOptionLabel,
      totpOptionLabel: rest.totpOptionLabel,
      recoveryOptionLabel: rest.recoveryOptionLabel,
      totpLabel: rest.totpLabel,
      recoveryLabel: rest.recoveryLabel,
      totpPlaceholder: rest.totpPlaceholder,
      recoveryPlaceholder: rest.recoveryPlaceholder,
      onKindChange: rest.onKindChange,
    }),
  );

  function handleKindSelect(rawValue: string) {
    if (rest.allowNone === true) {
      const nextKind = parseSecondFactorKind(rawValue, true);
      kind = nextKind;
      if (nextKind === "none" && code !== undefined) {
        code = "";
      }
      rest.onKindChange?.(nextKind);
      return;
    }
    const nextKind = parseSecondFactorKind(rawValue, false);
    kind = nextKind;
    rest.onKindChange?.(nextKind);
  }
</script>

{#snippet kindSelect(state: Extract<typeof resolved, { mode: "visible" }>, inlineLabel?: string)}
  <SelectInput
    id={state.kindId}
    name={state.kindName}
    label={inlineLabel}
    size={state.size}
    disabled={state.disabled}
    bind:value={() => state.kind, handleKindSelect}
  >
    {#if state.noneOptionLabel !== null}
      <option value="none">{state.noneOptionLabel}</option>
    {/if}
    <option value="totp">{state.totpOptionLabel}</option>
    <option value="recovery">{state.recoveryOptionLabel}</option>
  </SelectInput>
{/snippet}

{#snippet codeInput(
  state: Extract<typeof resolved, { mode: "visible" }>,
  codeField: SecondFactorCodeFieldState,
  inlineLabel?: string,
)}
  {#if code !== undefined}
    <TextInput
      id={state.codeId}
      name={state.codeName}
      label={inlineLabel}
      type="text"
      required
      size={state.size}
      mono
      disabled={state.disabled}
      autocomplete={codeField.autocomplete}
      inputmode={codeField.inputmode}
      placeholder={codeField.placeholder}
      bind:value={code}
    />
  {:else}
    <TextInput
      id={state.codeId}
      name={state.codeName}
      label={inlineLabel}
      type="text"
      required
      size={state.size}
      mono
      disabled={state.disabled}
      autocomplete={codeField.autocomplete}
      inputmode={codeField.inputmode}
      placeholder={codeField.placeholder}
    />
  {/if}
{/snippet}

{#if resolved.mode === "visible"}
  {#if resolved.layoutState.layout === "inline"}
    {@render kindSelect(resolved, resolved.kindLabel)}
    {#if resolved.codeField !== null}
      {@render codeInput(resolved, resolved.codeField, resolved.codeField.label)}
    {/if}
  {:else}
    <div class={resolved.layoutState.containerClass}>
      <FormField for={resolved.kindId} label={resolved.kindLabel} density={resolved.size}>
        {@render kindSelect(resolved)}
      </FormField>

      {#if resolved.codeField !== null}
        <FormField
          for={resolved.codeId}
          label={resolved.codeField.label}
          density={resolved.size}
          class={resolved.layoutState.codeFieldClass}
        >
          {@render codeInput(resolved, resolved.codeField)}
        </FormField>
      {/if}
    </div>
  {/if}
{:else if resolved.mode === "hidden_fallback"}
  <HiddenInput name={resolved.kindName} value="none" />
{/if}
