<script lang="ts">
  import { enhance } from "$app/forms";
  import { invalidate } from "$app/navigation";
  import RelativeTime from "$lib/components/RelativeTime.svelte";
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import CopyButton from "$lib/components/ui/CopyButton.svelte";
  import HiddenInput from "$lib/components/ui/HiddenInput.svelte";
  import SectionHeading from "$lib/components/ui/SectionHeading.svelte";
  import SegmentedToggle from "$lib/components/ui/SegmentedToggle.svelte";
  import SelectInput from "$lib/components/ui/SelectInput.svelte";
  import StatusBadge from "$lib/components/ui/StatusBadge.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import TextareaInput from "$lib/components/ui/TextareaInput.svelte";
  import { failureText, isOpen } from "$lib/analyses";
  import {
    BOARD_HEADER,
    CHECK_LABELS,
    DESIGN_VIEWPORTS,
    PAGE_BOARD,
    SCREEN_GAP,
    arrange,
    boardsOf,
    fit,
    moveBy,
    parseArrangement,
    pinchCamera,
    regionBetween,
    revisionBlocker,
    revisionNews,
    sideBySide,
    sketchDocument,
    versionTitle,
    zoomAt,
    type Camera,
    type DesignRegionView,
    type DesignVersionView,
    type DesignView,
    type DesignViewportName,
    type PlacedBoard,
    type Point,
  } from "$lib/design-canvas";
  import { PROSE_MAX_LENGTH, labelOf } from "$lib/loops";
  import { onMount, tick, untrack } from "svelte";

  interface Props {
    suggestionId: string;
    design: DesignView;
    isNew: boolean;
    picked: string | null;
    onpick: (version: DesignVersionView) => void;
  }

  type Tool = "move" | "comment";
  type Drag =
    | { kind: "pan"; pointer: number; from: Point; start: Point }
    | {
        kind: "board";
        pointer: number;
        from: Point;
        start: Point;
        id: string;
        movedBefore: Record<string, Point>;
      }
    | {
        kind: "region";
        pointer: number;
        from: Point;
        id: string;
        viewport: DesignViewportName;
        screen: HTMLElement;
      };

  interface Pin {
    boardId: string;
    commentId: string;
    label: string;
  }

  const REFRESH_EVERY_MS = 10_000;
  const ZOOM_STEP = 1.25;
  const KEY_STEP = 40;
  const KEY_STRIDE = 400;
  const VIEWPORT_IDS = DESIGN_VIEWPORTS.map(({ value, label }) => ({ id: value, label }));
  const TOOLS = [
    { value: "move", label: "Move" },
    { value: "comment", label: "Comment" },
  ] as const;

  let { suggestionId, design, isNew, picked, onpick }: Props = $props();

  const commentInputId = $props.id();
  let tool = $state<Tool>("move");
  let selectedId = $state(untrack(() => picked ?? design.versions[0]?.publicId ?? PAGE_BOARD));
  let pair = $state<[string, string] | null>(null);
  let moved = $state<Record<string, Point>>({});
  let camera = $state<Camera>({ x: 24, y: 24, scale: 0.15 });
  let view = $state({ width: 0, height: 0 });
  let drag = $state.raw<Drag | null>(null);
  let viewport = $state<DesignViewportName>("desktop");
  let region = $state<DesignRegionView | null>(null);
  let hoveredCommentId = $state<string | null>(null);
  let activeCommentId = $state<string | null>(null);
  let comment = $state("");
  let commentBox = $state<HTMLTextAreaElement>();
  let pending = $state<"comment" | "uncomment" | "revise" | null>(null);

  const boards = $derived(boardsOf(design));
  const selected = $derived(boards.find((board) => board.id === selectedId) ?? boards[0]);
  const compared = $derived(
    pair === null
      ? []
      : pair.flatMap((id) => boards.filter((board) => board.id === id)).slice(0, 2),
  );
  const placed = $derived(compared.length === 2 ? sideBySide(compared) : arrange(boards, moved));
  const marked = $derived(isNew ? picked : design.chosenVersion);
  const news = $derived(revisionNews(design));
  const isRevising = $derived(design.revision !== null && isOpen(design.revision.state));
  const storageKey = $derived(`garimpo:design:${suggestionId}`);
  const link = "text-fg-primary underline underline-offset-2 hover:decoration-2";

  onMount(() => {
    try {
      moved = parseArrangement(localStorage.getItem(storageKey));
    } catch {
      moved = {};
    }
    camera = fit(placed, view);
  });

  $effect(() => {
    if (!isRevising) {
      return;
    }
    const timer = setInterval(() => {
      if (document.visibilityState === "visible") {
        void invalidate("garimpo:suggestion");
      }
    }, REFRESH_EVERY_MS);
    return () => clearInterval(timer);
  });

  let lastPicked = untrack(() => picked);
  $effect(() => {
    const isHidden = view.width === 0 || view.height === 0;
    if (isHidden || picked === lastPicked) {
      return;
    }
    lastPicked = picked;
    untrack(() => {
      if (picked === null || picked === selected.id) {
        return;
      }
      select(picked);
      const board = placed.find(({ id }) => id === picked);
      if (board !== undefined) {
        revealFocused(board);
      }
    });
  });

  function remember() {
    try {
      localStorage.setItem(storageKey, JSON.stringify(moved));
    } catch {
      return;
    }
  }

  function select(id: string) {
    if (id === selected.id) {
      return;
    }
    if (pair !== null && !pair.includes(id)) {
      pair = null;
    }
    selectedId = id;
    region = null;
    activeCommentId = null;
    hoveredCommentId = null;
  }

  function show(id: string) {
    select(id);
    camera = fit(
      placed.filter((board) => board.id === id),
      view,
    );
  }

  function isCommentHighlighted(id: string): boolean {
    return hoveredCommentId === id || activeCommentId === id;
  }

  function leaveComment(id: string) {
    if (hoveredCommentId === id) {
      hoveredCommentId = null;
    }
  }

  function focusComment(boardId: string, commentId: string) {
    select(boardId);
    activeCommentId = commentId;
    void tick().then(() => {
      document.getElementById(`comment-${commentId}`)?.scrollIntoView({ block: "nearest" });
    });
  }

  function revealFocused(board: PlacedBoard) {
    const x = camera.x + (board.x + board.width / 2) * camera.scale;
    const y = camera.y + (board.y + BOARD_HEADER) * camera.scale;
    if (x < 0 || y < 0 || x > view.width || y > view.height) {
      camera = fit([board], view);
    }
  }

  function zoom(factor: number) {
    camera = zoomAt(camera, { x: view.width / 2, y: view.height / 2 }, factor);
  }

  function compareWith(id: string) {
    pair = id === "" ? null : [selected.id, id];
    camera = fit(placed, view);
  }

  function resetArrangement() {
    moved = {};
    pair = null;
    remember();
    camera = fit(placed, view);
  }

  function move(board: PlacedBoard, delta: Point, scale: number) {
    moved = { ...moved, [board.id]: moveBy(board, delta, scale) };
  }

  function onBoardKey(event: KeyboardEvent, board: PlacedBoard) {
    const step = event.shiftKey ? KEY_STRIDE : KEY_STEP;
    const arrows: Record<string, Point> = {
      ArrowLeft: { x: -step, y: 0 },
      ArrowRight: { x: step, y: 0 },
      ArrowUp: { x: 0, y: -step },
      ArrowDown: { x: 0, y: step },
    };
    if (event.ctrlKey || event.metaKey || event.altKey) {
      return;
    }
    const arrow = arrows[event.key];
    if (arrow !== undefined && pair === null) {
      move(board, arrow, 1);
      remember();
    } else if (event.key === "+" || event.key === "=") {
      zoom(ZOOM_STEP);
    } else if (event.key === "-") {
      zoom(1 / ZOOM_STEP);
    } else if (event.key === "0") {
      camera = fit(placed, view);
    } else {
      return;
    }
    event.preventDefault();
  }

  function regionOf(drag: Drag & { kind: "region" }, event: PointerEvent) {
    const box = drag.screen.getBoundingClientRect();
    const inside = (point: Point) => ({ x: point.x - box.left, y: point.y - box.top });
    const to = inside({ x: event.clientX, y: event.clientY });
    return regionBetween(inside(drag.from), to, box);
  }

  function gestures(canvas: HTMLElement) {
    const touches = new Map<number, Point>();
    let pinch: [Point, Point] | null = null;

    const touchPair = (): [Point, Point] | null => {
      const points = [...touches.values()];
      return points.length >= 2 ? [points[0], points[1]] : null;
    };

    const cancelDrag = () => {
      if (drag?.kind === "region") {
        region = null;
      } else if (drag?.kind === "board") {
        moved = drag.movedBefore;
      }
      drag = null;
    };

    const down = (event: PointerEvent) => {
      const target = event.target instanceof Element ? event.target : null;
      if (target?.closest("[data-pin]")) {
        return;
      }
      if (event.pointerType === "touch") {
        if (touches.size >= 2 && !touches.has(event.pointerId)) {
          return;
        }
        touches.set(event.pointerId, { x: event.clientX, y: event.clientY });
        canvas.setPointerCapture(event.pointerId);
        if (touches.size === 2) {
          cancelDrag();
          pinch = touchPair();
          return;
        }
      } else if (!event.isPrimary || (event.button !== 0 && event.button !== 1)) {
        return;
      }
      if (drag !== null || pinch !== null) {
        return;
      }
      const screen = target?.closest<HTMLElement>("[data-screen]") ?? null;
      const id = target?.closest<HTMLElement>("[data-board]")?.dataset.board;
      const board = placed.find((candidate) => candidate.id === id);
      const from = { x: event.clientX, y: event.clientY };
      const pointer = event.pointerId;
      if (board !== undefined && event.button === 0) {
        select(board.id);
        const shown = DESIGN_VIEWPORTS.find(({ value }) => value === screen?.dataset.screen);
        if (isNew && tool === "comment" && screen !== null && shown !== undefined) {
          viewport = shown.value;
          region = null;
          drag = { kind: "region", pointer, from, id: board.id, viewport, screen };
        } else if (pair === null) {
          const start = { x: board.x, y: board.y };
          drag = { kind: "board", pointer, from, start, id: board.id, movedBefore: moved };
        }
      }
      drag ??= { kind: "pan", pointer, from, start: { x: camera.x, y: camera.y } };
      canvas.setPointerCapture(pointer);
      if (event.button === 1) {
        event.preventDefault();
      }
    };
    const moving = (event: PointerEvent) => {
      if (event.pointerType === "touch" && touches.has(event.pointerId)) {
        touches.set(event.pointerId, { x: event.clientX, y: event.clientY });
        if (pinch !== null) {
          const next = touchPair();
          if (next !== null) {
            const box = canvas.getBoundingClientRect();
            camera = pinchCamera(camera, pinch, next, { x: box.left, y: box.top });
            pinch = next;
          }
          return;
        }
      }
      if (drag === null || event.pointerId !== drag.pointer) {
        return;
      }
      if (drag.kind === "region") {
        region = regionOf(drag, event);
        return;
      }
      const delta = { x: event.clientX - drag.from.x, y: event.clientY - drag.from.y };
      if (drag.kind === "pan") {
        camera = { ...camera, x: drag.start.x + delta.x, y: drag.start.y + delta.y };
      } else if (delta.x !== 0 || delta.y !== 0) {
        moved = { ...moved, [drag.id]: moveBy(drag.start, delta, camera.scale) };
      }
    };
    const up = (event: PointerEvent) => {
      if (event.pointerType === "touch") {
        touches.delete(event.pointerId);
        if (touches.size < 2) {
          pinch = null;
        }
      }
      if (drag === null || event.pointerId !== drag.pointer) {
        return;
      }
      const { kind } = drag;
      drag = null;
      if (kind === "board") {
        remember();
      } else if (kind === "region" && event.type === "pointerup") {
        void tick().then(() => commentBox?.focus({ preventScroll: true }));
      }
    };
    const wheel = (event: WheelEvent) => {
      if (!event.ctrlKey && !event.metaKey) {
        return;
      }
      event.preventDefault();
      const box = canvas.getBoundingClientRect();
      const at = { x: event.clientX - box.left, y: event.clientY - box.top };
      camera = zoomAt(camera, at, Math.exp(-event.deltaY / 200));
    };
    canvas.addEventListener("pointerdown", down);
    canvas.addEventListener("pointermove", moving);
    canvas.addEventListener("pointerup", up);
    canvas.addEventListener("pointercancel", up);
    canvas.addEventListener("wheel", wheel, { passive: false });
    return () => {
      canvas.removeEventListener("pointerdown", down);
      canvas.removeEventListener("pointermove", moving);
      canvas.removeEventListener("pointerup", up);
      canvas.removeEventListener("pointercancel", up);
      canvas.removeEventListener("wheel", wheel);
    };
  }

  function submitting(action: "comment" | "uncomment" | "revise") {
    return () => {
      pending = action;
      return async ({
        result,
        update,
      }: {
        result: { type: string };
        update: (options: { reset: boolean }) => Promise<void>;
      }) => {
        try {
          await update({ reset: false });
          if (action === "comment" && result.type === "success") {
            comment = "";
            region = null;
          }
        } finally {
          pending = null;
        }
      };
    };
  }

  function boxStyle(box: DesignRegionView): string {
    return (
      `left:${box.left / 10}%;top:${box.top / 10}%;` +
      `width:${box.width / 10}%;height:${box.height / 10}%`
    );
  }
