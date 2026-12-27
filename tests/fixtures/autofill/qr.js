// Pure zero-dependency ES module implementing ISO/IEC 18004 QR Code encoding
// (Byte mode, Versions 1..10, EC level M with fallback to L), QR rendering
// (luma buffer, SVG, Canvas, Data URL), RFC 4648 Base32, and RFC 6238 TOTP.

const BASE32_ALPHABET = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567';

// GF(256) tables for primitive polynomial x^8 + x^4 + x^3 + x^2 + 1 (0x11d)
const GF_EXP = new Uint8Array(512);
const GF_LOG = new Uint8Array(256);
{
  let x = 1;
  for (let i = 0; i < 255; i++) {
    GF_EXP[i] = x;
    GF_LOG[x] = i;
    x <<= 1;
    if (x & 0x100) {
      x ^= 0x11d;
    }
  }
  for (let i = 255; i < 512; i++) {
    GF_EXP[i] = GF_EXP[i - 255];
  }
}

function gfMul(a, b) {
  if (a === 0 || b === 0) return 0;
  return GF_EXP[GF_LOG[a] + GF_LOG[b]];
}

const RS_GEN_CACHE = new Map();

function rsGeneratorPoly(ecCount) {
  let gen = RS_GEN_CACHE.get(ecCount);
  if (gen) return gen;
  gen = new Uint8Array([1]);
  for (let i = 0; i < ecCount; i++) {
    const next = new Uint8Array(gen.length + 1);
    const root = GF_EXP[i];
    for (let j = 0; j < gen.length; j++) {
      next[j] ^= gen[j];
      next[j + 1] ^= gfMul(gen[j], root);
    }
    gen = next;
  }
  RS_GEN_CACHE.set(ecCount, gen);
  return gen;
}

function rsComputeRemainder(data, ecCount) {
  const gen = rsGeneratorPoly(ecCount);
  const rem = new Uint8Array(ecCount);
  for (let i = 0; i < data.length; i++) {
    const factor = data[i] ^ rem[0];
    for (let j = 0; j < ecCount - 1; j++) {
      rem[j] = rem[j + 1] ^ gfMul(gen[j + 1], factor);
    }
    rem[ecCount - 1] = gfMul(gen[ecCount], factor);
  }
  return rem;
}

// ISO/IEC 18004 Table 1 & Table 9 (Versions 1..10)
// Index 0 is unused so index === version.
const TOTAL_CODEWORDS = [0, 26, 44, 70, 100, 134, 172, 196, 242, 292, 346];

// [ecCodewordsPerBlock, numBlocks] per version (1..10)
const EC_SPECS = {
  M: [
    null,
    [10, 1], // v1: 16 data
    [16, 1], // v2: 28 data
    [26, 1], // v3: 44 data
    [18, 2], // v4: 64 data (2x32)
    [24, 2], // v5: 86 data (2x43)
    [16, 4], // v6: 108 data (4x27)
    [18, 4], // v7: 124 data (4x31)
    [22, 4], // v8: 154 data (2x38 + 2x39)
    [22, 5], // v9: 182 data (3x36 + 2x37)
    [26, 5], // v10: 216 data (4x43 + 1x44)
  ],
  L: [
    null,
    [7, 1],  // v1: 19 data
    [10, 1], // v2: 34 data
    [15, 1], // v3: 55 data
    [20, 1], // v4: 80 data
    [26, 1], // v5: 108 data
    [18, 2], // v6: 136 data (2x68)
    [20, 2], // v7: 156 data (2x78)
    [24, 2], // v8: 194 data (2x97)
    [30, 2], // v9: 232 data (2x116)
    [18, 4], // v10: 274 data (2x68 + 2x69)
  ],
};

// ISO/IEC 18004 Table 12 format indicator bits
const EC_FORMAT_BITS = {
  L: 0b01,
  M: 0b00,
};

// ISO/IEC 18004 Annex E Table E.1 alignment pattern center coordinates (v1..v10)
const ALIGNMENT_CENTERS = [
  [],
  [],
  [6, 18],
  [6, 22],
  [6, 26],
  [6, 30],
  [6, 34],
  [6, 22, 38],
  [6, 24, 42],
  [6, 26, 46],
  [6, 28, 50],
];

const UTF8_ENCODER = new TextEncoder();

