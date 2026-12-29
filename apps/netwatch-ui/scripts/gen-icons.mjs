// Generates the NetWatch app + tray icons (PNG + Windows ICO) with no dependencies.
// Icon: deep charcoal rounded tile with a geometric network pulse (sky -> violet).
// Run from apps/netwatch-ui: `bun scripts/gen-icons.mjs` (or `node scripts/gen-icons.mjs`).
import { deflateSync } from "node:zlib";
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const outDir = join(here, "..", "src-tauri", "icons");
mkdirSync(outDir, { recursive: true });

const hex = (h) => [
  parseInt(h.slice(1, 3), 16),
  parseInt(h.slice(3, 5), 16),
  parseInt(h.slice(5, 7), 16),
];
const clamp01 = (v) => Math.max(0, Math.min(1, v));
const lerp = (a, b, t) => a + (b - a) * t;
const mix = (c1, c2, t) => [
  lerp(c1[0], c2[0], t),
  lerp(c1[1], c2[1], t),
  lerp(c1[2], c2[2], t),
];

function sdRoundedRect(px, py, cx, cy, halfW, halfH, r) {
  const qx = Math.abs(px - cx) - (halfW - r);
  const qy = Math.abs(py - cy) - (halfH - r);
  const ax = Math.max(qx, 0);
  const ay = Math.max(qy, 0);
  return Math.hypot(ax, ay) + Math.min(Math.max(qx, qy), 0) - r;
}

function sdSegment(px, py, ax, ay, bx, by) {
  const pax = px - ax;
  const pay = py - ay;
  const bax = bx - ax;
  const bay = by - ay;
  const h = clamp01((pax * bax + pay * bay) / (bax * bax + bay * bay));
  return Math.hypot(pax - bax * h, pay - bay * h);
}

// Pulse polyline in a 256-unit design space.
const PULSE = [
  [42, 140],
  [86, 140],
  [106, 88],
  [132, 186],
  [156, 110],
  [176, 140],
  [214, 140],
];

const BG = hex("#12151c");
const BG_TOP = hex("#171c26");
const SKY = hex("#38bdf8");
const VIOLET = hex("#a78bfa");

function shade(x, y) {
  // Returns straight RGBA in 0..255.
  let bg = mix(BG_TOP, BG, clamp01(y / 256));
  // Subtle inner top highlight for a refined tile edge.
  const tileDist = sdRoundedRect(x, y, 128, 128, 116, 116, 54);
  if (tileDist > 0.75) return [0, 0, 0, 0];

  let r = bg[0];
  let g = bg[1];
  let b = bg[2];
  let a = 1;

  // 1px-equivalent inner border (3.5 units in 256 space, thin and quiet).
  const border = Math.exp(-Math.pow((tileDist + 3.25) / 1.05, 2));
  const borderAlpha = border * 0.14;
  r = lerp(r, 255, borderAlpha);
  g = lerp(g, 255, borderAlpha);
  b = lerp(b, 255, borderAlpha);

  // Subtle soft floor glow under the pulse for depth, kept very restrained.
  const glow = Math.exp(-(Math.pow((x - 128) / 120, 2) + Math.pow((y - 136) / 64, 2)) * 2.4);
  r += glow * 6;
  g += glow * 10;
  b += glow * 16;

  // Geometric network pulse: sky on the left blending to violet on the right.
  let d = Infinity;
  for (let i = 0; i < PULSE.length - 1; i++) {
    const [ax, ay] = PULSE[i];
    const [bx, by] = PULSE[i + 1];
    d = Math.min(d, sdSegment(x, y, ax, ay, bx, by));
  }
  const stroke = 14.5;
  const pulseCov = clamp01(stroke / 2 - d + 0.75);
  if (pulseCov > 0) {
    const t = clamp01((x - 42) / (214 - 42));
    const c = mix(SKY, VIOLET, t);
    r = lerp(r, c[0], pulseCov);
    g = lerp(g, c[1], pulseCov);
    b = lerp(b, c[2], pulseCov);
  }

  // Two small endpoint nodes anchor the pulse as a network path.
  for (const [nx, ny, col] of [
    [42, 140, SKY],
    [214, 140, VIOLET],
  ]) {
    const nd = Math.hypot(x - nx, y - ny);
    const cov = clamp01(11.5 - nd + 0.75);
    if (cov > 0) {
      r = lerp(r, col[0], cov);
      g = lerp(g, col[1], cov);
      b = lerp(b, col[2], cov);
    }
  }

  // Resolve the rounded-tile edge against transparency.
  const edgeAlpha = clamp01(0.5 - tileDist);
  a *= edgeAlpha;

  return [
    Math.round(clamp01(r / 255) * 255),
    Math.round(clamp01(g / 255) * 255),
    Math.round(clamp01(b / 255) * 255),
    Math.round(clamp01(a) * 255),
  ];
}

