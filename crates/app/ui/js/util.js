import { icon } from './icons.js';
export { icon, svg, KIND_ICON } from './icons.js';

/** Builds an element. Strings become text nodes, so server data is never parsed as HTML. */
export function h(tag, props, ...kids) {
  const el = document.createElement(tag);
  for (const k in props) {
    const v = props[k];
    if (v == null || v === false) continue;
    if (k === 'class') el.className = v;
    else if (k === 'style') for (const s in v) s.startsWith('--') ? el.style.setProperty(s, v[s]) : (el.style[s] = v[s]);
    else if (k === 'data') for (const d in v) el.dataset[d] = v[d];
    else if (k.startsWith('on')) el.addEventListener(k.slice(2), v);
    else if (k === 'value' || k === 'checked') el[k] = v;
    else el.setAttribute(k, v === true ? '' : v);
  }
  put(el, kids);
  return el;
}

function put(el, kids) {
  for (const k of kids) {
    if (k == null || k === false) continue;
    if (Array.isArray(k)) put(el, k);
    else el.append(k);
  }
}

export function fill(el, ...kids) { el.replaceChildren(); put(el, kids); return el; }

/** Icon-only button. `tip` is both the tooltip and the accessible name. */
export function iconButton(name, tip, onclick, o = {}) {
  return h('button', {
    type: 'button', class: 'ib ' + (o.class || ''), 'aria-label': tip, 'data-tip': tip,
    'data-keys': o.keys, 'aria-pressed': o.pressed == null ? null : String(o.pressed), onclick,
  }, icon(name, o.size));
}

export function button(label, onclick, o = {}) {
  return h('button', { type: 'button', class: 'b ' + (o.class || ''), disabled: o.disabled, 'data-tip': o.tip, onclick },
    o.icon && icon(o.icon, 16), h('span', null, label));
}

export const clamp = (v, a, b) => Math.min(b, Math.max(a, v));
export const round = (v, d = 3) => { const m = 10 ** d; return Math.round(v * m) / m; };
export const uid = () => Math.random().toString(36).slice(2, 9);
export const base = (src) => String(src || '').split('/').pop();
export const plural = (n, one, many = one + 's') => `${n} ${n === 1 ? one : many}`;
export const title = (s) => { s = String(s).replace(/([a-z])([A-Z])/g, '$1 $2').toLowerCase(); return s[0].toUpperCase() + s.slice(1); };

/** m:ss.ff, the last pair counting frames. */
export function timecode(t, fps = 30) {
  let f = Math.round(Math.max(0, t) * fps);
  const per = Math.round(fps), s = Math.floor(f / fps + 1e-6);
  f = Math.min(per - 1, Math.round(f - s * fps));
  const p = (n) => String(n).padStart(2, '0');
  const m = Math.floor(s / 60), hr = Math.floor(m / 60);
  return (hr ? hr + ':' + p(m % 60) : m) + ':' + p(s % 60) + '.' + p(f);
}

export function clock(t) {
  const s = Math.max(0, Math.round(t)), m = Math.floor(s / 60);
  return (m >= 60 ? Math.floor(m / 60) + ':' + String(m % 60).padStart(2, '0') : m) + ':' + String(s % 60).padStart(2, '0');
}

export function parseTime(text, fps = 30) {
  const m = /^\s*(?:(?:(\d+):)?(\d+):)?(\d+)(?:([.,])(\d+))?\s*s?\s*$/.exec(text);
  if (!m) return null;
  const whole = (+m[1] || 0) * 3600 + (+m[2] || 0) * 60 + +m[3];
  // After a colon the digits past the point are frames, as shown on screen.
  return whole + (m[5] ? (m[2] != null ? +m[5] / fps : +('0.' + m[5])) : 0);
}

export function bytes(n) {
  if (!(n > 0)) return '';
  const u = ['B', 'KB', 'MB', 'GB'];
  let i = 0;
  while (n >= 1000 && i < 3) { n /= 1000; i++; }
  return (n >= 100 || i === 0 ? Math.round(n) : n.toFixed(1)) + ' ' + u[i];
}

/** Links that come from a server may only be ordinary web pages. */
export const safeUrl = (u) => (/^https?:\/\//i.test(u || '') ? u : null);

export function link(label, url) {
  const href = safeUrl(url);
  return href ? h('a', { href, target: '_blank', rel: 'noopener noreferrer' }, label) : h('span', null, label);
}

export function debounce(fn, ms) {
  let t;
  return (...a) => { clearTimeout(t); t = setTimeout(() => fn(...a), ms); };
}

/** Runs `fn` at most once a frame. */
export function perFrame(fn) {
  let id = 0;
  return () => { id ||= requestAnimationFrame(() => { id = 0; fn(); }); };
}

/** Follows a pointer from press to release, with capture and Escape to cancel. */
export function track(e, { move, up, cancel, on = e.currentTarget }) {
  on.setPointerCapture(e.pointerId);
  const mv = (ev) => { if (ev.pointerId === e.pointerId) move(ev); };
  const stop = () => {
    on.removeEventListener('pointermove', mv);
    on.removeEventListener('pointerup', done);
    on.removeEventListener('pointercancel', drop);
    removeEventListener('keydown', esc, true);
    if (on.hasPointerCapture(e.pointerId)) on.releasePointerCapture(e.pointerId);
  };
  const done = (ev) => { if (ev.pointerId !== e.pointerId) return; stop(); up?.(ev); };
  const drop = () => { stop(); (cancel || up)?.(); };
  const esc = (ev) => { if (ev.key === 'Escape') { ev.stopPropagation(); ev.preventDefault(); drop(); } };
  on.addEventListener('pointermove', mv);
  on.addEventListener('pointerup', done);
  on.addEventListener('pointercancel', drop);
  addEventListener('keydown', esc, true);
}

export const typing = (el) => !!el && (el.isContentEditable || el.tagName === 'TEXTAREA' || (el.tagName === 'INPUT' && !/^(checkbox|radio|range|button)$/.test(el.type)));

export async function copyText(text) {
  try { await navigator.clipboard.writeText(text); return true; } catch { return false; }
}