function getDataCodewordCapacity(version, ecLevel) {
  const [ecPerBlock, numBlocks] = EC_SPECS[ecLevel][version];
  return TOTAL_CODEWORDS[version] - ecPerBlock * numBlocks;
}

function getMaxBytePayload(version, ecLevel) {
  const dataCw = getDataCodewordCapacity(version, ecLevel);
  const headerBits = 4 + (version <= 9 ? 8 : 16);
  return Math.floor((dataCw * 8 - headerBits) / 8);
}

function selectVersionAndEc(byteLength) {
  for (let version = 1; version <= 10; version++) {
    if (byteLength <= getMaxBytePayload(version, 'M')) {
      return { version, ecLevel: 'M' };
    }
  }
  for (let version = 1; version <= 10; version++) {
    if (byteLength <= getMaxBytePayload(version, 'L')) {
      return { version, ecLevel: 'L' };
    }
  }
  const maxBytes = getMaxBytePayload(10, 'L');
  throw new RangeError(
    `QR payload length (${byteLength} bytes) exceeds version 10-L capacity (${maxBytes} bytes)`
  );
}

function buildDataCodewords(bytes, version, ecLevel) {
  const totalDataCw = getDataCodewordCapacity(version, ecLevel);
  const capacityBits = totalDataCw * 8;
  const out = new Uint8Array(totalDataCw);
  let bitPos = 0;

  const appendBits = (value, length) => {
    for (let i = length - 1; i >= 0; i--) {
      if ((value >>> i) & 1) {
        out[bitPos >> 3] |= 1 << (7 - (bitPos & 7));
      }
      bitPos++;
    }
  };

  // Byte mode indicator (0100) + character count indicator (8 bits v1..9, 16 bits v10)
  appendBits(0b0100, 4);
  appendBits(bytes.length, version <= 9 ? 8 : 16);
  for (let i = 0; i < bytes.length; i++) {
    appendBits(bytes[i], 8);
  }

  // Terminator (up to 4 zero bits)
  const terminatorLen = Math.min(4, capacityBits - bitPos);
  bitPos += terminatorLen;

  // Pad to next byte boundary
  if (bitPos & 7) {
    bitPos += 8 - (bitPos & 7);
  }

  // Pad codewords alternating 0xEC and 0x11
  let bytePos = bitPos >> 3;
  let padToggle = 0;
  while (bytePos < totalDataCw) {
    out[bytePos++] = padToggle === 0 ? 0xec : 0x11;
    padToggle ^= 1;
  }

  return out;
}

function interleaveWithEc(dataCodewords, version, ecLevel) {
  const totalCw = TOTAL_CODEWORDS[version];
  const [ecPerBlock, numBlocks] = EC_SPECS[ecLevel][version];
  const g2Blocks = totalCw % numBlocks;
  const g1Blocks = numBlocks - g2Blocks;
  const g1DataCw = Math.floor(dataCodewords.length / numBlocks);
  const g2DataCw = g1DataCw + 1;

  const dataBlocks = new Array(numBlocks);
  const ecBlocks = new Array(numBlocks);
  let offset = 0;

  for (let b = 0; b < numBlocks; b++) {
    const blockLen = b < g1Blocks ? g1DataCw : g2DataCw;
    const blockData = dataCodewords.subarray(offset, offset + blockLen);
    offset += blockLen;
    dataBlocks[b] = blockData;
    ecBlocks[b] = rsComputeRemainder(blockData, ecPerBlock);
  }

  const interleaved = new Uint8Array(totalCw);
  let outIdx = 0;
  const maxDataLen = g2Blocks > 0 ? g2DataCw : g1DataCw;

  for (let i = 0; i < maxDataLen; i++) {
    for (let b = 0; b < numBlocks; b++) {
      if (i < dataBlocks[b].length) {
        interleaved[outIdx++] = dataBlocks[b][i];
      }
    }
  }
  for (let i = 0; i < ecPerBlock; i++) {
    for (let b = 0; b < numBlocks; b++) {
      interleaved[outIdx++] = ecBlocks[b][i];
    }
  }

  return interleaved;
}

function computeFormatBits(ecLevel, maskPattern) {
  const data = (EC_FORMAT_BITS[ecLevel] << 3) | (maskPattern & 7);
  let rem = data << 10;
  // BCH(15, 5) generator polynomial: x^10 + x^8 + x^5 + x^4 + x^2 + x + 1 (0x537)
  for (let bit = 14; bit >= 10; bit--) {
    if ((rem >>> bit) & 1) {
      rem ^= 0x537 << (bit - 10);
    }
  }
  return ((data << 10) | rem) ^ 0x5412;
}

