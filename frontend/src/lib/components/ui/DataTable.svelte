<script lang="ts">
  import type { Snippet } from "svelte";
  import SurfaceCard from "./SurfaceCard.svelte";

  export type DataTableAlign = "left" | "right";
  export type DataTableVariant = "card" | "embedded";

  export interface DataTableColumn {
    label: string;
    align?: DataTableAlign;
    class?: string;
    title?: string;
  }

  export type DataTableColumns = readonly [DataTableColumn, ...DataTableColumn[]];

  export type DataTableDensity = "default" | "compact";

  interface DataTableDensityStyle {
    readonly thead: string;
    readonly headerCell: string;
    readonly tbody: string;
  }

  interface Props {
    caption: string;
    captionVisible?: boolean;
    columns: DataTableColumns;
    density?: DataTableDensity;
    variant?: DataTableVariant;
    class?: string;
    header?: Snippet;
    children: Snippet;
  }

  const COLUMNS_MAX = 32;

  let {
    caption,
    captionVisible = false,
    columns,
    density = "default",
    variant = "card",
    class: className = "",
    header,
    children,
  }: Props = $props();

  const densityStyles: Record<DataTableDensity, DataTableDensityStyle> = {
    default: {
      thead:
        "border-b border-border-subtle bg-surface-header/70 font-mono text-[11px] font-medium " +
        "uppercase tracking-wider text-fg-muted",
      headerCell: "px-4 py-3",
      tbody: "divide-y divide-border-subtle",
    },
    compact: {
      thead:
        "border-b border-border-subtle bg-surface-header/70 font-mono text-[11px] font-medium " +
        "uppercase tracking-wider text-fg-muted",
      headerCell: "px-4 py-2.5",
      tbody: "divide-y divide-border-subtle",
    },
  };

  const alignClasses: Record<DataTableAlign, string> = {
    left: "",
    right: "text-right",
  };

  function resolveDensityStyle(value: DataTableDensity): DataTableDensityStyle {
    const style = densityStyles[value];
    if (style === undefined) {
      throw new Error(`Invariant violation: unknown DataTableDensity ${String(value)}`);
    }
    return style;
  }

  function assertNeverVariant(value: never): never {
    throw new Error(`Invariant violation: unknown DataTableVariant ${String(value)}`);
  }

  function resolveVariant(value: DataTableVariant): DataTableVariant {
    switch (value) {
      case "card":
      case "embedded":
        return value;
      default:
        return assertNeverVariant(value);
    }
  }

  function resolveAlignClass(align: DataTableAlign | undefined): string {
    const resolved = align ?? "left";
    const alignClass = alignClasses[resolved];
    if (alignClass === undefined) {
      throw new Error(`Invariant violation: unknown DataTableAlign ${String(align)}`);
    }
    return alignClass;
  }

  function validateTableProps(
    tableCaption: string,
    tableColumns: readonly DataTableColumn[],
  ): void {
    if (tableCaption.trim().length === 0) {
      throw new Error("Invariant violation: DataTable caption must be non-empty");
    }
    if (tableColumns.length === 0) {
      throw new Error("Invariant violation: DataTable requires at least one column");
    }
    if (tableColumns.length > COLUMNS_MAX) {
      throw new Error(
        `Invariant violation: DataTable column count ${tableColumns.length} exceeds ${COLUMNS_MAX}`,
      );
    }
    for (const column of tableColumns) {
      if (column.label.trim().length === 0) {
        throw new Error("Invariant violation: DataTable column label must be non-empty");
      }
      if (column.title !== undefined && column.title.trim().length === 0) {
        throw new Error(
          "Invariant violation: DataTable column title must be non-empty when provided",
        );
      }
      resolveAlignClass(column.align);
    }
  }

  const containerClass = $derived(className ? `overflow-hidden ${className}` : "overflow-hidden");

  const resolved = $derived.by(() => {
    validateTableProps(caption, columns);
    return {
      style: resolveDensityStyle(density),
      variant: resolveVariant(variant),
    };
  });
</script>

{#snippet tableContent()}
  {#if header}
    {@render header()}
  {/if}
  <div class="overflow-x-auto">
    <table class="w-full border-collapse text-left text-sm">
      <caption
        class={captionVisible
          ? "border-b border-border-subtle bg-surface-header/50 px-4 py-2.5 text-left text-xs " +
            "font-medium text-fg-secondary"
          : "sr-only"}
      >
        {caption}
      </caption>
      <thead class={resolved.style.thead}>
        <tr>
          {#each columns as column}
            <th
              scope="col"
              title={column.title}
              class={[resolved.style.headerCell, resolveAlignClass(column.align), column.class]}
            >
              {column.label}
            </th>
          {/each}
        </tr>
      </thead>
      <tbody class={resolved.style.tbody}>
        {@render children()}
      </tbody>
    </table>
  </div>
{/snippet}

{#if resolved.variant === "embedded"}
  <div class={containerClass}>
    {@render tableContent()}
  </div>
{:else}
  <SurfaceCard as="div" padding="none" class={containerClass}>
    {@render tableContent()}
  </SurfaceCard>
{/if}
