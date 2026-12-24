/**
 * Offline ISO/IEC 18004 QR Code encoder (Byte mode, ECC Level M, Versions 1..8).
 */

export interface QrMatrix {
  version: number;
  size: number;
  modules: boolean[][];
}

export interface QrSvg {
  version: number;
  viewBoxSize: number;
  path: string;
}

interface VersionSpec {
  version: number;
  totalCodewords: number;
  ecPerBlock: number;
  group1Blocks: number;
  group1Data: number;
  group2Blocks: number;
  group2Data: number;
  alignment: readonly number[];
}

const VERSIONS: readonly VersionSpec[] = [
  { version: 1, totalCodewords: 26, ecPerBlock: 10, group1Blocks: 1, group1Data: 16, group2Blocks: 0, group2Data: 0, alignment: [] },
  { version: 2, totalCodewords: 44, ecPerBlock: 16, group1Blocks: 1, group1Data: 28, group2Blocks: 0, group2Data: 0, alignment: [6, 18] },
  { version: 3, totalCodewords: 70, ecPerBlock: 26, group1Blocks: 1, group1Data: 44, group2Blocks: 0, group2Data: 0, alignment: [6, 22] },
  { version: 4, totalCodewords: 100, ecPerBlock: 18, group1Blocks: 2, group1Data: 32, group2Blocks: 0, group2Data: 0, alignment: [6, 26] },
  { version: 5, totalCodewords: 134, ecPerBlock: 24, group1Blocks: 2, group1Data: 43, group2Blocks: 0, group2Data: 0, alignment: [6, 30] },
  { version: 6, totalCodewords: 172, ecPerBlock: 16, group1Blocks: 4, group1Data: 27, group2Blocks: 0, group2Data: 0, alignment: [6, 34] },
  { version: 7, totalCodewords: 196, ecPerBlock: 18, group1Blocks: 4, group1Data: 31, group2Blocks: 0, group2Data: 0, alignment: [6, 22, 38] },
  { version: 8, totalCodewords: 242, ecPerBlock: 22, group1Blocks: 2, group1Data: 38, group2Blocks: 2, group2Data: 39, alignment: [6, 24, 42] },
];

const GF_EXP = new Uint8Array(512);
const GF_LOG = new Uint8Array(256);
(() => {
  let x = 1;
  for (let i = 0; i < 255; i += 1) {
    GF_EXP[i] = x;
    GF_LOG[x] = i;
    x <<= 1;
    if (x & 0x100) {
      x ^= 0x11d;
    }
  }
  for (let i = 255; i < 512; i += 1) {
    GF_EXP[i] = GF_EXP[i - 255];
  }
})();

function gfMul(a: number, b: number): number {
  if (a === 0 || b === 0) {
    return 0;
  }
  return GF_EXP[GF_LOG[a] + GF_LOG[b]];
}

function rsGeneratorPoly(degree: number): Uint8Array {
  let poly = new Uint8Array([1]);
  for (let i = 0; i < degree; i += 1) {
    const next = new Uint8Array(poly.length + 1);
    const factor = GF_EXP[i];
    for (let j = 0; j < poly.length; j += 1) {
      next[j] ^= poly[j];
      next[j + 1] ^= gfMul(poly[j], factor);
    }
    poly = next;
  }
  return poly;
}

function rsComputeEc(data: Uint8Array, ecCount: number): Uint8Array {
  const gen = rsGeneratorPoly(ecCount);
  const work = new Uint8Array(data.length + ecCount);
  work.set(data, 0);
  for (let i = 0; i < data.length; i += 1) {
    const lead = work[i];
    if (lead !== 0) {
      for (let j = 0; j < gen.length; j += 1) {
        work[i + j] ^= gfMul(gen[j], lead);
      }
    }
  }
  return work.slice(data.length);
}

function dataCapacity(spec: VersionSpec): number {
  return spec.group1Blocks * spec.group1Data + spec.group2Blocks * spec.group2Data;
}

function selectSpec(byteLength: number): VersionSpec {
  for (const spec of VERSIONS) {
    // Byte mode consumes 4 bits mode + 8 bits character count = 2 bytes.
    if (byteLength + 2 <= dataCapacity(spec)) {
      return spec;
    }
  }
  throw new RangeError(`QR payload exceeds Version 8-M capacity (${byteLength} bytes)`);
}

