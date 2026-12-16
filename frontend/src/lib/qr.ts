export interface QrSvg {
  size: number;
  path: string;
}

interface VersionSpec {
  version: number;
  ecPerBlock: number;
  blocks: number;
  totalData: number;
  alignment: readonly number[];
}

// Level M through version 24 covers even a fully escaped 254-byte account with issuer garimpo.
const VERSIONS: readonly VersionSpec[] = [
  { version: 1, totalData: 16, blocks: 1, ecPerBlock: 10, alignment: [] },
  { version: 2, totalData: 28, blocks: 1, ecPerBlock: 16, alignment: [6, 18] },
  { version: 3, totalData: 44, blocks: 1, ecPerBlock: 26, alignment: [6, 22] },
  { version: 4, totalData: 64, blocks: 2, ecPerBlock: 18, alignment: [6, 26] },
  { version: 5, totalData: 86, blocks: 2, ecPerBlock: 24, alignment: [6, 30] },
  { version: 6, totalData: 108, blocks: 4, ecPerBlock: 16, alignment: [6, 34] },
  { version: 7, totalData: 124, blocks: 4, ecPerBlock: 18, alignment: [6, 22, 38] },
  { version: 8, totalData: 154, blocks: 4, ecPerBlock: 22, alignment: [6, 24, 42] },
  { version: 9, totalData: 182, blocks: 5, ecPerBlock: 22, alignment: [6, 26, 46] },
  { version: 10, totalData: 216, blocks: 5, ecPerBlock: 26, alignment: [6, 28, 50] },
  { version: 11, totalData: 254, blocks: 5, ecPerBlock: 30, alignment: [6, 30, 54] },
  { version: 12, totalData: 290, blocks: 8, ecPerBlock: 22, alignment: [6, 32, 58] },
  { version: 13, totalData: 334, blocks: 9, ecPerBlock: 22, alignment: [6, 34, 62] },
  { version: 14, totalData: 365, blocks: 9, ecPerBlock: 24, alignment: [6, 26, 46, 66] },
  { version: 15, totalData: 415, blocks: 10, ecPerBlock: 24, alignment: [6, 26, 48, 70] },
  { version: 16, totalData: 453, blocks: 10, ecPerBlock: 28, alignment: [6, 26, 50, 74] },
  { version: 17, totalData: 507, blocks: 11, ecPerBlock: 28, alignment: [6, 30, 54, 78] },
  { version: 18, totalData: 563, blocks: 13, ecPerBlock: 26, alignment: [6, 30, 56, 82] },
  { version: 19, totalData: 627, blocks: 14, ecPerBlock: 26, alignment: [6, 30, 58, 86] },
  { version: 20, totalData: 669, blocks: 16, ecPerBlock: 26, alignment: [6, 34, 62, 90] },
  { version: 21, totalData: 714, blocks: 17, ecPerBlock: 26, alignment: [6, 28, 50, 72, 94] },
  { version: 22, totalData: 782, blocks: 17, ecPerBlock: 28, alignment: [6, 26, 50, 74, 98] },
  { version: 23, totalData: 860, blocks: 18, ecPerBlock: 28, alignment: [6, 30, 54, 78, 102] },
  { version: 24, totalData: 914, blocks: 20, ecPerBlock: 28, alignment: [6, 28, 54, 80, 106] },
];

const QUIET_ZONE = 4;

const GF_EXP = new Uint8Array(512);
const GF_LOG = new Uint8Array(256);
{
  let value = 1;
  for (let i = 0; i < 255; i++) {
    GF_EXP[i] = value;
    GF_LOG[value] = i;
    value <<= 1;
    if (value & 0x100) {
      value ^= 0x11d;
    }
  }
  for (let i = 255; i < 512; i++) {
    GF_EXP[i] = GF_EXP[i - 255];
  }
}

function gfMul(a: number, b: number): number {
  if (a === 0 || b === 0) {
    return 0;
  }
  return GF_EXP[GF_LOG[a] + GF_LOG[b]];
}

