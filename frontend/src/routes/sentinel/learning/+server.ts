import { LEARNING_ADDRESS } from "$lib/old-addresses";
import { redirect } from "@sveltejs/kit";
import type { RequestHandler } from "./$types";

export const GET: RequestHandler = () => {
  redirect(308, LEARNING_ADDRESS);
};
