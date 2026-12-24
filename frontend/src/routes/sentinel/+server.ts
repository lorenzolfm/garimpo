import { sentinelAddress } from "$lib/old-addresses";
import { redirect } from "@sveltejs/kit";
import type { RequestHandler } from "./$types";

export const GET: RequestHandler = ({ url }) => {
  redirect(308, sentinelAddress(url.searchParams));
};
