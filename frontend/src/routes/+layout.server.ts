import { ACT_NOW_KEY } from "$lib/inbox";
import { tryGetInboxSummary } from "$lib/server/inbox";
import type { LayoutServerLoad } from "./$types";

// The view leaves out the session token: layout data is serialised to the browser.
function adminView(session: App.AdminSession | null): App.AdminView | null {
  if (!session) {
    return null;
  }
  if (session.status === "must_change_password") {
    return { status: "must_change_password" };
  }
  return {
    status: "authenticated",
    publicId: session.publicId,
    totpEnabled: session.totpEnabled,
    withoutLogin: session.withoutLogin,
  };
}

export const load: LayoutServerLoad = async ({ locals, depends }) => {
  depends(ACT_NOW_KEY);
  const { session } = locals;
  const inboxSummary =
    session?.status === "authenticated" ? await tryGetInboxSummary(session.token) : null;
  const actNow =
    inboxSummary === null
      ? null
      : { problems: inboxSummary.actNow, isPartial: inboxSummary.isPartial };
  return { admin: adminView(session), actNow, inboxSummary };
};
