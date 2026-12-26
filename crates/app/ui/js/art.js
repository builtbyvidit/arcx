// Pictures drawn inside timeline clips: filmstrips, waveforms, caption words.
// Thumbnails and peaks load only for what is on screen, newest request first.
import * as api from './api.js';
import { hasSound } from './ops.js';
import { emit, mediaOf } from './store.js';
import { clamp } from './util.js';

const TILE_H = 64, KEEP = 400, AT_ONCE = 3;
const tiles = new Map();
let queue = [], active = 0;

function tile(src, t) {
  const k = src + '@' + t;
  let e = tiles.get(k);
  if (e) { tiles.delete(k); tiles.set(k, e); }
  else {
    tiles.set(k, e = { src, t, img: null });
    if (tiles.size > KEEP) { const [old] = tiles.keys(); tiles.delete(old); }
  }
  if (!e.img && !e.busy && !e.bad) { queue = queue.filter((x) => x !== e); queue.push(e); pump(); }
  return e.img;
}

function pump() {
  if (queue.length > 60) queue = queue.slice(-60);
  while (active < AT_ONCE && queue.length) {
    const e = queue.pop();
    const img = new Image();
    active++; e.busy = true;
    const done = (ok) => { active--; e.busy = false; ok ? (e.img = img) : (e.bad = true); emit('art', e.src); pump(); };
    img.onload = () => done(true);
    img.onerror = () => done(false);
    img.src = api.url('/api/thumb', { src: e.src, t: e.t, h: TILE_H });
  }
}

const peaks = new Map();
export function peaksOf(src) {
  if (!peaks.has(src)) {
    peaks.set(src, null);
    api.get('/api/peaks', { src }).then((r) => { peaks.set(src, r); emit('art', src); }, () => peaks.set(src, { peaks: [], perSecond: 1 }));
  }
  return peaks.get(src);
}

/** The nearest filmstrip step for a zoom level, so nearby zooms share thumbnails. */
const stepFor = (seconds) => 2 ** Math.max(-2, Math.round(Math.log2(seconds)));

/**
 * Draws the part of a clip between `from` and `to` (px from its left edge).
 * `ink` holds the theme's colours.
 */
export function draw(g, clip, { w, hgt, from, to, pps, ink }) {
  const top = hgt > 34 ? 17 : 0;
  if (clip.type === 'video' || clip.type === 'image') film(g, clip, { w, top, hgt, from, to, pps });
  if (hasSound(clip)) wave(g, clip, { w, hgt, from, to, pps, ink, top: clip.type === 'audio' ? top : Math.max(top, hgt - 15) });
  if (clip.type === 'captions') words(g, clip, { hgt, from, to, pps, ink });
  if (clip.transition && clip.transition.type !== 'none') handover(g, clip, { top, hgt, pps });
  if (clip.keys) marks(g, clip, { hgt, from, to, pps, ink });
}

function film(g, clip, { w, top, hgt, from, to, pps }) {
  const m = mediaOf(clip);
  const rowH = hgt - top;
  const tw = clamp(rowH * ((m?.width || 16) / (m?.height || 9)), 18, 200);
  const speed = clip.speed || 1, trim = clip.trim || 0;
  const video = clip.type === 'video';
  // Tiles start at the file's own zero, so trimming slides the strip instead of redrawing it.
  const lead = video ? (trim / speed) * pps : 0;
  const step = video ? stepFor((tw / pps) * speed) : 0;
  for (let i = Math.floor((from + lead) / tw); i * tw - lead < to; i++) {
    const x = i * tw - lead;
    let t = 0;
    if (video) {
      t = Math.max(0, ((i + 0.5) * tw / pps) * speed);
      if (clip.loop && m?.duration) t %= m.duration;
      if (m?.duration) t = Math.min(t, m.duration - 0.05);
      t = Math.max(0, Math.round(t / step) * step);
    }
    const img = tile(clip.src, t);
    if (img) {
      const s = Math.max(tw / img.width, rowH / img.height), sw = tw / s, sh = rowH / s;
      g.drawImage(img, (img.width - sw) / 2, (img.height - sh) / 2, sw, sh, x, top, tw + 0.5, rowH);
    }
    g.fillStyle = 'rgba(0,0,0,.28)';
    g.fillRect(Math.round(x), top, 1, rowH);
  }
}

