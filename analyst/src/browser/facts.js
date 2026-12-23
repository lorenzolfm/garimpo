const LIST_MAX = 16;
const OUTLINE_MAX = 6000;

const tally = () => {
  const counts = new Map();
  return {
    add: (value) => counts.set(value, (counts.get(value) ?? 0) + 1),
    list: () =>
      [...counts]
        .map(([value, uses]) => ({ value, uses }))
        .sort((one, other) => other.uses - one.uses),
  };
};

const tokens = () => {
  const lists = {
    colors: tally(),
    fonts: tally(),
    type_sizes: tally(),
    spacing: tally(),
    radii: tally(),
    components: tally(),
  };
  const paint = (text) => {
    const color = rgba(text);
    if (color.alpha > 0) lists.colors.add(hex(color));
  };
  for (const element of [...document.body.querySelectorAll("*")].slice(0, ELEMENTS_MAX)) {
    if (!isShown(element) || element.closest("svg")) continue;
    const style = getComputedStyle(element);
    const hasText = [...element.childNodes].some(
      (node) => node.nodeType === Node.TEXT_NODE && words(node.data) !== "",
    );
    if (hasText) {
      paint(style.color);
      lists.fonts.add(style.fontFamily.split(",")[0].replace(/["']/g, "").trim());
      lists.type_sizes.add(style.fontSize);
    }
    paint(style.backgroundColor);
    if (parseFloat(style.borderTopWidth) > 0 && style.borderTopStyle !== "none") {
      paint(style.borderTopColor);
    }
    for (const side of [style.paddingTop, style.paddingLeft, style.rowGap, style.marginBottom]) {
      if (parseFloat(side) > 0) lists.spacing.add(side);
    }
    if (parseFloat(style.borderTopLeftRadius) > 0) lists.radii.add(style.borderTopLeftRadius);
    const kind = element.matches("button, [role=button], input[type=submit]")
      ? "button"
      : element.matches("input, select, textarea")
        ? "field"
        : element.matches("a[href]") && parseFloat(style.paddingLeft) > 0
          ? "padded link"
          : null;
    if (kind !== null) {
      const { fontSize, fontWeight, paddingTop, paddingLeft, borderTopLeftRadius } = style;
      const border =
        parseFloat(style.borderTopWidth) > 0
          ? `${style.borderTopWidth} ${hex(rgba(style.borderTopColor))}`
          : "none";
      lists.components.add(
        `${kind}: text ${hex(rgba(style.color))} ${fontSize}/${fontWeight}, ` +
          `background ${hex(rgba(style.backgroundColor))}, padding ${paddingTop} ${paddingLeft}, ` +
          `radius ${borderTopLeftRadius}, border ${border}`,
      );
    }
  }
  return Object.fromEntries(Object.entries(lists).map(([name, list]) => [name, list.list()]));
};

const inconsistencies = (all) => {
  const found = [];
  const solid = all.colors.filter(({ value }) => value.length === 7);
  for (const [index, one] of solid.entries()) {
    for (const other of solid.slice(index + 1)) {
      const [first, second] = [rgba(one.value), rgba(other.value)];
      const apart = Math.hypot(
        first.red - second.red,
        first.green - second.green,
        first.blue - second.blue,
      );
      if (apart <= 10 && found.length < 4) {
        found.push(`${one.value} and ${other.value} are almost the same color.`);
      }
    }
  }
  const sizes = all.type_sizes.map(({ value }) => value);
  if (sizes.length > 8) found.push(`The page uses ${sizes.length} type sizes.`);
  if (all.fonts.length > 3) found.push(`The page uses ${all.fonts.length} fonts.`);
  if (all.radii.length > 5) found.push(`The page uses ${all.radii.length} corner radii.`);
  const odd = all.spacing.filter(({ value }) => parseFloat(value) % 4 !== 0);
  if (odd.length > 3) {
    const some = odd.slice(0, 5).map(({ value }) => value);
    found.push(`${odd.length} spacings are off a 4px grid, such as ${some.join(", ")}.`);
  }
  for (const kind of ["button", "field"]) {
    const styles = all.components.filter(({ value }) => value.startsWith(`${kind}:`));
    if (styles.length > 3) found.push(`The page draws a ${kind} in ${styles.length} ways.`);
  }
  for (const [check, what] of [
    ["contrast", "texts have too little contrast"],
    ["labels", "controls or images have no name"],
    ["focus_order", "controls break the focus order"],
  ]) {
    const failed = audited.filter((finding) => finding.check === check && finding.blocks);
    if (failed.length > 0) {
      const { element, detail } = failed[0];
      found.push(`At least ${failed.length} ${what}: ${element} ${detail}.`);
    }
  }
  return found.slice(0, LIST_MAX);
};

const outline = () => {
  const lines = [];
  const parts =
    "h1, h2, h3, h4, p, li, a[href], button, label, input, select, textarea, img, th, td, dt, dd";
  for (const element of [...document.body.querySelectorAll(parts)].slice(0, ELEMENTS_MAX)) {
    if (!isShown(element) || element.parentElement?.closest("a[href], button, p")) continue;
    const text = element.matches("input, select, textarea, img")
      ? (nameOf(element) ?? element.getAttribute("alt") ?? element.getAttribute("placeholder"))
      : element.innerText;
    lines.push(`${element.tagName.toLowerCase()}: ${short(words(text), 160)}`);
  }
  return [...new Set(lines)].join("\n").slice(0, OUTLINE_MAX);
};

const audited = audit();
const all = tokens();
const flaws = inconsistencies(all);
for (const name of Object.keys(all)) all[name] = all[name].slice(0, LIST_MAX);
return { system: { ...all, inconsistencies: flaws }, outline: outline() };
