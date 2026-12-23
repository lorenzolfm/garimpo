const FINDINGS_MAX = 20;
const ELEMENTS_MAX = 5000;
const CONTROLS =
  "a[href], button, input:not([type=hidden]), select, textarea, summary, " +
  "[role=button], [role=link], [role=checkbox], [role=radio], [role=switch], [role=tab], " +
  "[role=menuitem], [role=textbox], [role=combobox], [role=slider]";
const FOCUSABLE =
  `${CONTROLS}, [tabindex], [contenteditable=true], iframe, ` +
  "audio[controls], video[controls]";

const findings = [];
const add = (check, blocks, element, detail) => {
  findings.push({ check, blocks, element: describe(element), detail });
};

const stops = (image) =>
  [...image.matchAll(/(?:rgba?|hsla?|color|oklch|oklab|lab|lch)\([^()]*\)/g)].map(([text]) =>
    rgba(text),
  );

const behind = (element) => {
  const layers = [];
  for (let at = element; at !== null; at = at.parentElement) {
    const style = getComputedStyle(at);
    if (style.backgroundImage !== "none") {
      const colors = stops(style.backgroundImage);
      if (style.backgroundImage.includes("url(") || colors.length === 0) return null;
      layers.push(colors);
      if (colors.every((color) => color.alpha >= 0.995)) return flatten(layers);
    }
    const color = rgba(style.backgroundColor);
    if (color.alpha > 0) layers.push([color]);
    if (color.alpha >= 0.995) break;
  }
  return flatten(layers);
};

const flatten = (layers) => {
  const white = { red: 255, green: 255, blue: 255, alpha: 1 };
  let results = [white];
  for (const colors of layers.reverse()) {
    results = results.flatMap((below) => colors.map((color) => over(color, below))).slice(0, 64);
  }
  return results;
};

const faded = (element) => {
  let opacity = 1;
  for (let at = element; at !== null; at = at.parentElement) {
    opacity *= Number(getComputedStyle(at).opacity);
    if (rgba(getComputedStyle(at).backgroundColor).alpha >= 0.995) break;
  }
  return opacity;
};

const checkContrast = () => {
  const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  const seen = new Set();
  for (let count = 0; count < ELEMENTS_MAX && walker.nextNode(); count += 1) {
    const element = walker.currentNode.parentElement;
    if (words(walker.currentNode.data) === "" || seen.has(element)) continue;
    seen.add(element);
    if (!isShown(element) || element.closest("script, style, noscript, title, desc")) continue;
    if (element.closest(":disabled, [aria-disabled=true]")) continue;
    const style = getComputedStyle(element);
    const backgrounds = behind(element);
    if (backgrounds === null) {
      add("contrast", false, element, "is over an image, so its contrast can't be measured");
      continue;
    }
    const color = rgba(element instanceof SVGElement ? style.fill : style.color);
    const text = { ...color, alpha: color.alpha * faded(element) };
    const ratio = Math.min(...backgrounds.map((below) => contrast(over(text, below), below)));
    const size = parseFloat(style.fontSize);
    const isLarge = size >= 24 || (size >= 18.66 && Number(style.fontWeight) >= 700);
    const needed = isLarge ? 3 : 4.5;
    if (ratio < needed) {
      const has = Math.floor(ratio * 100) / 100;
      add("contrast", true, element, `has a contrast of ${has}:1 and needs ${needed}:1`);
    }
  }
};

const textOf = (element) => {
  let text = "";
  for (const node of element.childNodes) {
    if (node.nodeType === Node.TEXT_NODE) text += ` ${node.data}`;
    if (node.nodeType !== Node.ELEMENT_NODE) continue;
    if (node.getAttribute("aria-hidden") === "true") continue;
    if (!node.checkVisibility({ visibilityProperty: true }) && node.tagName !== "title") continue;
    text += ` ${node.getAttribute("aria-label") ?? node.getAttribute("alt") ?? textOf(node)}`;
  }
  return words(text);
};

const nameOf = (element) => {
  const ids = words(element.getAttribute("aria-labelledby")).split(" ").filter(Boolean);
  const labelled = ids.map((id) => words(document.getElementById(id)?.textContent)).join(" ");
  const labels = [...(element.labels ?? [])].map((label) => textOf(label)).join(" ");
  const type = element.tagName === "INPUT" ? element.type : "";
  const own = ["submit", "reset", "button"].includes(type)
    ? element.value || (type === "button" ? "" : type)
    : type === "image"
      ? element.alt
      : ["INPUT", "SELECT", "TEXTAREA"].includes(element.tagName)
        ? ""
        : textOf(element);
  return [labelled, element.getAttribute("aria-label"), labels, own, element.title]
    .map((name) => words(name))
    .find((name) => name !== "");
};

const checkLabels = () => {
  for (const element of [...document.querySelectorAll(CONTROLS)].slice(0, ELEMENTS_MAX)) {
    if (!isShown(element) || nameOf(element) !== undefined) continue;
    const hint = words(element.getAttribute("placeholder"));
    add(
      "labels",
      true,
      element,
      hint === "" ? "has no name for a screen reader" : `has a placeholder "${hint}" and no label`,
    );
  }
  for (const image of document.querySelectorAll("img, [role=img]")) {
    if (!isShown(image) || image.closest("[aria-hidden=true]")) continue;
    const named = image.tagName === "IMG" ? image.hasAttribute("alt") : nameOf(image) !== undefined;
    if (!named) add("labels", true, image, "is an image without a text alternative");
  }
  if (document.querySelector("h1") === null) {
    add("labels", false, document.body, "has no main heading (h1)");
  }
};

const isPinned = (element) => {
  for (let at = element; at !== null; at = at.parentElement) {
    if (["fixed", "sticky"].includes(getComputedStyle(at).position)) return true;
  }
  return false;
};

const checkFocusOrder = () => {
  let last = null;
  for (const element of [...document.querySelectorAll(FOCUSABLE)].slice(0, ELEMENTS_MAX)) {
    if (element.disabled || element.tabIndex < 0 || !isShown(element)) continue;
    if (element.tabIndex > 0) {
      add("focus_order", true, element, `has tabindex ${element.tabIndex}, so it jumps the queue`);
    }
    if (element.closest("[aria-hidden=true]")) {
      add("focus_order", true, element, "takes the focus but is hidden from a screen reader");
    }
    if (isPinned(element)) continue;
    const box = element.getBoundingClientRect();
    if (box.bottom + scrollY <= 0 || box.right <= 0) continue;
    if (last !== null) {
      const shared = Math.min(box.right, last.box.right) - Math.max(box.left, last.box.left);
      const isUnder = shared > Math.min(box.width, last.box.width) / 2;
      if (isUnder && box.bottom <= last.box.top) {
        const before = describe(last.element);
        add("focus_order", true, element, `is above ${before} but takes the focus after it`);
      }
    }
    last = { element, box };
  }
};

const audit = () => {
  checkContrast();
  checkLabels();
  checkFocusOrder();
  findings.sort((one, other) => Number(other.blocks) - Number(one.blocks));
  return findings.slice(0, FINDINGS_MAX);
};