function computeVersionBits(version) {
  let rem = version << 12;
  // Golay(18, 6) generator polynomial: x^12 + x^11 + x^10 + x^9 + x^8 + x^5 + x^2 + 1 (0x1f25)
  for (let bit = 17; bit >= 12; bit--) {
    if ((rem >>> bit) & 1) {
      rem ^= 0x1f25 << (bit - 12);
    }
  }
  return (version << 12) | rem;
}

function createBaseMatrix(version) {
  const size = 4 * version + 17;
  const modules = new Uint8Array(size * size);
  const isFunction = new Uint8Array(size * size);

  const setFunction = (r, c, dark) => {
    const idx = r * size + c;
    modules[idx] = dark ? 1 : 0;
    isFunction[idx] = 1;
  };

  // Finder patterns (7x7) + 1-module light separators
  const finderCenters = [
    [3, 3],
    [3, size - 4],
    [size - 4, 3],
  ];
  for (const [cy, cx] of finderCenters) {
    for (let dy = -4; dy <= 4; dy++) {
      for (let dx = -4; dx <= 4; dx++) {
        const r = cy + dy;
        const c = cx + dx;
        if (r >= 0 && r < size && c >= 0 && c < size) {
          const dist = Math.max(Math.abs(dy), Math.abs(dx));
          setFunction(r, c, dist !== 2 && dist !== 4);
        }
      }
    }
  }

  // Timing patterns
  for (let i = 8; i < size - 8; i++) {
    const dark = (i & 1) === 0;
    setFunction(6, i, dark);
    setFunction(i, 6, dark);
  }

  // Alignment patterns (versions 2..10)
  const centers = ALIGNMENT_CENTERS[version];
  const last = size - 7;
  for (let i = 0; i < centers.length; i++) {
    for (let j = 0; j < centers.length; j++) {
      const cy = centers[i];
      const cx = centers[j];
      if ((cy === 6 && cx === 6) || (cy === 6 && cx === last) || (cy === last && cx === 6)) {
        continue;
      }
      for (let dy = -2; dy <= 2; dy++) {
        for (let dx = -2; dx <= 2; dx++) {
          const dist = Math.max(Math.abs(dy), Math.abs(dx));
          setFunction(cy + dy, cx + dx, dist !== 1);
        }
      }
    }
  }

  // Reserve format info areas and place fixed dark module at (4*v + 9, 8)
  for (let i = 0; i <= 8; i++) {
    if (i !== 6) {
      setFunction(8, i, false);
      setFunction(i, 8, false);
    }
  }
  for (let i = 0; i < 8; i++) {
    setFunction(8, size - 1 - i, false);
  }
  for (let i = 0; i < 7; i++) {
    setFunction(size - 1 - i, 8, false);
  }
  setFunction(4 * version + 9, 8, true);

  // Version info blocks for versions 7..10
  if (version >= 7) {
    const vBits = computeVersionBits(version);
    for (let i = 0; i < 18; i++) {
      const bit = ((vBits >>> i) & 1) === 1;
      const a = Math.floor(i / 3);
      const b = i % 3;
      setFunction(size - 11 + b, a, bit);
      setFunction(a, size - 11 + b, bit);
    }
  }

  return { size, modules, isFunction };
}

function writeFormatInfo(modules, size, ecLevel, maskPattern) {
  const formatBits = computeFormatBits(ecLevel, maskPattern);

  // Copy 1 around top-left finder
  for (let i = 0; i <= 5; i++) {
    modules[8 * size + i] = (formatBits >>> (14 - i)) & 1;
  }
  modules[8 * size + 7] = (formatBits >>> 8) & 1;
  modules[8 * size + 8] = (formatBits >>> 7) & 1;
  modules[7 * size + 8] = (formatBits >>> 6) & 1;
  for (let i = 0; i <= 5; i++) {
    modules[(5 - i) * size + 8] = (formatBits >>> (5 - i)) & 1;
  }

  // Copy 2 split between bottom-left (bits 14..8) and top-right (bits 7..0)
  for (let i = 0; i < 7; i++) {
    modules[(size - 1 - i) * size + 8] = (formatBits >>> (14 - i)) & 1;
  }
  for (let i = 0; i < 8; i++) {
    modules[8 * size + (size - 8 + i)] = (formatBits >>> (7 - i)) & 1;
  }
}