// Render at 512 with 2x supersampling (1024 samples) and box-resample per target size.
function renderMaster(size = 512, ss = 2) {
  const W = size * ss;
  const hi = new Float64Array(W * W * 4);
  for (let py = 0; py < W; py++) {
    for (let px = 0; px < W; px++) {
      const x = ((px + 0.5) / W) * 256;
      const y = ((py + 0.5) / W) * 256;
      const [r, g, b, a] = shade(x, y);
      const k = (py * W + px) * 4;
      // Store premultiplied floats for correct downsampling.
      const af = a / 255;
      hi[k] = r * af;
      hi[k + 1] = g * af;
      hi[k + 2] = b * af;
      hi[k + 3] = af;
    }
  }
  const out = new Uint8Array(size * size * 4);
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      let r = 0;
      let g = 0;
      let b = 0;
      let a = 0;
      for (let sy = 0; sy < ss; sy++) {
        for (let sx = 0; sx < ss; sx++) {
          const k = ((y * ss + sy) * W + (x * ss + sx)) * 4;
          r += hi[k];
          g += hi[k + 1];
          b += hi[k + 2];
          a += hi[k + 3];
        }
      }
      const n = ss * ss;
      r /= n;
      g /= n;
      b /= n;
      a /= n;
      const k = (y * size + x) * 4;
      if (a <= 0) {
        out[k] = out[k + 1] = out[k + 2] = out[k + 3] = 0;
      } else {
        out[k] = Math.round(clamp01(r / a / 255) * 255);
        out[k + 1] = Math.round(clamp01(g / a / 255) * 255);
        out[k + 2] = Math.round(clamp01(b / a / 255) * 255);
        out[k + 3] = Math.round(clamp01(a) * 255);
      }
    }
  }
  return out;
}

function resample(master, masterSize, target) {
  const out = new Uint8Array(target * target * 4);
  const scale = masterSize / target;
  for (let ty = 0; ty < target; ty++) {
    const y0 = ty * scale;
    const y1 = y0 + scale;
    for (let tx = 0; tx < target; tx++) {
      const x0 = tx * scale;
      const x1 = x0 + scale;
      let r = 0;
      let g = 0;
      let b = 0;
      let a = 0;
      let wsum = 0;
      for (let sy = Math.floor(y0); sy < Math.ceil(y1); sy++) {
        const wy = Math.min(sy + 1, y1) - Math.max(sy, y0);
        if (wy <= 0) continue;
        for (let sx = Math.floor(x0); sx < Math.ceil(x1); sx++) {
          const wx = Math.min(sx + 1, x1) - Math.max(sx, x0);
          if (wx <= 0) continue;
          const k = (sy * masterSize + sx) * 4;
          const w = wx * wy;
          const af = master[k + 3] / 255;
          r += master[k] * af * w;
          g += master[k + 1] * af * w;
          b += master[k + 2] * af * w;
          a += af * w;
          wsum += w;
        }
      }
      const k = (ty * target + tx) * 4;
      if (wsum === 0 || a <= 0) {
        out[k] = out[k + 1] = out[k + 2] = out[k + 3] = 0;
      } else {
        out[k] = Math.round(clamp01(r / a / 255) * 255);
        out[k + 1] = Math.round(clamp01(g / a / 255) * 255);
        out[k + 2] = Math.round(clamp01(b / a / 255) * 255);
        out[k + 3] = Math.round(clamp01(a / wsum) * 255);
      }
    }
  }
  return out;
}

