export type AnsiStyle = {
  readonly fg: string | null;
  readonly bg: string | null;
  readonly bold: boolean;
  readonly dim: boolean;
  readonly italic: boolean;
  readonly underline: boolean;
  readonly inverse: boolean;
  readonly strikethrough: boolean;
};

export type StyledRun = {
  readonly text: string;
  readonly style: AnsiStyle;
};

export const DEFAULT_ANSI_STYLE: AnsiStyle = {
  fg: null,
  bg: null,
  bold: false,
  dim: false,
  italic: false,
  underline: false,
  inverse: false,
  strikethrough: false,
};

const MAX_PENDING_ESCAPE = 4096;

const ANSI_16_PALETTE: readonly string[] = [
  "#52525b",
  "#f87171",
  "#4ade80",
  "#facc15",
  "#60a5fa",
  "#c084fc",
  "#22d3ee",
  "#e4e4e7",
  "#a1a1aa",
  "#fca5a5",
  "#86efac",
  "#fde047",
  "#93c5fd",
  "#d8b4fe",
  "#67e8f9",
  "#fafafa",
];

const DEFAULT_INVERSE_FG = "#f4f5f7";
const DEFAULT_INVERSE_BG = "#09090b";

function clampByte(value: number): number {
  if (!Number.isFinite(value)) {
    return 0;
  }
  return Math.max(0, Math.min(255, Math.trunc(value)));
}

export function ansi256Color(index: number): string | null {
  if (!Number.isInteger(index) || index < 0 || index > 255) {
    return null;
  }
  if (index < 16) {
    return ANSI_16_PALETTE[index];
  }
  if (index < 232) {
    const offset = index - 16;
    const rIndex = Math.floor(offset / 36);
    const gIndex = Math.floor((offset % 36) / 6);
    const bIndex = offset % 6;
    const r = rIndex === 0 ? 0 : 55 + rIndex * 40;
    const g = gIndex === 0 ? 0 : 55 + gIndex * 40;
    const b = bIndex === 0 ? 0 : 55 + bIndex * 40;
    return `rgb(${r}, ${g}, ${b})`;
  }
  const gray = 8 + (index - 232) * 10;
  return `rgb(${gray}, ${gray}, ${gray})`;
}

export function ansiStylesEqual(a: AnsiStyle, b: AnsiStyle): boolean {
  return (
    a.fg === b.fg &&
    a.bg === b.bg &&
    a.bold === b.bold &&
    a.dim === b.dim &&
    a.italic === b.italic &&
    a.underline === b.underline &&
    a.inverse === b.inverse &&
    a.strikethrough === b.strikethrough
  );
}

export function ansiStyleToCss(style: AnsiStyle): string | undefined {
  let fg = style.fg;
  let bg = style.bg;
  if (style.inverse) {
    fg = style.bg ?? DEFAULT_INVERSE_BG;
    bg = style.fg ?? DEFAULT_INVERSE_FG;
  }
  if (fg === null && bg === null) {
    return undefined;
  }
  if (fg !== null && bg !== null) {
    return `color:${fg};background-color:${bg}`;
  }
  return fg !== null ? `color:${fg}` : `background-color:${bg}`;
}

export function ansiStyleClass(style: AnsiStyle): string {
  const classes: string[] = [];
  if (style.bold) {
    classes.push("font-bold");
  }
  if (style.dim) {
    classes.push("opacity-70");
  }
  if (style.italic) {
    classes.push("italic");
  }
  if (style.underline && style.strikethrough) {
    classes.push("[text-decoration:underline_line-through]");
  } else if (style.underline) {
    classes.push("underline");
  } else if (style.strikethrough) {
    classes.push("line-through");
  }
  return classes.join(" ");
}

function parseColorSubparams(parts: readonly string[]): string | null {
  if (parts.length < 2) {
    return null;
  }
  const mode = Number.parseInt(parts[1], 10);
  if (mode === 5 && parts.length >= 3) {
    return ansi256Color(Number.parseInt(parts[2], 10));
  }
  if (mode === 2) {
    const start = parts.length >= 6 ? 3 : 2;
    if (parts.length < start + 3) {
      return null;
    }
    const r = clampByte(Number.parseInt(parts[start], 10));
    const g = clampByte(Number.parseInt(parts[start + 1], 10));
    const b = clampByte(Number.parseInt(parts[start + 2], 10));
    return `rgb(${r}, ${g}, ${b})`;
  }
  return null;
}