function placeDataBits(modules, isFunction, size, codewords) {
  const totalBits = codewords.length * 8;
  let bitIdx = 0;
  let upward = true;

  for (let right = size - 1; right >= 1; right -= 2) {
    if (right === 6) {
      right = 5;
    }
    for (let step = 0; step < size; step++) {
      const r = upward ? size - 1 - step : step;
      for (let dx = 0; dx < 2; dx++) {
        const c = right - dx;
        const idx = r * size + c;
        if (!isFunction[idx]) {
          const bit =
            bitIdx < totalBits
              ? (codewords[bitIdx >> 3] >>> (7 - (bitIdx & 7))) & 1
              : 0;
          modules[idx] = bit;
          bitIdx++;
        }
      }
    }
    upward = !upward;
  }
}

function shouldFlipMask(maskPattern, r, c) {
  switch (maskPattern) {
    case 0:
      return ((r + c) & 1) === 0;
    case 1:
      return (r & 1) === 0;
    case 2:
      return c % 3 === 0;
    case 3:
      return (r + c) % 3 === 0;
    case 4:
      return ((Math.floor(r / 2) + Math.floor(c / 3)) & 1) === 0;
    case 5:
      return ((r * c) % 2) + ((r * c) % 3) === 0;
    case 6:
      return ((((r * c) % 2) + ((r * c) % 3)) & 1) === 0;
    case 7:
      return ((((r + c) % 2) + ((r * c) % 3)) & 1) === 0;
    default:
      return false;
  }
}

function evaluatePenalty(modules, size) {
  let penalty = 0;

  // N1: 5+ consecutive same-color modules in rows and columns
  for (let r = 0; r < size; r++) {
    let runColor = modules[r * size];
    let runLen = 1;
    for (let c = 1; c < size; c++) {
      const v = modules[r * size + c];
      if (v === runColor) {
        runLen++;
      } else {
        if (runLen >= 5) penalty += runLen - 2;
        runColor = v;
        runLen = 1;
      }
    }
    if (runLen >= 5) penalty += runLen - 2;
  }
  for (let c = 0; c < size; c++) {
    let runColor = modules[c];
    let runLen = 1;
    for (let r = 1; r < size; r++) {
      const v = modules[r * size + c];
      if (v === runColor) {
        runLen++;
      } else {
        if (runLen >= 5) penalty += runLen - 2;
        runColor = v;
        runLen = 1;
      }
    }
    if (runLen >= 5) penalty += runLen - 2;
  }

  // N2: 2x2 same-color blocks
  for (let r = 0; r < size - 1; r++) {
    const rowOff = r * size;
    const nextOff = rowOff + size;
    for (let c = 0; c < size - 1; c++) {
      const v = modules[rowOff + c];
      if (
        v === modules[rowOff + c + 1] &&
        v === modules[nextOff + c] &&
        v === modules[nextOff + c + 1]
      ) {
        penalty += 3;
      }
    }
  }

  // N3: 1:1:3:1:1 finder-like pattern with 4 light modules on either side
  for (let r = 0; r < size; r++) {
    const off = r * size;
    for (let c = 0; c <= size - 11; c++) {
      if (
        (modules[off + c] === 1 &&
          modules[off + c + 1] === 0 &&
          modules[off + c + 2] === 1 &&
          modules[off + c + 3] === 1 &&
          modules[off + c + 4] === 1 &&
          modules[off + c + 5] === 0 &&
          modules[off + c + 6] === 1 &&
          modules[off + c + 7] === 0 &&
          modules[off + c + 8] === 0 &&
          modules[off + c + 9] === 0 &&
          modules[off + c + 10] === 0) ||
        (modules[off + c] === 0 &&
          modules[off + c + 1] === 0 &&
          modules[off + c + 2] === 0 &&
          modules[off + c + 3] === 0 &&
          modules[off + c + 4] === 1 &&
          modules[off + c + 5] === 0 &&
          modules[off + c + 6] === 1 &&
          modules[off + c + 7] === 1 &&
          modules[off + c + 8] === 1 &&
          modules[off + c + 9] === 0 &&
          modules[off + c + 10] === 1)
      ) {
        penalty += 40;
      }
    }
  }
  for (let c = 0; c < size; c++) {
    for (let r = 0; r <= size - 11; r++) {
      if (
        (modules[r * size + c] === 1 &&
          modules[(r + 1) * size + c] === 0 &&
          modules[(r + 2) * size + c] === 1 &&
          modules[(r + 3) * size + c] === 1 &&
          modules[(r + 4) * size + c] === 1 &&
          modules[(r + 5) * size + c] === 0 &&
          modules[(r + 6) * size + c] === 1 &&
          modules[(r + 7) * size + c] === 0 &&
          modules[(r + 8) * size + c] === 0 &&
          modules[(r + 9) * size + c] === 0 &&
          modules[(r + 10) * size + c] === 0) ||
        (modules[r * size + c] === 0 &&
          modules[(r + 1) * size + c] === 0 &&
          modules[(r + 2) * size + c] === 0 &&
          modules[(r + 3) * size + c] === 0 &&
          modules[(r + 4) * size + c] === 1 &&
          modules[(r + 5) * size + c] === 0 &&
          modules[(r + 6) * size + c] === 1 &&
          modules[(r + 7) * size + c] === 1 &&
          modules[(r + 8) * size + c] === 1 &&
          modules[(r + 9) * size + c] === 0 &&
          modules[(r + 10) * size + c] === 1)
      ) {
        penalty += 40;
      }
    }
  }

  // N4: dark module balance around 50%
  let darkCount = 0;
  const total = size * size;
  for (let i = 0; i < total; i++) {
    darkCount += modules[i];
  }
  const k = Math.floor(Math.abs(darkCount * 20 - total * 10) / total);
  penalty += k * 10;

  return penalty;
}