function buildDataCodewords(bytes: Uint8Array, spec: VersionSpec): Uint8Array {
  const totalData = dataCapacity(spec);
  const bits: number[] = [];
  const pushBits = (value: number, width: number) => {
    for (let i = width - 1; i >= 0; i -= 1) {
      bits.push((value >>> i) & 1);
    }
  };

  // Byte mode indicator (0100) + 8-bit length (valid for Versions 1..9)
  pushBits(0b0100, 4);
  pushBits(bytes.length, 8);
  for (const byte of bytes) {
    pushBits(byte, 8);
  }

  const maxBits = totalData * 8;
  const terminator = Math.min(4, maxBits - bits.length);
  for (let i = 0; i < terminator; i += 1) {
    bits.push(0);
  }
  while (bits.length % 8 !== 0) {
    bits.push(0);
  }

  const codewords = new Uint8Array(totalData);
  const byteCount = bits.length / 8;
  for (let i = 0; i < byteCount; i += 1) {
    let val = 0;
    for (let b = 0; b < 8; b += 1) {
      val = (val << 1) | bits[i * 8 + b];
    }
    codewords[i] = val;
  }

  const padBytes = [0xec, 0x11];
  for (let i = byteCount; i < totalData; i += 1) {
    codewords[i] = padBytes[(i - byteCount) % 2];
  }
  return codewords;
}

function interleaveBlocks(data: Uint8Array, spec: VersionSpec): Uint8Array {
  const dataBlocks: Uint8Array[] = [];
  const ecBlocks: Uint8Array[] = [];
  let offset = 0;

  for (let b = 0; b < spec.group1Blocks; b += 1) {
    const slice = data.subarray(offset, offset + spec.group1Data);
    dataBlocks.push(slice);
    ecBlocks.push(rsComputeEc(slice, spec.ecPerBlock));
    offset += spec.group1Data;
  }
  for (let b = 0; b < spec.group2Blocks; b += 1) {
    const slice = data.subarray(offset, offset + spec.group2Data);
    dataBlocks.push(slice);
    ecBlocks.push(rsComputeEc(slice, spec.ecPerBlock));
    offset += spec.group2Data;
  }

  const out = new Uint8Array(spec.totalCodewords);
  let pos = 0;
  const maxDataLen = Math.max(spec.group1Data, spec.group2Data);
  for (let col = 0; col < maxDataLen; col += 1) {
    for (const blk of dataBlocks) {
      if (col < blk.length) {
        out[pos] = blk[col];
        pos += 1;
      }
    }
  }
  for (let col = 0; col < spec.ecPerBlock; col += 1) {
    for (const blk of ecBlocks) {
      out[pos] = blk[col];
      pos += 1;
    }
  }
  return out;
}

function createGrid(size: number): { modules: boolean[][]; reserved: boolean[][] } {
  const modules = Array.from({ length: size }, () => Array<boolean>(size).fill(false));
  const reserved = Array.from({ length: size }, () => Array<boolean>(size).fill(false));
  return { modules, reserved };
}

function placeFinder(
  modules: boolean[][],
  reserved: boolean[][],
  top: number,
  left: number,
  size: number,
) {
  for (let dr = -1; dr <= 7; dr += 1) {
    for (let dc = -1; dc <= 7; dc += 1) {
      const r = top + dr;
      const c = left + dc;
      if (r < 0 || r >= size || c < 0 || c >= size) {
        continue;
      }
      reserved[r][c] = true;
      if (dr === -1 || dr === 7 || dc === -1 || dc === 7) {
        modules[r][c] = false;
      } else if (
        dr === 0 ||
        dr === 6 ||
        dc === 0 ||
        dc === 6 ||
        (dr >= 2 && dr <= 4 && dc >= 2 && dc <= 4)
      ) {
        modules[r][c] = true;
      } else {
        modules[r][c] = false;
      }
    }
  }
}

function placeAlignment(
  modules: boolean[][],
  reserved: boolean[][],
  centerRow: number,
  centerCol: number,
) {
  for (let dr = -2; dr <= 2; dr += 1) {
    for (let dc = -2; dc <= 2; dc += 1) {
      const r = centerRow + dr;
      const c = centerCol + dc;
      reserved[r][c] = true;
      const dist = Math.max(Math.abs(dr), Math.abs(dc));
      modules[r][c] = dist === 2 || dist === 0;
    }
  }
}

