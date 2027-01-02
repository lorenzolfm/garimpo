<script lang="ts">
  import MarkdownScrollRegion from "$lib/components/MarkdownScrollRegion.svelte";
  import DataTable, {
    type DataTableColumn,
    type DataTableColumns,
  } from "$lib/components/ui/DataTable.svelte";
  import { assertInvariant, assertNever } from "$lib/invariant";
  import {
    inlineText,
    labelRegions,
    parseMarkdown,
    type MarkdownInline,
    type MarkdownStrongChild,
    type TableAlignment,
  } from "$lib/markdown";

  interface Props {
    content: string;
    embedded?: boolean;
    tableCaption?: string;
  }

  let { content, embedded = false, tableCaption }: Props = $props();

  const blocks = $derived(
    labelRegions(parseMarkdown(content), tableCaption?.trim() || "Summary table"),
  );

  function alignClass(alignment: TableAlignment): string {
    switch (alignment) {
      case "right":
        return "text-right tabular-nums";
      case "center":
        return "text-center";
      case "left":
      case null:
        return "text-left";
      default:
        return assertNever(alignment, "TableAlignment");
    }
  }

  function tableColumns(
    headers: readonly [MarkdownInline[], ...MarkdownInline[][]],
    alignments: readonly [TableAlignment, ...TableAlignment[]],
  ): DataTableColumns {
    assertInvariant(
      headers.length === alignments.length,
      "markdown table headers and alignments must have equal length",
    );
    const [firstHeader, ...restHeaders] = headers;
    const toColumn = (header: MarkdownInline[], index: number): DataTableColumn => {
      const alignment = alignments[index];
      assertInvariant(alignment !== undefined, "markdown table alignment index out of bounds");
      return {
        label: inlineText(header) || `Column ${index + 1}`,
        align: alignment ?? "left",
      };
    };
    const columns: DataTableColumns = [
      toColumn(firstHeader, 0),
      ...restHeaders.map((header, i) => toColumn(header, i + 1)),
    ];
    assertInvariant(
      columns.length === headers.length,
      "DataTable columns count must match markdown table headers",
    );
    return columns;
  }

  function tableHeaderAt(
    headers: readonly [MarkdownInline[], ...MarkdownInline[][]],
    index: number,
  ): MarkdownInline[] {
    assertInvariant(
      Number.isInteger(index) && index >= 0 && index < headers.length,
      "markdown table header index out of bounds",
    );
    return headers[index];
  }
</script>

{#snippet renderLeaf(node: MarkdownStrongChild)}
  {#if node.type === "text"}{node.text}{:else}<code
      class="rounded border border-border-subtle bg-canvas px-1.5 py-0.5 font-mono text-[11px]
             text-fg-primary">{node.text}</code
    >{/if}
{/snippet}

{#snippet renderInline(nodes: MarkdownInline[])}
  {#each nodes as node, idx (idx)}
    {#if node.type === "strong"}<strong class="font-semibold text-fg-primary"
        >{#each node.children as child, childIdx (childIdx)}{@render renderLeaf(
            child,
          )}{/each}</strong
      >{:else if node.type === "link"}<a
        href={node.href}
        target="_blank"
        rel="noopener noreferrer"
        class="relative scroll-m-1 rounded-xs text-fg-primary underline underline-offset-2
               hover:decoration-2 focus-visible:outline-offset-0"
        >{#each node.children as child, childIdx (childIdx)}{@render renderLeaf(child)}{/each}<span
          class="sr-only">{" (opens in new tab)"}</span
        ></a
      >{:else}{@render renderLeaf(node)}{/if}
  {/each}
{/snippet}

<div
  class={[
    "text-xs text-fg-secondary",
    embedded
      ? "space-y-2.5"
      : "space-y-3 border-b border-border-subtle bg-surface-subtle px-4 py-3.5",
  ]}
>
  {#each blocks as block, idx (idx)}
    {#if block.type === "heading"}
      {#if embedded}
        {#if block.level <= 2}
          <h4 class="text-xs font-semibold tracking-tight text-fg-primary">
            {@render renderInline(block.children)}
          </h4>
        {:else if block.level === 3}
          <h5 class="font-mono text-[11px] font-medium tracking-wider text-fg-muted uppercase">
            {@render renderInline(block.children)}
          </h5>
        {:else}
          <h6 class="font-mono text-[11px] font-medium tracking-wider text-fg-muted uppercase">
            {@render renderInline(block.children)}
          </h6>
        {/if}
      {:else if block.level <= 2}
        <h2 class="text-sm font-semibold tracking-tight text-fg-primary">
          {@render renderInline(block.children)}
        </h2>
      {:else if block.level === 3}
        <h3 class="text-sm font-semibold tracking-tight text-fg-primary">
          {@render renderInline(block.children)}
        </h3>
      {:else}
        <h4 class="font-mono text-[11px] font-medium tracking-wider text-fg-muted uppercase">
          {@render renderInline(block.children)}
        </h4>
      {/if}
    {:else if block.type === "paragraph"}
      <p class="leading-relaxed text-fg-secondary">{@render renderInline(block.children)}</p>
    {:else if block.type === "list"}
      <ul class="space-y-1.5 pl-4 text-fg-secondary">
        {#each block.items as item, itemIdx (itemIdx)}
          <li class="list-disc leading-relaxed marker:text-fg-muted">
            {@render renderInline(item)}
          </li>
        {/each}
      </ul>
    {:else if block.type === "table"}
      <DataTable
        variant="embedded"
        density="compact"
        preserveHeaderCase={true}
        caption={block.label}
        columns={tableColumns(block.headers, block.alignments)}
        class="rounded-md border border-border-subtle bg-canvas/70"
      >
        {#snippet headerCell(column, colIdx)}
          {@const header = tableHeaderAt(block.headers, colIdx)}
          {@render renderInline(header)}{#if inlineText(header) === ""}<span class="sr-only"
              >{column.label}</span
            >{/if}
        {/snippet}
        {#each block.rows as row, rowIdx (rowIdx)}
          <tr class="hover:bg-surface-elevated/50">
            {#each block.headers as _header, colIdx (colIdx)}
              {@const cell = row[colIdx]}
              <td
                class={`px-4 py-2 text-xs text-fg-primary ${alignClass(block.alignments[colIdx])}`}
              >
                {#if cell}
                  {@render renderInline(cell)}
                {/if}
              </td>
            {/each}
          </tr>
        {/each}
      </DataTable>
    {:else if block.type === "code_block"}
      <MarkdownScrollRegion label={block.label}>
        <pre
          class="bg-canvas px-3 py-2.5 font-mono text-[11px] leading-relaxed
                 text-fg-secondary"><code>{block.code}</code></pre>
      </MarkdownScrollRegion>
    {/if}
  {/each}
</div>
