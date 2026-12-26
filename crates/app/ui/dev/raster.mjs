// A small software renderer for the mock server: anti-aliased polygons, TrueType
// outlines and PNG. Development only; the real pictures come from arcx-draw.
import fs from 'node:fs';
import zlib from 'node:zlib';

export class Img {
  constructor(w, h) { this.w = w; this.h = h; this.d = new Uint8ClampedArray(w * h * 4); }
  clear(r, g, b) { const u = new Uint32Array(this.d.buffer); u.fill((255 << 24) | (b << 16) | (g << 8) | r); }
}

export function color(s, k = 1) {
  const names = { white: '#ffffff', black: '#000000' };
  s = names[s] || s || '#ffffff';
  if (s.startsWith('linear')) s = s.match(/#[0-9a-f]+/i)?.[0] || '#ffffff';
  let h = s.slice(1);
  if (h.length < 5) h = [...h].map((c) => c + c).join('');
  const n = [0, 2, 4, 6].map((i) => parseInt(h.slice(i, i + 2) || 'ff', 16));
  return [n[0], n[1], n[2], (n[3] / 255) * k];
}

/** Fills contours (arrays of x,y pairs) with 4 sub-scanlines and exact horizontal coverage. Non-zero winding. */
export function fill(img, contours, [r, g, b, a], clip) {
  if (a <= 0) return;
  let y0 = Infinity, y1 = -Infinity;
  const edges = [];
  for (const c of contours) for (let i = 0; i < c.length; i += 2) {
    const j = (i + 2) % c.length;
    let ax = c[i], ay = c[i + 1], bx = c[j], by = c[j + 1], dir = 1;
    if (ay === by) continue;
    if (ay > by) { [ax, ay, bx, by] = [bx, by, ax, ay]; dir = -1; }
    y0 = Math.min(y0, ay); y1 = Math.max(y1, by);
    edges.push([ay, by, ax, (bx - ax) / (by - ay), dir]);
  }
  const [cx, cy, cw, ch] = clip || [0, 0, img.w, img.h];
  y0 = Math.max(Math.floor(cy), Math.floor(y0)); y1 = Math.min(Math.ceil(cy + ch), img.h, Math.ceil(y1));
  const L = Math.max(0, cx), R = Math.min(img.w, cx + cw);
  edges.sort((p, q) => p[0] - q[0]);
  const cov = new Float32Array(img.w + 2), SUB = 4;
  let first = 0, act = [];
  for (let y = y0; y < y1; y++) {
    let lo = img.w, hi = 0;
    while (first < edges.length && edges[first][0] < y + 1) act.push(edges[first++]);
    act = act.filter((e) => e[1] > y);
    for (let s = 0; s < SUB; s++) {
      const sy = y + (s + 0.5) / SUB, xs = [];
      for (const e of act) if (e[0] <= sy && e[1] > sy) xs.push([e[2] + (sy - e[0]) * e[3], e[4]]);
      xs.sort((p, q) => p[0] - q[0]);
      let wind = 0;
      for (let i = 0; i < xs.length - 1; i++) {
        wind += xs[i][1];
        if (!wind) continue;
        const p = Math.max(L, xs[i][0]), q = Math.min(R, xs[i + 1][0]);
        if (q <= p) continue;
        const ip = Math.floor(p), iq = Math.floor(q);
        lo = Math.min(lo, ip); hi = Math.max(hi, iq + 1);
        if (ip === iq) cov[ip] += (q - p) / SUB;
        else { cov[ip] += (ip + 1 - p) / SUB; for (let x = ip + 1; x < iq; x++) cov[x] += 1 / SUB; cov[iq] += (q - iq) / SUB; }
      }
    }
    let o = (y * img.w + lo) * 4;
    for (let x = lo; x < Math.min(hi, img.w); x++, o += 4) {
      const k = Math.min(1, cov[x]) * a; cov[x] = 0;
      if (k <= 0) continue;
      img.d[o] += (r - img.d[o]) * k; img.d[o + 1] += (g - img.d[o + 1]) * k; img.d[o + 2] += (b - img.d[o + 2]) * k; img.d[o + 3] = 255;
    }
    cov[img.w] = 0;
  }
}

export const rect = (x, y, w, h, r = 0) => {
  r = Math.min(r, w / 2, h / 2);
  if (r < 0.5) return [[x, y, x + w, y, x + w, y + h, x, y + h]];
  const p = [];
  for (const [cx, cy, a] of [[x + w - r, y + r, -90], [x + w - r, y + h - r, 0], [x + r, y + h - r, 90], [x + r, y + r, 180]])
    for (let i = 0; i <= 8; i++) { const t = ((a + i * 11.25) * Math.PI) / 180; p.push(cx + Math.cos(t) * r, cy + Math.sin(t) * r); }
  return [p];
};
export const ellipse = (cx, cy, rx, ry, from = 0, to = 360) => { const p = []; const n = 64; for (let i = 0; i < n; i++) { const t = ((from + ((to - from) * i) / n) * Math.PI) / 180; p.push(cx + Math.cos(t) * rx, cy + Math.sin(t) * ry); } return [p]; };
export const spin = (cs, cx, cy, deg) => { if (!deg) return cs; const a = (deg * Math.PI) / 180, c = Math.cos(a), s = Math.sin(a); return cs.map((p) => p.map((_, i) => (i % 2 ? cy + (p[i - 1] - cx) * s + (p[i] - cy) * c : cx + (p[i] - cx) * c - (p[i + 1] - cy) * s))); };

/* ---- TrueType ---- */
class Font {
  constructor(file) {
    const b = this.b = fs.readFileSync(file), t = {};
    for (let i = 0; i < b.readUInt16BE(4); i++) { const o = 12 + i * 16; t[b.toString('latin1', o, o + 4)] = b.readUInt32BE(o + 8); }
    this.t = t; this.upm = b.readUInt16BE(t.head + 18); this.long = b.readInt16BE(t.head + 50);
    this.asc = b.readInt16BE(t.hhea + 4) / this.upm; this.desc = -b.readInt16BE(t.hhea + 6) / this.upm; this.nh = b.readUInt16BE(t.hhea + 34);
    for (let i = 0; i < b.readUInt16BE(t.cmap + 2); i++) { const o = t.cmap + b.readUInt32BE(t.cmap + 4 + i * 8 + 4); if (b.readUInt16BE(o) === 4) this.cm = o; }
    this.cache = new Map();
  }
  id(ch) {
    const b = this.b, o = this.cm, n = b.readUInt16BE(o + 6) / 2;
    for (let i = 0; i < n; i++) if (ch <= b.readUInt16BE(o + 14 + i * 2)) {
      const s = b.readUInt16BE(o + 16 + n * 2 + i * 2);
      if (ch < s) return 0;
      const d = b.readInt16BE(o + 16 + n * 4 + i * 2), ro = o + 16 + n * 6 + i * 2, r = b.readUInt16BE(ro);
      if (!r) return (ch + d) & 65535;
      const g = b.readUInt16BE(ro + r + (ch - s) * 2);
      return g ? (g + d) & 65535 : 0;
    }
    return 0;
  }
  adv(g) { return this.b.readUInt16BE(this.t.hmtx + Math.min(g, this.nh - 1) * 4) / this.upm; }
  glyph(g) {
    if (this.cache.has(g)) return this.cache.get(g);
    const out = this.read(g); this.cache.set(g, out); return out;
  }
  read(g) {
    const b = this.b, L = this.t.loca, at = (i) => (this.long ? b.readUInt32BE(L + i * 4) : b.readUInt16BE(L + i * 2) * 2);
    if (at(g) === at(g + 1)) return [];
    let o = this.t.glyf + at(g);
    const n = b.readInt16BE(o); o += 10;
    if (n < 0) {
      const out = [];
      for (;;) {
        const fl = b.readUInt16BE(o), gi = b.readUInt16BE(o + 2); o += 4;
        let dx, dy, m = [1, 0, 0, 1];
        if (fl & 1) { dx = b.readInt16BE(o); dy = b.readInt16BE(o + 2); o += 4; } else { dx = b.readInt8(o); dy = b.readInt8(o + 1); o += 2; }
        const f = () => { o += 2; return b.readInt16BE(o - 2) / 16384; };
        if (fl & 8) { m[0] = m[3] = f(); } else if (fl & 64) { m[0] = f(); m[3] = f(); } else if (fl & 128) m = [f(), f(), f(), f()];
        for (const c of this.glyph(gi)) out.push(c.map((v, i) => (i % 2 ? -(c[i - 1] * m[1] - v * m[3]) - dy / this.upm : v * m[0] - c[i + 1] * m[2] + dx / this.upm)));
        if (!(fl & 32)) return out;
      }
    }
    const ends = []; for (let i = 0; i < n; i++, o += 2) ends.push(b.readUInt16BE(o));
    o += 2 + b.readUInt16BE(o);
    const N = ends[n - 1] + 1, fl = [];
    while (fl.length < N) { const f = b[o++]; fl.push(f); if (f & 8) for (let r = b[o++]; r--;) fl.push(f); }
    const co = (s, same) => { let v = 0; return fl.map((f) => { if (f & s) v += f & same ? b[o++] : -b[o++]; else if (!(f & same)) { v += b.readInt16BE(o); o += 2; } return v; }); };
    const xs = co(2, 16), ys = co(4, 32), out = [];
    let s = 0;
    for (const e of ends) {
      const P = []; for (let i = s; i <= e; i++) P.push([xs[i] / this.upm, -ys[i] / this.upm, fl[i] & 1]);
      s = e + 1;
      const Q = []; P.forEach((p, i) => { const q = P[(i + 1) % P.length]; Q.push(p); if (!p[2] && !q[2]) Q.push([(p[0] + q[0]) / 2, (p[1] + q[1]) / 2, 1]); });
      const st = Q.findIndex((p) => p[2]), c = [];
      for (let i = 0; i < Q.length; i++) {
        const p = Q[(st + i) % Q.length];
        if (p[2]) c.push(p[0], p[1]);
        else { const a = Q[(st + i - 1 + Q.length) % Q.length], z = Q[(st + i + 1) % Q.length]; for (let k = 1; k < 6; k++) { const t = k / 6, u = 1 - t; c.push(u * u * a[0] + 2 * u * t * p[0] + t * t * z[0], u * u * a[1] + 2 * u * t * p[1] + t * t * z[1]); } }
      }
      out.push(c);
    }
    return out;
  }
}
const DIR = 'C:/Windows/Fonts/', loaded = new Map();
export function font(family = 'Segoe UI', weight = 600, italic = false) {
  const f = /georgia/i.test(family) ? (italic ? 'georgiai' : 'georgia') : /consol/i.test(family) ? 'consola' : /impact/i.test(family) ? 'impact' : weight >= 850 ? 'seguibl' : italic ? 'segoeuiz' : weight >= 700 ? 'segoeuib' : weight >= 550 ? 'seguisb' : 'segoeui';
  if (!loaded.has(f)) loaded.set(f, new Font(DIR + f + '.ttf'));
  return loaded.get(f);
}
export function measure(fnt, text, size, track = 0) { let w = 0; for (const ch of text) w += fnt.adv(fnt.id(ch.codePointAt(0))) + track; return w * size; }
export function glyphs(fnt, text, size, x, y, track = 0) {
  const out = [];
  for (const ch of text) { const g = fnt.id(ch.codePointAt(0)); for (const c of fnt.glyph(g)) out.push(c.map((v, i) => (i % 2 ? y + v * size : x + v * size))); x += (fnt.adv(g) + track) * size; }
  return out;
}

/* ---- PNG ---- */
const crcT = Array.from({ length: 256 }, (_, n) => { for (let k = 0; k < 8; k++) n = n & 1 ? 0xedb88320 ^ (n >>> 1) : n >>> 1; return n >>> 0; });
const crc = (b) => { let c = ~0; for (const x of b) c = crcT[(c ^ x) & 255] ^ (c >>> 8); return ~c >>> 0; };
export function png(img) {
  const raw = Buffer.alloc((img.w * 4 + 1) * img.h);
  for (let y = 0; y < img.h; y++) raw.set(img.d.subarray(y * img.w * 4, (y + 1) * img.w * 4), y * (img.w * 4 + 1) + 1);
  const chunk = (t, d) => { const b = Buffer.alloc(12 + d.length); b.writeUInt32BE(d.length); b.write(t, 4, 'latin1'); d.copy(b, 8); b.writeUInt32BE(crc(b.subarray(4, 8 + d.length)), 8 + d.length); return b; };
  const h = Buffer.alloc(13); h.writeUInt32BE(img.w); h.writeUInt32BE(img.h, 4); h[8] = 8; h[9] = 6;
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk('IHDR', h), chunk('IDAT', zlib.deflateSync(raw, { level: 1 })), chunk('IEND', Buffer.alloc(0))]);
}