function rsGenerator(degree: number): Uint8Array {
  let poly = new Uint8Array([1]);
  for (let i = 0; i < degree; i++) {
    const next = new Uint8Array(poly.length + 1);
    const root = GF_EXP[i];
    for (let j = 0; j < poly.length; j++) {
      next[j] ^= poly[j];
      next[j + 1] ^= gfMul(poly[j], root);
    }
    poly = next;
  }
  return poly;
}

function rsEncode(data: Uint8Array, ecCount: number): Uint8Array {
  const generator = rsGenerator(ecCount);
  const remainder = new Uint8Array(ecCount);
  for (let i = 0; i < data.length; i++) {
    const factor = data[i] ^ remainder[0];
    remainder.copyWithin(0, 1);
    remainder[ecCount - 1] = 0;
    if (factor !== 0) {
      for (let j = 0; j < ecCount; j++) {
        remainder[j] ^= gfMul(generator[j + 1], factor);
      }
    }
  }
  return remainder;
}

function selectVersion(byteLength: number): VersionSpec {
  for (const spec of VERSIONS) {
    const { totalData } = spec;
    const headerBits = 4 + (spec.version < 10 ? 8 : 16);
    if (headerBits + byteLength * 8 <= totalData * 8) {
      return spec;
    }
  }
  throw new Error("QR payload exceeds supported version 24 capacity.");
}

function encodeCodewords(bytes: Uint8Array, spec: VersionSpec): Uint8Array {
  const { totalData } = spec;
  const bits: number[] = [];
  const pushBits = (value: number, count: number) => {
    for (let i = count - 1; i >= 0; i--) {
      bits.push((value >>> i) & 1);
    }
  };

  pushBits(0b0100, 4);
  pushBits(bytes.length, spec.version < 10 ? 8 : 16);
  for (const byte of bytes) {
    pushBits(byte, 8);
  }

  const capacityBits = totalData * 8;
  const terminator = Math.min(4, capacityBits - bits.length);
  pushBits(0, terminator);
  while (bits.length % 8 !== 0) {
    bits.push(0);
  }

  const data = new Uint8Array(totalData);
  const byteCount = bits.length / 8;
  for (let i = 0; i < byteCount; i++) {
    let byte = 0;
    for (let b = 0; b < 8; b++) {
      byte = (byte << 1) | bits[i * 8 + b];
    }
    data[i] = byte;
  }
  for (let i = byteCount, pad = 0; i < totalData; i++, pad++) {
    data[i] = pad % 2 === 0 ? 0xec : 0x11;
  }

  const dataBlocks: Uint8Array[] = [];
  const ecBlocks: Uint8Array[] = [];
  const totalBlocks = spec.blocks;
  const shortLength = Math.floor(totalData / totalBlocks);
  const shortBlocks = totalBlocks - (totalData % totalBlocks);
  let offset = 0;
  for (let i = 0; i < totalBlocks; i++) {
    const length = i < shortBlocks ? shortLength : shortLength + 1;
    const block = data.subarray(offset, offset + length);
    offset += length;
    dataBlocks.push(block);
    ecBlocks.push(rsEncode(block, spec.ecPerBlock));
  }
  if (offset !== totalData) throw new Error("QR blocks must consume all data bytes");

  const maxDataLen = Math.ceil(totalData / totalBlocks);
  const result = new Uint8Array(totalData + totalBlocks * spec.ecPerBlock);
  let pos = 0;
  for (let col = 0; col < maxDataLen; col++) {
    for (const block of dataBlocks) {
      if (col < block.length) {
        result[pos++] = block[col];
      }
    }
  }
  for (let col = 0; col < spec.ecPerBlock; col++) {
    for (const block of ecBlocks) {
      result[pos++] = block[col];
    }
  }
  if (pos !== result.length) throw new Error("QR interleaving must fill every codeword");
  return result;
}

function formatBits(mask: number): number {
  const data = (0b00 << 3) | (mask & 0b111);
  let rem = data << 10;
  for (let bit = 14; bit >= 10; bit--) {
    if ((rem >>> bit) & 1) {
      rem ^= 0x537 << (bit - 10);
    }
  }
  return ((data << 10) | rem) ^ 0x5412;
}

