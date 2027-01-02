import { assertInvariant } from "$lib/invariant";

export type MarkdownStrongChild = { type: "text"; text: string } | { type: "code"; text: string };

export type MarkdownInline =
  | MarkdownStrongChild
  | { type: "strong"; children: MarkdownStrongChild[] }
  | { type: "link"; href: string; children: MarkdownStrongChild[] };

export type HeadingLevel = 1 | 2 | 3 | 4 | 5 | 6;

export type TableAlignment = "left" | "center" | "right" | null;

export type MarkdownBlock =
  | { type: "heading"; level: HeadingLevel; children: MarkdownInline[] }
  | { type: "paragraph"; children: MarkdownInline[] }
  | { type: "list"; items: MarkdownInline[][] }
  | { type: "code_block"; language: string; code: string }
  | {
      type: "table";
      headers: [MarkdownInline[], ...MarkdownInline[][]];
      alignments: [TableAlignment, ...TableAlignment[]];
      rows: MarkdownInline[][][];
    };

type RegionBlock = Extract<MarkdownBlock, { type: "table" | "code_block" }>;

export type LabeledMarkdownBlock =
  Exclude<MarkdownBlock, RegionBlock> | (RegionBlock & { label: string });

const HEADING_PATTERN = /^(#{1,6})\s+(.*)$/;
const LIST_ITEM_PATTERN = /^[-*]\s+(.*)$/;
const BACKTICK_FENCE_OPEN_PATTERN = /^(`{3,})([^`\n]*)$/;
const TILDE_FENCE_OPEN_PATTERN = /^(~{3,})([^\n]*)$/;
const MARKDOWN_MARKERS_MAX = 8192;
const TABLE_COLUMNS_MAX = 64;
const TABLE_DELIMITER_CELL_PATTERN = /^(:?)-{3,}(:?)$/;

export function parseSafeHref(raw: string): string | null {
  const trimmed = raw.trim();
  if (trimmed.length === 0) {
    return null;
  }
  for (let i = 0; i < trimmed.length; i += 1) {
    const code = trimmed.charCodeAt(i);
    if (code <= 0x1f || code === 0x7f) {
      return null;
    }
  }
  let parsed: URL;
  try {
    parsed = new URL(trimmed);
  } catch {
    return null;
  }
  if (parsed.protocol !== "http:" && parsed.protocol !== "https:") {
    return null;
  }
  return parsed.href;
}

function splitTableCells(line: string): string[] | null {
  const trimmed = line.trim();
  if (!trimmed.includes("|")) {
    return null;
  }
  let start = 0;
  let end = trimmed.length;
  if (trimmed.startsWith("|")) {
    start += 1;
  }
  if (end > start && trimmed.endsWith("|") && !trimmed.endsWith("\\|")) {
    end -= 1;
  }
  const cells: string[] = [];
  let current = "";
  let inCode = false;
  for (let i = start; i < end; i += 1) {
    const ch = trimmed[i];
    if (ch === "\\" && i + 1 < end && trimmed[i + 1] === "|") {
      current += "|";
      i += 1;
      continue;
    }
    if (ch === "`") {
      inCode = !inCode;
      current += ch;
      continue;
    }
    if (ch === "|" && !inCode) {
      cells.push(current.trim());
      current = "";
      continue;
    }
    current += ch;
  }
  cells.push(current.trim());
  return cells.length > 0 ? cells : null;
}

function parseTableAlignments(line: string): TableAlignment[] | null {
  const cells = splitTableCells(line);
  if (cells === null || cells.length === 0) {
    return null;
  }
  const alignments: TableAlignment[] = [];
  for (const cell of cells) {
    const match = TABLE_DELIMITER_CELL_PATTERN.exec(cell);
    if (match === null) {
      return null;
    }
    const left = match[1] === ":";
    const right = match[2] === ":";
    if (left && right) {
      alignments.push("center");
    } else if (right) {
      alignments.push("right");
    } else if (left) {
      alignments.push("left");
    } else {
      alignments.push(null);
    }
  }
  return alignments;
}

