// Ready-made openings, cards and endings: choose colours, fill in the words, place.
import * as api from './api.js';
import * as F from './fields.js';
import { fail } from './float.js';
import { strip } from './looks.js';
import { S, applySummary, diff, select } from './store.js';
import { button, clock, fill, h, icon } from './util.js';

export function templatesPanel() {
  const body = h('div', { class: 'pn-scroll' });
  let data = null, palette = '', query = '';
  const colours = (redraw) => h('div', { class: 'pals', role: 'listbox', 'aria-label': 'Colours' }, data.palettes.map((p) => h('button', { type: 'button', class: 'pal', role: 'option', 'aria-selected': String(p.id === palette), 'aria-label': p.name, 'data-tip': p.name, onclick: () => { palette = p.id; redraw(); } }, p.colors.slice(0, 4).map((c) => h('i', { style: { background: c } })))));
  const picture = (t) => strip('template', palette ? `${t.id}.${palette}` : t.id);

  async function list() {
    if (!data) {
      fill(body, h('div', { class: 'blank' }, h('p', null, 'Loading templates')));
      try { data = await api.get('/api/templates'); palette = data.palettes[0]?.id || ''; } catch (e) { return fill(body, h('div', { class: 'blank' }, h('p', null, e.message), button('Try again', list))); }
    }
    const find = h('input', { type: 'search', class: 'field txt', value: query, placeholder: `Search ${data.templates.length} templates`, 'aria-label': 'Search templates' });
    const out = h('div');
    const draw = () => {
      const hits = data.templates.filter((t) => `${t.name} ${t.group} ${t.about}`.toLowerCase().includes(query)), groups = [...new Set(hits.map((t) => t.group))];
      fill(out, groups.length ? groups.map((g) => h('section', { class: 'pn-sec' }, h('h3', null, g), h('div', { class: 'looks' }, hits.filter((t) => t.group === g).map((t) => h('button', { type: 'button', class: 'look', 'data-tip': t.about, onclick: () => one(t) }, picture(t), h('span', null, t.name)))))) : h('p', { class: 'fine' }, 'No template matches that.'));
    };
    find.addEventListener('input', () => { query = find.value.trim().toLowerCase(); draw(); });
    find.addEventListener('keydown', (e) => { if (e.key !== 'Escape') e.stopPropagation(); });
    fill(body, find, h('section', { class: 'pn-sec' }, colours(list)), out);
    draw();
  }

  const words = new Map();   // what was typed stays when the colours change
  function one(t) {
    const slots = words.get(t.id) || Object.fromEntries(t.slots.map((s) => [s.id, s.default]));
    words.set(t.id, slots);
    const go = button('Add at the playhead', async () => {
      go.disabled = true;
      const before = S.project;
      try { applySummary(await api.post('/api/templates/apply', { id: t.id, palette, t: S.time, slots })); select(diff(before, S.project)); } catch (e) { fail(e); }
      go.disabled = false;
    }, { class: 'primary wide' });
    const big = h('div', { class: 'look big' }, picture(t));
    fill(body, h('button', { type: 'button', class: 'b plain back', onclick: list }, icon('stepBack', 16), h('span', null, 'All templates')), big,
      h('h3', { class: 'count' }, t.name), h('p', { class: 'fine lead' }, `${t.about.replace(/\.$/, '')}. ${clock(t.duration)} long.`),
      h('div', { class: 'form' }, colours(() => one(t)), t.slots.map((s) => h('label', { class: 'slot' }, h('span', { class: 'lab' }, s.label), F.text({ label: s.label, value: slots[s.id], oninput: (v) => { slots[s.id] = v; } }))), go));
  }
  list();
  return [body];
}
