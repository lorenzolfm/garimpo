import { assertInvariant } from "$lib/invariant";
import {
  SECRETS_PER_PROJECT_MAX,
  firstSecretFieldError,
  parseSecretFormMode,
  validateBranchPattern,
  validateSecretName,
  validateSecretValue,
  type SecretFieldErrors,
  type SecretsLoadState,
} from "$lib/secrets";
import { readFormString, requireAuthenticatedSession } from "$lib/server/auth";
import {
  deleteProjectSecret,
  grpcCode,
  grpcProblem,
  listProjectSecrets,
  parseId,
  saveProjectSecret,
} from "$lib/server/ci";
import { resolveProjectIdBySlug } from "$lib/server/project-routes";
import { status as GrpcStatus } from "@grpc/grpc-js";
import { error, fail } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

export const load: PageServerLoad = async ({ parent, locals, params }) => {
  const session = requireAuthenticatedSession(locals);
  const { project } = await parent();
  const projectId = parseId(project.id);
  let secretsState: SecretsLoadState;

  if (projectId === null || project.slug !== params.slug) {
    secretsState = { kind: "error", problem: "Invalid project identifier." };
  } else {
    try {
      const secrets = await listProjectSecrets(session.token, projectId);
      secretsState = { kind: "loaded", secrets };
    } catch (caught) {
      if (grpcCode(caught) === GrpcStatus.NOT_FOUND) {
        error(404, "No such project.");
      }
      secretsState = { kind: "error", problem: grpcProblem(caught) };
    }
  }

  return {
    pageTitle: `${project.slug} · Secrets`,
    secretsState,
    secretLimit: SECRETS_PER_PROJECT_MAX,
  };
};

export const actions: Actions = {
  save: async ({ locals, params, request }) => {
    const session = requireAuthenticatedSession(locals);
    const form = await request.formData();
    const projectId = readFormString(form, "projectId");
    if (parseId(projectId) === null) {
      return fail(400, { intent: "error" as const, problem: "Invalid project identifier." });
    }
    const mode = parseSecretFormMode(form.get("mode"));
    if (mode === null || (mode === "create" && form.has("secretId"))) {
      return fail(400, { intent: "error" as const, problem: "Invalid secret form mode." });
    }
    let target;
    if (mode === "rotate") {
      const secretId = parseId(readFormString(form, "secretId"));
      if (secretId === null) {
        return fail(400, { intent: "error" as const, problem: "Invalid secret identifier." });
      }
      target = { mode, secretId } as const;
    } else {
      target = { mode } as const;
    }
    const draft = {
      intent: "save" as const,
      projectId,
      name: readFormString(form, "name"),
      branchPattern: readFormString(form, "branchPattern"),
      target:
        target.mode === "create"
          ? target
          : { mode: target.mode, secretId: target.secretId.toString() },
    };
    type SaveFailure = typeof draft & {
      problem: string;
      fieldErrors?: SecretFieldErrors;
    };
    const saveFail = (
      status: 400 | 409 | 502,
      problem: string,
      fieldErrors?: SecretFieldErrors,
    ) => {
      assertInvariant(problem.trim().length > 0, "secret failure problem must be non-empty");
      if (fieldErrors !== undefined) {
        assertInvariant(
          Object.values(fieldErrors).some(
            (value) => typeof value === "string" && value.trim().length > 0,
          ),
          "secret failure fieldErrors must contain at least one error when provided",
        );
      }
      const payload: SaveFailure = fieldErrors
        ? { ...draft, problem, fieldErrors }
        : { ...draft, problem };
      return fail(status, payload);
    };
    const nameCheck = validateSecretName(draft.name);
    const branchCheck = validateBranchPattern(draft.branchPattern);
    const valueCheck = validateSecretValue(readFormString(form, "value"));
    const fieldErrors: SecretFieldErrors = {};
    if (!nameCheck.ok) {
      fieldErrors.name = nameCheck.error;
    }
    if (!branchCheck.ok) {
      fieldErrors.branchPattern = branchCheck.error;
    }
    if (!valueCheck.ok) {
      fieldErrors.value = valueCheck.error;
    }
    const firstProblem = firstSecretFieldError(fieldErrors, mode);
    if (firstProblem !== undefined) {
      return saveFail(400, firstProblem, fieldErrors);
    }
    assertInvariant(
      nameCheck.ok && branchCheck.ok && valueCheck.ok,
      "validated secret input must pass name, branchPattern, and value checks",
    );
    const resolved = await resolveProjectIdBySlug(params.slug, projectId);
    if (!resolved.ok) {
      return fail(resolved.status, { intent: "error" as const, problem: resolved.problem });
    }
    try {
      const secret = await saveProjectSecret(session.token, {
        target,
        projectId: resolved.projectId,
        name: nameCheck.value,
        branchPattern: branchCheck.value,
        plaintextValue: valueCheck.value,
      });
      return { intent: "save" as const, saved: true as const, mode, secret };
    } catch (caught) {
      const code = grpcCode(caught);
      if (code === GrpcStatus.ALREADY_EXISTS) {
        const problem = "This name and pattern already exist. Use Rotate to replace the value.";
        return saveFail(409, problem, mode === "create" ? { name: problem } : undefined);
      }
      if (code === GrpcStatus.INVALID_ARGUMENT) {
        return saveFail(400, "Invalid secret input.");
      }
      if (code === GrpcStatus.NOT_FOUND) {
        return fail(404, {
          intent: "error" as const,
          problem:
            mode === "rotate"
              ? "Secret changed or was deleted. Reload before rotating."
              : "Project not found.",
        });
      }
      if (code === GrpcStatus.RESOURCE_EXHAUSTED) {
        return saveFail(
          409,
          `Project reached the maximum of ${SECRETS_PER_PROJECT_MAX} secrets. ` +
            "Delete an obsolete secret before adding another.",
        );
      }
      console.error("SaveProjectSecret failed with gRPC status", code);
      return saveFail(502, "Could not confirm the save. Reload to check.");
    }
  },

  delete: async ({ locals, params, request }) => {
    const session = requireAuthenticatedSession(locals);
    const form = await request.formData();
    const secretId = parseId(readFormString(form, "secretId"));
    if (secretId === null) {
      return fail(400, {
        intent: "error" as const,
        problem: "Invalid secret identifier.",
      });
    }

    const resolved = await resolveProjectIdBySlug(params.slug, readFormString(form, "projectId"));
    if (!resolved.ok) {
      return fail(resolved.status, {
        intent: "error" as const,
        problem: resolved.problem,
      });
    }

    try {
      await deleteProjectSecret(session.token, {
        projectId: resolved.projectId,
        secretId,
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
          problem: "Secret not found or already deleted.",
        });
      }
      return fail(502, {
        intent: "error" as const,
        problem: grpcProblem(caught),
      });
    }
  },
};
