// Effects, filters, transitions and moves: shown as eight-frame strips that play
// under the pointer, and applied to clips by clicking or dragging.
import * as api from './api.js';
import * as act from './actions.js';
import * as F from './fields.js';
import { closePopover, popover, toast } from './float.js';
import { end, find } from './ops.js';
import { S, edit, fps, prefs, selected } from './store.js';
import { carryLook } from './timeline.js';
import { button, clamp, fill, h, icon, iconButton, plural, round, title, track } from './util.js';

/* ---- Lists that only build what is on screen ------------------------------------- */
/** `make(item)` builds a cell once; `wake(el, item)` runs when it has stayed in view. */
export function virtual(scroller, { min, rowH, gap = 10, make, wake }) {
  const box = h('div', { class: 'virtual' });
  let items = [], live = new Map(), timer = 0;
  function draw() {
    if (!box.isConnected) return;
    const w = box.clientWidth, cols = Math.max(1, Math.floor((w + gap) / (min + gap))), cw = (w - gap * (cols - 1)) / cols;
    box.style.height = Math.ceil(items.length / cols) * rowH + 'px';
    const top = scroller.getBoundingClientRect().top - box.getBoundingClientRect().top;
    const a = Math.max(0, Math.floor(top / rowH) - 1) * cols, b = Math.min(items.length, (Math.ceil((top + scroller.clientHeight) / rowH) + 1) * cols);
    const next = new Map();
    for (let i = a; i < b; i++) {
      const it = items[i];
      let el = live.get(it);
      if (!el) box.append(el = make(it));
      Object.assign(el.style, { width: cw + 'px', transform: `translate(${(i % cols) * (cw + gap)}px, ${Math.floor(i / cols) * rowH}px)` });
      next.set(it, el); live.delete(it);
    }
    for (const el of live.values()) el.remove();
    live = next;
    clearTimeout(timer);
    timer = setTimeout(() => { for (const [it, el] of live) if (!el.awake) { el.awake = true; wake?.(el, it); } }, 90);
  }
  scroller.addEventListener('scroll', () => requestAnimationFrame(draw), { passive: true });
  new ResizeObserver(draw).observe(box);
  box.set = (list) => { items = list; for (const el of live.values()) el.remove(); live = new Map(); draw(); };
  return box;
}

/* ---- Strips --------------------------------------------------------------------------- */
const seen = new IntersectionObserver((list) => {
  for (const e of list) if (e.isIntersecting) { seen.unobserve(e.target); const i = e.target.firstChild; i.src = i.dataset.src; }
}, { rootMargin: '80px' });

/** Frame four at rest; the whole strip on hover. */
export function strip(kind, id) {
  const img = h('img', { alt: '', draggable: 'false', data: { src: api.url('/api/preview', { kind, id }) }, onload: () => box.classList.add('ready'), onerror: () => fill(box, icon(kind === 'camera' ? 'camera' : 'adjust')) });
  const box = h('span', { class: 'strip8' }, img);
  if (id && id !== 'none') seen.observe(box); else fill(box, icon('none'));
  return box;
}

const NAMES = { slideLeft: 'Slide left', words: 'Word by word', letters: 'Letter by letter', dip: 'Dip to black', fade: 'Fade' };
const listOf = (kind) => (S.schema[{ effect: 'effects', filter: 'filters', transition: 'transitions', move: 'moves' }[kind]] || []).map((x) => (typeof x === 'string' ? { id: x, name: NAMES[x] || title(x) } : x));
export const nameOf = (kind, id) => (id && id !== 'none' ? listOf(kind).find((x) => x.id === id)?.name || title(id) : 'None');

export function lookGrid(kind, { value, onpick, none, only, tile = (el) => el }) {
  const find2 = h('input', { type: 'search', class: 'field txt', placeholder: 'Search', 'aria-label': `Search ${kind}s`, 'data-focus': true });
  const grid = h('div', { class: 'looks', role: 'listbox', 'aria-label': `${title(kind)}s` });
  let list = listOf(kind).filter((x) => x.id !== 'none' && (!only || only(x.id)));
  if (none) list = [{ id: 'none', name: 'None' }, ...list];
  const cells = list.map((x) => [x, tile(h('button', { type: 'button', class: 'look', role: 'option', 'aria-selected': String((value || (none ? 'none' : '')) === x.id), 'data-tip': x.about, onclick: () => onpick(x.id === 'none' ? null : x.id) }, strip(kind, x.id), h('span', null, x.name)), x)]);
  const draw = () => { const q = find2.value.trim().toLowerCase(); fill(grid, cells.filter(([x]) => !q || `${x.name} ${x.about || ''}`.toLowerCase().includes(q)).map(([, el]) => el)); if (!grid.children.length) fill(grid, h('p', { class: 'fine' }, 'Nothing by that name.')); };
  find2.addEventListener('input', draw);
  find2.addEventListener('keydown', (e) => { if (e.key !== 'Escape') e.stopPropagation(); });
  draw();
  return { find: find2, grid };
}

