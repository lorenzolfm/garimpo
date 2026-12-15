<script lang="ts">
  import { parseMarkdown, type MarkdownInline, type MarkdownStrongChild } from "$lib/markdown";

  interface Props {
    content: string;
  }

  let { content }: Props = $props();

  const blocks = $derived(parseMarkdown(content));
</script>

{#snippet renderLeaf(node: MarkdownStrongChild)}
  {#if node.type === "text"}{node.text}{:else}<code
      class="rounded border border-zinc-800 bg-zinc-950/80 px-1.5 py-0.5 font-mono text-[11px]
             text-zinc-200">{node.text}</code
    >{/if}
{/snippet}

{#snippet renderInline(nodes: MarkdownInline[])}
  {#each nodes as node, idx (idx)}
    {#if node.type === "strong"}<strong class="font-semibold text-zinc-100"
        >{#each node.children as child, childIdx (childIdx)}{@render renderLeaf(
            child,
          )}{/each}</strong
      >{:else}{@render renderLeaf(node)}{/if}
  {/each}
{/snippet}

<div class="space-y-3 border-b border-zinc-800 bg-zinc-900/25 px-4 py-3.5 text-xs text-zinc-300">
  {#each blocks as block, idx (idx)}
    {#if block.type === "heading"}
      {#if block.level <= 2}
        <h2 class="text-sm font-semibold tracking-tight text-zinc-100">
          {@render renderInline(block.children)}
        </h2>
      {:else if block.level === 3}
        <h3 class="text-sm font-semibold tracking-tight text-zinc-100">
          {@render renderInline(block.children)}
        </h3>
      {:else}
        <h4 class="font-mono text-[11px] font-medium tracking-wider text-zinc-400 uppercase">
          {@render renderInline(block.children)}
        </h4>
      {/if}
    {:else if block.type === "paragraph"}
      <p class="leading-relaxed text-zinc-300">{@render renderInline(block.children)}</p>
    {:else if block.type === "list"}
      <ul class="space-y-1.5 pl-4 text-zinc-300">
        {#each block.items as item, itemIdx (itemIdx)}
          <li class="list-disc leading-relaxed marker:text-fg-muted">
            {@render renderInline(item)}
          </li>
        {/each}
      </ul>
    {:else if block.type === "code_block"}
      <pre
        class="overflow-x-auto rounded-md border border-zinc-800 bg-zinc-950 px-3 py-2.5 font-mono
               text-[11px] leading-relaxed text-zinc-300"><code>{block.code}</code></pre>
    {/if}
  {/each}
</div>
