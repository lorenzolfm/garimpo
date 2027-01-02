import { assertInvariant } from "$lib/invariant";
import {
  NOTIFICATION_CHANNELS_PER_PROJECT_MAX,
  firstNotificationFieldError,
  parseChannelKind,
  parseTriggerEvents,
  validateChannelName,
  validateOptionalBranchPattern,
  validateOptionalSigningSecret,
  validateTelegramBotToken,
  validateTelegramChatId,
  validateWebhookUrl,
  type NotificationFieldErrors,
  type NotificationsLoadState,
} from "$lib/notifications";
import { readFormString, requireAuthenticatedSession } from "$lib/server/auth";
import {
  createProjectNotificationChannel,
  deleteProjectNotificationChannel,
  grpcCode,
  grpcProblem,
  listProjectNotificationChannels,
  parseId,
  testProjectNotificationChannel,
  updateProjectNotificationChannel,
} from "$lib/server/ci";
import { resolveProjectIdBySlug } from "$lib/server/project-routes";
import { status as GrpcStatus } from "@grpc/grpc-js";
import { error, fail } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

function readCheckbox(form: FormData, name: string): boolean {
  return form.get(name) === "on" || form.get(name) === "true";
}

type NotificationDraftIdentity =
  | { intent: "create"; projectId: string }
  | { intent: "update"; projectId: string; channelId: string };

function parseNotificationChannelForm<TIdentity extends NotificationDraftIdentity>(
  form: FormData,
  identity: TIdentity,
) {
  const kind = parseChannelKind(form.get("kind"));
  if (kind === null) {
    return {
      ok: false as const,
      failure: fail(400, { intent: "error" as const, problem: "Invalid channel kind." }),
    };
  }

  const subscription = {
    enabled: readCheckbox(form, "enabled"),
    notifyOnFailure: readCheckbox(form, "notifyOnFailure"),
    notifyOnRecovery: readCheckbox(form, "notifyOnRecovery"),
    notifyOnFuzzCrash: readCheckbox(form, "notifyOnFuzzCrash"),
    triggerEvents: parseTriggerEvents(form.getAll("triggerEvents")),
  };
  const draft = {
    ...identity,
    kind,
    name: readFormString(form, "name"),
    branchPattern: readFormString(form, "branchPattern"),
    telegramChatId: readFormString(form, "telegramChatId"),
    ...subscription,
  };

  const fieldErrors: NotificationFieldErrors = {};
  const nameCheck = validateChannelName(draft.name);
  if (!nameCheck.ok) {
    fieldErrors.name = nameCheck.error;
  }
  const branchCheck = validateOptionalBranchPattern(draft.branchPattern);
  if (!branchCheck.ok) {
    fieldErrors.branchPattern = branchCheck.error;
  }
  const hasEvents =
    subscription.notifyOnFailure || subscription.notifyOnRecovery || subscription.notifyOnFuzzCrash;
  if (!hasEvents) {
    fieldErrors.events = "Select at least one notification event.";
  }

  const shared =
    nameCheck.ok && branchCheck.ok && hasEvents
      ? {
          ok: true as const,
          settings: { name: nameCheck.value, branchPattern: branchCheck.value, ...subscription },
        }
      : { ok: false as const, fieldErrors };

  return {
    ok: true as const,
    draft,
    shared,
  };
}

function notificationDraftFailure<TDraft extends { intent: "create" | "update" }>(
  status: 400 | 409 | 502,
  draft: TDraft,
  problem: string,
  fieldErrors?: NotificationFieldErrors,
) {
  assertInvariant(problem.trim().length > 0, "notification failure problem must be non-empty");
  if (fieldErrors !== undefined) {
    assertInvariant(
      Object.values(fieldErrors).some(
        (value) => typeof value === "string" && value.trim().length > 0,
      ),
      "notification failure fieldErrors must contain at least one error when provided",
    );
  }
  const payload: TDraft & { problem: string; fieldErrors?: NotificationFieldErrors } = fieldErrors
    ? { ...draft, problem, fieldErrors }
    : { ...draft, problem };
  return fail(status, payload);
}

function mapNotificationWriteError<TDraft extends { intent: "create" | "update" }>(
  caught: unknown,
  draft: TDraft,
) {
  const code = grpcCode(caught);
  if (code === GrpcStatus.ALREADY_EXISTS) {
    const problem =
      draft.intent === "create"
        ? "A channel with this name already exists."
        : "Another channel already uses that name.";
    return notificationDraftFailure(409, draft, problem, { name: problem });
  }
  if (code === GrpcStatus.INVALID_ARGUMENT) {
    return notificationDraftFailure(400, draft, grpcProblem(caught));
  }
  if (draft.intent === "create" && code === GrpcStatus.RESOURCE_EXHAUSTED) {
    return notificationDraftFailure(
      409,
      draft,
      `Project reached the maximum of ${NOTIFICATION_CHANNELS_PER_PROJECT_MAX} channels. ` +
        "Delete an unused channel before adding another.",
    );
  }
  if (draft.intent === "update" && code === GrpcStatus.NOT_FOUND) {
    return fail(404, { intent: "error" as const, problem: "Channel not found or deleted." });
  }
  return notificationDraftFailure(502, draft, grpcProblem(caught));
}