function setupFunctionPatterns(spec: VersionSpec): {
  modules: boolean[][];
  reserved: boolean[][];
} {
  const size = spec.version * 4 + 17;
  const { modules, reserved } = createGrid(size);

  placeFinder(modules, reserved, 0, 0, size);
  placeFinder(modules, reserved, 0, size - 7, size);
  placeFinder(modules, reserved, size - 7, 0, size);

  // Alignment patterns
  const coords = spec.alignment;
  for (const r of coords) {
    for (const c of coords) {
      if (reserved[r][c]) {
        continue;
      }
      placeAlignment(modules, reserved, r, c);
    }
  }

  // Timing patterns
  for (let i = 8; i < size - 8; i += 1) {
    const dark = i % 2 === 0;
    if (!reserved[6][i]) {
      reserved[6][i] = true;
      modules[6][i] = dark;
    }
    if (!reserved[i][6]) {
      reserved[i][6] = true;
      modules[i][6] = dark;
    }
  }

  // Dark module
  modules[4 * spec.version + 9][8] = true;
  reserved[4 * spec.version + 9][8] = true;

  // Reserve format info cells (values filled per mask later)
  for (let i = 0; i < 9; i += 1) {
    if (i !== 6) {
      reserved[8][i] = true;
      reserved[i][8] = true;
    }
  }
  for (let i = 0; i < 8; i += 1) {
    reserved[8][size - 1 - i] = true;
    if (i < 7) {
      reserved[size - 1 - i][8] = true;
    }
  }

  // Version info for Version >= 7
  if (spec.version >= 7) {
    let bits = spec.version << 12;
    for (let i = 17; i >= 12; i -= 1) {
      if ((bits >>> i) & 1) {
        bits ^= 0x1f25 << (i - 12);
      }
    }
    const info = (spec.version << 12) | bits;
    for (let i = 0; i < 18; i += 1) {
      const dark = ((info >>> i) & 1) === 1;
      const a = Math.floor(i / 3);
      const b = i % 3;
      reserved[a][size - 11 + b] = true;
      modules[a][size - 11 + b] = dark;
      reserved[size - 11 + b][a] = true;
      modules[size - 11 + b][a] = dark;
    }
  }

  return { modules, reserved };
}

function placeCodewords(
  modules: boolean[][],
  reserved: boolean[][],
  codewords: Uint8Array,
) {
  const size = modules.length;
  const totalBits = codewords.length * 8;
  let bitIndex = 0;
  let upward = true;

  for (let rightCol = size - 1; rightCol >= 1; rightCol -= 2) {
    if (rightCol === 6) {
      rightCol -= 1;
    }
    for (let step = 0; step < size; step += 1) {
      const r = upward ? size - 1 - step : step;
      for (const dc of [0, -1]) {
        const c = rightCol + dc;
        if (reserved[r][c]) {
          continue;
        }
        let bit = false;
        if (bitIndex < totalBits) {
          const byte = codewords[bitIndex >>> 3];
          bit = ((byte >>> (7 - (bitIndex & 7))) & 1) === 1;
          bitIndex += 1;
        }
        modules[r][c] = bit;
      }
    }
    upward = !upward;
  }
}

function maskMatches(mask: number, r: number, c: number): boolean {
  switch (mask) {
    case 0:
      return (r + c) % 2 === 0;
    case 1:
      return r % 2 === 0;
    case 2:
      return c % 3 === 0;
    case 3:
      return (r + c) % 3 === 0;
    case 4:
      return (Math.floor(r / 2) + Math.floor(c / 3)) % 2 === 0;
    case 5:
      return ((r * c) % 2) + ((r * c) % 3) === 0;
    case 6:
      return (((r * c) % 2) + ((r * c) % 3)) % 2 === 0;
    default:
      return (((r + c) % 2) + ((r * c) % 3)) % 2 === 0;
  }
}

function writeFormatInfo(modules: boolean[][], mask: number) {
  const size = modules.length;
  // Error correction level M = 00
  const data = mask & 7;
  let bits = data << 10;
  for (let i = 14; i >= 10; i -= 1) {
    if ((bits >>> i) & 1) {
      bits ^= 0x537 << (i - 10);
    }
  }
  const format = ((data << 10) | bits) ^ 0x5412;

  for (let i = 0; i < 15; i += 1) {
    const dark = ((format >>> i) & 1) === 1;
    // Copy 1: top-left (bits 0..14 from top-vertical up to left-horizontal)
    if (i < 6) {
      modules[i][8] = dark;
    } else if (i < 8) {
      modules[i + 1][8] = dark;
    } else if (i === 8) {
      modules[8][7] = dark;
    } else {
      modules[8][14 - i] = dark;
    }

    // Copy 2: bottom-left & top-right
    if (i < 8) {
      modules[8][size - 1 - i] = dark;
    } else {
      modules[size - 15 + i][8] = dark;
    }
  }
}