function isTableStart(lines: string[], index: number): boolean {
  if (index + 1 >= lines.length) {
    return false;
  }
  const headerCells = splitTableCells(lines[index]);
  if (headerCells === null || headerCells.length > TABLE_COLUMNS_MAX) {
    return false;
  }
  const alignments = parseTableAlignments(lines[index + 1]);
  return alignments !== null && alignments.length === headerCells.length;
}

function matchFenceOpen(
  line: string,
): { char: "`" | "~"; length: number; language: string } | null {
  const backtick = BACKTICK_FENCE_OPEN_PATTERN.exec(line);
  if (backtick !== null) {
    return { char: "`", length: backtick[1].length, language: backtick[2].trim() };
  }
  const tilde = TILDE_FENCE_OPEN_PATTERN.exec(line);
  if (tilde !== null) {
    return { char: "~", length: tilde[1].length, language: tilde[2].trim() };
  }
  return null;
}

function parseHeadingLevel(hashes: string): HeadingLevel {
  switch (hashes.length) {
    case 1:
      return 1;
    case 2:
      return 2;
    case 3:
      return 3;
    case 4:
      return 4;
    case 5:
      return 5;
    case 6:
      return 6;
    default:
      throw new Error(`Invariant violation: heading level out of range (${hashes.length})`);
  }
}

function isFenceClose(line: string, markerChar: "`" | "~", markerLen: number): boolean {
  assertInvariant(markerLen >= 3, `fence marker length must be >= 3, got ${markerLen}`);
  const trimmed = line.trimEnd();
  if (trimmed.length < markerLen) {
    return false;
  }
  for (let i = 0; i < trimmed.length; i += 1) {
    if (trimmed[i] !== markerChar) {
      return false;
    }
  }
  return true;
}

function parseCodeSpan(
  text: string,
  start: number,
):
  | { matched: true; code: string; nextIndex: number }
  | { matched: false; literal: string; nextIndex: number } {
  assertInvariant(start >= 0 && start < text.length, "code span start out of bounds");
  assertInvariant(text[start] === "`", "code span must start with backtick");
  let tickCount = 1;
  while (start + tickCount < text.length && text[start + tickCount] === "`") {
    tickCount += 1;
  }
  const delimiter = "`".repeat(tickCount);
  const closeIndex = text.indexOf(delimiter, start + tickCount);
  if (closeIndex !== -1) {
    let code = text.slice(start + tickCount, closeIndex);
    if (code.length >= 2 && code.startsWith(" ") && code.endsWith(" ") && code.trim() !== "") {
      code = code.slice(1, -1);
    }
    return { matched: true, code, nextIndex: closeIndex + tickCount };
  }
  return { matched: false, literal: delimiter, nextIndex: start + tickCount };
}

function parseCodeAndText(text: string): MarkdownStrongChild[] {
  const nodes: MarkdownStrongChild[] = [];
  let buffer = "";
  let i = 0;

  const flushText = () => {
    if (buffer.length > 0) {
      nodes.push({ type: "text", text: buffer });
      buffer = "";
    }
  };

  while (i < text.length) {
    const start = i;
    if (text[i] === "`") {
      const span = parseCodeSpan(text, i);
      if (span.matched) {
        flushText();
        nodes.push({ type: "code", text: span.code });
      } else {
        buffer += span.literal;
      }
      i = span.nextIndex;
    } else {
      buffer += text[i];
      i += 1;
    }
    assertInvariant(i > start, "parseCodeAndText failed to advance");
  }

  flushText();
  return nodes;
}