// ---- PNG ----
const CRC_TABLE = (() => {
  const t = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    t[n] = c >>> 0;
  }
  return t;
})();
function crc32(buf) {
  let c = 0xffffffff;
  for (let i = 0; i < buf.length; i++) c = CRC_TABLE[(c ^ buf[i]) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}
function chunk(type, data) {
  const len = Buffer.alloc(4);
  len.writeUInt32BE(data.length);
  const body = Buffer.concat([Buffer.from(type, "ascii"), data]);
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(body));
  return Buffer.concat([len, body, crc]);
}
function encodePng(rgba, size) {
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(size, 0);
  ihdr.writeUInt32BE(size, 4);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 6; // RGBA
  ihdr[10] = 0;
  ihdr[11] = 0;
  ihdr[12] = 0;
  const raw = Buffer.alloc((size * 4 + 1) * size);
  for (let y = 0; y < size; y++) {
    const rowStart = y * (size * 4 + 1);
    raw[rowStart] = 0; // filter: None
    Buffer.from(rgba.buffer, rgba.byteOffset + y * size * 4, size * 4).copy(raw, rowStart + 1);
  }
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk("IHDR", ihdr),
    chunk("IDAT", deflateSync(raw, { level: 9 })),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}

// ---- ICO ----
// 32-bit BGRA BMP entries for small sizes (max compatibility), PNG for 256.
function encodeBmpEntry(rgba, size) {
  const header = Buffer.alloc(40);
  header.writeUInt32LE(40, 0); // biSize
  header.writeInt32LE(size, 4); // biWidth
  header.writeInt32LE(size * 2, 8); // biHeight (XOR + AND masks)
  header.writeUInt16LE(1, 12); // planes
  header.writeUInt16LE(32, 14); // bit count
  header.writeUInt32LE(0, 16); // BI_RGB
  header.writeUInt32LE(size * size * 4, 20); // biSizeImage (XOR only)
  // pixels: bottom-up BGRA (straight alpha)
  const pixels = Buffer.alloc(size * size * 4);
  for (let y = 0; y < size; y++) {
    const srcY = size - 1 - y;
    for (let x = 0; x < size; x++) {
      const s = (srcY * size + x) * 4;
      const d = (y * size + x) * 4;
      pixels[d] = rgba[s + 2];
      pixels[d + 1] = rgba[s + 1];
      pixels[d + 2] = rgba[s];
      pixels[d + 3] = rgba[s + 3];
    }
  }
  // AND mask: 1 bit per pixel, rows padded to 32 bits. Fully zero; alpha governs transparency.
  const maskRow = Math.ceil(size / 32) * 4;
  const mask = Buffer.alloc(maskRow * size);
  return Buffer.concat([header, pixels, mask]);
}
function encodeIco(entries) {
  const header = Buffer.alloc(6);
  header.writeUInt16LE(0, 0);
  header.writeUInt16LE(1, 2);
  header.writeUInt16LE(entries.length, 4);
  const dir = Buffer.alloc(16 * entries.length);
  let offset = 6 + dir.length;
  const blobs = [];
  entries.forEach(({ size, data }, i) => {
    const o = i * 16;
    dir[o] = size >= 256 ? 0 : size;
    dir[o + 1] = size >= 256 ? 0 : size;
    dir[o + 2] = 0;
    dir[o + 3] = 0;
    dir.writeUInt16LE(1, o + 4);
    dir.writeUInt16LE(32, o + 6);
    dir.writeUInt32LE(data.length, o + 8);
    dir.writeUInt32LE(offset, o + 12);
    offset += data.length;
    blobs.push(data);
  });
  return Buffer.concat([header, dir, ...blobs]);
}

const MASTER = 512;
const master = renderMaster(MASTER, 2);
const at = (size) => resample(master, MASTER, size);

writeFileSync(join(outDir, "icon.png"), encodePng(master, MASTER));
writeFileSync(join(outDir, "128x128@2x.png"), encodePng(at(256), 256));
writeFileSync(join(outDir, "128x128.png"), encodePng(at(128), 128));
writeFileSync(join(outDir, "32x32.png"), encodePng(at(32), 32));
writeFileSync(join(outDir, "icon.ico"), encodeIco([
  { size: 16, data: encodeBmpEntry(at(16), 16) },
  { size: 32, data: encodeBmpEntry(at(32), 32) },
  { size: 48, data: encodeBmpEntry(at(48), 48) },
  { size: 64, data: encodeBmpEntry(at(64), 64) },
  { size: 128, data: encodeBmpEntry(at(128), 128) },
  { size: 256, data: encodePng(at(256), 256) },
]));

console.log(`Generated icons in ${outDir}`);
