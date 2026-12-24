const CHECKED_MAX = 30;
const LISTED_MAX = 60;
const TARGET_MIN = 24;
const VAGUE = new Set([
  ...["here", "click here", "more", "read more", "learn more", "link", "this"],
  ...["aqui", "clique aqui", "mais", "leia mais", "saiba mais", "ver mais"],
  ...["aquí", "haz clic aquí", "más", "leer más", "ver más"],
]);
const CRITERIA = {
  contrast: "WCAG 1.4.3 AA",
  labels: "WCAG 1.1.1, 3.3.2 or 4.1.2 A",
  focus_order: "WCAG 2.4.3 A",
};

const items = [];
const note = (area, rule, element, detail) => {
  const shown = element instanceof Element ? describe(element) : element;
  items.push({ area, rule, element: shown, detail });
};
const content = (selector) => words(document.head.querySelector(selector)?.content);

const isInText = (element) => {
  const parent = element.parentElement;
  if (!element.matches("a[href]") || parent === null) return false;
  return words(parent.innerText).length > words(element.innerText).length + 3;
};

const checkMore = () => {
  const root = document.documentElement;
  if (words(root.lang) === "") {
    note("accessibility", "language", "<html>", "names no language (WCAG 3.1.1 A)");
  }
  if (words(document.title) === "") {
    note("accessibility", "title", "<title>", "is missing or empty (WCAG 2.4.2 A)");
  }
  const zoom = content("meta[name=viewport]").toLowerCase();
  const most = Number(/maximum-scale\s*=\s*([\d.]+)/.exec(zoom)?.[1] ?? 10);
  if (/user-scalable\s*=\s*(no|0)/.test(zoom) || most < 2) {
    note("accessibility", "zoom", `<meta name="viewport">`, "blocks zoom (WCAG 1.4.4 AA)");
  }
  if (document.querySelector("main, [role=main]") === null) {
    note("accessibility", "landmark", "<body>", "has no main landmark (WCAG 1.3.1 A)");
  }
  let level = 0;
  for (const heading of document.querySelectorAll("h1, h2, h3, h4, h5, h6")) {
    if (!isShown(heading)) continue;
    const own = Number(heading.tagName[1]);
    if (own > level + 1 && level > 0) {
      note("accessibility", "headings", heading, `follows an h${level} (WCAG 1.3.1 A)`);
    }
    level = own;
  }
  if (root.scrollWidth > innerWidth + 1) {
    const over = `is ${root.scrollWidth} pixels wide in a window of ${innerWidth}`;
    note("accessibility", "reflow", "<html>", `${over}, so it scrolls sideways (WCAG 1.4.10 AA)`);
  }
  for (const control of [...document.querySelectorAll(CONTROLS)].slice(0, ELEMENTS_MAX)) {
    if (!isShown(control)) continue;
    const { width, height } = control.getBoundingClientRect();
    if ((width < TARGET_MIN || height < TARGET_MIN) && !isInText(control)) {
      const size = `${Math.round(width)} by ${Math.round(height)}`;
      const rule = "less than 24 by 24 unless it has space around it (WCAG 2.5.8 AA)";
      note("accessibility", "target_size", control, `is ${size} pixels, ${rule}`);
    }
    const name = nameOf(control)?.toLowerCase();
    if (control.matches("a[href]") && VAGUE.has(name)) {
      note("accessibility", "link_text", control, "doesn't say where it goes (WCAG 2.4.4 A)");
    }
  }
};

const checkOwn = () => {
  for (const { check, element, detail } of audit()) {
    if (HAS_AXE && check !== "focus_order") continue;
    items.push({
      area: "accessibility",
      rule: check,
      element,
      detail: `${detail} (${CRITERIA[check]})`,
    });
  }
};

