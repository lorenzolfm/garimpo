import { SESSION_COOKIE, adminWhoAmI } from "$lib/server/grpc";
import type { LayoutServerLoad } from "./$types";

export const load: LayoutServerLoad = async ({ cookies }) => {
  const token = cookies.get(SESSION_COOKIE);
  const publicId = await adminWhoAmI(token);
  return {
    operator: {
      signedIn: publicId !== null,
      publicId,
    },
  };
};
