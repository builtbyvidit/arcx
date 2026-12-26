import * as api from './api.js';
import * as act from './actions.js';
import { menu } from './float.js';
import { slider } from './fields.js';
import { find } from './ops.js';
import * as player from './player.js';
import { S, emit, fps, gesture, on, prefs, select, setPref } from './store.js';
import { clipMenu } from './timeline.js';
import { px } from './ease.js';
import { clamp, h, icon, iconButton, round, svg, track } from './util.js';
import { keysOf } from './commands.js';

const PAD = 20, BAR = 68;
let el, stage, frame, canvas, g, over, boxes, guides, note, zoomLabel;
let k = 1;                 // CSS px per project px
let zoom = 'fit';
let bounds = [];
let flying = false;

export function createPreview() {
  canvas = h('canvas', { class: 'screen', role: 'img', 'aria-label': 'Preview' });
  g = canvas.getContext('2d', { alpha: false });
  guides = svg('svg', { class: 'guides', 'aria-hidden': 'true' });
  boxes = h('div', { class: 'boxes' });
  over = h('div', { class: 'over', tabindex: -1 }, guides, boxes);
  note = h('div', { class: 'stage-note', role: 'status' }, 'Loading preview');
  frame = h('div', { class: 'frame loading' }, canvas, note, over);
  stage = h('div', { class: 'stage' }, frame);
  el = h('section', { class: 'preview', 'aria-label': 'Preview' }, stage, transport());

  over.addEventListener('pointerdown', press);
  over.addEventListener('dblclick', (e) => { if (hit(e)) emit('inspect'); });
  over.addEventListener('contextmenu', (e) => {
    e.preventDefault();
    const b = hit(e);
    if (!b) return;
    if (!S.selection.has(b.id)) select(b.id);
    clipMenu({ x: e.clientX, y: e.clientY });
  });
  stage.addEventListener('pointerdown', (e) => { if (e.target === stage) select([]); });
  stage.addEventListener('wheel', (e) => {
    if (!e.ctrlKey) return;
    e.preventDefault();
    setZoom(clamp(k * devicePixelRatio * Math.exp(-e.deltaY * 0.002), 0.1, 4));
  }, { passive: false });
  new ResizeObserver(size).observe(stage);

  on('project', () => { size(); drawBoxes(); });
  on('selection', drawBoxes);
  on('time', () => { want(); if (!S.playing) getBounds(); });
  on('rev', () => { want(); getBounds(); });
  on('play', () => { el.classList.toggle('playing', S.playing); want(); if (!S.playing) getBounds(); });
  on('online', () => { if (S.online) want(); });
  on('prefs', (key) => { if (key === 'quality') want(); if (key === 'safe') drawGuides([]); });
  return el;
}

/* ---- Size ------------------------------------------------------------------------ */
function size() {
  if (!S.project) return;
  const { width, height } = S.project;
  const w = stage.clientWidth - PAD * 2, hh = stage.clientHeight - PAD - BAR;
  if (w < 20 || hh < 20) return;
  k = zoom === 'fit' ? Math.min(w / width, hh / height) : zoom / devicePixelRatio;
  const fw = Math.round(width * k), fh = Math.round(height * k);
  frame.style.width = fw + 'px'; frame.style.height = fh + 'px';
  stage.classList.toggle('zoomed', zoom !== 'fit');
  zoomLabel.textContent = zoom === 'fit' ? 'Fit' : Math.round(zoom * 100) + '%';
  drawBoxes();
  drawGuides([]);
  want();
}
function setZoom(z) { zoom = z; size(); }

/* ---- Frames: one request at a time, always for the latest moment ------------------- */
let shown = '', wanted = '', late = 1, wait = 0;
const QUALITY = { full: 1, half: 0.5, quarter: 0.25 };

function wantedWidth() {
  const full = Math.min(S.project.width, Math.ceil(S.project.width * k * devicePixelRatio));
  const q = S.playing ? (prefs.quality === 'auto' ? late : QUALITY[prefs.quality]) : 1;
  return Math.max(96, Math.round(full * q / 2) * 2);
}

