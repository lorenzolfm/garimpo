<script lang="ts">
  import MarkdownScrollRegion from "$lib/components/MarkdownScrollRegion.svelte";
  import {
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

  function alignClass(alignment: TableAlignment | undefined): string {
    if (alignment === "right") {
      return "text-right tabular-nums";
    }
    if (alignment === "center") {
      return "text-center";
    }
    return "text-left";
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
        class="relative text-fg-primary underline underline-offset-2
               hover:decoration-2"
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
      <MarkdownScrollRegion label={block.label}>
        <table class="w-full border-collapse text-xs">
          <caption class="sr-only">{block.label}</caption>
          <thead>
            <tr class="border-b border-border-subtle bg-surface-header/70">
              {#each block.headers as header, colIdx (colIdx)}
                <th
                  scope="col"
                  class={`px-3 py-2 font-mono text-[11px] font-medium text-fg-muted
                          ${alignClass(block.alignments[colIdx])}`}
                >
                  {@render renderInline(header)}
                </th>
              {/each}
            </tr>
          </thead>
          <tbody class="divide-y divide-border-subtle">
            {#each block.rows as row, rowIdx (rowIdx)}
              <tr class="hover:bg-surface-elevated/50">
                {#each row as cell, colIdx (colIdx)}
                  <td class={`px-3 py-2 text-fg-primary ${alignClass(block.alignments[colIdx])}`}>
                    {@render renderInline(cell)}
                  </td>
                {/each}
              </tr>
            {/each}
          </tbody>
        </table>
      </MarkdownScrollRegion>
    {:else if block.type === "code_block"}
      <MarkdownScrollRegion label={block.label}>
        <pre
          class="bg-canvas px-3 py-2.5 font-mono text-[11px] leading-relaxed
                 text-fg-secondary"><code>{block.code}</code></pre>
      </MarkdownScrollRegion>
    {/if}
  {/each}
</div>