export const load: PageServerLoad = async ({ parent, locals, params }) => {
  const session = requireAuthenticatedSession(locals);
  const { project } = await parent();
  const projectId = parseId(project.id);
  let notificationsState: NotificationsLoadState;

  if (projectId === null || project.slug !== params.slug) {
    notificationsState = { kind: "error", problem: "Invalid project identifier." };
  } else {
    try {
      const channels = await listProjectNotificationChannels(session.token, projectId);
      notificationsState = { kind: "loaded", channels };
    } catch (caught) {
      if (grpcCode(caught) === GrpcStatus.NOT_FOUND) {
        error(404, "No such project.");
      }
      notificationsState = { kind: "error", problem: grpcProblem(caught) };
    }
  }

  return {
    pageTitle: `${project.slug} · Notifications`,
    notificationsState,
    channelLimit: NOTIFICATION_CHANNELS_PER_PROJECT_MAX,
  };
};

export const actions: Actions = {
  create: async ({ locals, params, request }) => {
    const session = requireAuthenticatedSession(locals);
    const form = await request.formData();
    const projectId = readFormString(form, "projectId");
    if (parseId(projectId) === null) {
      return fail(400, { intent: "error" as const, problem: "Invalid project identifier." });
    }

    const parsed = parseNotificationChannelForm(form, { intent: "create" as const, projectId });
    if (!parsed.ok) {
      return parsed.failure;
    }
    const { draft, shared } = parsed;
    const fieldErrors: NotificationFieldErrors = shared.ok ? {} : { ...shared.fieldErrors };

    let target:
      | { kind: "telegram"; botToken: string; chatId: string }
      | { kind: "webhook"; url: string; signingSecret: Uint8Array | null }
      | null = null;

    if (draft.kind === "telegram") {
      const tokenCheck = validateTelegramBotToken(readFormString(form, "telegramBotToken"));
      if (!tokenCheck.ok) {
        fieldErrors.telegramBotToken = tokenCheck.error;
      }
      const chatCheck = validateTelegramChatId(draft.telegramChatId);
      if (!chatCheck.ok) {
        fieldErrors.telegramChatId = chatCheck.error;
      }
      if (tokenCheck.ok && chatCheck.ok) {
        target = { kind: "telegram", botToken: tokenCheck.value, chatId: chatCheck.value };
      }
    } else {
      const urlCheck = validateWebhookUrl(readFormString(form, "webhookUrl"));
      if (!urlCheck.ok) {
        fieldErrors.webhookUrl = urlCheck.error;
      }
      const secretCheck = validateOptionalSigningSecret(readFormString(form, "signingSecret"));
      if (!secretCheck.ok) {
        fieldErrors.signingSecret = secretCheck.error;
      }
      if (urlCheck.ok && secretCheck.ok) {
        target = { kind: "webhook", url: urlCheck.value, signingSecret: secretCheck.value };
      }
    }

    const firstProblem = firstNotificationFieldError(fieldErrors, draft.kind);
    if (firstProblem !== undefined) {
      return notificationDraftFailure(400, draft, firstProblem, fieldErrors);
    }
    assertInvariant(
      shared.ok && target !== null,
      "validated notification create payload must have settings and target",
    );

    const resolved = await resolveProjectIdBySlug(params.slug, projectId);
    if (!resolved.ok) {
      return fail(resolved.status, { intent: "error" as const, problem: resolved.problem });
    }

    try {
      const channel = await createProjectNotificationChannel(session.token, {
        ...shared.settings,
        projectId: resolved.projectId,
        target,
      });
      return { intent: "create" as const, saved: true as const, channel };
    } catch (caught) {
      return mapNotificationWriteError(caught, draft);
    }
  },

  update: async ({ locals, params, request }) => {
    const session = requireAuthenticatedSession(locals);
    const form = await request.formData();
    const projectId = readFormString(form, "projectId");
    const channelIdRaw = readFormString(form, "channelId");
    const channelId = parseId(channelIdRaw);
    if (parseId(projectId) === null || channelId === null) {
      return fail(400, { intent: "error" as const, problem: "Invalid channel identifier." });
    }

    const parsed = parseNotificationChannelForm(form, {
      intent: "update" as const,
      projectId,
      channelId: channelIdRaw,
    });
    if (!parsed.ok) {
      return parsed.failure;
    }
    const { draft, shared } = parsed;
    const fieldErrors: NotificationFieldErrors = shared.ok ? {} : { ...shared.fieldErrors };
    const clearSigningSecret = readCheckbox(form, "clearSigningSecret");

    let rotateTarget: string | undefined;
    let telegramChatId: string | undefined;
    let replaceSigningSecret: Uint8Array | undefined;

    if (draft.kind === "telegram") {
      const rotateTokenRaw = readFormString(form, "rotateTarget");
      if (rotateTokenRaw.trim().length > 0) {
        const tokenCheck = validateTelegramBotToken(rotateTokenRaw);
        if (!tokenCheck.ok) {
          fieldErrors.telegramBotToken = tokenCheck.error;
        } else {
          rotateTarget = tokenCheck.value;
        }
      }
      if (draft.telegramChatId.trim().length > 0) {
        const chatCheck = validateTelegramChatId(draft.telegramChatId);
        if (!chatCheck.ok) {
          fieldErrors.telegramChatId = chatCheck.error;
        } else {
          telegramChatId = chatCheck.value;
        }
      }
    } else {
      const rotateUrlRaw = readFormString(form, "rotateTarget");
      if (rotateUrlRaw.trim().length > 0) {
        const urlCheck = validateWebhookUrl(rotateUrlRaw);
        if (!urlCheck.ok) {
          fieldErrors.webhookUrl = urlCheck.error;
        } else {
          rotateTarget = urlCheck.value;
        }
      }
      const secretRaw = readFormString(form, "signingSecret");
      if (secretRaw.length > 0) {
        const secretCheck = validateOptionalSigningSecret(secretRaw);
        if (!secretCheck.ok) {
          fieldErrors.signingSecret = secretCheck.error;
        } else {
          replaceSigningSecret = secretCheck.value ?? undefined;
        }
      }
    }

    const firstProblem = firstNotificationFieldError(fieldErrors, draft.kind);
    if (firstProblem !== undefined) {
      return notificationDraftFailure(400, draft, firstProblem, fieldErrors);
    }
    assertInvariant(shared.ok, "validated notification update payload must have settings");

    const resolved = await resolveProjectIdBySlug(params.slug, projectId);
    if (!resolved.ok) {
      return fail(resolved.status, { intent: "error" as const, problem: resolved.problem });
    }

    try {
      const channel = await updateProjectNotificationChannel(session.token, {
        ...shared.settings,
        projectId: resolved.projectId,
        channelId,
        rotateTarget,
        telegramChatId,
        replaceSigningSecret,
        clearSigningSecret: draft.kind === "webhook" && clearSigningSecret && !replaceSigningSecret,
      });
      return { intent: "update" as const, saved: true as const, channel };
    } catch (caught) {
      return mapNotificationWriteError(caught, draft);
    }
  },

  test: async ({ locals, params, request }) => {
    const session = requireAuthenticatedSession(locals);
    const form = await request.formData();
    const projectId = readFormString(form, "projectId");
    const channelId = parseId(readFormString(form, "channelId"));
    const channelName = readFormString(form, "channelName");
    if (channelId === null) {
      return fail(400, { intent: "error" as const, problem: "Invalid channel identifier." });
    }
    const resolved = await resolveProjectIdBySlug(params.slug, projectId);
    if (!resolved.ok) {
      return fail(resolved.status, { intent: "error" as const, problem: resolved.problem });
    }
    try {
      const result = await testProjectNotificationChannel(session.token, {
        projectId: resolved.projectId,
        channelId,
      });
      return {
        intent: "test" as const,
        projectId: resolved.projectId.toString(),
        channelId: channelId.toString(),
        channelName,
        result,
      };
    } catch (caught) {
      const code = grpcCode(caught);
      if (code === GrpcStatus.NOT_FOUND) {
        return fail(404, { intent: "error" as const, problem: "Channel not found." });
      }
      return fail(502, { intent: "error" as const, problem: grpcProblem(caught) });
    }
  },

  delete: async ({ locals, params, request }) => {
    const session = requireAuthenticatedSession(locals);
    const form = await request.formData();
    const channelId = parseId(readFormString(form, "channelId"));
    if (channelId === null) {
      return fail(400, { intent: "error" as const, problem: "Invalid channel identifier." });
    }
    const resolved = await resolveProjectIdBySlug(params.slug, readFormString(form, "projectId"));
    if (!resolved.ok) {
      return fail(resolved.status, { intent: "error" as const, problem: resolved.problem });
    }
    try {
      await deleteProjectNotificationChannel(session.token, {
        projectId: resolved.projectId,
        channelId,
      });
      return {
        intent: "delete" as const,
        deleted: true as const,
        projectId: resolved.projectId.toString(),
      };
    } catch (caught) {
      if (grpcCode(caught) === GrpcStatus.NOT_FOUND) {
        return fail(404, {
          intent: "error" as const,
          problem: "Channel not found or already deleted.",
        });
      }
      return fail(502, { intent: "error" as const, problem: grpcProblem(caught) });
    }
  },
};