function want() {
  if (!S.project || !S.rev || flying || !S.online) return;
  // Frames sit between ticks: aim at the middle so rounding never shows the one before.
  const f = Math.min(Math.floor(S.time * fps() + 1e-3), Math.max(0, Math.ceil(S.length * fps() - 1e-3) - 1));
  const w = wantedWidth();
  wanted = f + ':' + w + ':' + S.rev;
  if (wanted === shown) return;
  flying = true;
  const t0 = performance.now(), id = wanted;
  api.frame((f + 0.5) / fps(), w).then((r) => {
    if (!r.width || r.data.length !== r.width * r.height * 4) throw new Error('The preview frame arrived incomplete.');
    if (canvas.width !== r.width || canvas.height !== r.height) { canvas.width = r.width; canvas.height = r.height; }
    g.putImageData(new ImageData(r.data, r.width, r.height), 0, 0);
    shown = id;
    say('');
    if (S.playing && prefs.quality === 'auto') adapt(performance.now() - t0);
    else if (!S.playing) late = Math.max(late, 0.5);
    wait = 0;
  }).catch((e) => {
    if (e.status === 0) { wait = 800; return; }   // offline: the banner says so
    shown = id;
    say(e.message);
    if (!e.status) { wait = Math.min(4000, wait * 2 + 500); shown = ''; }
  }).finally(() => { flying = false; wait ? setTimeout(want, wait) : want(); });
}

/** Lowers the resolution when frames cannot keep up, and raises it carefully again. */
let good = 0;
function adapt(ms) {
  const room = 1000 / fps();
  if (ms > room * 1.25) { late = Math.max(0.25, late * 0.8); good = 0; }
  else if (ms < room * 0.5 && ++good > 20) { late = Math.min(1, late * 1.2); good = 0; }
}

function say(text) {
  frame.classList.remove('loading');
  note.hidden = !text;
  note.textContent = text;
  note.classList.toggle('bad', !!text);
}

/* ---- Bounds and the selection box --------------------------------------------------- */
let askBounds = 0;
function getBounds() {
  clearTimeout(askBounds);
  if (S.playing) { drawBoxes(); return; }
  askBounds = setTimeout(async () => {
    if (S.playing || !S.project) return;
    try { bounds = (await api.get('/api/bounds', { t: ((Math.floor(S.time * fps() + 1e-3) + 0.5) / fps()).toFixed(4) })).filter((b) => !/^(camera|adjust)$/.test(find(S.project, b.id)?.clip.type)); } catch { return; }
    if (!held) drawBoxes();
  }, 30);
}

const HANDLES = ['nw', 'n', 'ne', 'e', 'se', 's', 'sw', 'w'];
const sideHandles = (clip) => ({ text: ['e', 'w'], captions: [], number: [], chart: ['n', 'e', 's', 'w'] }[clip.type] || ['n', 'e', 's', 'w']);

function drawBoxes() {
  if (!S.project || !boxes) return;
  const list = S.playing ? [] : bounds.filter((b) => S.selection.has(b.id));
  boxes.replaceChildren(...list.map((b) => {
    const f = find(S.project, b.id);
    const node = h('div', { class: 'box' });
    setBox(node, b);
    if (f && list.length === 1 && !f.track.locked) {
      for (const c of HANDLES) if (c.length === 2 || sideHandles(f.clip).includes(c)) node.append(h('i', { class: 'hd ' + c, data: { c } }));
      node.append(h('i', { class: 'hd rot', data: { c: 'rot' } }, icon('rotate', 14)));
    }
    return node;
  }));
}
function setBox(node, b) {
  Object.assign(node.style, { width: b.w * k + 'px', height: b.h * k + 'px', transform: `translate(${b.x * k}px, ${b.y * k}px) rotate(${b.rotation || 0}deg)` });
  node.classList.toggle('low', b.y * k < 8);
  node.classList.toggle('small', b.w * k < 44 || b.h * k < 30);
}

/** Bounds are the box before rotation, turned about its own centre. */
const centre = (b) => [b.x + b.w / 2, b.y + b.h / 2];
const turn = (x, y, deg) => { const a = (deg * Math.PI) / 180, c = Math.cos(a), s = Math.sin(a); return [x * c - y * s, x * s + y * c]; };
const at = (e) => { const r = over.getBoundingClientRect(); return [(e.clientX - r.left) / k, (e.clientY - r.top) / k]; };

function hit(e) {
  const [x, y] = at(e), inside = (b) => { const [cx, cy] = centre(b), [dx, dy] = turn(x - cx, y - cy, -(b.rotation || 0)), m = 4 / k; return Math.abs(dx) <= b.w / 2 + m && Math.abs(dy) <= b.h / 2 + m; };
  const list = bounds.filter((b) => { const f = find(S.project, b.id); return f && !f.track.locked && inside(b); });
  return list.at(-1);
}

