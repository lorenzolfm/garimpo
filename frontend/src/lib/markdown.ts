export type MarkdownInline =
  | { type: "text"; text: string }
  | { type: "strong"; children: MarkdownInline[] }
  | { type: "code"; text: string };

export type MarkdownBlock =
  | { type: "heading"; level: 1 | 2 | 3 | 4 | 5 | 6; children: MarkdownInline[] }
  | { type: "paragraph"; children: MarkdownInline[] }
  | { type: "list"; items: MarkdownInline[][] }
  | { type: "code_block"; language: string; code: string };

const HEADING_PATTERN = /^(#{1,6})\s+(.*)$/;
const LIST_ITEM_PATTERN = /^[-*]\s+(.*)$/;
const FENCE_OPEN_PATTERN = /^(`{3,}|~{3,})([^\n]*)$/;

function isFenceClose(line: string, markerChar: string, markerLen: number): boolean {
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

export function parseInline(text: string): MarkdownInline[] {
  const nodes: MarkdownInline[] = [];
  let buffer = "";
  let i = 0;

  const flushText = () => {
    if (buffer.length > 0) {
      nodes.push({ type: "text", text: buffer });
      buffer = "";
    }
  };

  while (i < text.length) {
    if (text[i] === "`") {
      let tickCount = 1;
      while (i + tickCount < text.length && text[i + tickCount] === "`") {
        tickCount += 1;
      }
      const delimiter = "`".repeat(tickCount);
      const closeIndex = text.indexOf(delimiter, i + tickCount);
      if (closeIndex !== -1) {
        flushText();
        let code = text.slice(i + tickCount, closeIndex);
        if (code.length >= 2 && code.startsWith(" ") && code.endsWith(" ") && code.trim() !== "") {
          code = code.slice(1, -1);
        }
        nodes.push({ type: "code", text: code });
        i = closeIndex + tickCount;
        continue;
      }
      buffer += delimiter;
      i += tickCount;
      continue;
    }

    if (text[i] === "*" && text[i + 1] === "*") {
      const closeIndex = text.indexOf("**", i + 2);
      if (closeIndex !== -1 && closeIndex > i + 2) {
        flushText();
        const inner = text.slice(i + 2, closeIndex);
        nodes.push({ type: "strong", children: parseInline(inner) });
        i = closeIndex + 2;
        continue;
      }
    }

    buffer += text[i];
    i += 1;
  }

  flushText();
  return nodes;
}

export function parseMarkdown(source: string): MarkdownBlock[] {
  const lines = source.replace(/\r\n?/g, "\n").split("\n");
  const blocks: MarkdownBlock[] = [];
  let i = 0;

  while (i < lines.length) {
    const line = lines[i];
    const trimmed = line.trim();

    if (trimmed === "") {
      i += 1;
      continue;
    }

    const fenceMatch = FENCE_OPEN_PATTERN.exec(line);
    if (fenceMatch !== null) {
      const marker = fenceMatch[1];
      const markerChar = marker[0];
      const markerLen = marker.length;
      const language = fenceMatch[2].trim();
      const codeLines: string[] = [];
      i += 1;
      while (i < lines.length && !isFenceClose(lines[i], markerChar, markerLen)) {
        codeLines.push(lines[i]);
        i += 1;
      }
      if (i < lines.length) {
        i += 1;
      }
      blocks.push({ type: "code_block", language, code: codeLines.join("\n") });
      continue;
    }

    const headingMatch = HEADING_PATTERN.exec(line);
    if (headingMatch !== null) {
      const level = headingMatch[1].length as 1 | 2 | 3 | 4 | 5 | 6;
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
      blocks.push({ type: "list", items });
      continue;
    }

    const paragraphLines: string[] = [];
    while (i < lines.length) {
      const candidate = lines[i];
      if (
        candidate.trim() === "" ||
        FENCE_OPEN_PATTERN.test(candidate) ||
        HEADING_PATTERN.test(candidate) ||
        LIST_ITEM_PATTERN.test(candidate)
      ) {
        break;
      }
      paragraphLines.push(candidate);
      i += 1;
    }
    blocks.push({ type: "paragraph", children: parseInline(paragraphLines.join(" ")) });
  }

  return blocks;
}
