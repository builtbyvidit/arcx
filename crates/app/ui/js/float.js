// Things that float: menus, popovers, dialogs, notices and tooltips.
import { button, clamp, fill, h, icon, iconButton } from './util.js';

const modal = () => [...document.querySelectorAll('dialog[open]')].pop();
const host = () => modal() || document.body;

/** Puts `el` beside `at` (an element, a rect or a point), inside the window. */
function place(el, at, side = 'below', align = 'start') {
  const r = at.getBoundingClientRect ? at.getBoundingClientRect() : { left: at.x, right: at.x, top: at.y, bottom: at.y, width: 0 };
  const w = el.offsetWidth, hgt = el.offsetHeight, gap = at.getBoundingClientRect ? 6 : 2, m = 8;
  let x, y;
  if (side === 'right' || side === 'left') {
    x = side === 'right' ? r.right + gap : r.left - w - gap;
    if (x + w > innerWidth - m) x = r.left - w - gap;
    if (x < m) x = r.right + gap;
    y = align === 'center' ? (r.top + r.bottom - hgt) / 2 : r.top;
  } else {
    x = align === 'end' ? r.right - w : align === 'center' ? (r.left + r.right - w) / 2 : r.left;
    y = side === 'above' ? r.top - hgt - gap : r.bottom + gap;
    if (side === 'below' && y + hgt > innerHeight - m && r.top - hgt - gap > m) y = r.top - hgt - gap;
    if (side === 'above' && y < m) y = r.bottom + gap;
  }
  el.style.left = Math.round(clamp(x, m, Math.max(m, innerWidth - w - m))) + 'px';
  el.style.top = Math.round(clamp(y, m, Math.max(m, innerHeight - hgt - m))) + 'px';
}

let open = null;
export function closePopover(refocus = true) {
  if (!open) return;
  const o = open;
  open = null;
  o.el.remove();
  removeEventListener('pointerdown', o.away, true);
  removeEventListener('resize', o.gone);
  if (o.at.setAttribute) o.at.removeAttribute('aria-expanded');
  if (refocus && o.back?.isConnected) o.back.focus({ preventScroll: true });
  o.onclose?.();
}

export function popover(content, at, o = {}) {
  if (open && open.at === at) { closePopover(); return null; }
  closePopover(false);
  const el = h('div', { class: 'glass pop ' + (o.class || ''), role: o.role || 'dialog', 'aria-label': o.label, tabindex: -1 }, content);
  const away = (e) => { if (!el.contains(e.target) && !(at.contains?.(e.target))) closePopover(false); };
  const gone = () => closePopover(false);
  open = { el, at, away, gone, onclose: o.onclose, back: o.back || (document.activeElement !== document.body ? document.activeElement : null) };
  host().append(el);
  place(el, at, o.side, o.align);
  if (at.setAttribute) at.setAttribute('aria-expanded', 'true');
  addEventListener('pointerdown', away, true);
  addEventListener('resize', gone);
  el.addEventListener('keydown', (e) => {
    if (e.key === 'Escape') { e.stopPropagation(); e.preventDefault(); closePopover(); }
  });
  if (o.focus !== false) (el.querySelector('[data-focus]') || el).focus({ preventScroll: true });
  return el;
}

/**
 * items: '-' | {head} | {label, icon, keys, note, run, disabled, checked, danger, art}
 */
export function menu(items, at, o = {}) {
  const rows = [];
  const list = h('div', { class: 'menu-list', style: o.width ? { minWidth: o.width + 'px' } : null }, items.filter(Boolean).map((it) => {
    if (it === '-') return h('div', { class: 'menu-sep', role: 'separator' });
    if (it.head) return h('div', { class: 'menu-head' }, it.head);
    const row = h('button', {
      type: 'button', class: 'menu-item' + (it.danger ? ' danger' : ''), tabindex: -1,
      role: it.checked == null ? 'menuitem' : 'menuitemradio', 'aria-checked': it.checked == null ? null : String(it.checked),
      disabled: it.disabled,
      onclick: () => { closePopover(); it.run?.(); },
      onpointerenter: () => { if (!it.disabled) row.focus({ preventScroll: true }); },
    }, h('span', { class: 'menu-icon' }, it.art || (it.checked ? icon('check', 16) : it.icon && icon(it.icon, 16))),
    h('span', { class: 'menu-label', style: it.style }, it.label, it.note && h('small', null, it.note)),
    it.keys && h('kbd', null, it.keys));
    if (!it.disabled) rows.push(row);
    return row;
  }));
  const el = popover(list, at, { role: 'menu', class: 'menu', focus: false, ...o });
  if (!el) return;
  (rows.find((r) => r.getAttribute('aria-checked') === 'true') || (o.first === false ? el : rows[0]))?.focus({ preventScroll: false });
  let typed = '', at2 = 0;
  el.addEventListener('keydown', (e) => {
    const i = rows.indexOf(document.activeElement);
    const go = (n) => { e.preventDefault(); rows[(n + rows.length) % rows.length]?.focus(); };
    if (e.key === 'ArrowDown') go(i + 1);
    else if (e.key === 'ArrowUp') go(i < 0 ? -1 : i - 1);
    else if (e.key === 'Home') go(0);
    else if (e.key === 'End') go(-1);
    else if (e.key === 'Tab') { e.preventDefault(); closePopover(); }
    else if (e.key.length === 1 && e.key !== ' ' && !e.ctrlKey) {
      typed = e.timeStamp - at2 < 700 ? typed + e.key.toLowerCase() : e.key.toLowerCase();
      at2 = e.timeStamp;
      rows.find((r) => r.querySelector('.menu-label').textContent.toLowerCase().startsWith(typed))?.focus();
    }
    e.stopPropagation();
  });
  return el;
}

