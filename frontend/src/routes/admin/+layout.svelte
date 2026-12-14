<script lang="ts">
  import { page } from "$app/state";
  import { PageHeader } from "$lib/components/ui";
  import type { LayoutProps } from "./$types";

  let { data, children }: LayoutProps = $props();

  const adminSections = [
    { href: "/admin", routeId: "/admin", label: "Overview" },
    { href: "/admin/password", routeId: "/admin/password", label: "Password" },
    { href: "/admin/totp", routeId: "/admin/totp", label: "TOTP 2FA" },
    { href: "/admin/passkeys", routeId: "/admin/passkeys", label: "Passkeys" },
    { href: "/admin/permissions", routeId: "/admin/permissions", label: "Permissions" },
  ] as const;

  const headers: Record<string, { title: string; description: string }> = {
    "/admin": {
      title: "Admin & Crons",
      description:
        "Manage account security settings, inspect permissions, and control background crons.",
    },
    "/admin/password": {
      title: "Change Password",
      description: "Choose a new passphrase of at least 15 characters.",
    },
    "/admin/totp": {
      title: "Two-Factor Authentication (TOTP)",
      description: "Protect password sign-ins and sensitive actions with an authenticator app.",
    },
    "/admin/passkeys": {
      title: "Passkeys",
      description: "Register WebAuthn passkeys for passwordless sign-in and step-up verification.",
    },
    "/admin/permissions": {
      title: "Admin Permissions",
      description:
        "Inspect any admin's RBAC grants, add time-bounded permissions, or revoke active access.",
    },
  };

  const routeId = $derived(page.route.id ?? "/admin");
  const currentHeader = $derived(headers[routeId] ?? headers["/admin"]);
  const showSubNav = $derived(data.admin?.status !== "must_change_password");
</script>

<div class="space-y-6">
  <PageHeader title={currentHeader.title}>
    {currentHeader.description}
    {#snippet status()}
      {#if showSubNav}
        <nav
          aria-label="Admin sections"
          class="inline-flex flex-wrap items-center gap-1 rounded-control border
                 border-border-subtle bg-surface-header p-1"
        >
          {#each adminSections as section (section.href)}
            <a
              href={section.href}
              aria-current={routeId === section.routeId ? "page" : undefined}
              class="rounded-control border border-transparent px-3 py-1.5 font-mono text-xs
                     font-medium text-fg-secondary transition-colors hover:text-fg-primary
                     aria-[current=page]:border-accent/35 aria-[current=page]:bg-accent/15
                     aria-[current=page]:text-accent"
            >
              {section.label}
            </a>
          {/each}
        </nav>
      {/if}
    {/snippet}
  </PageHeader>

  {@render children()}
</div>