/** A button that names the current look and opens the grid beside the inspector. */
export function lookButton(kind, label, read, write, o = {}) {
  const text = h('span', { class: 'sel-label' });
  const b = h('button', { type: 'button', class: 'field sel', 'aria-haspopup': 'dialog', onclick: () => {
    const g = lookGrid(kind, { value: read(), none: true, ...o, onpick: (id) => { closePopover(); write(id); } });
    popover([g.find, g.grid], b, { label, side: 'left', class: 'looks-pop' });
  } }, text, icon('down', 14));
  b.show = (id, mixed) => { text.textContent = mixed ? 'Mixed' : nameOf(kind, id); text.classList.toggle('unset', !id || id === 'none'); b.setAttribute('aria-label', `${label}: ${text.textContent}`); };
  return b;
}

/* ---- Applying ------------------------------------------------------------------------------ */
const takes = (clip, name) => { const f = act.field(name); return f && act.applies(f, clip.type); };
export const effectOf = (id) => ({ type: id, amount: 0.5 });
const inkOf = (info) => (typeof info.color === 'string' ? info.color : null);

/** With nothing selected, effects and filters go on an adjustment layer over everything. */
export function applyLook(kind, id, ids = [...S.selection], way = 'enter') {
  const name = kind === 'effect' ? 'effects' : kind === 'move' ? way : kind;
  let list = ids.map((x) => find(S.project, x)).filter(Boolean);
  if (!list.length && (kind === 'effect' || kind === 'filter')) {
    return act.place({ type: 'adjust', start: S.time, duration: 4, name: nameOf(kind, id), ...(kind === 'effect' ? { effects: [effectOf(id)] } : { filter: id }) }, { label: `Add ${nameOf(kind, id).toLowerCase()}` });
  }
  if (kind === 'transition') {
    const cut = (f) => f.track.clips.some((c) => c !== f.clip && Math.abs(end(c) - f.clip.start) < 0.021);
    if (!list.length) {
      const all = S.project.tracks.filter((t) => !t.locked).flatMap((t) => t.clips.filter((c) => /video|image/.test(c.type)).map((clip) => ({ track: t, clip }))).filter(cut);
      list = all.sort((a, b) => Math.abs(a.clip.start - S.time) - Math.abs(b.clip.start - S.time)).slice(0, 1);
    } else list = list.filter(cut);
    if (!list.length) return toast('A transition needs two clips that touch. Select the second one.');
  }
  list = list.filter((f) => takes(f.clip, name) && !f.track.locked);
  if (!list.length) return toast(kind === 'move' ? 'Select a clip with a picture first.' : 'That does not work on the selected clip.');
  edit(list.map(({ clip }) => ({ op: 'set', id: clip.id, props: { [name]: kind === 'effect' ? [...(clip.effects || []), effectOf(id)] : kind === 'filter' ? id : { ...clip[name], type: id } } })), `${kind === 'effect' ? 'Add' : 'Set'} ${nameOf(kind, id).toLowerCase()}`);
}

export function effectsPanel() {
  const body = h('div', { class: 'pn-scroll' }), hint = h('p', { class: 'fine lead' });
  let kind = 'effect', way = 'enter';
  const HINT = { effect: 'Click for the selected clip, or drag onto one. With nothing selected it covers everything below.', filter: 'Click for the selected clip, or drag onto one. With nothing selected it covers everything below.', transition: 'Click for the cut nearest the playhead, or drag onto the second clip.', move: 'How the selected clip arrives or leaves.' };
  const ways = F.segments({ label: 'Arrive or leave', value: way, options: [{ value: 'enter', label: 'Arrive' }, { value: 'exit', label: 'Leave' }], onchange: (v) => { way = v; } });
  const tabs = F.segments({ label: 'Kind', value: kind, options: [['effect', 'Effects'], ['filter', 'Filters'], ['transition', 'Cuts'], ['move', 'Moves']].map(([value, label]) => ({ value, label })), onchange: (v) => { kind = v; draw(); } });
  function draw() {
    const g = lookGrid(kind, { onpick: () => {}, tile: (el, x) => {
      el.addEventListener('pointerdown', (e) => carryLook(e, el.firstChild.cloneNode(true), (id) => applyLook(kind, x.id, [id], way), () => { el.skip = true; applyLook(kind, x.id, undefined, way); }));
      el.addEventListener('keydown', (e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); e.stopPropagation(); applyLook(kind, x.id, undefined, way); } });
      return el;
    } });
    hint.textContent = HINT[kind];
    fill(body, hint, kind === 'move' && ways, g.find, g.grid);
  }
  draw();
  return [h('div', { class: 'pn-tools' }, tabs), body];
}