/* ---- Moving things in the picture ------------------------------------------------------ */
let held = false;
function press(e) {
  if (e.button || S.playing) { if (S.playing && !e.button) player.pause(); return; }
  const c = e.target.closest('.hd')?.dataset.c;
  if (c) { const b = bounds.find((x) => S.selection.has(x.id)); return c === 'rot' ? rotate(e, b) : resize(e, b, c); }
  const b = hit(e);
  if (!b) return select([]);
  if (e.shiftKey || e.ctrlKey) return select(b.id, { toggle: true });
  if (!S.selection.has(b.id)) select(b.id);
  drag(e, b);
}

/** A value in the unit the clip already uses, so "50%" stays a percentage. */
function same(clip, name, value, whole) {
  const was = act.valueOf(clip, name) ?? act.DEFAULTS[name];
  return typeof was === 'string' && was.trim().endsWith('%') ? round((value / whole) * 100, 2) + '%' : round(value, 1);
}

function follow(e, label, fn, done) {
  const g2 = gesture(label, true);
  let moved = false;
  held = true;
  over.classList.add('held');
  const stop = () => { held = false; over.classList.remove('held'); drawGuides([]); hint(''); };
  track(e, {
    on: over,
    move: (ev) => {
      if (!moved && Math.hypot(ev.clientX - e.clientX, ev.clientY - e.clientY) < 3) return;
      moved = true;
      g2.update(fn(ev));
    },
    up: () => { stop(); if (moved) g2.commit(); else { g2.cancel(); done?.(); } getBounds(); },
    cancel: () => { stop(); g2.cancel(); getBounds(); },
  });
}

let hintEl;
function hint(text) {
  hintEl ||= over.appendChild(h('div', { class: 'glass hint', hidden: true }));
  hintEl.hidden = !text;
  hintEl.textContent = text;
}

function drag(e, lead) {
  const list = bounds.filter((b) => S.selection.has(b.id)).map((b) => ({ b, clip: find(S.project, b.id)?.clip, track: find(S.project, b.id)?.track })).filter((x) => x.clip && !x.track.locked);
  const start = at(e), { width: W, height: H } = S.project;
  const origin = list.map(({ clip }) => [px(act.valueOf(clip, 'x') ?? '50%', W), px(act.valueOf(clip, 'y') ?? '50%', H)]);
  const targets = lines(new Set(list.map((x) => x.b.id)));
  follow(e, list.length > 1 ? 'Move clips' : 'Move ' + act.clipName(list[0].clip), (ev) => {
    const p = at(ev);
    let dx = p[0] - start[0], dy = p[1] - start[1];
    if (ev.shiftKey) Math.abs(dx) > Math.abs(dy) ? (dy = 0) : (dx = 0);
    const shown = [];
    if (prefs.snap !== ev.altKey) {
      const e2 = extent(lead);
      const sx = snapAxis([e2.x + dx, e2.x + e2.w / 2 + dx, e2.x + e2.w + dx], targets.x), sy = snapAxis([e2.y + dy, e2.y + e2.h / 2 + dy, e2.y + e2.h + dy], targets.y);
      if (sx) { dx += sx.by; shown.push({ x: sx.to }); }
      if (sy) { dy += sy.by; shown.push({ y: sy.to }); }
    }
    drawGuides(shown);
    const ops = list.map(({ clip, b }, i) => {
      const values = {};
      if (dx) values.x = same(clip, 'x', origin[i][0] + dx, W);
      if (dy) values.y = same(clip, 'y', origin[i][1] + dy, H);
      const node = boxFor(b.id);
      if (node) setBox(node, { ...b, x: b.x + dx, y: b.y + dy });
      return { op: 'set', id: clip.id, props: act.manyProps(clip, values) };
    });
    hint(`${Math.round(origin[0][0] + dx)}, ${Math.round(origin[0][1] + dy)}`);
    return ops;
  }, () => { if (S.selection.size > 1) select(lead.id); });
}
const boxFor = (id) => boxes.children[bounds.filter((b) => S.selection.has(b.id)).findIndex((b) => b.id === id)];

