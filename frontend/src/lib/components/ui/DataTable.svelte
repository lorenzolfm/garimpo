<script lang="ts">
  import type { Snippet } from "svelte";

  export type DataTableAlign = "left" | "right";

  export interface DataTableColumn {
    label: string;
    align?: DataTableAlign;
    class?: string;
  }

  export type DataTableColumns = readonly [DataTableColumn, ...DataTableColumn[]];

  export type DataTableDensity = "default" | "compact";

  interface DataTableDensityStyle {
    readonly wrapper: string;
    readonly thead: string;
    readonly headerCell: string;
    readonly tbody: string;
  }

  interface Props {
    caption: string;
    captionVisible?: boolean;
    columns: DataTableColumns;
    density?: DataTableDensity;
    class?: string;
    children: Snippet;
  }

  const COLUMNS_MAX = 32;

  let {
    caption,
    captionVisible = false,
    columns,
    density = "default",
    class: className = "",
    children,
  }: Props = $props();

  const densityStyles: Record<DataTableDensity, DataTableDensityStyle> = {
    default: {
      wrapper: "overflow-x-auto rounded-card border border-border-subtle bg-surface",
      thead:
        "border-b border-border-subtle bg-surface-elevated/60 " +
        "font-mono text-xs uppercase tracking-wider text-fg-muted",
      headerCell: "px-4 py-3",
      tbody: "divide-y divide-border-subtle",
    },
    compact: {
      wrapper: "overflow-x-auto rounded-card border border-border-subtle bg-surface",
      thead:
        "border-b border-border-subtle bg-surface-elevated/60 " +
        "font-mono text-[11px] uppercase tracking-wider text-fg-muted",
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
      resolveAlignClass(column.align);
    }
  }

  const style = $derived.by(() => {
    validateTableProps(caption, columns);
    return resolveDensityStyle(density);
  });
</script>

<div class={[style.wrapper, className]}>
  <table class="w-full text-left text-sm">
    <caption
      class={captionVisible
        ? "border-b border-border-subtle bg-surface-elevated/60 px-4 py-2.5 text-left text-xs " +
          "font-medium text-fg-secondary"
        : "sr-only"}
    >
      {caption}
    </caption>
    <thead class={style.thead}>
      <tr>
        {#each columns as column}
          <th scope="col" class={[style.headerCell, resolveAlignClass(column.align), column.class]}>
            {column.label}
          </th>
        {/each}
      </tr>
    </thead>
    <tbody class={style.tbody}>
      {@render children()}
    </tbody>
  </table>
</div>
