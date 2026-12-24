import type { ErrorId } from "$lib/error-id";

declare global {
  namespace App {
    type AdminSession =
      | {
          status: "authenticated";
          publicId: string;
          totpEnabled: boolean;
          withoutLogin: boolean;
          token: string;
        }
      | {
          status: "must_change_password";
          token: string;
        };

    type AdminView =
      | {
          status: "authenticated";
          publicId: string;
          totpEnabled: boolean;
          withoutLogin: boolean;
        }
      | {
          status: "must_change_password";
        };

    interface Locals {
      session: AdminSession | null;
    }

    interface Error {
      message: string;
      errorId?: ErrorId;
    }

    interface PageData {
      pageTitle?: string;
    }
  }
}

export {};