export function encodeQrMatrix(text) {
  if (typeof text !== 'string') {
    throw new TypeError('QR payload must be a string');
  }
  const bytes = UTF8_ENCODER.encode(text);
  const { version, ecLevel } = selectVersionAndEc(bytes.length);
  const dataCodewords = buildDataCodewords(bytes, version, ecLevel);
  const interleaved = interleaveWithEc(dataCodewords, version, ecLevel);

  const { size, modules: baseModules, isFunction } = createBaseMatrix(version);
  placeDataBits(baseModules, isFunction, size, interleaved);

  let bestModules = null;
  let bestPenalty = Infinity;

  for (let mask = 0; mask < 8; mask++) {
    const candidate = new Uint8Array(baseModules);
    for (let r = 0; r < size; r++) {
      const rowOff = r * size;
      for (let c = 0; c < size; c++) {
        const idx = rowOff + c;
        if (!isFunction[idx] && shouldFlipMask(mask, r, c)) {
          candidate[idx] ^= 1;
        }
      }
    }
    writeFormatInfo(candidate, size, ecLevel, mask);
    const penalty = evaluatePenalty(candidate, size);
    if (penalty < bestPenalty) {
      bestPenalty = penalty;
      bestModules = candidate;
    }
  }

  return { size, version, ecLevel, modules: bestModules };
}

export function renderQrLuma(text, { targetEdge = 256, quietModules = 4 } = {}) {
  const { size, modules } = encodeQrMatrix(text);
  const totalModules = size + 2 * quietModules;
  const scale = Math.max(1, Math.floor(targetEdge / totalModules));
  const width = totalModules * scale;
  const height = width;
  const luma = new Uint8Array(width * height);
  luma.fill(255);

  for (let r = 0; r < size; r++) {
    const rowOff = r * size;
    const py0 = (r + quietModules) * scale;
    for (let c = 0; c < size; c++) {
      if (modules[rowOff + c] === 1) {
        const px0 = (c + quietModules) * scale;
        for (let dy = 0; dy < scale; dy++) {
          const lineOff = (py0 + dy) * width + px0;
          for (let dx = 0; dx < scale; dx++) {
            luma[lineOff + dx] = 0;
          }
        }
      }
    }
  }

  return { width, height, luma };
}

export function renderQrSvg(text, { sizePx = 220, quietModules = 4 } = {}) {
  const { size, modules } = encodeQrMatrix(text);
  const totalModules = size + 2 * quietModules;
  const parts = [];

  for (let r = 0; r < size; r++) {
    const rowOff = r * size;
    const y = r + quietModules;
    let c = 0;
    while (c < size) {
      if (modules[rowOff + c] === 1) {
        const start = c;
        while (c < size && modules[rowOff + c] === 1) {
          c++;
        }
        const runLen = c - start;
        parts.push(`M${start + quietModules} ${y}h${runLen}v1h-${runLen}z`);
      } else {
        c++;
      }
    }
  }

  return (
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${totalModules} ${totalModules}" ` +
    `width="${sizePx}" height="${sizePx}" shape-rendering="crispEdges">` +
    `<rect width="${totalModules}" height="${totalModules}" fill="#ffffff"/>` +
    `<path d="${parts.join('')}" fill="#000000"/>` +
    `</svg>`
  );
}

