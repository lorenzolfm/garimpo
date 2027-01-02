<script lang="ts">
  import Timestamp from "$lib/components/Timestamp.svelte";
  import { enhance } from "$app/forms";
  import { afterNavigate } from "$app/navigation";
  import { onDestroy, tick } from "svelte";
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import CheckboxInput from "$lib/components/ui/CheckboxInput.svelte";
  import DataTable, { type DataTableColumns } from "$lib/components/ui/DataTable.svelte";
  import DisclosureCard from "$lib/components/ui/DisclosureCard.svelte";
  import FormField from "$lib/components/ui/FormField.svelte";
  import { focusElementById, joinAriaIds } from "$lib/components/ui/form-control";
  import HiddenInput from "$lib/components/ui/HiddenInput.svelte";
  import SectionHeading from "$lib/components/ui/SectionHeading.svelte";
  import SelectInput from "$lib/components/ui/SelectInput.svelte";
  import StatusBadge from "$lib/components/ui/StatusBadge.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import TextInput from "$lib/components/ui/TextInput.svelte";
  import { assertInvariant } from "$lib/invariant";
  import { hasExternalOpenDialog } from "$lib/keyboard-shortcuts";
  import {
    captureDeleteFocusNeighbors,
    deleteFocusCandidateIds,
    type DeleteFocusNeighbors,
    type DeleteFocusOutcome,
  } from "$lib/list-focus";
  import {
    CHANNEL_NAME_MAX_LENGTH,
    TRIGGER_EVENT_OPTIONS,
    editorSubmitLabel,
    firstInvalidNotificationControlId,
    formatSubscribedEvents,
    resolveNotificationPanelState,
    shouldDismissNotificationPanelOnKeydown,
    type NotificationChannelKindView,
    type NotificationFieldErrors,
    type NotificationPendingAction,
    type ProjectNotificationChannelView,
    type ScopedNotificationPanel,
    type TriggerEventFilterView,
  } from "$lib/notifications";
  import type { ActionData, PageData } from "./$types";

  let { data, form }: { data: PageData; form: ActionData } = $props();

  type Panel =
    | { mode: "closed" }
    | {
        mode: "create";
        source?: "header" | "empty";
        kind: NotificationChannelKindView;
        name: string;
        telegramChatId: string;
        branchPattern: string;
        enabled: boolean;
        notifyOnFailure: boolean;
        notifyOnRecovery: boolean;
        notifyOnFuzzCrash: boolean;
        triggerEvents: TriggerEventFilterView[];
        problem?: string;
        fieldErrors?: NotificationFieldErrors;
      }
    | {
        mode: "edit";
        channelId: string;
        kind: NotificationChannelKindView;
        targetPreview: string;
        hasSigningSecret: boolean;
        name: string;
        telegramChatId: string;
        branchPattern: string;
        enabled: boolean;
        notifyOnFailure: boolean;
        notifyOnRecovery: boolean;
        notifyOnFuzzCrash: boolean;
        triggerEvents: TriggerEventFilterView[];
        problem?: string;
        fieldErrors?: NotificationFieldErrors;
      }
    | { mode: "delete"; channelId: string };

  const channels = $derived(
    data.notificationsState.kind === "loaded" ? data.notificationsState.channels : [],
  );
  const loadProblem = $derived(
    data.notificationsState.kind === "error" ? data.notificationsState.problem : null,
  );
  const channelCount = $derived(
    data.notificationsState.kind === "loaded" ? data.notificationsState.channels.length : null,
  );
  const atLimit = $derived(channelCount !== null && channelCount >= data.channelLimit);

  function panelFor(result: ActionData, projectId: string): Panel {
    if (result?.intent === "create" && "problem" in result && result.projectId === projectId) {
      return {
        mode: "create",
        kind: result.kind,
        name: result.name,
        telegramChatId: result.telegramChatId,
        branchPattern: result.branchPattern,
        enabled: result.enabled,
        notifyOnFailure: result.notifyOnFailure,
        notifyOnRecovery: result.notifyOnRecovery,
        notifyOnFuzzCrash: result.notifyOnFuzzCrash,
        triggerEvents: result.triggerEvents,
        problem: result.problem,
        fieldErrors: result.fieldErrors,
      };
    }
    if (result?.intent === "update" && "problem" in result && result.projectId === projectId) {
      const existing = channels.find((item) => item.id === result.channelId);
      return {
        mode: "edit",
        channelId: result.channelId,
        kind: result.kind,
        targetPreview: existing?.targetPreview ?? "",
        hasSigningSecret: existing?.hasSigningSecret ?? false,
        name: result.name,
        telegramChatId: result.telegramChatId,
        branchPattern: result.branchPattern,
        enabled: result.enabled,
        notifyOnFailure: result.notifyOnFailure,
        notifyOnRecovery: result.notifyOnRecovery,
        notifyOnFuzzCrash: result.notifyOnFuzzCrash,
        triggerEvents: result.triggerEvents,
        problem: result.problem,
        fieldErrors: result.fieldErrors,
      };
    }
    return { mode: "closed" };
  }

  const FOCUS_CANDIDATE_IDS_MAX = 4;

  let localPanel = $state<ScopedNotificationPanel<Panel> | null>(null);
  const channelIds = $derived(channels.map((item) => item.id));
  const panel = $derived<Panel>(
    resolveNotificationPanelState(
      localPanel,
      panelFor(form, data.project.id),
      data.project.id,
      channelIds,
    ),
  );
  let pending = $state<NotificationPendingAction | null>(null);
  let activeMutationToken = 0;
  let focusTransitionToken = 0;
  let destroyed = false;

  function currentPanel(): Panel {
    return panel;
  }

  function isActiveMutation(token: number, projectId: string): boolean {
    return !destroyed && token === activeMutationToken && data.project.id === projectId;
  }

  function canRestoreFocus(focusToken: number, mutationToken: number, projectId: string): boolean {
    return (
      typeof document !== "undefined" &&
      isActiveMutation(mutationToken, projectId) &&
      focusToken === focusTransitionToken &&
      pending === null
    );
  }

  function setLocalPanel(projectId: string, nextPanel: Panel): number {
    assertInvariant(projectId.trim().length > 0, "projectId must be non-empty");
    localPanel = { projectId, panel: nextPanel };
    focusTransitionToken += 1;
    return focusTransitionToken;
  }

  let addChannelButton = $state<HTMLButtonElement | undefined>(undefined);
  let addFirstChannelButton = $state<HTMLButtonElement | undefined>(undefined);
  let channelNameInput = $state<HTMLInputElement | undefined>(undefined);
  let keepChannelButton = $state<HTMLButtonElement | undefined>(undefined);

  afterNavigate(() => {
    activeMutationToken += 1;
    focusTransitionToken += 1;
    pending = null;
    localPanel = null;
  });

  onDestroy(() => {
    destroyed = true;
    activeMutationToken += 1;
    focusTransitionToken += 1;
    pending = null;
    localPanel = null;
  });

  const kindOptions: readonly { value: NotificationChannelKindView; label: string }[] = [
    { value: "telegram", label: "Telegram bot" },
    { value: "webhook", label: "Generic HTTP webhook" },
  ];

  const panelKind = $derived(panel.mode === "create" ? panel.kind : "telegram");

  function focusEnabledButton(button: HTMLButtonElement | undefined): boolean {
    if (!button || button.disabled) {
      return false;
    }
    button.focus();
    return true;
  }

  function focusEnabledTriggerById(elementId: string): boolean {
    assertInvariant(elementId.trim().length > 0, "elementId must be non-empty");
    if (typeof document === "undefined") {
      return false;
    }
    const trigger = document.getElementById(elementId);
    if (trigger instanceof HTMLButtonElement && !trigger.disabled) {
      trigger.focus();
      return true;
    }
    return false;
  }

  function focusFirstRowEditTrigger(): boolean {
    const firstId = channels[0]?.id;
    return firstId ? focusEnabledTriggerById(`edit-channel-${firstId}`) : false;
  }

  function restoreChannelActionFocus(
    triggerPrefix: "test-channel" | "delete-channel-trigger",
    neighbors: DeleteFocusNeighbors,
    outcome: DeleteFocusOutcome,
  ) {
    const candidateIds = deleteFocusCandidateIds(neighbors, outcome, channels[0]?.id ?? null);
    assertInvariant(
      candidateIds.length <= FOCUS_CANDIDATE_IDS_MAX,
      `candidateIds length ${candidateIds.length} exceeds ${FOCUS_CANDIDATE_IDS_MAX}`,
    );
    for (let index = 0; index < candidateIds.length; index += 1) {
      if (focusEnabledTriggerById(`${triggerPrefix}-${candidateIds[index]}`)) {
        return;
      }
    }
    if (focusEnabledButton(addFirstChannelButton)) {
      return;
    }
    if (focusEnabledButton(addChannelButton)) {
      return;
    }
    focusFirstRowEditTrigger();
  }

  function isFocusInsideDeleteControls(channelId: string): boolean {
    assertInvariant(channelId.trim().length > 0, "channelId must be non-empty");
    if (typeof document === "undefined") {
      return false;
    }
    const row = document.getElementById(`delete-channel-${channelId}`);
    const trigger = document.getElementById(`delete-channel-trigger-${channelId}`);
    const active = document.activeElement;
    return Boolean(row?.contains(active) || trigger?.contains(active));
  }

  function selectKind(kind: NotificationChannelKindView) {
    if (pending !== null || panel.mode !== "create") {
      return;
    }
    setLocalPanel(data.project.id, {
      ...panel,
      kind,
      problem: undefined,
      fieldErrors: undefined,
    });
  }

  function scrollElementIntoView(element: HTMLElement, block: ScrollLogicalPosition) {
    if (typeof window === "undefined") {
      return;
    }
    const prefersReducedMotion =
      window.matchMedia?.("(prefers-reduced-motion: reduce)").matches ?? false;
    element.scrollIntoView({
      behavior: prefersReducedMotion ? "auto" : "smooth",
      block,
    });
  }

  function scrollEditorIntoView() {
    if (typeof document === "undefined") {
      return;
    }
    const editor = document.getElementById("channel-editor");
    if (editor instanceof HTMLElement) {
      scrollElementIntoView(editor, "start");
    }
  }

  function focusChannelEditor() {
    scrollEditorIntoView();
    if (channelNameInput && !channelNameInput.disabled) {
      channelNameInput.focus({ preventScroll: true });
    }
  }

  function focusChannelEditorFailure(activePanel: Extract<Panel, { mode: "create" | "edit" }>) {
    const invalidId = firstInvalidNotificationControlId(activePanel.fieldErrors, activePanel.kind);
    if (invalidId !== null && focusElementById(invalidId, { preventScroll: true })) {
      const invalidTarget = document.getElementById(invalidId);
      if (invalidTarget instanceof HTMLElement) {
        scrollElementIntoView(invalidTarget, "nearest");
      }
      return;
    }
    scrollEditorIntoView();
    if (activePanel.problem && focusElementById("channel-form-problem", { preventScroll: true })) {
      return;
    }
    if (channelNameInput && !channelNameInput.disabled) {
      channelNameInput.focus({ preventScroll: true });
    }
  }

  async function openCreateForm(source: "header" | "empty") {
    if (pending !== null || channelCount === null || atLimit) {
      return;
    }
    const token = activeMutationToken;
    const projectId = data.project.id;
    const focusToken = setLocalPanel(projectId, {
      mode: "create",
      source,
      kind: "telegram",
      name: "",
      telegramChatId: "",
      branchPattern: "",
      enabled: true,
      notifyOnFailure: true,
      notifyOnRecovery: true,
      notifyOnFuzzCrash: true,
      triggerEvents: [],
    });
    await tick();
    if (!canRestoreFocus(focusToken, token, projectId) || currentPanel().mode !== "create") {
      return;
    }
    focusChannelEditor();
  }

  async function openEditForm(channel: ProjectNotificationChannelView) {
    assertInvariant(channel.id.trim().length > 0, "channel.id must be non-empty");
    if (pending !== null) {
      return;
    }
    const token = activeMutationToken;
    const projectId = data.project.id;
    const focusToken = setLocalPanel(projectId, {
      mode: "edit",
      channelId: channel.id,
      kind: channel.kind,
      targetPreview: channel.targetPreview,
      hasSigningSecret: channel.hasSigningSecret,
      name: channel.name,
      telegramChatId: channel.telegramChatId ?? "",
      branchPattern: channel.branchPattern ?? "",
      enabled: channel.enabled,
      notifyOnFailure: channel.notifyOnFailure,
      notifyOnRecovery: channel.notifyOnRecovery,
      notifyOnFuzzCrash: channel.notifyOnFuzzCrash,
      triggerEvents: [...channel.triggerEvents],
    });
    await tick();
    const activePanel = currentPanel();
    if (
      !canRestoreFocus(focusToken, token, projectId) ||
      activePanel.mode !== "edit" ||
      activePanel.channelId !== channel.id
    ) {
      return;
    }
    focusChannelEditor();
  }

  async function closeForm() {
    if (pending !== null || panel.mode === "closed") {
      return;
    }
    const previous = panel;
    const token = activeMutationToken;
    const projectId = data.project.id;
    const focusToken = setLocalPanel(projectId, { mode: "closed" });
    await tick();
    if (!canRestoreFocus(focusToken, token, projectId) || currentPanel().mode !== "closed") {
      return;
    }
    if (
      previous.mode === "create" &&
      previous.source === "empty" &&
      focusEnabledButton(addFirstChannelButton)
    ) {
      return;
    }
    if (previous.mode === "edit" || previous.mode === "delete") {
      const prefix = previous.mode === "edit" ? "edit-channel" : "delete-channel-trigger";
      if (focusEnabledTriggerById(`${prefix}-${previous.channelId}`)) {
        return;
      }
    }
    if (focusEnabledButton(addChannelButton)) {
      return;
    }
    focusFirstRowEditTrigger();
  }

  async function toggleDelete(channelId: string) {
    assertInvariant(channelId.trim().length > 0, "channelId must be non-empty");
    if (pending !== null) {
      return;
    }
    if (panel.mode === "delete" && panel.channelId === channelId) {
      await closeForm();
      return;
    }
    const token = activeMutationToken;
    const projectId = data.project.id;
    const focusToken = setLocalPanel(projectId, { mode: "delete", channelId });
    await tick();
    const activePanel = currentPanel();
    if (
      !canRestoreFocus(focusToken, token, projectId) ||
      activePanel.mode !== "delete" ||
      activePanel.channelId !== channelId
    ) {
      return;
    }
    focusEnabledButton(keepChannelButton);
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if (typeof document === "undefined") {
      return;
    }
    const panelContext =
      panel.mode === "delete"
        ? {
            panelMode: "delete" as const,
            focusInsideDeleteControls: isFocusInsideDeleteControls(panel.channelId),
          }
        : { panelMode: panel.mode };
    if (
      !shouldDismissNotificationPanelOnKeydown(event, {
        ...panelContext,
        hasPendingAction: pending !== null,
        hasExternalOpenDialog: hasExternalOpenDialog(document, null),
      })
    ) {
      return;
    }
    event.preventDefault();
    void closeForm();
  }

  const columns: DataTableColumns = [
    { label: "Channel" },
    { label: "Subscriptions & filters" },
    { label: "Last delivery" },
    { label: "Actions", align: "right" },
  ];
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<div class="space-y-6">
  <div class="flex flex-wrap items-start justify-between gap-4">
    <div class="space-y-1">
      <div class="flex flex-wrap items-center gap-2.5">
        <SectionHeading title="Notifications" level="h2" />
        {#if channelCount !== null}
          <StatusBadge
            tone={atLimit ? "warning" : "neutral"}
            label={`${channelCount} / ${data.channelLimit} channels`}
            size="sm"
            live={false}
          />
        {/if}
      </div>
      <p class="text-sm text-fg-secondary">
        Deliver CI failures, recoveries, and fuzz crash alerts to Telegram chats or HTTPS webhooks.
      </p>
    </div>

    <div class="flex flex-wrap items-center gap-2">
      {#if panel.mode === "closed" || panel.mode === "delete"}
        <Button
          bind:element={addChannelButton}
          type="button"
          variant="primary"
          size="sm"
          disabled={pending !== null || channelCount === null || atLimit}
          aria-describedby={atLimit ? "notifications-limit-banner" : undefined}
          onclick={() => openCreateForm("header")}
        >
          Add channel
        </Button>
      {:else}
        <Button
          type="button"
          variant="secondary"
          size="sm"
          disabled={pending !== null}
          onclick={closeForm}
        >
          Cancel
        </Button>
      {/if}
    </div>
  </div>

  <DisclosureCard
    title="Delivery security and retry behavior"
    summary="Encrypted credentials, HTTPS webhooks, automatic retries"
  >
    <ul class="list-disc space-y-1 pl-4">
      <li>
        Telegram bot tokens, webhook URLs, and optional HMAC-SHA256 signing secrets are encrypted at
        rest and write-only. Stored values are never returned after saving.
      </li>
      <li>
        Webhook endpoints must use HTTPS and resolve to public IP addresses. Signed requests include
        an <code class="font-mono text-fg-primary">X-Garimpo-Signature-256</code> header.
      </li>
      <li>
        Alerts are delivered in the background and automatically retried with backoff if an endpoint
        is temporarily unreachable or returns a 5xx error.
      </li>
    </ul>
  </DisclosureCard>

  {#if atLimit && panel.mode !== "edit"}
    <AlertBanner id="notifications-limit-banner" tone="warning">
      This project has reached the {data.channelLimit}-channel limit. Delete an unused channel
      before adding a new one.
    </AlertBanner>
  {/if}

  {#if loadProblem}
    <AlertBanner tone="error">{loadProblem}</AlertBanner>
  {/if}

  {#if form?.intent === "create" && form.saved && form.channel.projectId === data.project.id}
    <AlertBanner tone="ok">
      Added {form.channel.kind === "telegram" ? "Telegram" : "webhook"} channel
      <code class="font-mono">{form.channel.name}</code>.
    </AlertBanner>
  {/if}

  {#if form?.intent === "update" && form.saved && form.channel.projectId === data.project.id}
    <AlertBanner tone="ok">
      Updated channel <code class="font-mono">{form.channel.name}</code>.
    </AlertBanner>
  {/if}

  {#if form?.intent === "delete" && form.projectId === data.project.id}
    <AlertBanner tone="ok">Deleted notification channel.</AlertBanner>
  {/if}

  {#if form?.intent === "test" && form.projectId === data.project.id}
    {#if form.result.delivered}
      <AlertBanner tone="ok">
        Test notification delivered to <code class="font-mono">{form.channelName}</code>
        {#if form.result.httpStatus !== null}
          (HTTP {form.result.httpStatus})
        {/if}.
      </AlertBanner>
    {:else}
      <AlertBanner tone="error">
        Test notification failed for <code class="font-mono">{form.channelName}</code>:
        {form.result.error ?? "delivery failed"}
        {#if form.result.httpStatus !== null}
          (HTTP {form.result.httpStatus})
        {/if}
      </AlertBanner>
    {/if}
  {/if}

  {#if form?.intent === "error"}
    <AlertBanner tone="error">{form.problem}</AlertBanner>
  {/if}

  {#if panel.mode === "create" || panel.mode === "edit"}
    {#key panel.mode === "edit" ? `edit:${panel.channelId}` : panel.mode}
      <SurfaceCard id="channel-editor" as="section" padding="md" class="scroll-mt-20 space-y-4">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <SectionHeading
            title={panel.mode === "edit"
              ? `Edit channel ${panel.name}`
              : "Add notification channel"}
            level="h3"
          />
          <span class="font-mono text-xs text-fg-muted">
            {panel.mode === "edit" ? "leave credentials blank to keep" : "write-only credentials"}
          </span>
        </div>

        {#if panel.problem}
          <AlertBanner id="channel-form-problem" tabindex={-1} tone="error">
            {panel.problem}
          </AlertBanner>
        {/if}

        <form
          method="POST"
          action={panel.mode === "edit" ? "?/update" : "?/create"}
          class="space-y-5"
          use:enhance={({ cancel }) => {
            if (pending !== null || (panel.mode !== "create" && panel.mode !== "edit")) {
              cancel();
              return;
            }
            const token = ++activeMutationToken;
            const submittedProjectId = data.project.id;
            const source = panel.mode === "create" ? panel.source : undefined;
            const editedChannelId = panel.mode === "edit" ? panel.channelId : null;
            pending = { kind: panel.mode };
            return async ({ result, update }) => {
              try {
                if (!isActiveMutation(token, submittedProjectId)) {
                  return;
                }
                await update({ reset: false });
                if (!isActiveMutation(token, submittedProjectId)) {
                  return;
                }
                localPanel = null;
                const syncedPanel = currentPanel();
                if (source && syncedPanel.mode === "create") {
                  localPanel = {
                    projectId: submittedProjectId,
                    panel: { ...syncedPanel, source },
                  };
                }
              } finally {
                if (
                  isActiveMutation(token, submittedProjectId) &&
                  (pending?.kind === "create" || pending?.kind === "edit")
                ) {
                  pending = null;
                }
              }
              if (result.type === "redirect" || !isActiveMutation(token, submittedProjectId)) {
                return;
              }
              const focusToken = ++focusTransitionToken;
              await tick();
              if (!canRestoreFocus(focusToken, token, submittedProjectId)) {
                return;
              }
              const activePanel = currentPanel();
              if (activePanel.mode === "closed") {
                const savedChannelId =
                  (form?.intent === "create" || form?.intent === "update") &&
                  "saved" in form &&
                  form.saved
                    ? form.channel.id
                    : editedChannelId;
                if (
                  editedChannelId !== null &&
                  focusEnabledTriggerById(`edit-channel-${editedChannelId}`)
                ) {
                  return;
                }
                if (source === "empty" && focusEnabledButton(addFirstChannelButton)) {
                  return;
                }
                if (focusEnabledButton(addChannelButton)) {
                  return;
                }
                if (
                  savedChannelId !== null &&
                  focusEnabledTriggerById(`edit-channel-${savedChannelId}`)
                ) {
                  return;
                }
                focusFirstRowEditTrigger();
              } else if (activePanel.mode === "create" || activePanel.mode === "edit") {
                focusChannelEditorFailure(activePanel);
              }
            };
          }}
        >
          <HiddenInput name="projectId" value={data.project.id} />
          {#if panel.mode === "edit"}
            <HiddenInput name="channelId" value={panel.channelId} />
            <HiddenInput name="kind" value={panel.kind} />
          {/if}

          <div class="grid gap-4 sm:grid-cols-2">
            <FormField for="notify-name" label="Channel name">
              <TextInput
                bind:element={channelNameInput}
                id="notify-name"
                name="name"
                disabled={pending !== null}
                value={panel.name}
                placeholder="release-alerts"
                required
                maxlength={CHANNEL_NAME_MAX_LENGTH}
                aria-invalid={panel.fieldErrors?.name ? "true" : undefined}
                aria-describedby={panel.fieldErrors?.name ? "notify-name-error" : undefined}
              />
              {#if panel.fieldErrors?.name}
                <p id="notify-name-error" class="text-xs text-status-error-text">
                  {panel.fieldErrors.name}
                </p>
              {/if}
            </FormField>

            {#if panel.mode === "create"}
              <SelectInput
                id="notify-kind"
                name="kind"
                label="Channel type"
                disabled={pending !== null}
                bind:value={() => panelKind, selectKind}
              >
                {#each kindOptions as option (option.value)}
                  <option value={option.value}>{option.label}</option>
                {/each}
              </SelectInput>
            {:else}
              <div class="space-y-1.5">
                <p class="text-[11px] font-semibold uppercase tracking-wider text-fg-secondary">
                  Current target
                </p>
                <p
                  class="rounded-control border border-border-subtle bg-surface-subtle px-3.5 py-2.5
                       font-mono text-sm text-fg-primary"
                >
                  {panel.kind === "telegram" ? "Telegram" : "Webhook"} · {panel.targetPreview}
                </p>
              </div>
            {/if}
          </div>

          {#if panel.kind === "telegram"}
            <div class="grid gap-4 sm:grid-cols-2">
              <FormField
                for="notify-telegram-token"
                label={panel.mode === "edit"
                  ? "Rotate Telegram bot token (optional)"
                  : "Telegram bot token"}
              >
                <TextInput
                  id="notify-telegram-token"
                  name={panel.mode === "edit" ? "rotateTarget" : "telegramBotToken"}
                  type="password"
                  autocomplete="off"
                  mono
                  disabled={pending !== null}
                  required={panel.mode === "create"}
                  aria-invalid={panel.fieldErrors?.telegramBotToken ? "true" : undefined}
                  aria-describedby={joinAriaIds(
                    panel.fieldErrors?.telegramBotToken && "notify-telegram-token-error",
                    "notify-telegram-token-hint",
                  )}
                  placeholder={panel.mode === "edit"
                    ? "Leave blank to keep existing bot token"
                    : "123456789:AAH..."}
                />
                {#if panel.fieldErrors?.telegramBotToken}
                  <p id="notify-telegram-token-error" class="text-xs text-status-error-text">
                    {panel.fieldErrors.telegramBotToken}
                  </p>
                {/if}
                <p id="notify-telegram-token-hint" class="text-xs text-fg-muted">
                  From @BotFather, formatted as 123456:ABC-DEF...
                </p>
              </FormField>

              <FormField for="notify-telegram-chat-id" label="Telegram chat ID">
                <TextInput
                  id="notify-telegram-chat-id"
                  name="telegramChatId"
                  value={panel.telegramChatId}
                  mono
                  disabled={pending !== null}
                  required={panel.mode === "create"}
                  aria-invalid={panel.fieldErrors?.telegramChatId ? "true" : undefined}
                  aria-describedby={joinAriaIds(
                    panel.fieldErrors?.telegramChatId && "notify-telegram-chat-id-error",
                    "notify-telegram-chat-id-hint",
                  )}
                  placeholder="-1001234567890"
                />
                {#if panel.fieldErrors?.telegramChatId}
                  <p id="notify-telegram-chat-id-error" class="text-xs text-status-error-text">
                    {panel.fieldErrors.telegramChatId}
                  </p>
                {/if}
                <p id="notify-telegram-chat-id-hint" class="text-xs text-fg-muted">
                  Numeric group/chat ID (e.g. -1001234567890) or @channel
                </p>
              </FormField>
            </div>
          {:else}
            <div class="grid gap-4 sm:grid-cols-2">
              <FormField
                for="notify-webhook-url"
                label={panel.mode === "edit" ? "Rotate webhook URL (optional)" : "Webhook URL"}
              >
                <TextInput
                  id="notify-webhook-url"
                  name={panel.mode === "edit" ? "rotateTarget" : "webhookUrl"}
                  type="url"
                  autocomplete="off"
                  mono
                  disabled={pending !== null}
                  required={panel.mode === "create"}
                  aria-invalid={panel.fieldErrors?.webhookUrl ? "true" : undefined}
                  aria-describedby={joinAriaIds(
                    panel.fieldErrors?.webhookUrl && "notify-webhook-url-error",
                    "notify-webhook-url-hint",
                  )}
                  placeholder={panel.mode === "edit"
                    ? "Leave blank to keep existing URL"
                    : "https://hooks.example.com/garimpo"}
                />
                {#if panel.fieldErrors?.webhookUrl}
                  <p id="notify-webhook-url-error" class="text-xs text-status-error-text">
                    {panel.fieldErrors.webhookUrl}
                  </p>
                {/if}
                <p id="notify-webhook-url-hint" class="text-xs text-fg-muted">
                  Must be HTTPS and resolve to a public IP
                </p>
              </FormField>

              <FormField
                for="notify-signing-secret"
                label={panel.mode === "edit"
                  ? "Replace HMAC-SHA256 signing secret (optional)"
                  : "HMAC-SHA256 signing secret (optional)"}
              >
                <TextInput
                  id="notify-signing-secret"
                  name="signingSecret"
                  type="password"
                  autocomplete="off"
                  mono
                  disabled={pending !== null}
                  aria-invalid={panel.fieldErrors?.signingSecret ? "true" : undefined}
                  aria-describedby={joinAriaIds(
                    panel.fieldErrors?.signingSecret && "notify-signing-secret-error",
                    "notify-signing-secret-hint",
                  )}
                  placeholder={panel.mode === "edit" && panel.hasSigningSecret
                    ? "Secret configured — enter new value to rotate"
                    : "Optional shared secret"}
                />
                {#if panel.fieldErrors?.signingSecret}
                  <p id="notify-signing-secret-error" class="text-xs text-status-error-text">
                    {panel.fieldErrors.signingSecret}
                  </p>
                {/if}
                <p id="notify-signing-secret-hint" class="text-xs text-fg-muted">
                  Sent as X-Garimpo-Signature-256: sha256=&lt;hex&gt;
                </p>
              </FormField>
            </div>

            {#if panel.mode === "edit" && panel.hasSigningSecret}
              <CheckboxInput
                name="clearSigningSecret"
                disabled={pending !== null}
                label="Clear existing signing secret"
                description="Stop signing requests unless a replacement secret is entered above."
              />
            {/if}
          {/if}

          <fieldset
            id="notify-events"
            class="space-y-2"
            aria-describedby={panel.fieldErrors?.events ? "notify-events-error" : undefined}
          >
            <legend class="text-[11px] font-semibold uppercase tracking-wider text-fg-secondary">
              Event subscriptions
            </legend>
            <div class="grid gap-2.5 sm:grid-cols-3">
              <CheckboxInput
                id="notify-event-failure"
                name="notifyOnFailure"
                checked={panel.notifyOnFailure}
                disabled={pending !== null}
                aria-invalid={panel.fieldErrors?.events ? "true" : undefined}
                aria-describedby={panel.fieldErrors?.events ? "notify-events-error" : undefined}
                label="Run failed"
                description="CI, scheduled, or mutation run finishes failed."
              />
              <CheckboxInput
                name="notifyOnRecovery"
                checked={panel.notifyOnRecovery}
                disabled={pending !== null}
                aria-invalid={panel.fieldErrors?.events ? "true" : undefined}
                aria-describedby={panel.fieldErrors?.events ? "notify-events-error" : undefined}
                label="Run recovered"
                description="Run succeeds after a prior failure on the same ref."
              />
              <CheckboxInput
                name="notifyOnFuzzCrash"
                checked={panel.notifyOnFuzzCrash}
                disabled={pending !== null}
                aria-invalid={panel.fieldErrors?.events ? "true" : undefined}
                aria-describedby={panel.fieldErrors?.events ? "notify-events-error" : undefined}
                label="Fuzz crash"
                description="A fuzzing job records a crash."
              />
            </div>
            {#if panel.fieldErrors?.events}
              <p id="notify-events-error" class="text-xs text-status-error-text">
                {panel.fieldErrors.events}
              </p>
            {/if}
          </fieldset>

          <div class="grid gap-4 sm:grid-cols-2">
            <FormField for="notify-branch-pattern" label="Branch / tag filter (optional)">
              <TextInput
                id="notify-branch-pattern"
                name="branchPattern"
                value={panel.branchPattern}
                mono
                disabled={pending !== null}
                aria-invalid={panel.fieldErrors?.branchPattern ? "true" : undefined}
                aria-describedby={joinAriaIds(
                  panel.fieldErrors?.branchPattern && "notify-branch-pattern-error",
                  "notify-branch-pattern-hint",
                )}
                placeholder="refs/heads/main"
              />
              {#if panel.fieldErrors?.branchPattern}
                <p id="notify-branch-pattern-error" class="text-xs text-status-error-text">
                  {panel.fieldErrors.branchPattern}
                </p>
              {/if}
              <p id="notify-branch-pattern-hint" class="text-xs text-fg-muted">
                Leave blank for all refs, or use refs/heads/main or refs/heads/release/*
              </p>
            </FormField>

            <fieldset class="space-y-1.5" aria-describedby="notify-trigger-events-hint">
              <legend class="text-[11px] font-semibold uppercase tracking-wider text-fg-secondary">
                Trigger filter (optional)
              </legend>
              <div class="grid grid-cols-2 gap-2">
                {#each TRIGGER_EVENT_OPTIONS as option (option.value)}
                  <CheckboxInput
                    name="triggerEvents"
                    value={option.value}
                    checked={panel.triggerEvents.includes(option.value)}
                    disabled={pending !== null}
                    label={option.label}
                  />
                {/each}
              </div>
              <p id="notify-trigger-events-hint" class="text-xs text-fg-muted">
                Leave all unchecked to match every trigger.
              </p>
            </fieldset>
          </div>

          <CheckboxInput
            name="enabled"
            checked={panel.enabled}
            disabled={pending !== null}
            label="Channel enabled"
            description="Disabled channels retain configuration and can still be tested manually."
          />

          <div class="flex flex-wrap items-center justify-end gap-2 pt-1">
            <Button
              type="button"
              variant="secondary"
              size="sm"
              disabled={pending !== null}
              onclick={closeForm}
            >
              Cancel
            </Button>
            <Button type="submit" variant="primary" size="sm" disabled={pending !== null}>
              {editorSubmitLabel(panel.mode, pending)}
            </Button>
          </div>
        </form>
      </SurfaceCard>
    {/key}
  {/if}

  {#if data.notificationsState.kind === "loaded" && channels.length === 0}
    <SurfaceCard as="section" padding="md" class="space-y-3 text-center">
      <p class="text-sm font-medium text-fg-primary">No notification channels configured</p>
      <p class="mx-auto max-w-md text-xs text-fg-secondary">
        Add a Telegram bot or HTTPS webhook channel to get alerted on failures, recoveries, and fuzz
        crashes.
      </p>
      {#if panel.mode === "closed"}
        <div>
          <Button
            bind:element={addFirstChannelButton}
            type="button"
            variant="primary"
            size="sm"
            disabled={pending !== null || atLimit}
            aria-describedby={atLimit ? "notifications-limit-banner" : undefined}
            onclick={() => openCreateForm("empty")}
          >
            Add channel
          </Button>
        </div>
      {/if}
    </SurfaceCard>
  {:else if channels.length > 0}
    <DataTable caption="Project notification channels" {columns} stickyLastColumn>
      {#each channels as channel (channel.id)}
        {@const events = formatSubscribedEvents(channel)}
        {@const isConfirmingDelete = panel.mode === "delete" && panel.channelId === channel.id}
        {@const isTestingChannel = pending?.kind === "test" && pending.channelId === channel.id}
        {@const isDeletingChannel = pending?.kind === "delete" && pending.channelId === channel.id}
        {@const deletePanelId = `delete-channel-${channel.id}`}
        <tr class="border-t border-border-subtle align-top hover:bg-surface-subtle/40">
          <td class="px-4 py-3">
            <div class="space-y-1">
              <div class="flex flex-wrap items-center gap-2">
                <span class="font-mono text-sm font-medium text-fg-primary">{channel.name}</span>
                <StatusBadge
                  tone={channel.kind === "telegram" ? "info" : "neutral"}
                  label={channel.kind === "telegram" ? "Telegram" : "Webhook"}
                  size="sm"
                  live={false}
                />
                <StatusBadge
                  tone={channel.enabled ? "ok" : "neutral"}
                  label={channel.enabled ? "enabled" : "disabled"}
                  size="sm"
                  live={false}
                />
              </div>
              <p class="font-mono text-xs text-fg-secondary">
                {channel.targetPreview}
                {#if channel.kind === "webhook" && channel.hasSigningSecret}
                  · signed
                {/if}
              </p>
            </div>
          </td>

          <td class="px-4 py-3">
            <div class="space-y-1 text-xs">
              <div class="flex flex-wrap gap-1">
                {#each events as label (label)}
                  <StatusBadge tone="neutral" {label} size="sm" live={false} />
                {/each}
              </div>
              <p class="font-mono text-fg-secondary">
                {channel.branchPattern ?? "all refs"}
                {#if channel.triggerEvents.length > 0}
                  · {channel.triggerEvents.join(", ")}
                {/if}
              </p>
            </div>
          </td>

          <td class="px-4 py-3">
            {#if channel.lastDeliveryStatus === "succeeded"}
              <div class="space-y-1">
                <StatusBadge
                  tone="ok"
                  label={channel.lastDeliveryHttpStatus
                    ? `HTTP ${channel.lastDeliveryHttpStatus}`
                    : "Delivered"}
                  size="sm"
                  live={false}
                />
                {#if channel.lastDeliveryAt}
                  <p class="font-mono text-xs text-fg-muted">
                    <Timestamp iso={channel.lastDeliveryAt} />
                  </p>
                {/if}
              </div>
            {:else if channel.lastDeliveryStatus === "failed"}
              <div class="space-y-1">
                <StatusBadge
                  tone="error"
                  label={channel.lastDeliveryHttpStatus
                    ? `Failed (${channel.lastDeliveryHttpStatus})`
                    : "Failed"}
                  size="sm"
                  live={false}
                />
                {#if channel.lastDeliveryError}
                  <p class="max-w-xs whitespace-normal break-words text-xs text-fg-secondary">
                    {channel.lastDeliveryError}
                  </p>
                {/if}
                {#if channel.lastDeliveryAt}
                  <p class="font-mono text-xs text-fg-muted">
                    <Timestamp iso={channel.lastDeliveryAt} />
                  </p>
                {/if}
              </div>
            {:else}
              <span class="text-xs text-fg-muted">Never delivered</span>
            {/if}
          </td>

          <td class="px-4 py-3 text-right">
            <div class="flex flex-wrap items-center justify-end gap-2">
              <form
                method="POST"
                action="?/test"
                use:enhance={({ cancel }) => {
                  if (pending !== null) {
                    cancel();
                    return;
                  }
                  const token = ++activeMutationToken;
                  const submittedProjectId = data.project.id;
                  const testedChannelId = channel.id;
                  const neighbors = captureDeleteFocusNeighbors(channelIds, testedChannelId);
                  if (panel.mode === "create" || panel.mode === "edit") {
                    localPanel = { projectId: submittedProjectId, panel };
                  }
                  pending = { kind: "test", channelId: testedChannelId };
                  return async ({ result, update }) => {
                    try {
                      if (!isActiveMutation(token, submittedProjectId)) {
                        return;
                      }
                      await update({ reset: false });
                    } finally {
                      if (isActiveMutation(token, submittedProjectId) && pending?.kind === "test") {
                        pending = null;
                      }
                    }
                    if (
                      result.type === "redirect" ||
                      !isActiveMutation(token, submittedProjectId)
                    ) {
                      return;
                    }
                    const focusToken = ++focusTransitionToken;
                    await tick();
                    if (!canRestoreFocus(focusToken, token, submittedProjectId)) {
                      return;
                    }
                    restoreChannelActionFocus("test-channel", neighbors, "retained");
                  };
                }}
              >
                <HiddenInput name="projectId" value={data.project.id} />
                <HiddenInput name="channelId" value={channel.id} />
                <HiddenInput name="channelName" value={channel.name} />
                <Button
                  id={`test-channel-${channel.id}`}
                  type="submit"
                  variant="secondary"
                  size="sm"
                  aria-label={isTestingChannel
                    ? `Testing notification to ${channel.name}`
                    : `Send test notification to ${channel.name}`}
                  disabled={pending !== null}
                >
                  {isTestingChannel ? "Testing…" : "Send test"}
                </Button>
              </form>

              <Button
                id={`edit-channel-${channel.id}`}
                type="button"
                variant="secondary"
                size="sm"
                aria-label={`Edit channel ${channel.name}`}
                disabled={pending !== null}
                onclick={() => openEditForm(channel)}
              >
                Edit
              </Button>

              <Button
                id={`delete-channel-trigger-${channel.id}`}
                type="button"
                variant={isConfirmingDelete ? "secondary" : "danger"}
                size="sm"
                aria-expanded={isConfirmingDelete}
                aria-controls={deletePanelId}
                aria-label={isConfirmingDelete
                  ? `Cancel deleting channel ${channel.name}`
                  : `Delete channel ${channel.name}`}
                disabled={pending !== null}
                onclick={() => toggleDelete(channel.id)}
              >
                {isConfirmingDelete ? "Cancel" : "Delete"}
              </Button>
            </div>
          </td>
        </tr>
        {#if isConfirmingDelete}
          <tr
            id={deletePanelId}
            class="border-t border-status-error-border/40 bg-status-error-bg/40"
          >
            <td colspan="4" class="px-4 py-3">
              <form
                method="POST"
                action="?/delete"
                class="flex flex-wrap items-center justify-between gap-3"
                use:enhance={({ cancel }) => {
                  if (pending !== null) {
                    cancel();
                    return;
                  }
                  const token = ++activeMutationToken;
                  const submittedProjectId = data.project.id;
                  const deletingId = channel.id;
                  const neighbors = captureDeleteFocusNeighbors(channelIds, deletingId);
                  pending = { kind: "delete", channelId: deletingId };
                  return async ({ result, update }) => {
                    try {
                      if (!isActiveMutation(token, submittedProjectId)) {
                        return;
                      }
                      await update({ reset: false });
                      if (!isActiveMutation(token, submittedProjectId)) {
                        return;
                      }
                      localPanel = null;
                    } finally {
                      if (
                        isActiveMutation(token, submittedProjectId) &&
                        pending?.kind === "delete"
                      ) {
                        pending = null;
                      }
                    }
                    if (
                      result.type === "redirect" ||
                      !isActiveMutation(token, submittedProjectId)
                    ) {
                      return;
                    }
                    const focusToken = ++focusTransitionToken;
                    await tick();
                    if (
                      !canRestoreFocus(focusToken, token, submittedProjectId) ||
                      currentPanel().mode !== "closed"
                    ) {
                      return;
                    }
                    restoreChannelActionFocus(
                      "delete-channel-trigger",
                      neighbors,
                      result.type === "success" ? "deleted" : "retained",
                    );
                  };
                }}
              >
                <HiddenInput name="projectId" value={data.project.id} />
                <HiddenInput name="channelId" value={channel.id} />
                <p class="text-xs text-fg-primary">
                  Permanently delete <code class="font-mono font-semibold">{channel.name}</code>?
                  Future alerts will no longer be delivered to this endpoint.
                </p>
                <div class="flex flex-wrap items-center gap-2">
                  <Button
                    bind:element={keepChannelButton}
                    type="button"
                    variant="secondary"
                    size="sm"
                    disabled={pending !== null}
                    onclick={closeForm}
                  >
                    Keep channel
                  </Button>
                  <Button type="submit" variant="danger" size="sm" disabled={pending !== null}>
                    {isDeletingChannel ? "Deleting..." : "Confirm delete"}
                  </Button>
                </div>
              </form>
            </td>
          </tr>
        {/if}
      {/each}
    </DataTable>
  {/if}
</div>
