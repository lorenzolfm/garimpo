<script lang="ts">
  import type { Snippet } from "svelte";

  export interface DataTableColumn {
    label: string;
    align?: "left" | "right";
    class?: string;
  }

  export type DataTableDensity = "default" | "compact";

  interface Props {
    caption: string;
    captionVisible?: boolean;
    columns: readonly DataTableColumn[];
    density?: DataTableDensity;
    class?: string;
    children: Snippet;
  }

  let {
    caption,
    captionVisible = false,
    columns,
    density = "default",
    class: className = "",
    children,
  }: Props = $props();

  const wrapperClasses: Record<DataTableDensity, string> = {
    default: "overflow-x-auto rounded-lg border border-zinc-800 bg-zinc-900/40",
    compact: "overflow-x-auto rounded-lg border border-zinc-800",
  };

  const theadClasses: Record<DataTableDensity, string> = {
    default:
      "border-b border-zinc-800 bg-zinc-900/80 " +
      "font-mono text-xs uppercase tracking-wider text-zinc-400",
    compact: "bg-zinc-900/80 font-mono text-[11px] uppercase tracking-wider text-fg-muted",
  };

  const headerCellClasses: Record<DataTableDensity, string> = {
    default: "px-4 py-3",
    compact: "px-4 py-2.5",
  };

  const tbodyClasses: Record<DataTableDensity, string> = {
    default: "divide-y divide-zinc-800/80",
    compact: "divide-y divide-zinc-800 bg-zinc-900/40",
  };
</script>

<div class={[wrapperClasses[density], className]}>
  <table class="w-full text-left text-sm">
    <caption
      class={captionVisible ? "px-4 py-2.5 text-left text-xs font-medium text-zinc-400" : "sr-only"}
    >
      {caption}
    </caption>
    <thead class={theadClasses[density]}>
      <tr>
        {#each columns as column}
          <th
            scope="col"
            class={[
              headerCellClasses[density],
              column.align === "right" && "text-right",
              column.class,
            ]}
          >
            {column.label}
          </th>
        {/each}
      </tr>
    </thead>
    <tbody class={tbodyClasses[density]}>
      {@render children()}
    </tbody>
  </table>
</div>
