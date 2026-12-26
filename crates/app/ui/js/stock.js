import * as api from './api.js';
import * as act from './actions.js';
import * as F from './fields.js';
import { dialog, fail, toast } from './float.js';
import { audition } from './player.js';
import { S, addMedia, run } from './store.js';
import { button, bytes, clock, copyText, fill, h, icon, iconButton, link } from './util.js';

export function stockPanel() {
  let kind = 'image', provider = '', commercial = false, page = 1, items = [], providers = [], ticket = 0, last = null;
  const grid = h('div', { class: 'grid stock' }), foot = h('div', { class: 'stock-foot' }), warn = h('div', { class: 'stock-warn' });
  const input = h('input', { type: 'search', class: 'field txt', placeholder: 'Harbour at dawn', 'aria-label': 'Search stock media', onkeydown: (e) => { e.stopPropagation(); if (e.key === 'Enter') search(true); } });
  const who = h('div', { class: 'grow' });
  const kinds = F.segments({ label: 'Kind', value: kind, options: [['image', 'Pictures'], ['video', 'Video'], ['audio', 'Sound']].map(([value, label]) => ({ value, label })), onchange: (v) => { kind = v; drawWho(); if (input.value.trim()) search(true); else intro(); } });
  const free = h('button', { type: 'button', class: 'b plain chk', role: 'checkbox', 'aria-checked': 'false', 'data-tip': 'Leave out licences that forbid commercial use', onclick: () => { commercial = !commercial; free.setAttribute('aria-checked', commercial); if (last) search(true); } }, h('i', null, icon('check', 12)), 'Commercial use');

  function drawWho() {
    const ok = providers.filter((p) => !p.kinds || p.kinds.includes(kind));
    if (provider && !ok.some((p) => p.id === provider)) provider = '';
    fill(who, F.select({ label: 'Source', value: provider, options: [{ value: '', label: 'All sources' }, ...ok.map((p) => ({ value: p.id, label: p.name, note: p.needsKey && !p.hasKey ? 'Needs your own key' : p.about }))], onchange: (v) => {
      const p = providers.find((x) => x.id === v);
      if (p && p.needsKey && !p.hasKey) { keyNote(p); return drawWho(); }
      provider = v; if (input.value.trim()) search(true);
    } }));
  }
  function keyNote(p) {
    dialog({ title: `${p.name} needs a key`, class: 'dlg-small', body: h('div', { class: 'dlg-body' }, h('p', null, `${p.about || ''} A key is free and stays on this PC.`), h('p', null, link('Get a key', p.keyUrl)), h('p', { class: 'fine' }, `Set the environment variable ${p.keyName}, then start ArcX again.`)) });
  }
  function intro() {
    items = []; grid.replaceChildren(); fill(warn);
    fill(foot, h('div', { class: 'blank' }, h('p', null, 'Free media, with its author and licence'), h('small', null, 'Credits are kept with the project, ready to copy into a description.')));
  }

  async function search(fresh) {
    const q = input.value.trim();
    if (!q) return intro();
    if (fresh) { page = 1; items = []; fill(grid, Array.from({ length: 6 }, () => h('div', { class: 'card ghosted' }, h('div', { class: 'card-pic' })))); } else page++;
    last = q;
    const mine = ++ticket;
    fill(foot, !fresh && h('p', { class: 'fine' }, 'Searching')); fill(warn);
    try {
      const r = await api.get('/api/stock/search', { q, kind, provider, page, commercial });
      if (mine !== ticket) return;
      if (fresh) grid.replaceChildren();
      items.push(...r.items);
      grid.append(...r.items.map(card));
      fill(warn, r.warnings.map((w) => h('p', { class: 'fine' }, icon('info', 14), w)));
      fill(foot, !items.length ? h('div', { class: 'blank' }, h('p', null, `Nothing found for “${q}”.`), h('small', null, 'Try fewer or more general words, or another source.')) : r.more && button('Show more', () => search(false)));
    } catch (e) {
      if (mine !== ticket) return;
      if (fresh) grid.replaceChildren();
      fill(foot, h('div', { class: 'blank' }, h('p', null, e.message), button('Try again', () => search(fresh))));
    }
  }

  function card(it) {
    const audio = it.kind === 'audio', thumb = /^(https?:\/\/|\/|data:image\/)/.test(it.thumb || '') ? it.thumb : '';
    const add = iconButton('plus', 'Add at the playhead', get, { size: 16, class: 'card-add stop' });
    const el = h('div', { class: 'card' }, h('div', { class: 'card-pic' + (audio ? ' snd' : '') }, !audio && thumb ? h('img', { src: thumb, alt: it.title || '', loading: 'lazy', referrerpolicy: 'no-referrer', draggable: 'false' }) : icon(audio ? 'audio' : 'image', 22),
      it.duration > 0 && h('span', { class: 'card-len' }, clock(it.duration))),
    h('span', { class: 'card-name', title: it.title }, it.title || 'Untitled'), h('small', { class: 'credit' }, link(it.author || 'Unknown author', it.page), ' · ', link(it.license, it.licenseUrl)));
    const wrap = h('div', { class: 'card-wrap' }, el, add, audio && it.url && iconButton('play', 'Listen', () => audition(it.url), { size: 16, class: 'listen stop' }));
    async function get() {
      if (wrap.classList.contains('busy')) return;
      wrap.classList.add('busy');
      const at = S.time;
      try {
        const m = await run('/api/stock/fetch', { item: it }, { label: `Download ${it.title || 'file'}${it.bytes ? ', ' + bytes(it.bytes) : ''}` });
        addMedia(m);
        act.place(act.mediaClip(m, at));
        wrap.classList.add('used');
      } catch (e) { fail(e); }
      wrap.classList.remove('busy');
    }
    return wrap;
  }

  api.get('/api/stock/providers').then((p) => { providers = p; drawWho(); }, () => {});
  drawWho(); intro();
  return [h('div', { class: 'pn-tools' }, input, iconButton('search', 'Search', () => search(true))), h('div', { class: 'pn-tools' }, kinds), h('div', { class: 'pn-tools' }, who, free),
    h('div', { class: 'pn-scroll' }, warn, grid, foot), h('div', { class: 'pn-foot' }, button('Credits', credits, { icon: 'info', class: 'plain' }))];
}

/** Text for a video description, one source a line. */
export async function credits() {
  let text;
  try { text = (await api.get('/api/credits')).text; } catch (e) { return fail(e); }
  const area = h('textarea', { class: 'field txt credits', rows: 8, readonly: true, 'aria-label': 'Credits', value: text });
  const d = dialog({
    title: 'Credits', body: h('div', { class: 'dlg-body' }, text ? [h('p', null, 'Everything on the timeline that came from a stock source. Paste this into the video description.'), area] : h('p', null, 'Nothing in the timeline came from a stock source, so there is nobody to credit.')),
    actions: text && [button('Copy', async () => { if (await copyText(text)) { toast('Credits copied.'); d.close(); } else { area.select(); toast('Press Ctrl+C to copy.'); } }, { icon: 'copy', class: 'primary' })],
  });
}