export function applySgrParams(current: AnsiStyle, rawParams: string): AnsiStyle {
  if (rawParams.length === 0) {
    return DEFAULT_ANSI_STYLE;
  }
  let fg = current.fg;
  let bg = current.bg;
  let bold = current.bold;
  let dim = current.dim;
  let italic = current.italic;
  let underline = current.underline;
  let inverse = current.inverse;
  let strikethrough = current.strikethrough;

  const tokens = rawParams.split(";");
  for (let index = 0; index < tokens.length; index += 1) {
    const token = tokens[index];
    if (token.includes(":")) {
      const subparts = token.split(":");
      const head = Number.parseInt(subparts[0], 10);
      if (head === 38 || head === 48) {
        const color = parseColorSubparams(subparts);
        if (color !== null) {
          if (head === 38) {
            fg = color;
          } else {
            bg = color;
          }
        }
      } else if (head === 4) {
        underline = subparts[1] !== "0";
      }
      continue;
    }

    const code = token === "" ? 0 : Number.parseInt(token, 10);
    if (Number.isNaN(code)) {
      continue;
    }

    if (code === 0) {
      fg = null;
      bg = null;
      bold = false;
      dim = false;
      italic = false;
      underline = false;
      inverse = false;
      strikethrough = false;
    } else if (code === 1) {
      bold = true;
    } else if (code === 2) {
      dim = true;
    } else if (code === 3) {
      italic = true;
    } else if (code === 4) {
      underline = true;
    } else if (code === 7) {
      inverse = true;
    } else if (code === 9) {
      strikethrough = true;
    } else if (code === 22) {
      bold = false;
      dim = false;
    } else if (code === 23) {
      italic = false;
    } else if (code === 24) {
      underline = false;
    } else if (code === 27) {
      inverse = false;
    } else if (code === 29) {
      strikethrough = false;
    } else if (code >= 30 && code <= 37) {
      fg = ANSI_16_PALETTE[code - 30];
    } else if (code === 38 || code === 48 || code === 58) {
      const mode = Number.parseInt(tokens[index + 1] ?? "", 10);
      if (mode === 5 && index + 2 < tokens.length) {
        const color = ansi256Color(Number.parseInt(tokens[index + 2], 10));
        if (color !== null) {
          if (code === 38) {
            fg = color;
          } else if (code === 48) {
            bg = color;
          }
        }
        index += 2;
      } else if (mode === 2 && index + 4 < tokens.length) {
        const r = clampByte(Number.parseInt(tokens[index + 2], 10));
        const g = clampByte(Number.parseInt(tokens[index + 3], 10));
        const b = clampByte(Number.parseInt(tokens[index + 4], 10));
        const color = `rgb(${r}, ${g}, ${b})`;
        if (code === 38) {
          fg = color;
        } else if (code === 48) {
          bg = color;
        }
        index += 4;
      }
    } else if (code === 39) {
      fg = null;
    } else if (code >= 40 && code <= 47) {
      bg = ANSI_16_PALETTE[code - 40];
    } else if (code === 49) {
      bg = null;
    } else if (code >= 90 && code <= 97) {
      fg = ANSI_16_PALETTE[code - 90 + 8];
    } else if (code >= 100 && code <= 107) {
      bg = ANSI_16_PALETTE[code - 100 + 8];
    }
  }

  return { fg, bg, bold, dim, italic, underline, inverse, strikethrough };
}

type EscapeScanResult =
  | { readonly kind: "incomplete" }
  | { readonly kind: "sgr"; readonly end: number; readonly params: string }
  | { readonly kind: "strip"; readonly end: number };

function isCsiParamByte(code: number): boolean {
  return code >= 0x30 && code <= 0x3f;
}

function isCsiIntermediateByte(code: number): boolean {
  return code >= 0x20 && code <= 0x2f;
}

function isCsiFinalByte(code: number): boolean {
  return code >= 0x40 && code <= 0x7e;
}

function isEscapeFinalByte(code: number): boolean {
  return code >= 0x30 && code <= 0x7e;
}

function isSgrParamString(params: string): boolean {
  for (let index = 0; index < params.length; index += 1) {
    const code = params.charCodeAt(index);
    const isDigit = code >= 0x30 && code <= 0x39;
    if (!isDigit && code !== 0x3b && code !== 0x3a) {
      return false;
    }
  }
  return true;
}