function penaltyScore(modules: boolean[][]): number {
  const size = modules.length;
  let score = 0;

  // N1: 5+ adjacent modules of same color in row/column
  for (let r = 0; r < size; r += 1) {
    let runColor = modules[r][0];
    let runLen = 1;
    for (let c = 1; c < size; c += 1) {
      if (modules[r][c] === runColor) {
        runLen += 1;
      } else {
        if (runLen >= 5) {
          score += 3 + (runLen - 5);
        }
        runColor = modules[r][c];
        runLen = 1;
      }
    }
    if (runLen >= 5) {
      score += 3 + (runLen - 5);
    }
  }

  for (let c = 0; c < size; c += 1) {
    let runColor = modules[0][c];
    let runLen = 1;
    for (let r = 1; r < size; r += 1) {
      if (modules[r][c] === runColor) {
        runLen += 1;
      } else {
        if (runLen >= 5) {
          score += 3 + (runLen - 5);
        }
        runColor = modules[r][c];
        runLen = 1;
      }
    }
    if (runLen >= 5) {
      score += 3 + (runLen - 5);
    }
  }

  // N2: 2x2 blocks of same color
  for (let r = 0; r < size - 1; r += 1) {
    for (let c = 0; c < size - 1; c += 1) {
      const color = modules[r][c];
      if (
        modules[r][c + 1] === color &&
        modules[r + 1][c] === color &&
        modules[r + 1][c + 1] === color
      ) {
        score += 3;
      }
    }
  }

  // N3: finder-like 1:1:3:1:1 pattern with 4 light modules on either side
  const isFinderSeq = (seq: boolean[], start: number): boolean =>
    seq[start] &&
    !seq[start + 1] &&
    seq[start + 2] &&
    seq[start + 3] &&
    seq[start + 4] &&
    !seq[start + 5] &&
    seq[start + 6];
  const fourLight = (seq: boolean[], start: number): boolean =>
    !seq[start] && !seq[start + 1] && !seq[start + 2] && !seq[start + 3];

  const checkLine = (line: boolean[]) => {
    for (let i = 0; i <= line.length - 11; i += 1) {
      if (
        (fourLight(line, i) && isFinderSeq(line, i + 4)) ||
        (isFinderSeq(line, i) && fourLight(line, i + 7))
      ) {
        score += 40;
      }
    }
  };

  for (let r = 0; r < size; r += 1) {
    checkLine(modules[r]);
  }
  for (let c = 0; c < size; c += 1) {
    const col: boolean[] = [];
    for (let r = 0; r < size; r += 1) {
      col.push(modules[r][c]);
    }
    checkLine(col);
  }

  // N4: dark module ratio deviation from 50%
  let dark = 0;
  for (let r = 0; r < size; r += 1) {
    for (let c = 0; c < size; c += 1) {
      if (modules[r][c]) {
        dark += 1;
      }
    }
  }
  const percent = (dark * 100) / (size * size);
  const k = Math.floor(Math.abs(percent - 50) / 5);
  score += k * 10;

  return score;
}

export function encodeQrMatrix(text: string): QrMatrix {
  const bytes = new TextEncoder().encode(text);
  const spec = selectSpec(bytes.length);
  const data = buildDataCodewords(bytes, spec);
  const stream = interleaveBlocks(data, spec);
  const { modules: base, reserved } = setupFunctionPatterns(spec);
  placeCodewords(base, reserved, stream);

  const size = base.length;
  let bestScore = Number.POSITIVE_INFINITY;
  let bestModules = base;

  for (let mask = 0; mask < 8; mask += 1) {
    const candidate = base.map((row, r) =>
      row.map((val, c) => (!reserved[r][c] && maskMatches(mask, r, c) ? !val : val)),
    );
    writeFormatInfo(candidate, mask);
    const score = penaltyScore(candidate);
    if (score < bestScore) {
      bestScore = score;
      bestModules = candidate;
    }
  }

  return {
    version: spec.version,
    size,
    modules: bestModules,
  };
}

export function qrSvgPath(text: string, quietZone = 4): QrSvg {
  const matrix = encodeQrMatrix(text);
  const parts: string[] = [];
  for (let r = 0; r < matrix.size; r += 1) {
    const y = r + quietZone;
    let c = 0;
    while (c < matrix.size) {
      if (!matrix.modules[r][c]) {
        c += 1;
        continue;
      }
      const start = c;
      while (c < matrix.size && matrix.modules[r][c]) {
        c += 1;
      }
      parts.push(`M${start + quietZone},${y}h${c - start}v1h-${c - start}z`);
    }
  }
  return {
    version: matrix.version,
    viewBoxSize: matrix.size + quietZone * 2,
    path: parts.join(''),
  };
}