export function parseInline(text: string): MarkdownInline[] {
  const nodes: MarkdownInline[] = [];
  let buffer = "";
  let nextBracket = -1;
  let nextParen = -1;
  let i = 0;

  const flushText = () => {
    if (buffer.length > 0) {
      nodes.push({ type: "text", text: buffer });
      buffer = "";
    }
  };

  while (i < text.length) {
    const start = i;
    if (text[i] === "`") {
      const span = parseCodeSpan(text, i);
      if (span.matched) {
        flushText();
        nodes.push({ type: "code", text: span.code });
      } else {
        buffer += span.literal;
      }
      i = span.nextIndex;
    } else if (text[i] === "[") {
      if (nextBracket < i) {
        const found = text.indexOf("]", i + 1);
        nextBracket = found === -1 ? text.length : found;
      }
      if (nextBracket > i + 1 && text[nextBracket + 1] === "(") {
        const hrefStart = nextBracket + 2;
        if (nextParen < hrefStart) {
          const found = text.indexOf(")", hrefStart);
          nextParen = found === -1 ? text.length : found;
        }
        if (nextParen < text.length) {
          const href = parseSafeHref(text.slice(hrefStart, nextParen));
          if (href !== null) {
            flushText();
            const label = text.slice(i + 1, nextBracket);
            nodes.push({ type: "link", href, children: parseCodeAndText(label) });
            i = nextParen + 1;
            continue;
          }
          buffer += text.slice(i, nextParen + 1);
          i = nextParen + 1;
          continue;
        }
      }
      buffer += text[i];
      i += 1;
    } else if (text[i] === "*" && text[i + 1] === "*") {
      const closeIndex = text.indexOf("**", i + 2);
      if (closeIndex !== -1 && closeIndex > i + 2) {
        flushText();
        const inner = text.slice(i + 2, closeIndex);
        nodes.push({ type: "strong", children: parseCodeAndText(inner) });
        i = closeIndex + 2;
      } else {
        buffer += text[i];
        i += 1;
      }
    } else {
      buffer += text[i];
      i += 1;
    }
    assertInvariant(i > start, "parseInline failed to advance");
  }

  flushText();
  return nodes;
}

export function parseMarkdown(source: string): MarkdownBlock[] {
  let markers = 0;
  for (const character of source) {
    if ("|[*`\r\n".includes(character) && ++markers > MARKDOWN_MARKERS_MAX) {
      return [{ type: "code_block", language: "", code: source }];
    }
  }
  const lines = source.replace(/\r\n?/g, "\n").split("\n");
  const blocks: MarkdownBlock[] = [];
  let i = 0;

  while (i < lines.length) {
    const start = i;
    const line = lines[i];
    const trimmed = line.trim();

    if (trimmed === "") {
      i += 1;
      continue;
    }

    const fence = matchFenceOpen(line);
    if (fence !== null) {
      const codeLines: string[] = [];
      i += 1;
      while (i < lines.length && !isFenceClose(lines[i], fence.char, fence.length)) {
        codeLines.push(lines[i]);
        i += 1;
      }
      if (i < lines.length) {
        i += 1;
      }
      blocks.push({ type: "code_block", language: fence.language, code: codeLines.join("\n") });
      assertInvariant(i > start, "parseMarkdown fence loop failed to advance");
      continue;
    }

    const headingMatch = HEADING_PATTERN.exec(line);
    if (headingMatch !== null) {
      const level = parseHeadingLevel(headingMatch[1]);
      blocks.push({ type: "heading", level, children: parseInline(headingMatch[2].trim()) });
      i += 1;
      continue;
    }

    if (LIST_ITEM_PATTERN.test(line)) {
      const items: MarkdownInline[][] = [];
      while (i < lines.length) {
        const itemMatch = LIST_ITEM_PATTERN.exec(lines[i]);
        if (itemMatch === null) {
          break;
        }
        items.push(parseInline(itemMatch[1].trim()));
        i += 1;
      }
      assertInvariant(items.length > 0 && i > start, "parseMarkdown list loop failed to advance");
      blocks.push({ type: "list", items });
      continue;
    }

    if (isTableStart(lines, i)) {
      const headerCells = splitTableCells(lines[i]);
      const rawAlignments = parseTableAlignments(lines[i + 1]);
      assertInvariant(headerCells !== null, "parseMarkdown table header cells missing");
      assertInvariant(rawAlignments !== null, "parseMarkdown table alignments missing");
      assertInvariant(
        headerCells.length === rawAlignments.length,
        "parseMarkdown table header and alignment counts must match",
      );
      const [firstHeaderCell, ...restHeaderCells] = headerCells;
      const [firstAlignment, ...restAlignments] = rawAlignments;
      assertInvariant(
        firstHeaderCell !== undefined,
        "parseMarkdown table must have at least one header",
      );
      assertInvariant(
        firstAlignment !== undefined,
        "parseMarkdown table must have at least one alignment",
      );
      const headers: [MarkdownInline[], ...MarkdownInline[][]] = [
        parseInline(firstHeaderCell),
        ...restHeaderCells.map((cell) => parseInline(cell)),
      ];
      const alignments: [TableAlignment, ...TableAlignment[]] = [firstAlignment, ...restAlignments];
      const colCount = headers.length;
      i += 2;
      const rows: MarkdownInline[][][] = [];
      while (i < lines.length) {
        const candidate = lines[i];
        if (
          candidate.trim() === "" ||
          matchFenceOpen(candidate) !== null ||
          HEADING_PATTERN.test(candidate) ||
          LIST_ITEM_PATTERN.test(candidate)
        ) {
          break;
        }
        const cells = splitTableCells(candidate);
        if (cells === null) {
          break;
        }
        rows.push(cells.slice(0, colCount).map((cell) => parseInline(cell)));
        i += 1;
      }
      assertInvariant(i > start, "parseMarkdown table loop failed to advance");
      blocks.push({ type: "table", headers, alignments, rows });
      continue;
    }

    const paragraphLines: string[] = [];
    while (i < lines.length) {
      const candidate = lines[i];
      if (
        candidate.trim() === "" ||
        matchFenceOpen(candidate) !== null ||
        HEADING_PATTERN.test(candidate) ||
        LIST_ITEM_PATTERN.test(candidate) ||
        isTableStart(lines, i)
      ) {
        break;
      }
      paragraphLines.push(candidate);
      i += 1;
    }
    assertInvariant(
      paragraphLines.length > 0 && i > start,
      "parseMarkdown paragraph loop failed to advance",
    );
    blocks.push({ type: "paragraph", children: parseInline(paragraphLines.join(" ")) });
  }

  return blocks;
}

