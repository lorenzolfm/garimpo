import { isValidProjectSlug } from "$lib/fuzz";
import {
  NOTIFICATION_CHANNELS_PER_PROJECT_MAX,
  parseChannelKind,
  parseTriggerEvents,
  validateChannelName,
  validateOptionalBranchPattern,
  validateOptionalSigningSecret,
  validateTelegramBotToken,
  validateTelegramChatId,
  validateWebhookUrl,
  type NotificationsLoadState,
} from "$lib/notifications";
import { readFormString, requireAuthenticatedSession } from "$lib/server/auth";
import {
  createProjectNotificationChannel,
  deleteProjectNotificationChannel,
  getProjectIdBySlug,
  grpcCode,
  grpcProblem,
  listProjectNotificationChannels,
  parseId,
  testProjectNotificationChannel,
  updateProjectNotificationChannel,
} from "$lib/server/ci";
import { status as GrpcStatus } from "@grpc/grpc-js";
import { error, fail } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

async function resolveProjectIdBySlug(
  token: string,
  slug: string,
  expectedId: string,
): Promise<{ ok: true; projectId: bigint } | { ok: false; status: number; problem: string }> {
  if (!isValidProjectSlug(slug)) {
    return { ok: false, status: 404, problem: "Project not found." };
  }
  try {
    const projectId = await getProjectIdBySlug(token, slug);
    if (projectId.toString() !== expectedId) {
      return { ok: false, status: 409, problem: "Project changed. Reload before continuing." };
    }
    return { ok: true, projectId };
  } catch (caught) {
    if (grpcCode(caught) === GrpcStatus.NOT_FOUND) {
      return { ok: false, status: 404, problem: "Project not found." };
    }
    return { ok: false, status: 502, problem: grpcProblem(caught) };
  }
}

