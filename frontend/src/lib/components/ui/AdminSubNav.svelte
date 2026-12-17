<script lang="ts">
  const sections = [
    { href: "/admin", label: "Overview" },
    { href: "/admin/password", label: "Password" },
    { href: "/admin/totp", label: "TOTP 2FA" },
    { href: "/admin/passkeys", label: "Passkeys" },
    { href: "/admin/permissions", label: "Permissions" },
  ] as const;

  let { current }: { current: (typeof sections)[number]["href"] } = $props();
</script>

<nav class="flex flex-wrap items-center gap-2 text-xs" aria-label="Admin sections">
  {#each sections as section (section.href)}
    <a
      href={section.href}
      aria-current={current === section.href ? "page" : undefined}
      class="rounded-control border border-border-subtle bg-surface-subtle px-3 py-1.5 font-medium
             text-fg-secondary transition-colors hover:border-border-strong hover:text-fg-primary
             aria-[current=page]:border-accent/50 aria-[current=page]:bg-accent/10
             aria-[current=page]:text-accent-hover"
    >
      {section.label}
    </a>
  {/each}
</nav>