/** Opens a modal. `body` may be a node or a function given the dialog. */
export function dialog({ title, body, actions, class: cls = '', onclose, bare }) {
  closePopover(false);
  const back = document.activeElement;
  const d = h('dialog', { class: 'glass dlg ' + cls, 'aria-label': title });
  const shut = () => d.close();
  if (!bare) d.append(h('header', { class: 'dlg-head' }, h('h2', null, title), iconButton('close', 'Close', shut)));
  d.append(typeof body === 'function' ? body(d) : body);
  if (actions) d.append(h('footer', { class: 'dlg-foot' }, actions));
  d.addEventListener('close', () => { closePopover(false); d.remove(); if (back?.isConnected) back.focus?.({ preventScroll: true }); onclose?.(); });
  d.addEventListener('pointerdown', (e) => {
    if (e.target !== d) return;
    const r = d.getBoundingClientRect();
    if (e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom) shut();
  });
  d.addEventListener('keydown', (e) => e.stopPropagation());
  document.body.append(d);
  d.showModal();
  d.querySelector('[data-focus]')?.focus();
  return d;
}

export function confirm({ title, text, ok = 'Continue', danger, detail }) {
  return new Promise((answer) => {
    let yes = false;
    const d = dialog({
      title, class: 'dlg-small', onclose: () => answer(yes),
      body: h('div', { class: 'dlg-body' }, h('p', null, text), detail),
      actions: [
        button('Cancel', () => d.close()),
        h('button', { type: 'button', class: 'b ' + (danger ? 'danger' : 'primary'), 'data-focus': true, onclick: () => { yes = true; d.close(); } }, ok),
      ],
    });
  });
}

/* ---- Notices ---------------------------------------------------------------- */
let tray;
export function toast(message, o = {}) {
  tray ||= document.body.appendChild(h('div', { class: 'toasts', role: 'status', 'aria-live': 'polite' }));
  if (tray.parentNode !== host()) host().append(tray);
  const gone = () => { el.classList.add('out'); setTimeout(() => el.remove(), 160); };
  const el = h('div', { class: 'glass toast' + (o.kind ? ' ' + o.kind : '') },
    o.kind === 'bad' && icon('warn', 16),
    h('div', { class: 'toast-text' }, h('div', null, message), o.detail && h('small', null, o.detail)),
    o.action && button(o.action, () => { gone(); o.run(); }, { class: 'small' }),
    iconButton('close', 'Dismiss', gone, { size: 14 }));
  tray.append(el);
  while (tray.children.length > 4) tray.firstChild.remove();
  setTimeout(gone, o.kind === 'bad' ? 9000 : 5000);
}

export function fail(e, what) {
  const issue = e.issues?.[0];
  toast(what ? `${what} ${e.message}` : e.message, { kind: 'bad', detail: issue && [issue.path, issue.problem, issue.fix].filter(Boolean).join(': ') });
}

/* ---- Tooltips ----------------------------------------------------------------- */
let tip, tipTimer, tipFor, warm = 0;
function hideTip() {
  clearTimeout(tipTimer);
  if (tip?.isConnected) { tip.remove(); warm = performance.now(); }
  tipFor = null;
}
function showTip(t) {
  tip ||= h('div', { class: 'glass tip', role: 'tooltip' });
  fill(tip, t.dataset.tip, t.dataset.keys && h('kbd', null, t.dataset.keys));
  host().append(tip);
  place(tip, t, t.dataset.side || (t.closest('.rail') ? 'right' : 'below'), 'center');
}
function wantTip(e) {
  const t = e.target.closest?.('[data-tip]');
  if (t === tipFor) return;
  hideTip();
  if (!t || t.getAttribute('aria-expanded') === 'true') return;
  tipFor = t;
  tipTimer = setTimeout(() => t.isConnected && showTip(t), performance.now() - warm < 300 ? 60 : 450);
}
addEventListener('pointerover', (e) => { if (e.pointerType !== 'touch') wantTip(e); });
addEventListener('pointerdown', hideTip, true);
addEventListener('keydown', hideTip, true);
addEventListener('focusin', (e) => { if (e.target.matches?.(':focus-visible')) wantTip(e); });
addEventListener('focusout', hideTip);
