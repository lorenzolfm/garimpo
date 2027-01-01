import { untrack } from "svelte";
import { LogPages } from "$lib/log-pages";
import type { JobLog, LogGroup, LogLine } from "$lib/run-log";

type PageLineNode = {
  readonly kind: "line";
  readonly line: LogLine;
  readonly index: number;
  readonly depth: number;
};
type PageGroupNode = {
  readonly kind: "group";
  readonly group: LogGroup;
  readonly headerIndex: number | null;
  readonly depth: number;
  readonly children: PageNode[];
};
export type PageNode =
  PageLineNode | PageGroupNode | { readonly kind: "end"; readonly line: LogLine };

export function createLogPageView(
  getLog: () => JobLog | undefined,
  getPinnedPage: () => number | null,
) {
  const pages = $derived(new LogPages(getLog()?.segments ?? []));
  const summary = $derived.by(() => {
    const index = pages;
    void getLog()?.bytes;
    return untrack(() => index.update());
  });
  const pageIndex = $derived(Math.min(getPinnedPage() ?? summary.lastPage, summary.lastPage));
  const tailRevision = $derived(pageIndex === summary.lastPage ? summary.tailRevision : null);
  const lines = $derived.by(() => {
    void tailRevision;
    const index = pages;
    const page = pageIndex;
    return untrack(() => index.read(page));
  });
  const pageNodesRevision = $derived.by(() => {
    const revision = summary.tailRevision;
    return pages.hasGroupSpanningToTail(pageIndex) ? revision : null;
  });
  const pageNodes = $derived.by<PageNode[]>(() => {
    void pageNodesRevision;
    const roots: PageNode[] = [];
    const stack: PageGroupNode[] = [];
    const pushNode = (node: PageNode) => {
      const parent = stack.at(-1);
      if (parent !== undefined) {
        parent.children.push(node);
      } else {
        roots.push(node);
      }
    };
    const pushGroup = (group: LogGroup, headerIndex: number | null) => {
      const node: PageGroupNode = {
        kind: "group",
        group,
        headerIndex,
        depth: stack.length,
        children: [],
      };
      pushNode(node);
      stack.push(node);
    };
    for (const group of pages.startGroups(pageIndex)) {
      pushGroup(group, null);
    }
    for (let i = 0; i < lines.length; i += 1) {
      const line = lines[i];
      while (stack.length > 0 && stack[stack.length - 1].group.endLine < line.number) {
        stack.pop();
      }
      const group = pages.group(`group-${line.number}`);
      if (group !== undefined) {
        pushGroup(group, i);
      } else if (pages.isGroupEnd(line.number)) {
        pushNode({ kind: "end", line });
      } else {
        pushNode({ kind: "line", line, index: i, depth: stack.length });
      }
    }
    return roots;
  });

  return {
    get pages() {
      return pages;
    },
    get summary() {
      return summary;
    },
    get pageIndex() {
      return pageIndex;
    },
    get lines() {
      return lines;
    },
    get pageNodes() {
      return pageNodes;
    },
  };
}
