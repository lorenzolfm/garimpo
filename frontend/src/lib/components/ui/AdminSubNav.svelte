<script module lang="ts">
  export const adminSections = [
    {
      href: "/admin",
      label: "Overview",
      title: "Admin & Crons",
      description:
        "Manage account security settings, inspect permissions, and control background crons.",
    },
    {
      href: "/admin/password",
      label: "Password",
      title: "Change Password",
      description: "Choose a new passphrase of at least 15 characters.",
    },
    {
      href: "/admin/totp",
      label: "TOTP 2FA",
      title: "Two-Factor Authentication (TOTP)",
      description: "Protect password sign-ins and sensitive actions with an authenticator app.",
    },
    {
      href: "/admin/passkeys",
      label: "Passkeys",
      title: "Passkeys",
      description: "Register WebAuthn passkeys for passwordless sign-in and step-up verification.",
    },
    {
      href: "/admin/permissions",
      label: "Permissions",
      title: "Admin Permissions",
      description:
        "Inspect any admin's RBAC grants, add time-bounded permissions, or revoke active access.",
    },
    {
      href: "/admin/webhooks",
      label: "Webhooks",
      title: "Unmatched Webhooks",
      description:
        "Inspect invalid-signature, malformed, and unregistered-repository webhook failures. " +
        "Unverified request bodies are never persisted.",
    },
  ] as const;
</script>

<script lang="ts">
  import { assertInvariant } from "$lib/invariant";

  let { current }: { current: (typeof adminSections)[number]["href"] } = $props();

  const currentHref = $derived.by(() => {
    assertInvariant(
      adminSections.some((section) => section.href === current),
      `unknown AdminSubNav section ${String(current)}`,
    );
    return current;
  });
</script>

<nav
  aria-label="Admin sections"
  class="inline-flex flex-wrap items-center gap-1 rounded-control border
         border-border-subtle bg-surface-header p-1"
>
  {#each adminSections as section (section.href)}
    <a
      href={section.href}
      aria-current={currentHref === section.href ? "page" : undefined}
      class="inline-flex items-center min-h-11 sm:min-h-9 rounded-control border border-transparent
             px-3 py-1.5 font-mono text-xs font-medium text-fg-secondary transition-colors
             hover:text-fg-primary aria-[current=page]:border-fg-primary
             aria-[current=page]:bg-surface-elevated aria-[current=page]:font-semibold
             aria-[current=page]:text-fg-primary"
    >
      {section.label}
    </a>
  {/each}
</nav>