function wave(g, clip, { w, hgt, top, from, to, pps, ink }) {
  const p = peaksOf(clip.src);
  if (!p?.peaks.length) return;
  const strip = clip.type === 'video';
  if (strip) { g.fillStyle = 'rgba(0,0,0,.5)'; g.fillRect(from, top, to - from, hgt - top); }
  const vol = Math.min(1.6, clip.volume ?? 1), speed = clip.speed || 1, trim = clip.trim || 0;
  const mid = strip ? hgt : (top + hgt) / 2, room = strip ? hgt - top - 2 : (hgt - top) / 2 - 3;
  const inLen = (clip.fadeIn || 0) * pps, outLen = (clip.fadeOut || 0) * pps;
  const n = p.peaks.length, bar = 2, gap = 1;
  g.fillStyle = strip ? 'rgba(255,255,255,.7)' : ink.wave;
  g.beginPath();
  for (let x = Math.floor(from / (bar + gap)) * (bar + gap); x < to; x += bar + gap) {
    let a = Math.floor((trim + (x / pps) * speed) * p.perSecond), b = Math.max(a + 1, Math.floor((trim + ((x + bar + gap) / pps) * speed) * p.perSecond));
    if (clip.loop) { a %= n; b = Math.min(n, a + Math.max(1, b - a)); }
    let v = 0;
    for (let i = a; i < b && i < n; i += Math.max(1, (b - a) >> 4)) if (p.peaks[i] > v) v = p.peaks[i];
    let k = (v / 255) * vol;
    if (inLen && x < inLen) k *= x / inLen;
    if (outLen && x > w - outLen) k *= (w - x) / outLen;
    const hh = Math.max(0.75, Math.min(room, k * room));
    strip ? g.rect(x, mid - hh, bar, hh) : g.rect(x, mid - hh, bar, hh * 2);
  }
  g.fill();
  if (!strip && (inLen || outLen)) {
    g.strokeStyle = ink.line; g.lineWidth = 1;
    g.beginPath();
    if (inLen) { g.moveTo(0, hgt); g.lineTo(inLen, top); }
    if (outLen) { g.moveTo(w - outLen, top); g.lineTo(w, hgt); }
    g.stroke();
  }
}

function words(g, clip, { hgt, from, to, pps, ink }) {
  g.font = '11px "Segoe UI Variable Text", "Segoe UI", sans-serif';
  g.textBaseline = 'middle';
  const list = clip.words || [];
  // Zoomed out, single words are too narrow to read: show whole phrases instead.
  if (list.length && (list.at(-1).t / list.length) * pps < 30) return phrases(g, list, { hgt, from, to, pps, ink });
  for (let i = 0; i < list.length; i++) {
    const x = list[i].t * pps, next = list[i + 1];
    const wide = Math.max(1, Math.min(list[i].d + 0.12, next ? next.t - list[i].t : list[i].d) * pps - 1);
    if (x > to) break;
    if (x + wide < from) continue;
    g.fillStyle = ink.word;
    g.fillRect(x, 3, wide, hgt - 6);
    if (wide < 13) continue;
    g.save();
    g.beginPath(); g.rect(x, 0, wide - 2, hgt); g.clip();
    g.fillStyle = ink.on;
    g.fillText(list[i].w.replace(/\*/g, ''), x + 4, hgt / 2 + 0.5);
    g.restore();
  }
}

function phrases(g, list, { hgt, from, to, pps, ink }) {
  for (let i = 0, a = 0; i < list.length; i++) {
    const w = list[i], next = list[i + 1];
    if (next && next.t - w.t - w.d < 0.3 && !/[.!?]$/.test(w.w)) continue;
    const x = list[a].t * pps, wide = Math.max(2, (w.t + w.d) * pps - x);
    if (x < to && x + wide > from) {
      g.fillStyle = ink.word;
      g.fillRect(x, 3, wide, hgt - 6);
      g.save(); g.beginPath(); g.rect(x, 0, wide - 3, hgt); g.clip();
      g.fillStyle = ink.on;
      if (wide > 20) g.fillText(list.slice(a, i + 1).map((q) => q.w).join(' ').replace(/\*/g, ''), x + 4, hgt / 2 + 0.5);
      g.restore();
    }
    a = i + 1;
  }
}

function handover(g, clip, { top, hgt, pps }) {
  const w = Math.max(6, (clip.transition.duration ?? 0.5) * pps);
  // The part still covered by the clip before it.
  g.fillStyle = 'rgba(0,0,0,.5)';
  g.beginPath(); g.moveTo(0, top); g.lineTo(w, top); g.lineTo(0, hgt); g.fill();
  g.fillStyle = 'rgba(255,255,255,.7)';
  g.fillRect(w - 0.5, top, 1, hgt - top);
}

function marks(g, clip, { hgt, from, to, pps, ink }) {
  const seen = new Set();
  g.fillStyle = ink.mark;
  g.strokeStyle = 'rgba(0,0,0,.55)'; g.lineWidth = 1;
  for (const k in clip.keys) for (const { t } of clip.keys[k]) {
    const x = Math.round(t * pps);
    if (seen.has(x) || x < from - 5 || x > to + 5) continue;
    seen.add(x);
    g.beginPath(); g.moveTo(x, hgt - 6.5); g.lineTo(x + 3, hgt - 3.5); g.lineTo(x, hgt - 0.5); g.lineTo(x - 3, hgt - 3.5); g.closePath();
    g.stroke(); g.fill();
  }
}