/* ---- The effects of a clip, in the inspector ------------------------------------------------- */
export function effectStack(live) {
  const box = h('div', { class: 'fx' });
  let shape = '', rows = [];
  const cur = () => selected()[0]?.clip.effects || [];
  const write = (list) => act.setProp('effects', list.length ? list : null);
  const patch = (i, ch, send = act.setProp) => send('effects', cur().map((e, n) => (n === i ? { ...e, ...ch } : e)));
  const swap = (i, to) => { const l = cur().slice(); l.splice(to, 0, l.splice(i, 1)[0]); write(l); };
  const add = button('Add effect', () => {
    const g = lookGrid('effect', { onpick: (id) => { closePopover(); write([...cur(), effectOf(id)]); } });
    popover([g.find, g.grid], add, { label: 'Add effect', side: 'left', class: 'looks-pop' });
  }, { icon: 'plus', class: 'small' });

  function row(e, i, n) {
    const info = listOf('effect').find((x) => x.id === e.type);
    const amount = F.slider({ label: `${nameOf('effect', e.type)} amount`, min: 0, max: 1, value: e.amount ?? 0.5, oninput: (v) => { pct.textContent = Math.round(v * 100) + '%'; patch(i, { amount: round(v, 2) }, act.previewProp); }, onchange: (v) => patch(i, { amount: round(v, 2) }) });
    const pct = h('span', { class: 'fine num-out' });
    const grip = h('button', { type: 'button', class: 'fx-grip', 'aria-label': `Move ${nameOf('effect', e.type)}`, 'data-tip': 'Drag to reorder. Later effects work on earlier ones',
      onkeydown: (ev) => { const d = { ArrowUp: -1, ArrowDown: 1 }[ev.key]; if (d) { ev.preventDefault(); ev.stopPropagation(); if (cur()[i + d]) { swap(i, i + d); box.querySelectorAll('.fx-grip')[i + d]?.focus(); } } },
      onpointerdown: (ev) => { let to = i; const hh = el.offsetHeight + 4; track(ev, { move: (m) => { const dy = m.clientY - ev.clientY; to = clamp(i + Math.round(dy / hh), 0, n - 1); el.style.transform = `translateY(${dy}px)`; el.classList.add('lifted'); rows.forEach((r, k) => { if (k !== i) r.el.style.transform = `translateY(${(k > i && k <= to ? -hh : k < i && k >= to ? hh : 0)}px)`; }); }, up: () => { shape = ''; to !== i ? swap(i, to) : refresh(); }, cancel: () => { shape = ''; refresh(); } }); } }, icon('grip', 14));
    const el = h('div', { class: 'fx-row' }, grip, h('span', { class: 'fx-name' }, nameOf('effect', e.type)),
      info?.color && F.color({ label: `${info.name} colour`, value: e.color || inkOf(info), gradient: false, placeholder: 'Default', oninput: (v) => patch(i, { color: v }, act.previewProp), onchange: (v) => patch(i, { color: v }) }),
      iconButton('close', `Remove ${nameOf('effect', e.type)}`, () => write(cur().filter((_, k) => k !== i)), { size: 14 }), h('div', { class: 'fx-amount' }, amount, pct));
    return { el, show: (x) => { amount.set(x.amount ?? 0.5); pct.textContent = Math.round((x.amount ?? 0.5) * 100) + '%'; } };
  }
  function refresh() {
    const l = cur(), s = l.map((e) => e.type + (e.color || '')).join();
    if (s !== shape || !box.children.length) { shape = s; rows = l.map((e, i) => row(e, i, l.length)); fill(box, rows.map((r) => r.el), add); }
    rows.forEach((r, i) => r.show(l[i]));
  }
  live.push(refresh);
  return box;
}

/* ---- Fonts, each in its own face ----------------------------------------------------------------- */
export function fontButton(label, onpick) {
  const text = h('span', { class: 'sel-label' });
  let now;
  const b = h('button', { type: 'button', class: 'field sel', 'aria-haspopup': 'dialog', onclick: () => {
    const q = h('input', { type: 'search', class: 'field txt', placeholder: `Search ${plural(S.schema.fonts.length, 'font')}`, 'aria-label': 'Search fonts', 'data-focus': true });
    const list = h('div', { class: 'fonts', role: 'listbox', 'aria-label': 'Fonts' });
    const grid = virtual(list, { min: 400, rowH: 32, gap: 0, make: (f) => h('button', { type: 'button', class: 'font', role: 'option', 'aria-selected': String(f === now), style: { fontFamily: `"${f.replace(/["\\]/g, '')}", var(--font)` }, onclick: () => { closePopover(); onpick(f); } }, f) });
    list.append(grid);
    const draw = () => { const s = q.value.trim().toLowerCase(); list.scrollTop = 0; grid.set(S.schema.fonts.filter((f) => f.toLowerCase().includes(s))); };
    q.addEventListener('input', draw);
    q.addEventListener('keydown', (e) => { if (e.key === 'Enter' && grid.firstChild) grid.firstChild.click(); if (e.key !== 'Escape') e.stopPropagation(); });
    popover([q, list], b, { label, side: 'left', class: 'fonts-pop' });
    draw();
    const at = S.schema.fonts.indexOf(now);
    if (at > 6) { list.scrollTop = at * 32 - 100; }
  } }, text, icon('down', 14));
  b.set = (v, s = {}) => { now = v; text.textContent = s.mixed ? 'Mixed' : v || 'Segoe UI'; text.style.fontFamily = v ? `"${v.replace(/["\\]/g, '')}"` : ''; text.classList.toggle('unset', v == null); b.setAttribute('aria-label', `${label}: ${text.textContent}`); };
  return b;
}
