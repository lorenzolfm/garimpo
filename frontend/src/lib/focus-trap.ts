export const FOCUSABLE_SELECTOR = [
  "a[href]",
  "area[href]",
  "button:not([disabled])",
  'input:not([disabled]):not([type="hidden"])',
  "select:not([disabled])",
  "textarea:not([disabled])",
  '[tabindex]:not([tabindex="-1"])',
].join(", ");

function isElementVisible(element: HTMLElement): boolean {
  if (element.hidden || element.closest("[hidden], [inert]")) {
    return false;
  }
  if (element.getAttribute("aria-hidden") === "true") {
    return false;
  }
  if (typeof window !== "undefined" && typeof window.getComputedStyle === "function") {
    const style = window.getComputedStyle(element);
    if (style.display === "none" || style.visibility === "hidden") {
      return false;
    }
  }
  return true;
}

export function getFocusableElements(container: HTMLElement): HTMLElement[] {
  const candidates = Array.from(container.querySelectorAll<HTMLElement>(FOCUSABLE_SELECTOR));
  return candidates.filter((element) => {
    if ("disabled" in element && Boolean((element as HTMLButtonElement).disabled)) {
      return false;
    }
    return isElementVisible(element);
  });
}

export function trapDialogTabKey(
  event: Pick<KeyboardEvent, "key" | "shiftKey" | "preventDefault">,
  container: HTMLElement | null,
  activeElement: Element | null = typeof document !== "undefined" ? document.activeElement : null,
): boolean {
  if (event.key !== "Tab" || !container) {
    return false;
  }

  const focusables = getFocusableElements(container);
  if (focusables.length === 0) {
    event.preventDefault();
    container.focus();
    return true;
  }

  const first = focusables[0];
  const last = focusables[focusables.length - 1];
  const isInside = activeElement !== null && container.contains(activeElement);

  if (event.shiftKey) {
    if (!isInside || activeElement === container || activeElement === first) {
      event.preventDefault();
      last.focus();
      return true;
    }
    return false;
  }

  if (!isInside || activeElement === last) {
    event.preventDefault();
    first.focus();
    return true;
  }

  return false;
}