function versionBits(version: number): number {
  let rem = version << 12;
  for (let bit = 17; bit >= 12; bit--) {
    if ((rem >>> bit) & 1) {
      rem ^= 0x1f25 << (bit - 12);
    }
  }
  return (version << 12) | rem;
}

function maskBit(mask: number, row: number, col: number): boolean {
  switch (mask) {
    case 0:
      return (row + col) % 2 === 0;
    case 1:
      return row % 2 === 0;
    case 2:
      return col % 3 === 0;
    case 3:
      return (row + col) % 3 === 0;
    case 4:
      return (Math.floor(row / 2) + Math.floor(col / 3)) % 2 === 0;
    case 5:
      return ((row * col) % 2) + ((row * col) % 3) === 0;
    case 6:
      return (((row * col) % 2) + ((row * col) % 3)) % 2 === 0;
    default:
      return (((row + col) % 2) + ((row * col) % 3)) % 2 === 0;
  }
}

function linePenalty(matrix: Uint8Array, size: number, start: number, stride: number): number {
  let score = 0;
  let run = 0;
  let pattern = 0;
  for (let i = 0; i < size; i++) {
    const index = start + i * stride;
    run = i > 0 && matrix[index] === matrix[index - stride] ? run + 1 : 1;
    if (run === 5) score += 3;
    if (run > 5) score++;

    // Penalize finder-like patterns with four light modules on either side.
    pattern = ((pattern << 1) | matrix[index]) & 0x7ff;
    if (i >= 10 && (pattern === 0b10111010000 || pattern === 0b00001011101)) {
      score += 40;
    }
  }
  return score;
}

function penalty(matrix: Uint8Array, size: number): number {
  let score = 0;
  const at = (r: number, c: number) => matrix[r * size + c];

  for (let i = 0; i < size; i++) {
    score += linePenalty(matrix, size, i * size, 1);
    score += linePenalty(matrix, size, i, size);
  }

  for (let r = 0; r < size - 1; r++) {
    for (let c = 0; c < size - 1; c++) {
      const v = at(r, c);
      if (v === at(r, c + 1) && v === at(r + 1, c) && v === at(r + 1, c + 1)) {
        score += 3;
      }
    }
  }

  let dark = 0;
  for (let i = 0; i < matrix.length; i++) {
    dark += matrix[i];
  }
  const percent = (dark * 100) / matrix.length;
  score += Math.floor(Math.abs(percent - 50) / 5) * 10;

  return score;
}