/** Upright extent of a turned box. */
function extent(b) {
  const a = ((b.rotation || 0) * Math.PI) / 180, w = Math.abs(b.w * Math.cos(a)) + Math.abs(b.h * Math.sin(a)), hh = Math.abs(b.w * Math.sin(a)) + Math.abs(b.h * Math.cos(a));
  const [cx, cy] = centre(b);
  return { x: cx - w / 2, y: cy - hh / 2, w, h: hh };
}
function lines(skip) {
  const { width: W, height: H } = S.project;
  const x = [0, W / 2, W], y = [0, H / 2, H];
  for (const b of bounds) if (!skip.has(b.id)) {
    const e = extent(b);
    if (e.w > W * 0.98 && e.h > H * 0.98) continue;
    x.push(e.x, e.x + e.w / 2, e.x + e.w); y.push(e.y, e.y + e.h / 2, e.y + e.h);
  }
  x.push(W * 0.05, W * 0.95); y.push(H * 0.05, H * 0.95);
  return { x, y };
}
function snapAxis(mine, theirs) {
  let best = null, room = 6 / k;
  for (const m of mine) for (const t of theirs) if (Math.abs(t - m) < room) { room = Math.abs(t - m); best = { by: t - m, to: t }; }
  return best;
}

function drawGuides(list) {
  if (!S.project) return;
  const { width: W, height: H } = S.project, out = [];
  if (prefs.safe) for (const m of [0.05, 0.1]) out.push(svg('rect', { class: 'safe', x: W * m * k, y: H * m * k, width: W * (1 - 2 * m) * k, height: H * (1 - 2 * m) * k }));
  for (const l of list) out.push(l.x != null ? svg('line', { x1: l.x * k, x2: l.x * k, y1: 0, y2: H * k }) : svg('line', { y1: l.y * k, y2: l.y * k, x1: 0, x2: W * k }));
  guides.replaceChildren(...out);
}

const ANCHOR = (a = 'center') => [/left/i.test(a) ? 0 : /right/i.test(a) ? 1 : 0.5, /top/i.test(a) ? 0 : /bottom/i.test(a) ? 1 : 0.5];

function resize(e, b, corner) {
  const { clip } = find(S.project, b.id), { width: W, height: H } = S.project;
  const rot = b.rotation || 0, [cx, cy] = centre(b);
  const hx = corner.includes('w') ? -1 : corner.includes('e') ? 1 : 0, hy = corner.includes('n') ? -1 : corner.includes('s') ? 1 : 0;
  const scale0 = Number(act.valueOf(clip, 'scale') ?? 1), start = at(e);
  const [ax, ay] = ANCHOR(clip.anchor), free = clip.type === 'shape' && clip.shape !== 'path';
  const w0 = b.w / scale0, h0 = b.h / scale0;
  const node = boxes.firstChild, side = corner.length === 1;
  follow(e, 'Resize ' + act.clipName(clip), (ev) => {
    const p = at(ev), [dx, dy] = turn(p[0] - start[0], p[1] - start[1], -rot);
    const both = ev.altKey ? 2 : 1;                // Alt resizes from the middle
    let w = Math.max(4, b.w + dx * hx * both), hh = Math.max(4, b.h + dy * hy * both);
    const keep = !side && (free ? ev.shiftKey : true);
    if (keep) { const s = Math.max(0.02, ((w / b.w) + (hh / b.h)) / 2); w = b.w * s; hh = b.h * s; }
    // The opposite corner stays put: the centre travels half the growth.
    const [mx, my] = both === 2 ? [0, 0] : turn(((w - b.w) / 2) * hx, ((hh - b.h) / 2) * hy, rot);
    const nx = cx + mx, ny = cy + my;
    const [ox, oy] = turn((ax - 0.5) * w, (ay - 0.5) * hh, rot);
    const values = {};
    if (side || free) {
      if (hx) values.w = same({ ...clip, w: act.valueOf(clip, 'w') ?? 0 }, 'w', w / scale0, W);
      if (hy) values.h = same({ ...clip, h: act.valueOf(clip, 'h') ?? 0 }, 'h', hh / scale0, H);
    } else values.scale = round(scale0 * (w / b.w), 4);
    const x = nx + ox, y = ny + oy;
    if (Math.abs(x - px(act.valueOf(clip, 'x') ?? '50%', W)) > 0.05) values.x = same(clip, 'x', x, W);
    if (Math.abs(y - px(act.valueOf(clip, 'y') ?? '50%', H)) > 0.05) values.y = same(clip, 'y', y, H);
    setBox(node, { ...b, x: nx - w / 2, y: ny - hh / 2, w, h: hh });
    hint(values.scale != null ? Math.round(values.scale * 100) + '%' : `${Math.round(w / scale0 || w0)} × ${Math.round(hh / scale0 || h0)}`);
    return [{ op: 'set', id: clip.id, props: act.manyProps(clip, values) }];
  });
}

