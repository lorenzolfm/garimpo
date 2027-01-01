interface ScrollAxisMetrics {
  scrollOffset: number;
  clientLength: number;
  scrollLength: number;
}

export interface ScrollFades {
  readonly showStartFade: boolean;
  readonly showEndFade: boolean;
}

export const NO_SCROLL_FADES: ScrollFades = Object.freeze({
  showStartFade: false,
  showEndFade: false,
});

export const SCROLL_FADE_EPSILON_PX = 1;

function computeScrollFades(metrics: ScrollAxisMetrics): ScrollFades {
  const { scrollOffset, clientLength, scrollLength } = metrics;
  if (
    !Number.isFinite(scrollOffset) ||
    !Number.isFinite(clientLength) ||
    !Number.isFinite(scrollLength) ||
    clientLength <= 0 ||
    scrollLength <= clientLength + SCROLL_FADE_EPSILON_PX
  ) {
    return NO_SCROLL_FADES;
  }

  return {
    showStartFade: scrollOffset > SCROLL_FADE_EPSILON_PX,
    showEndFade: scrollOffset + clientLength < scrollLength - SCROLL_FADE_EPSILON_PX,
  };
}

type HorizontalScrollElement = Pick<HTMLElement, "scrollLeft" | "clientWidth" | "scrollWidth">;
type VerticalScrollElement = Pick<HTMLElement, "scrollTop" | "clientHeight" | "scrollHeight">;

export function horizontalScrollFades(element: HorizontalScrollElement): ScrollFades {
  return computeScrollFades({
    scrollOffset: element.scrollLeft,
    clientLength: element.clientWidth,
    scrollLength: element.scrollWidth,
  });
}

export function verticalScrollFades(element: VerticalScrollElement): ScrollFades {
  return computeScrollFades({
    scrollOffset: element.scrollTop,
    clientLength: element.clientHeight,
    scrollLength: element.scrollHeight,
  });
}

export function observeVerticalScrollFades(
  scroller: HTMLElement,
  content: HTMLElement,
  onChange: (fades: ScrollFades) => void,
): () => void {
  function update() {
    onChange(verticalScrollFades(scroller));
  }

  const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(update);
  observer?.observe(scroller);
  observer?.observe(content, { box: "border-box" });
  scroller.addEventListener("scroll", update);
  update();

  return () => {
    observer?.disconnect();
    scroller.removeEventListener("scroll", update);
    onChange(NO_SCROLL_FADES);
  };
}