function buildMatrix(
  spec: VersionSpec,
  codewords: Uint8Array,
): { size: number; matrix: Uint8Array } {
  const size = spec.version * 4 + 17;
  const base = new Uint8Array(size * size);
  const reserved = new Uint8Array(size * size);

  const setFn = (r: number, c: number, dark: boolean) => {
    base[r * size + c] = dark ? 1 : 0;
    reserved[r * size + c] = 1;
  };

  const drawFinder = (top: number, left: number) => {
    for (let dr = -1; dr <= 7; dr++) {
      for (let dc = -1; dc <= 7; dc++) {
        const r = top + dr;
        const c = left + dc;
        if (r < 0 || r >= size || c < 0 || c >= size) continue;
        const inOuter = dr >= 0 && dr <= 6 && dc >= 0 && dc <= 6;
        const onBorder = dr === 0 || dr === 6 || dc === 0 || dc === 6;
        const inInner = dr >= 2 && dr <= 4 && dc >= 2 && dc <= 4;
        setFn(r, c, inOuter && (onBorder || inInner));
      }
    }
  };

  drawFinder(0, 0);
  drawFinder(0, size - 7);
  drawFinder(size - 7, 0);

  for (const r of spec.alignment) {
    for (const c of spec.alignment) {
      if (reserved[r * size + c]) continue;
      for (let dr = -2; dr <= 2; dr++) {
        for (let dc = -2; dc <= 2; dc++) {
          const dark = Math.max(Math.abs(dr), Math.abs(dc)) !== 1;
          setFn(r + dr, c + dc, dark);
        }
      }
    }
  }

  for (let i = 8; i < size - 8; i++) {
    if (!reserved[6 * size + i]) setFn(6, i, i % 2 === 0);
    if (!reserved[i * size + 6]) setFn(i, 6, i % 2 === 0);
  }

  for (let i = 0; i < 9; i++) {
    if (i !== 6) {
      reserved[8 * size + i] = 1;
      reserved[i * size + 8] = 1;
    }
  }
  for (let i = 0; i < 8; i++) {
    reserved[8 * size + (size - 1 - i)] = 1;
    reserved[(size - 1 - i) * size + 8] = 1;
  }
  setFn(size - 8, 8, true);

  if (spec.version >= 7) {
    const bits = versionBits(spec.version);
    for (let i = 0; i < 18; i++) {
      const dark = ((bits >>> i) & 1) === 1;
      const a = Math.floor(i / 3);
      const b = size - 11 + (i % 3);
      setFn(a, b, dark);
      setFn(b, a, dark);
    }
  }

  let bitIndex = 0;
  const totalBits = codewords.length * 8;
  for (let right = size - 1; right >= 1; right -= 2) {
    if (right === 6) right = 5;
    const upward = ((right + 1) & 2) === 0;
    for (let step = 0; step < size; step++) {
      const r = upward ? size - 1 - step : step;
      for (let dx = 0; dx < 2; dx++) {
        const c = right - dx;
        if (reserved[r * size + c]) continue;
        let dark = false;
        if (bitIndex < totalBits) {
          dark = ((codewords[bitIndex >>> 3] >>> (7 - (bitIndex & 7))) & 1) === 1;
        }
        base[r * size + c] = dark ? 1 : 0;
        bitIndex++;
      }
    }
  }

  if (bitIndex < totalBits || bitIndex >= totalBits + 8) {
    throw new Error("QR matrix must fit all codewords with fewer than eight remainder bits");
  }

  let bestScore = Number.POSITIVE_INFINITY;
  let bestMatrix = base;

  for (let mask = 0; mask < 8; mask++) {
    const candidate = base.slice();
    for (let r = 0; r < size; r++) {
      for (let c = 0; c < size; c++) {
        if (!reserved[r * size + c] && maskBit(mask, r, c)) {
          candidate[r * size + c] ^= 1;
        }
      }
    }
    const fmt = formatBits(mask);
    for (let i = 0; i < 15; i++) {
      const dark = (fmt >>> i) & 1;
      if (i < 6) {
        candidate[i * size + 8] = dark;
      } else if (i < 8) {
        candidate[(i + 1) * size + 8] = dark;
      } else {
        candidate[(size - 15 + i) * size + 8] = dark;
      }
      if (i < 8) {
        candidate[8 * size + (size - 1 - i)] = dark;
      } else if (i < 9) {
        candidate[8 * size + (15 - i)] = dark;
      } else {
        candidate[8 * size + (14 - i)] = dark;
      }
    }
    const score = penalty(candidate, size);
    if (score < bestScore) {
      bestScore = score;
      bestMatrix = candidate;
    }
  }

  return { size, matrix: bestMatrix };
}

export function encodeQrSvg(text: string): QrSvg {
  if (text.length > VERSIONS[VERSIONS.length - 1].totalData) {
    throw new Error("QR payload exceeds supported version 24 capacity.");
  }
  const bytes = new TextEncoder().encode(text);
  const spec = selectVersion(bytes.length);
  const codewords = encodeCodewords(bytes, spec);
  const { size, matrix } = buildMatrix(spec, codewords);

  const segments: string[] = [];
  for (let r = 0; r < size; r++) {
    let c = 0;
    while (c < size) {
      if (matrix[r * size + c] === 0) {
        c++;
        continue;
      }
      const start = c;
      while (c < size && matrix[r * size + c] === 1) {
        c++;
      }
      const run = c - start;
      segments.push(`M${start + QUIET_ZONE} ${r + QUIET_ZONE}h${run}v1h-${run}z`);
    }
  }

  return {
    size: size + QUIET_ZONE * 2,
    path: segments.join(""),
  };
}