</script>

{#snippet regionBox(box: DesignRegionView, pin: Pin | null)}
  {@const highlighted = pin !== null && isCommentHighlighted(pin.commentId)}
  <div
    class={[
      "pointer-events-none absolute border-fg-primary outline outline-canvas",
      pin === null ? "border-dashed" : "border-solid",
      highlighted ? "bg-fg-primary/30" : "bg-fg-primary/15",
    ]}
    style={boxStyle(box)}
    style:border-width={highlighted ? "calc(3px * var(--unit))" : "calc(2px * var(--unit))"}
    style:outline-width="calc(1px * var(--unit))"
  >
    {#if pin !== null}
      {@const { boardId, commentId, label } = pin}
      <Button
        variant="plain"
        data-pin={commentId}
        aria-label={`Show comment ${label}`}
        aria-pressed={activeCommentId === commentId}
        class={[
          "pointer-events-auto absolute top-0 left-0 origin-top-left rounded-sm px-1.5 font-mono",
          "text-xs font-semibold text-canvas",
          highlighted ? "bg-fg-primary ring-2 ring-canvas" : "bg-fg-primary hover:bg-fg-secondary",
        ]}
        style="transform: scale(var(--unit))"
        onclick={() => focusComment(boardId, commentId)}
        onmouseenter={() => (hoveredCommentId = commentId)}
        onmouseleave={() => leaveComment(commentId)}
        onfocus={() => (hoveredCommentId = commentId)}
        onblur={() => leaveComment(commentId)}
      >
        {label}
      </Button>
    {/if}
  </div>
{/snippet}

<section
  aria-labelledby="canvas"
  class="space-y-4 xl:relative xl:left-1/2 xl:w-[min(100vw-4rem,110rem)] xl:-translate-x-1/2"
>
  <SectionHeading id="canvas" title="Design" />
  <p class="text-sm text-fg-secondary wrap-anywhere">
    <a class={link} href={design.pageUrl} rel="noreferrer">{design.pageUrl}</a>
    as it was <RelativeTime iso={design.capturedAt} />, and what the agent drew.
  </p>

  {#if isNew && news !== null}
    {@const revised = versionTitle(news.revised).toLowerCase()}
    {#if news.state === "queued"}
      <AlertBanner tone="status">
        The revision of {revised} waits for an analyst runner with a browser.
      </AlertBanner>
    {:else if isRevising}
      <AlertBanner tone="status">
        The agent is revising {revised}. This page refreshes by itself.
      </AlertBanner>
    {:else if news.result !== null}
      {@const result = news.result}
      <AlertBanner tone="ok">
        {versionTitle(result)} is ready.
        {#snippet action()}
          <Button variant="secondary" size="sm" onclick={() => show(result.publicId)}>
            Show it
          </Button>
        {/snippet}
      </AlertBanner>
    {:else}
      <AlertBanner tone="warning">
        The revision of {revised} brought no new version{design.revision?.lastFailure
          ? `: ${failureText(design.revision.lastFailure)}`
          : ""}. You can ask again.
      </AlertBanner>
    {/if}
  {/if}

  <div class="flex flex-wrap items-end gap-3">
    {#if isNew}
      <SegmentedToggle label="Tool" hideLabel options={TOOLS} bind:value={tool} />
    {/if}
    <div class="flex flex-wrap items-center gap-1.5" role="group" aria-label="Boards">
      {#each boards as board (board.id)}
        {@const isSelected = board.id === selected.id}
        <Button
          variant="plain"
          aria-pressed={isSelected}
          class={[
            "rounded-control border px-2.5 py-1.5 text-xs font-medium",
            isSelected
              ? "border-fg-primary bg-surface-elevated text-fg-primary"
              : "border-border-control bg-surface-subtle text-fg-secondary " +
                "hover:border-fg-secondary hover:bg-surface-elevated hover:text-fg-primary",
          ]}
          onclick={() => show(board.id)}
        >
          {board.title}{board.id === marked ? " · picked" : ""}
        </Button>
      {/each}
    </div>
    <div class="flex items-center gap-1" role="group" aria-label="Zoom">
      <Button variant="secondary" size="sm" aria-label="Zoom out" onclick={() => zoom(0.8)}>
        −
      </Button>
      <span class="w-12 text-center font-mono text-xs text-fg-secondary">
        {Math.round(camera.scale * 100)}%
      </span>
      <Button variant="secondary" size="sm" aria-label="Zoom in" onclick={() => zoom(ZOOM_STEP)}>
        +
      </Button>
      <Button variant="secondary" size="sm" onclick={() => (camera = fit(placed, view))}>
        Fit
      </Button>
    </div>
    <Button variant="secondary" size="sm" onclick={resetArrangement}>Tidy up</Button>
    <SelectInput
      label="Compare with"
      size="sm"
      bind:value={() => pair?.find((id) => id !== selected.id) ?? "", (id) => compareWith(id)}
    >
      <option value="">Nothing</option>
      {#each boards.filter((board) => board.id !== selected.id) as board (board.id)}
        <option value={board.id}>{board.title}</option>
      {/each}
    </SelectInput>
  </div>

  {#if compared.length === 2}
    <AlertBanner tone="status">
      Comparing <strong class="font-medium text-fg-primary">{compared[0].title}</strong> with
      <strong class="font-medium text-fg-primary">{compared[1].title}</strong> · Frame dragging is
      locked
      {#snippet action()}
        <Button variant="secondary" size="sm" onclick={() => compareWith("")}>Exit compare</Button>
      {/snippet}
    </AlertBanner>
  {/if}

  <div class="grid gap-4 xl:grid-cols-[minmax(0,1fr)_22rem]">
    <div class="min-w-0 space-y-2">
      <div
        role="group"
        aria-label="Canvas"
        aria-describedby="canvas-help"
        class={[
          "relative h-[70vh] min-h-96 touch-none overflow-clip rounded-card border select-none",
          "border-border-default bg-canvas",
          tool === "comment" && isNew ? "cursor-crosshair" : "cursor-grab",
        ]}
        bind:clientWidth={view.width}
        bind:clientHeight={view.height}
        {@attach gestures}
      >
        <div
          class="absolute top-0 left-0 origin-top-left"
          style:transform={`translate(${camera.x}px, ${camera.y}px) scale(${camera.scale})`}
          style:--unit={1 / camera.scale}
        >
          {#each placed as board (board.id)}
            {@const isSelected = board.id === selected.id}
            <div
              data-board={board.id}
              class="absolute"
              style:left={`${board.x}px`}
              style:top={`${board.y}px`}
              style:width={`${board.width}px`}
              style:height={`${board.height}px`}
            >
              <div
                class="absolute left-0 origin-bottom-left pb-1"
                style:bottom={`${board.height - BOARD_HEADER}px`}
                style:transform="scale(var(--unit))"
                style:max-width={`${Math.max(96, board.width * camera.scale)}px`}
              >
                <Button
                  variant="plain"
                  aria-pressed={isSelected}
                  class={[
                    "block max-w-full truncate rounded-control px-2 py-1 text-xs font-medium",
                    isSelected
                      ? "bg-fg-primary text-canvas"
                      : "bg-surface-elevated text-fg-primary hover:underline",
                  ]}
                  onclick={() => select(board.id)}
                  onfocus={() => revealFocused(board)}
                  onkeydown={(event: KeyboardEvent) => onBoardKey(event, board)}
                >
                  {board.title}{board.id === marked ? " · picked" : ""}
                </Button>
              </div>
              <div
                class="absolute inset-x-0 bottom-0 flex items-start"
                style:top={`${BOARD_HEADER}px`}
                style:gap={`${SCREEN_GAP}px`}
              >
                {#each board.screens as screen (screen.publicId)}
                  {@const label = labelOf(VIEWPORT_IDS, screen.viewport)}
                  <div
                    data-screen={screen.viewport}
                    class={[
                      "relative shrink-0 bg-fg-primary",
                      isSelected ? "outline-fg-primary" : "outline-border-strong",
                    ]}
                    style:width={`${screen.width}px`}
                    style:height={`${screen.height}px`}
                    style:outline-style="solid"
                    style:outline-width="calc(2px * var(--unit))"
                  >
                    {#if board.version === null}
                      <img
                        src={`/suggestions/${suggestionId}/screens/${screen.publicId}`}
                        alt={`${label} screenshot of the page now`}
                        width={screen.width}
                        height={screen.height}
                        draggable="false"
                        class="pointer-events-none block"
                      />
                    {:else}
                      <iframe
                        title={`${board.title}, ${label}`}
                        sandbox=""
                        srcdoc={sketchDocument(board.version)}
                        width={screen.width}
                        height={screen.height}
                        tabindex="-1"
                        inert
                        class="pointer-events-none block border-0"
                      ></iframe>
                    {/if}
                    {#each board.comments as note, index (note.publicId)}
                      {#if note.region !== null && note.viewport === screen.viewport}
                        {@render regionBox(note.region, {
                          boardId: board.id,
                          commentId: note.publicId,
                          label: String(index + 1),
                        })}
                      {/if}
                    {/each}
                    {#if isSelected && region !== null && viewport === screen.viewport}
                      {@render regionBox(region, null)}
                    {/if}
                  </div>
                {/each}
              </div>
            </div>
          {/each}
        </div>
      </div>
      <p id="canvas-help" class="text-xs text-fg-secondary">
        Scroll to move the page. Hold Ctrl or ⌘ while you scroll to zoom, or pinch with two fingers.
        Drag the background to pan. Drag a frame to move it, or focus its title and use the arrow
        keys, + and −. With Comment, drag over a part of a screen to mark it.
      </p>
    </div>

    <SurfaceCard as="aside" padding="sm" ariaLabelledby="frame" class="space-y-5">
      <div class="space-y-2" aria-live="polite">
        <SectionHeading id="frame" title={selected.title} level="h3" />
        {#if selected.version !== null}
          {@const version = selected.version}
          <div class="flex flex-wrap gap-2">
            <StatusBadge
              tone={version.accessible ? "ok" : "error"}
              label={version.accessible ? "Passes the checks" : "Fails the checks"}
              size="sm"
              live={false}
            />
            {#each version.improves as goal (goal)}
              <StatusBadge tone="neutral" label={goal} size="sm" live={false} />
            {/each}
          </div>
          <p class="text-sm whitespace-pre-wrap wrap-anywhere">{version.rationale}</p>
          {#if version.revisesNumber !== null}
            <p class="text-xs text-fg-secondary">
              Revises version {version.revisesNumber}, <RelativeTime iso={version.createdAt} />
            </p>
          {/if}
        {:else}
          <p class="text-sm text-fg-secondary">
            Comments here go into every revision, whichever version it starts from.
          </p>
        {/if}
      </div>

      {#if selected.version !== null}
        <div class="space-y-2">
          <h4 class="text-sm font-semibold">Accessibility</h4>
          {#if selected.version.findings.length === 0}
            <p class="text-sm text-fg-secondary">
              Contrast, labels and focus order pass at both sizes.
            </p>
          {:else}
            <ul class="space-y-2 text-sm">
              {#each selected.version.findings as finding}
                <li class="wrap-anywhere">
                  <span
                    class={[
                      "font-medium",
                      finding.blocks ? "text-status-error-text" : "text-status-warning-text",
                    ]}
                  >
                    {CHECK_LABELS[finding.check]}{finding.blocks ? "" : " (look yourself)"}:
                  </span>
                  <code class="font-mono text-xs">{finding.element}</code>
                  {finding.detail}, on {finding.viewport}.
                </li>
              {/each}
            </ul>
          {/if}
        </div>
      {/if}

      <div class="space-y-3">
        <h4 class="text-sm font-semibold">Comments</h4>
        {#if selected.comments.length === 0}
          <p class="text-sm text-fg-secondary">None yet.</p>
        {:else}
          <ol class="space-y-3">
            {#each selected.comments as note, index (note.publicId)}
              {@const highlighted = isCommentHighlighted(note.publicId)}
              <li
                id={`comment-${note.publicId}`}
                data-comment={note.publicId}
                class={[
                  "space-y-1 rounded-control border p-3 transition-colors",
                  highlighted
                    ? "border-fg-primary bg-surface-elevated"
                    : "border-border-subtle hover:border-border-strong",
                ]}
                onmouseenter={() => (hoveredCommentId = note.publicId)}
                onmouseleave={() => leaveComment(note.publicId)}
              >
                <Button
                  variant="plain"
                  aria-pressed={activeCommentId === note.publicId}
                  class="block min-h-6 w-full text-left text-xs text-fg-secondary"
                  onclick={() => (activeCommentId = note.publicId)}
                  onfocus={() => (hoveredCommentId = note.publicId)}
                  onblur={() => leaveComment(note.publicId)}
                >
                  <span class="font-mono text-fg-secondary">{index + 1}</span>
                  {labelOf(VIEWPORT_IDS, note.viewport)}{note.region === null
                    ? ", the whole screen"
                    : ", the marked part"}
                </Button>
                <p class="text-sm whitespace-pre-wrap wrap-anywhere">{note.body}</p>
                {#if isNew}
                  <form method="POST" action="?/uncomment" use:enhance={submitting("uncomment")}>
                    <HiddenInput name="comment" value={note.publicId} />
                    <Button
                      type="submit"
                      variant="plain"
                      class="min-h-6 text-xs text-fg-secondary underline hover:text-fg-primary"
                      aria-label={`Remove comment ${index + 1}`}
                      disabled={pending !== null}
                    >
                      Remove
                    </Button>
                  </form>
                {/if}
              </li>
            {/each}
          </ol>
        {/if}
        {#if isNew}
          <form
            method="POST"
            action="?/comment"
            class="space-y-3"
            use:enhance={submitting("comment")}
          >
            <HiddenInput name="version" value={selected.version?.publicId ?? ""} />
            <HiddenInput name="viewport" value={viewport} />
            <HiddenInput
              name="region"
              value={region === null
                ? ""
                : [region.left, region.top, region.width, region.height].join(",")}
            />
            <SegmentedToggle
              label="Screen"
              options={DESIGN_VIEWPORTS}
              bind:value={viewport}
              onchange={() => (region = null)}
            />
            <div class="space-y-1.5">
              <div class="flex items-center justify-between gap-2">
                <label
                  for={commentInputId}
                  class="block text-[11px] font-semibold tracking-wider text-fg-secondary uppercase"
                >
                  {region === null ? "Comment on the whole screen" : "Comment on the marked part"}
                </label>
                {#if region !== null}
                  <Button
                    variant="plain"
                    class="text-xs font-medium text-fg-primary underline underline-offset-2
                           hover:decoration-2"
                    onclick={() => (region = null)}
                  >
                    Clear selection
                  </Button>
                {/if}
              </div>
              <TextareaInput
                id={commentInputId}
                name="comment"
                required
                rows={3}
                maxlength={PROSE_MAX_LENGTH}
                bind:value={comment}
                bind:element={commentBox}
              />
            </div>
            <Button type="submit" variant="secondary" size="sm" disabled={pending !== null}>
              {pending === "comment" ? "Adding…" : "Comment"}
            </Button>
          </form>
        {/if}
      </div>

      {#if selected.version !== null}
        <div class="flex flex-wrap gap-2">
          <CopyButton value={selected.version.html} label="Copy HTML" />
          <CopyButton value={selected.version.css} label="Copy CSS" />
        </div>
      {/if}

      {#if isNew && selected.version !== null}
        {@const version = selected.version}
        {@const blocker = revisionBlocker(design, version)}
        <div class="space-y-3 border-t border-border-subtle pt-4">
          <div class="flex flex-wrap gap-2">
            <Button
              size="sm"
              disabled={!version.accessible || version.publicId === picked}
              aria-describedby={version.accessible ? undefined : "pick-blocker"}
              onclick={() => onpick(version)}
            >
              {version.publicId === picked ? "Picked" : "Pick this version"}
            </Button>
            <form method="POST" action="?/revise" use:enhance={submitting("revise")}>
              <HiddenInput name="version" value={version.publicId} />
              <Button
                type="submit"
                variant="secondary"
                size="sm"
                disabled={pending !== null || blocker !== null}
                aria-describedby={blocker === null ? undefined : "revise-blocker"}
              >
                {pending === "revise" ? "Asking…" : "Ask for a revision"}
              </Button>
            </form>
          </div>
          {#if !version.accessible}
            <p id="pick-blocker" class="text-xs text-fg-secondary">
              You can pick it once a revision passes the accessibility checks.
            </p>
          {/if}
          {#if blocker !== null}
            <p id="revise-blocker" class="text-xs text-fg-secondary">{blocker}</p>
          {/if}
        </div>
      {/if}
    </SurfaceCard>
  </div>
</section>
