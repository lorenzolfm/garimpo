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
  };
}

export const load: LayoutServerLoad = async ({ locals }) => {
  return { admin: adminView(locals.session) };
};