export function renderQrCanvas(canvas, text, { sizePx = 220, quietModules = 4 } = {}) {
  if (!canvas || typeof canvas.getContext !== 'function') {
    throw new TypeError('Expected a canvas element with getContext()');
  }
  const { size, modules } = encodeQrMatrix(text);
  const totalModules = size + 2 * quietModules;
  const scale = Math.max(1, Math.floor(sizePx / totalModules));
  const width = totalModules * scale;
  const height = width;

  canvas.width = width;
  canvas.height = height;
  const ctx = canvas.getContext('2d');
  if (!ctx) {
    throw new Error('Failed to acquire 2D canvas context');
  }
  ctx.imageSmoothingEnabled = false;
  ctx.fillStyle = '#ffffff';
  ctx.fillRect(0, 0, width, height);
  ctx.fillStyle = '#000000';

  for (let r = 0; r < size; r++) {
    const rowOff = r * size;
    const y = (r + quietModules) * scale;
    let c = 0;
    while (c < size) {
      if (modules[rowOff + c] === 1) {
        const start = c;
        while (c < size && modules[rowOff + c] === 1) {
          c++;
        }
        ctx.fillRect((start + quietModules) * scale, y, (c - start) * scale, scale);
      } else {
        c++;
      }
    }
  }

  return { width, height };
}

export function renderQrDataUrl(text, { sizePx = 220, quietModules = 4 } = {}) {
  if (typeof document !== 'undefined' && typeof document.createElement === 'function') {
    const canvas = document.createElement('canvas');
    renderQrCanvas(canvas, text, { sizePx, quietModules });
    return canvas.toDataURL('image/png');
  }
  const svg = renderQrSvg(text, { sizePx, quietModules });
  return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
}

export function randomSyntheticBase32(byteLength = 20) {
  if (!Number.isInteger(byteLength) || byteLength <= 0) {
    throw new RangeError('byteLength must be a positive integer');
  }
  const bytes = new Uint8Array(byteLength);
  globalThis.crypto.getRandomValues(bytes);

  let out = '';
  let bits = 0;
  let value = 0;
  for (let i = 0; i < bytes.length; i++) {
    value = (value << 8) | bytes[i];
    bits += 8;
    while (bits >= 5) {
      out += BASE32_ALPHABET[(value >>> (bits - 5)) & 31];
      bits -= 5;
    }
  }
  if (bits > 0) {
    out += BASE32_ALPHABET[(value << (5 - bits)) & 31];
  }
  return out;
}

export function decodeBase32(input) {
  if (typeof input !== 'string') {
    throw new TypeError('Base32 input must be a string');
  }
  const cleaned = input.replace(/[\s-]+/g, '').toUpperCase().replace(/=+$/, '');
  if (cleaned.length === 0) {
    return new Uint8Array(0);
  }
  const out = new Uint8Array(Math.floor((cleaned.length * 5) / 8));
  let bits = 0;
  let value = 0;
  let outIdx = 0;

  for (let i = 0; i < cleaned.length; i++) {
    const ch = cleaned[i];
    const idx = BASE32_ALPHABET.indexOf(ch);
    if (idx === -1) {
      throw new Error(`Invalid Base32 character: ${ch}`);
    }
    value = (value << 5) | idx;
    bits += 5;
    if (bits >= 8) {
      out[outIdx++] = (value >>> (bits - 8)) & 0xff;
      bits -= 8;
    }
  }

  return out;
}