function rotate(e, b) {
  const { clip } = find(S.project, b.id), [cx, cy] = centre(b);
  const angle = (ev) => { const p = at(ev); return (Math.atan2(p[1] - cy, p[0] - cx) * 180) / Math.PI; };
  const a0 = angle(e), r0 = Number(act.valueOf(clip, 'rotation') ?? 0), node = boxes.firstChild;
  follow(e, 'Rotate ' + act.clipName(clip), (ev) => {
    let r = r0 + angle(ev) - a0;
    r = ((r + 540) % 360) - 180;
    if (ev.shiftKey) r = Math.round(r / 15) * 15;
    else if (!ev.altKey) { const q = Math.round(r / 45) * 45; if (Math.abs(q - r) < 3) r = q; }
    r = round(r, 1);
    setBox(node, { ...b, rotation: (b.rotation || 0) + r - r0 });
    hint(r + '°');
    return [{ op: 'set', id: clip.id, props: act.manyProps(clip, { rotation: r }) }];
  });
}

/* ---- Transport ---------------------------------------------------------------------------- */
function transport() {
  const playBtn = iconButton('play', 'Play', player.toggle, { keys: 'Space', class: 'play', size: 20 });
  const pauseIcon = icon('pause', 20), playIcon = playBtn.firstChild;
  const loop = iconButton('loop', 'Loop', () => player.setLooping(!player.looping), { pressed: false });
  const speed = h('span', { class: 'tp-rate' });
  on('play', () => {
    playBtn.replaceChildren(S.playing ? pauseIcon : playIcon);
    const name = S.playing ? 'Pause' : 'Play';
    playBtn.dataset.tip = name; playBtn.setAttribute('aria-label', name);
    playBtn.classList.toggle('busy', !!S.preparing && S.playing);
    loop.setAttribute('aria-pressed', player.looping);
    speed.textContent = S.preparing && S.playing ? 'Preparing sound' : S.playing && player.rate !== 1 ? player.rate + 'x' : '';
  });
  const volume = slider({ label: 'Preview volume', min: 0, max: 1, value: prefs.volume, oninput: (v) => setPref('volume', v) });
  const vol = iconButton('sound', 'Mute the preview', () => { setPref('volume', prefs.volume ? 0 : 1); volume.set(prefs.volume); });
  on('prefs', (n) => { if (n === 'volume') vol.replaceChildren(icon(prefs.volume ? 'sound' : 'mute')); });
  zoomLabel = h('span', null, 'Fit');
  const view = h('button', { type: 'button', class: 'b plain', 'aria-haspopup': 'menu', 'data-tip': 'Preview size and quality', onclick: () => menu([
    { head: 'Size' }, ...[['Fit', 'fit'], ['50%', 0.5], ['100%', 1], ['200%', 2]].map(([label, z]) => ({ label, checked: zoom === z, run: () => setZoom(z) })),
    { head: 'While playing' }, ...[['Adjust to this PC', 'auto'], ['Full', 'full'], ['Half', 'half'], ['Quarter', 'quarter']].map(([label, q]) => ({ label, checked: prefs.quality === q, run: () => setPref('quality', q) })),
    '-', { label: 'Safe margins', checked: prefs.safe, run: () => setPref('safe', !prefs.safe) },
  ], view, { side: 'above', align: 'end', width: 190 }) }, zoomLabel, icon('down', 14));
  return h('div', { class: 'glass transport', role: 'toolbar', 'aria-label': 'Playback' },
    h('div', { class: 'tp-side' }, vol, volume, speed),
    h('div', { class: 'tp-mid' },
      iconButton('start', 'Go to start', () => player.seek(0), { keys: 'Home' }),
      iconButton('stepBack', 'Back one frame', () => player.seek(S.time - 1 / fps()), { keys: keysOf('back') }),
      playBtn,
      iconButton('stepForward', 'Forward one frame', () => player.seek(S.time + 1 / fps()), { keys: keysOf('forward') }),
      iconButton('end', 'Go to end', () => player.seek(S.length), { keys: 'End' })),
    h('div', { class: 'tp-side end' }, loop, view, iconButton('full', 'Full screen', fullscreen, { keys: keysOf('fullscreen') })));
}

export function fullscreen() {
  if (document.fullscreenElement) document.exitFullscreen();
  else el.requestFullscreen?.();
}