function readCheckbox(form: FormData, name: string): boolean {
  return form.get(name) === "on" || form.get(name) === "true";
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
    const kind = parseChannelKind(form.get("kind"));
    if (kind === null) {
      return fail(400, { intent: "error" as const, problem: "Invalid channel kind." });
    }

    const name = readFormString(form, "name");
    const branchPatternRaw = readFormString(form, "branchPattern");
    const enabled = readCheckbox(form, "enabled");
    const notifyOnFailure = readCheckbox(form, "notifyOnFailure");
    const notifyOnRecovery = readCheckbox(form, "notifyOnRecovery");
    const notifyOnFuzzCrash = readCheckbox(form, "notifyOnFuzzCrash");
    const triggerEvents = parseTriggerEvents(form.getAll("triggerEvents"));
    const telegramChatIdRaw = readFormString(form, "telegramChatId");

    const draft = {
      intent: "create" as const,
      projectId,
      kind,
      name,
      branchPattern: branchPatternRaw,
      telegramChatId: telegramChatIdRaw,
      enabled,
      notifyOnFailure,
      notifyOnRecovery,
      notifyOnFuzzCrash,
      triggerEvents,
    };

    const nameCheck = validateChannelName(name);
    if (!nameCheck.ok) {
      return fail(400, { ...draft, problem: nameCheck.error });
    }
    const branchCheck = validateOptionalBranchPattern(branchPatternRaw);
    if (!branchCheck.ok) {
      return fail(400, { ...draft, problem: branchCheck.error });
    }
    if (!notifyOnFailure && !notifyOnRecovery && !notifyOnFuzzCrash) {
      return fail(400, { ...draft, problem: "Select at least one notification event." });
    }

    let target:
      | { kind: "telegram"; botToken: string; chatId: string }
      | { kind: "webhook"; url: string; signingSecret: Uint8Array | null };

    if (kind === "telegram") {
      const tokenCheck = validateTelegramBotToken(readFormString(form, "telegramBotToken"));
      if (!tokenCheck.ok) {
        return fail(400, { ...draft, problem: tokenCheck.error });
      }
      const chatCheck = validateTelegramChatId(telegramChatIdRaw);
      if (!chatCheck.ok) {
        return fail(400, { ...draft, problem: chatCheck.error });
      }
      target = { kind: "telegram", botToken: tokenCheck.value, chatId: chatCheck.value };
    } else {
      const urlCheck = validateWebhookUrl(readFormString(form, "webhookUrl"));
      if (!urlCheck.ok) {
        return fail(400, { ...draft, problem: urlCheck.error });
      }
      const secretCheck = validateOptionalSigningSecret(readFormString(form, "signingSecret"));
      if (!secretCheck.ok) {
        return fail(400, { ...draft, problem: secretCheck.error });
      }
      target = { kind: "webhook", url: urlCheck.value, signingSecret: secretCheck.value };
    }

    const resolved = await resolveProjectIdBySlug(session.token, params.slug, projectId);
    if (!resolved.ok) {
      return fail(resolved.status, { intent: "error" as const, problem: resolved.problem });
    }

    try {
      const channel = await createProjectNotificationChannel(session.token, {
        projectId: resolved.projectId,
        name: nameCheck.value,
        target,
        enabled,
        notifyOnFailure,
        notifyOnRecovery,
        notifyOnFuzzCrash,
        branchPattern: branchCheck.value,
        triggerEvents,
      });
      return { intent: "create" as const, saved: true as const, channel };
    } catch (caught) {
      const code = grpcCode(caught);
      if (code === GrpcStatus.ALREADY_EXISTS) {
        return fail(409, { ...draft, problem: "A channel with this name already exists." });
      }
      if (code === GrpcStatus.INVALID_ARGUMENT) {
        return fail(400, { ...draft, problem: grpcProblem(caught) });
      }
      if (code === GrpcStatus.RESOURCE_EXHAUSTED) {
        return fail(409, {
          ...draft,
          problem:
            `Project reached the maximum of ${NOTIFICATION_CHANNELS_PER_PROJECT_MAX} channels. ` +
            "Delete an unused channel before adding another.",
        });
      }
      return fail(502, { ...draft, problem: grpcProblem(caught) });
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
    const kind = parseChannelKind(form.get("kind"));
    if (kind === null) {
      return fail(400, { intent: "error" as const, problem: "Invalid channel kind." });
    }

    const name = readFormString(form, "name");
    const branchPatternRaw = readFormString(form, "branchPattern");
    const enabled = readCheckbox(form, "enabled");
    const notifyOnFailure = readCheckbox(form, "notifyOnFailure");
    const notifyOnRecovery = readCheckbox(form, "notifyOnRecovery");
    const notifyOnFuzzCrash = readCheckbox(form, "notifyOnFuzzCrash");
    const triggerEvents = parseTriggerEvents(form.getAll("triggerEvents"));
    const telegramChatIdRaw = readFormString(form, "telegramChatId");
    const clearSigningSecret = readCheckbox(form, "clearSigningSecret");

    const draft = {
      intent: "update" as const,
      projectId,
      channelId: channelIdRaw,
      kind,
      name,
      branchPattern: branchPatternRaw,
      telegramChatId: telegramChatIdRaw,
      enabled,
      notifyOnFailure,
      notifyOnRecovery,
      notifyOnFuzzCrash,
      triggerEvents,
    };

    const nameCheck = validateChannelName(name);
    if (!nameCheck.ok) {
      return fail(400, { ...draft, problem: nameCheck.error });
    }
    const branchCheck = validateOptionalBranchPattern(branchPatternRaw);
    if (!branchCheck.ok) {
      return fail(400, { ...draft, problem: branchCheck.error });
    }
    if (!notifyOnFailure && !notifyOnRecovery && !notifyOnFuzzCrash) {
      return fail(400, { ...draft, problem: "Select at least one notification event." });
    }

    let rotateTarget: string | undefined;
    let telegramChatId: string | undefined;
    let replaceSigningSecret: Uint8Array | undefined;

    if (kind === "telegram") {
      const rotateTokenRaw = readFormString(form, "rotateTarget");
      if (rotateTokenRaw.trim().length > 0) {
        const tokenCheck = validateTelegramBotToken(rotateTokenRaw);
        if (!tokenCheck.ok) {
          return fail(400, { ...draft, problem: tokenCheck.error });
        }
        rotateTarget = tokenCheck.value;
      }
      if (telegramChatIdRaw.trim().length > 0) {
        const chatCheck = validateTelegramChatId(telegramChatIdRaw);
        if (!chatCheck.ok) {
          return fail(400, { ...draft, problem: chatCheck.error });
        }
        telegramChatId = chatCheck.value;
      }
    } else {
      const rotateUrlRaw = readFormString(form, "rotateTarget");
      if (rotateUrlRaw.trim().length > 0) {
        const urlCheck = validateWebhookUrl(rotateUrlRaw);
        if (!urlCheck.ok) {
          return fail(400, { ...draft, problem: urlCheck.error });
        }
        rotateTarget = urlCheck.value;
      }
      const secretRaw = readFormString(form, "signingSecret");
      if (secretRaw.length > 0) {
        const secretCheck = validateOptionalSigningSecret(secretRaw);
        if (!secretCheck.ok) {
          return fail(400, { ...draft, problem: secretCheck.error });
        }
        replaceSigningSecret = secretCheck.value ?? undefined;
      }
    }

    const resolved = await resolveProjectIdBySlug(session.token, params.slug, projectId);
    if (!resolved.ok) {
      return fail(resolved.status, { intent: "error" as const, problem: resolved.problem });
    }

    try {
      const channel = await updateProjectNotificationChannel(session.token, {
        projectId: resolved.projectId,
        channelId,
        name: nameCheck.value,
        rotateTarget,
        telegramChatId,
        replaceSigningSecret,
        clearSigningSecret: kind === "webhook" && clearSigningSecret && !replaceSigningSecret,
        enabled,
        notifyOnFailure,
        notifyOnRecovery,
        notifyOnFuzzCrash,
        branchPattern: branchCheck.value,
        triggerEvents,
      });
      return { intent: "update" as const, saved: true as const, channel };
    } catch (caught) {
      const code = grpcCode(caught);
      if (code === GrpcStatus.ALREADY_EXISTS) {
        return fail(409, { ...draft, problem: "Another channel already uses that name." });
      }
      if (code === GrpcStatus.INVALID_ARGUMENT) {
        return fail(400, { ...draft, problem: grpcProblem(caught) });
      }
      if (code === GrpcStatus.NOT_FOUND) {
        return fail(404, { intent: "error" as const, problem: "Channel not found or deleted." });
      }
      return fail(502, { ...draft, problem: grpcProblem(caught) });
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
    const resolved = await resolveProjectIdBySlug(session.token, params.slug, projectId);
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
    const resolved = await resolveProjectIdBySlug(
      session.token,
      params.slug,
      readFormString(form, "projectId"),
    );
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