export function buildTotpUri({
  issuer = 'KeevaLab',
  account = 'alice.demo@localhost',
  secret,
  digits = 6,
  period = 30,
} = {}) {
  if (typeof secret !== 'string' || secret.trim().length === 0) {
    throw new Error('TOTP secret must be a non-empty Base32 string');
  }
  const cleanSecret = secret.replace(/[\s-]+/g, '').toUpperCase().replace(/=+$/, '');
  if (decodeBase32(cleanSecret).length === 0) {
    throw new Error('TOTP secret must decode to at least one byte');
  }

  const label = issuer
    ? `${encodeURIComponent(issuer)}:${encodeURIComponent(account)}`
    : encodeURIComponent(account);
  const params = new URLSearchParams();
  params.set('secret', cleanSecret);
  if (issuer) {
    params.set('issuer', issuer);
  }
  params.set('algorithm', 'SHA1');
  params.set('digits', String(digits));
  params.set('period', String(period));

  return `otpauth://totp/${label}?${params.toString()}`;
}

async function computeHotpForStep(key, step, digits) {
  const counter = new ArrayBuffer(8);
  const view = new DataView(counter);
  view.setBigUint64(0, BigInt(step), false);

  const mac = new Uint8Array(await globalThis.crypto.subtle.sign('HMAC', key, counter));
  const offset = mac[mac.length - 1] & 0x0f;
  const binary =
    ((mac[offset] & 0x7f) << 24) |
    ((mac[offset + 1] & 0xff) << 16) |
    ((mac[offset + 2] & 0xff) << 8) |
    (mac[offset + 3] & 0xff);
  const mod = 10 ** digits;
  return String(binary % mod).padStart(digits, '0');
}

async function importHmacSha1Key(secretBase32) {
  const keyBytes = decodeBase32(secretBase32);
  if (keyBytes.length === 0) {
    throw new Error('TOTP secret must not be empty');
  }
  return globalThis.crypto.subtle.importKey(
    'raw',
    keyBytes,
    { name: 'HMAC', hash: 'SHA-1' },
    false,
    ['sign']
  );
}

export async function generateTotp(
  secretBase32,
  { timestampMs = Date.now(), period = 30, digits = 6 } = {}
) {
  if (!Number.isFinite(period) || period <= 0) {
    throw new RangeError('TOTP period must be a positive number');
  }
  if (!Number.isInteger(digits) || digits < 1 || digits > 10) {
    throw new RangeError('TOTP digits must be an integer between 1 and 10');
  }
  const key = await importHmacSha1Key(secretBase32);
  const sec = Math.floor(timestampMs / 1000);
  const step = Math.floor(sec / period);
  if (step < 0) {
    throw new RangeError('TOTP timestamp must be non-negative');
  }
  const remainingSec = period - (((sec % period) + period) % period);
  const code = await computeHotpForStep(key, step, digits);
  return { code, remainingSec, step };
}

function timingSafeStringEqual(a, b) {
  if (a.length !== b.length) return false;
  let diff = 0;
  for (let i = 0; i < a.length; i++) {
    diff |= a.charCodeAt(i) ^ b.charCodeAt(i);
  }
  return diff === 0;
}

export async function verifyTotp(
  secretBase32,
  code,
  { timestampMs = Date.now(), period = 30, digits = 6, window = 1 } = {}
) {
  if (!Number.isFinite(period) || period <= 0) {
    throw new RangeError('TOTP period must be a positive number');
  }
  if (!Number.isInteger(digits) || digits < 1 || digits > 10) {
    throw new RangeError('TOTP digits must be an integer between 1 and 10');
  }
  if (!Number.isInteger(window) || window < 0) {
    throw new RangeError('TOTP window must be a non-negative integer');
  }

  const key = await importHmacSha1Key(secretBase32);
  const sec = Math.floor(timestampMs / 1000);
  const step = Math.floor(sec / period);
  if (step < 0) {
    throw new RangeError('TOTP timestamp must be non-negative');
  }

  const expectedCode = await computeHotpForStep(key, step, digits);
  const normalized = String(code ?? '').replace(/[\s-]+/g, '');
  if (normalized.length !== digits || !/^\d+$/.test(normalized)) {
    return { valid: false, matchedOffset: null, expectedCode };
  }

  if (timingSafeStringEqual(normalized, expectedCode)) {
    return { valid: true, matchedOffset: 0, expectedCode };
  }

  for (let offset = 1; offset <= window; offset++) {
    for (const delta of [-offset, offset]) {
      const candidateStep = step + delta;
      if (candidateStep < 0) continue;
      const candidateCode = await computeHotpForStep(key, candidateStep, digits);
      if (timingSafeStringEqual(normalized, candidateCode)) {
        return { valid: true, matchedOffset: delta, expectedCode };
      }
    }
  }

  return { valid: false, matchedOffset: null, expectedCode };
}