const checkSearch = () => {
  const title = words(document.title);
  const about = content("meta[name=description]");
  const tag = (name) => `<meta name="${name}">`;
  if (title.length > 60) {
    note("seo", "title", "<title>", `has ${title.length} characters, and searches show about 60`);
  }
  if (about === "") note("seo", "description", tag("description"), "is missing");
  if (about.length > 160) {
    const length = `has ${about.length} characters`;
    note("seo", "description", tag("description"), `${length}, and searches show about 160`);
  }
  if (document.head.querySelector("link[rel=canonical]") === null) {
    note("seo", "canonical", `<link rel="canonical">`, "is missing");
  }
  if (/noindex/i.test(content("meta[name=robots]"))) {
    note("seo", "robots", tag("robots"), "keeps this page out of searches");
  }
  const headings = document.querySelectorAll("h1").length;
  if (headings !== 1) note("seo", "h1", "<h1>", `appears ${headings} times`);
  for (const name of ["og:title", "og:description", "og:image"]) {
    if (content(`meta[property="${name}"]`) === "") {
      note("seo", "card", `<meta property="${name}">`, "is missing, so shared links look bare");
    }
  }
  if (document.querySelector("script[type='application/ld+json']") === null) {
    note("seo", "structured_data", `<script type="application/ld+json">`, "is missing");
  }
};

const statusOf = async (path) => {
  try {
    const answer = await fetch(new URL(path, location.origin), {
      signal: AbortSignal.timeout(3000),
    });
    return answer.status;
  } catch {
    return null;
  }
};

const kinds = () => {
  const found = [];
  for (const script of document.querySelectorAll("script[type='application/ld+json']")) {
    try {
      const data = JSON.parse(script.textContent);
      for (const thing of [data["@graph"] ?? data].flat()) found.push(String(thing["@type"]));
    } catch {
      found.push("not valid JSON");
    }
  }
  return found.slice(0, 8).join(", ");
};

const about = async () => {
  const [robots, sitemap] = await Promise.all(["/robots.txt", "/sitemap.xml"].map(statusOf));
  if (sitemap !== null && sitemap >= 400) {
    note("seo", "sitemap", "/sitemap.xml", `answers ${sitemap}`);
  }
  const languages = [...document.head.querySelectorAll("link[rel=alternate][hreflang]")];
  const facts = {
    title: words(document.title),
    description: content("meta[name=description]"),
    language: document.documentElement.lang,
    "other languages": languages.map((link) => link.hreflang).join(", "),
    canonical: document.head.querySelector("link[rel=canonical]")?.href,
    robots: content("meta[name=robots]"),
    "og:title": content(`meta[property="og:title"]`),
    "og:description": content(`meta[property="og:description"]`),
    "og:image": content(`meta[property="og:image"]`),
    "twitter:card": content(`meta[name="twitter:card"]`),
    "structured data": kinds(),
    "/robots.txt": robots,
    "/sitemap.xml": sitemap,
  };
  return Object.entries(facts)
    .map(([name, value]) => `${name}: ${short(words(String(value ?? "")), 300) || "none"}`)
    .join("\n");
};

const elements = () => {
  const parts =
    "h1, h2, h3, h4, p, li, a[href], button, label, input, select, textarea, img, th, td, dt, dd";
  const seen = new Set();
  const listed = [];
  for (const element of [...document.body.querySelectorAll(parts)].slice(0, ELEMENTS_MAX)) {
    if (listed.length === LISTED_MAX) break;
    if (!isShown(element) || element.parentElement?.closest("a[href], button, p")) continue;
    const text = element.matches("input, select, textarea, img")
      ? (nameOf(element) ?? element.getAttribute("alt") ?? element.getAttribute("placeholder"))
      : element.innerText;
    const tag = element.tagName.toLowerCase();
    const said = short(words(text), 240);
    if (said === "" || seen.has(tag + said)) continue;
    seen.add(tag + said);
    listed.push({ area: "element", rule: "seen", element: `<${tag}>`, detail: said });
  }
  return listed;
};

checkMore();
checkOwn();
const checked = items.splice(0).slice(0, CHECKED_MAX);
if (!IS_FIRST) return { items: checked, about: "" };
checkSearch();
const told = await about();
return { items: [...checked, ...items, ...elements()], about: told };