export function inlineText(nodes: MarkdownInline[]): string {
  return nodes
    .flatMap((node) => (node.type === "strong" || node.type === "link" ? node.children : [node]))
    .map((leaf) => leaf.text)
    .join("")
    .replace(/\s+/g, " ")
    .trim();
}

export function labelRegions(blocks: MarkdownBlock[], tableLabel: string): LabeledMarkdownBlock[] {
  assertInvariant(tableLabel.trim() !== "", "table label must be non-empty");
  let heading = "";
  const labelCounts = new Map<string, number>();
  const withLabel = (block: RegionBlock, label: string): LabeledMarkdownBlock => {
    labelCounts.set(label, (labelCounts.get(label) ?? 0) + 1);
    return { ...block, label };
  };
  const labeled = blocks.map((block): LabeledMarkdownBlock => {
    if (block.type === "heading") {
      heading = inlineText(block.children);
    } else if (block.type === "table") {
      return withLabel(block, heading || tableLabel);
    } else if (block.type === "code_block") {
      return withLabel(block, block.language ? `${block.language} code block` : "Code block");
    }
    return block;
  });

  const ordinals = new Map<string, number>();
  const distinct = labeled.map((block): LabeledMarkdownBlock => {
    if (!("label" in block) || labelCounts.get(block.label) === 1) {
      return block;
    }
    let ordinal = (ordinals.get(block.label) ?? 0) + 1;
    while (labelCounts.has(`${block.label} ${ordinal}`)) {
      ordinal += 1;
    }
    ordinals.set(block.label, ordinal);
    return { ...block, label: `${block.label} ${ordinal}` };
  });
  const labels = distinct.flatMap((block) => ("label" in block ? [block.label] : []));
  assertInvariant(new Set(labels).size === labels.length, "region labels must be distinct");
  return distinct;
}