function scanEscapeAt(input: string, escIndex: number): EscapeScanResult {
  const nextIndex = escIndex + 1;
  if (nextIndex >= input.length) {
    return { kind: "incomplete" };
  }

  const nextCode = input.charCodeAt(nextIndex);

  if (nextCode === 0x5b) {
    let cursor = nextIndex + 1;
    const paramStart = cursor;
    while (cursor < input.length && isCsiParamByte(input.charCodeAt(cursor))) {
      cursor += 1;
    }
    const paramEnd = cursor;
    while (cursor < input.length && isCsiIntermediateByte(input.charCodeAt(cursor))) {
      cursor += 1;
    }
    if (cursor >= input.length) {
      if (cursor - escIndex > MAX_PENDING_ESCAPE) {
        return { kind: "strip", end: cursor };
      }
      return { kind: "incomplete" };
    }
    const finalCode = input.charCodeAt(cursor);
    if (!isCsiFinalByte(finalCode)) {
      return { kind: "strip", end: cursor };
    }
    const params = input.slice(paramStart, paramEnd);
    const hasIntermediate = cursor > paramEnd;
    if (finalCode === 0x6d && !hasIntermediate && isSgrParamString(params)) {
      return { kind: "sgr", end: cursor + 1, params };
    }
    return { kind: "strip", end: cursor + 1 };
  }

  if (nextCode === 0x5d) {
    let cursor = nextIndex + 1;
    while (cursor < input.length) {
      const code = input.charCodeAt(cursor);
      if (code === 0x07) {
        return { kind: "strip", end: cursor + 1 };
      }
      if (code === 0x0a) {
        return { kind: "strip", end: cursor };
      }
      if (code === 0x1b) {
        if (cursor + 1 >= input.length) {
          if (cursor - escIndex > MAX_PENDING_ESCAPE) {
            return { kind: "strip", end: input.length };
          }
          return { kind: "incomplete" };
        }
        if (input.charCodeAt(cursor + 1) === 0x5c) {
          return { kind: "strip", end: cursor + 2 };
        }
        return { kind: "strip", end: cursor };
      }
      cursor += 1;
    }
    if (cursor - escIndex > MAX_PENDING_ESCAPE) {
      return { kind: "strip", end: cursor };
    }
    return { kind: "incomplete" };
  }

  if (isCsiIntermediateByte(nextCode)) {
    if (nextIndex + 1 >= input.length) {
      return { kind: "incomplete" };
    }
    const end = isEscapeFinalByte(input.charCodeAt(nextIndex + 1)) ? nextIndex + 2 : nextIndex + 1;
    return { kind: "strip", end };
  }

  return { kind: "strip", end: isEscapeFinalByte(nextCode) ? nextIndex + 1 : nextIndex };
}

export function sanitizeAnsiStream(
  chunk: string,
  previousPending: string = "",
): { text: string; pending: string } {
  const input = previousPending.length > 0 ? previousPending + chunk : chunk;
  if (input.length === 0) {
    return { text: "", pending: "" };
  }

  let text = "";
  let trailingSgr = "";
  let incomplete = "";
  let cursor = 0;

  while (cursor < input.length) {
    const escIndex = input.indexOf("\x1b", cursor);
    const plainEnd = escIndex === -1 ? input.length : escIndex;
    if (plainEnd > cursor) {
      text += trailingSgr + input.slice(cursor, plainEnd);
      trailingSgr = "";
    }
    if (escIndex === -1) {
      break;
    }
    const scanned = scanEscapeAt(input, escIndex);
    if (scanned.kind === "incomplete") {
      incomplete = input.slice(escIndex);
      break;
    }
    if (scanned.kind === "sgr") {
      trailingSgr += input.slice(escIndex, scanned.end);
    }
    cursor = scanned.end;
  }

  const wouldOpenLine = text.length === 0 || text.endsWith("\n");
  if (wouldOpenLine && trailingSgr.length <= MAX_PENDING_ESCAPE) {
    return { text, pending: trailingSgr + incomplete };
  }
  return { text: text + trailingSgr, pending: incomplete };
}

export function stripAnsi(text: string): string {
  if (!text.includes("\x1b")) {
    return text;
  }
  let output = "";
  let cursor = 0;
  while (cursor < text.length) {
    const escIndex = text.indexOf("\x1b", cursor);
    if (escIndex === -1) {
      output += text.slice(cursor);
      break;
    }
    if (escIndex > cursor) {
      output += text.slice(cursor, escIndex);
    }
    const scanned = scanEscapeAt(text, escIndex);
    if (scanned.kind === "incomplete") {
      break;
    }
    cursor = scanned.end;
  }
  return output;
}

export class AnsiStreamParser {
  #style: AnsiStyle;
  #pending = "";

  constructor(style: AnsiStyle = DEFAULT_ANSI_STYLE) {
    this.#style = style;
  }

  get style(): AnsiStyle {
    return this.#style;
  }

  feed(chunk: string): StyledRun[] {
    const input = this.#pending.length > 0 ? this.#pending + chunk : chunk;
    this.#pending = "";
    if (input.length === 0) {
      return [];
    }

    const runs: StyledRun[] = [];
    const pushRun = (text: string) => {
      if (text.length === 0) {
        return;
      }
      const last = runs.at(-1);
      if (last !== undefined && ansiStylesEqual(last.style, this.#style)) {
        runs[runs.length - 1] = { text: last.text + text, style: last.style };
      } else {
        runs.push({ text, style: this.#style });
      }
    };

    let cursor = 0;
    while (cursor < input.length) {
      const escIndex = input.indexOf("\x1b", cursor);
      if (escIndex === -1) {
        pushRun(input.slice(cursor));
        break;
      }
      if (escIndex > cursor) {
        pushRun(input.slice(cursor, escIndex));
      }
      const scanned = scanEscapeAt(input, escIndex);
      if (scanned.kind === "incomplete") {
        this.#pending = input.slice(escIndex);
        break;
      }
      if (scanned.kind === "sgr") {
        this.#style = applySgrParams(this.#style, scanned.params);
      }
      cursor = scanned.end;
    }

    return runs;
  }
}

export function parseAnsi(text: string): StyledRun[] {
  const parser = new AnsiStreamParser();
  return parser.feed(text);
}
