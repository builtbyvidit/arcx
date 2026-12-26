import * as api from './api.js';
import { createChat, focusChat } from './chat.js';
import { captionFile, captionsPanel } from './captions.js';
import { cheatSheet, keysOf, listen, palette } from './commands.js';
import { exportDialog } from './export.js';
import { rgba, setSwatches, toHex } from './fields.js';
import { fail, popover, toast } from './float.js';
import { createInspector } from './inspector.js';
import { audioPanel, chooseFiles, elementsPanel, importFiles, mediaPanel, settingsPanel, skillsPanel, textPanel } from './library.js';
import { effectsPanel } from './looks.js';
import { seek } from './player.js';
import { createPreview } from './preview.js';
import { stockPanel } from './stock.js';
import { S, cancelJob, connect, edit, emit, fps, isBusy, loadMedia, on, prefs, redo, reload, select, selected, setPref, undo } from './store.js';
import { templatesPanel } from './templates.js';
import { createTimeline, dropPoint, reveal } from './timeline.js';
import { button, clamp, fill, h, icon, iconButton, parseTime, svg, track } from './util.js';

const PANELS = [['media', 'Media', mediaPanel], ['stock', 'Stock', stockPanel], ['text', 'Text', textPanel], ['captions', 'Captions', captionsPanel], ['audio', 'Audio', audioPanel], ['elements', 'Elements', elementsPanel], ['effects', 'Effects', effectsPanel], ['templates', 'Templates', templatesPanel], ['skills', 'Skills', skillsPanel], ['settings', 'Settings', settingsPanel]];

/* ---- Appearance ---------------------------------------------------------------- */
const light = matchMedia('(prefers-color-scheme: light)');
function look() {
  const root = document.documentElement;
  const theme = prefs.theme === 'light' || (prefs.theme === 'system' && light.matches) ? 'light' : 'dark';
  const weak = (navigator.hardwareConcurrency || 4) <= 2 || matchMedia('(prefers-reduced-transparency: reduce)').matches;
  root.dataset.effects = prefs.effects === 'reduced' || (prefs.effects !== 'full' && weak) ? 'reduced' : 'full';
  if (root.dataset.theme !== theme) { root.dataset.theme = theme; dispatchEvent(new Event('arcx-theme')); }
}
light.addEventListener('change', look);
on('prefs', (k) => { if (k === 'theme' || k === 'effects') look(); });

/* ---- Library -------------------------------------------------------------------------- */
const built = {};
let shown = localStorage.getItem('arcx.panel') || 'media';
const panelBox = h('section', { class: 'panel', 'aria-label': 'Library' });
const rail = h('nav', { class: 'rail', 'aria-label': 'Library' }, PANELS.map(([id, name], i) => h('button', {
  type: 'button', class: 'rail-b' + (id === 'settings' ? ' last' : ''), data: { id }, 'data-tip': name, 'data-keys': String((i + 1) % 10), 
  onclick: () => (shown === id && !document.body.classList.contains('no-left') ? closeLeft() : openPanel(id)),
}, icon(id, 20), h('span', null, name))));

function openPanel(id) {
  const [, name, make] = PANELS.find((p) => p[0] === id);
  shown = id;
  localStorage.setItem('arcx.panel', id);
  document.body.classList.remove('no-left');
  if (compact.matches) document.body.classList.add('left-open');
  built[id] ||= h('div', { class: 'pn' }, h('header', { class: 'pn-head' }, h('h2', null, name)), make());
  panelBox.replaceChildren(built[id]);
  built[id].querySelector('.cap')?.redraw?.();
  panelBox.setAttribute('aria-label', name);
  for (const b of rail.children) b.setAttribute('aria-pressed', String(b.dataset.id === id));
}
function closeLeft() {
  document.body.classList.remove('left-open');
  if (!compact.matches) document.body.classList.add('no-left');
  for (const b of rail.children) b.setAttribute('aria-pressed', 'false');
}
const compact = matchMedia('(max-width: 859px)');

/* ---- Right side: inspector and assistant ------------------------------------------------ */
function side() {
  const insp = createInspector(), chat = createChat();
  const box = h('aside', { class: 'side', 'aria-label': 'Inspector and assistant' });
  const tab = (id, name, ic) => h('button', { type: 'button', role: 'tab', class: 'tab', data: { id }, onclick: () => show(id) }, icon(ic, 16), name);
  const tabs = h('div', { class: 'tabs', role: 'tablist' }, tab('inspect', 'Inspector', 'inspect'), tab('chat', 'Assistant', 'chat'));
  const split = iconButton('dock', '', () => { setPref('stacked', !prefs.stacked); show(prefs.side); }, { size: 16 });
  const divider = h('div', { class: 'stack-line' });
  box.append(h('div', { class: 'side-head' }, tabs, split), insp, divider, chat);
  function show(id) {
    setPref('side', id);
    box.classList.toggle('stacked', prefs.stacked);
    insp.hidden = !prefs.stacked && id !== 'inspect';
    chat.hidden = !prefs.stacked && id !== 'chat';
    divider.hidden = !prefs.stacked;
    for (const t of tabs.children) t.setAttribute('aria-selected', String(prefs.stacked || t.dataset.id === id));
    split.replaceChildren(icon(prefs.stacked ? 'tabs' : 'dock', 16));
    split.dataset.tip = prefs.stacked ? 'Show one at a time' : 'Show both';
    split.setAttribute('aria-label', split.dataset.tip);
    tabs.children[1].classList.remove('news');
  }
  show(prefs.side);
  on('chat', () => { if (chat.hidden) tabs.children[1].classList.add('news'); });
  on('ask', () => { document.body.classList.add('right-open'); show('chat'); focusChat(); });
  on('inspect', () => { document.body.classList.add('right-open'); show('inspect'); const t = document.getElementById('insp-text'); if (t) { t.focus(); t.select(); } });
  return box;
}

const who = (by) => (by === 'file' ? 'Another program' : by[0].toUpperCase() + by.slice(1));

/* ---- Top bar ------------------------------------------------------------------------------ */
function topbar() {
  const mark = svg('svg', { viewBox: '0 0 24 24', width: 24, height: 24, class: 'logo', role: 'img', 'aria-label': 'ArcX' },
    svg('path', { class: 'logo-frame', d: 'M4 9V5.500C4 4.7 4.7 4 5.5 4H9M15 4h3.500c.8 0 1.5.7 1.5 1.500V9M20 15v3.500c0 .8-.7 1.5-1.5 1.500H15M9 20H5.500c-.8 0-1.5-.7-1.5-1.500V15' }),
    svg('path', { class: 'logo-mark', d: 'M8.2 16.300c2-3.3 4.8-6.3 7.7-8.7' }));
  const name = h('input', { class: 'pname', 'aria-label': 'Project name', placeholder: 'Untitled', spellcheck: 'false', autocomplete: 'off' });
  name.addEventListener('blur', () => { const v = name.value.trim(); if (S.project && v !== (S.project.name || '')) edit([{ op: 'setProject', props: { name: v } }], 'Rename project'); });
  name.addEventListener('keydown', (e) => { e.stopPropagation(); if (e.key === 'Enter') name.blur(); if (e.key === 'Escape') { name.value = S.project.name; name.blur(); } });
  const saved = h('span', { class: 'saved', role: 'status' });
  const u = iconButton('undo', 'Undo', undo, { keys: keysOf('undo') }), r = iconButton('redo', 'Redo', redo, { keys: keysOf('redo') });
  const news = h('div', { class: 'news-line', role: 'status', 'aria-live': 'polite' });
  const jobs = h('button', { type: 'button', class: 'b plain jobs', hidden: true, 'aria-haspopup': 'dialog', onclick: () => popover(jobList(), jobs, { label: 'Jobs', align: 'end' }) });
  const past = iconButton('history', 'Changes made by others', () => popover(history(), past, { label: 'Changes', align: 'end' }));

  let hideNews = 0;
  on('activity', (a) => {
    clearTimeout(hideNews);
    const rev = a.rev;
    fill(news, h('i', { class: 'stroke' }), h('b', null, who(a.by)), h('span', null, a.label), a.ids.length > 0 && button('Show', () => { select(a.ids); const f = selected()[0]; if (f) { reveal(f.clip); seek(f.clip.start); emit('time', 'show'); } }, { class: 'small plain' }), button('Undo', () => { if (S.rev === rev) undo(); else toast('Something else has changed since. Use Undo step by step.'); fill(news); }, { class: 'small plain' }));
    hideNews = setTimeout(() => fill(news), 12000);
  });
  on('project', () => { if (document.activeElement !== name) name.value = S.project.name || ''; document.title = (S.project.name || 'Untitled') + ' - ArcX'; name.style.width = clamp((name.value || 'Untitled').length + 2, 8, 34) + 'ch'; });
  const state = () => { u.disabled = !S.canUndo; r.disabled = !S.canRedo; saved.textContent = !S.online ? 'Offline' : isBusy() ? 'Saving' : 'Saved'; };
  on('project rev saving online', state);
  on('jobs', () => {
    const list = [...S.jobs.values()], live = list.filter((j) => j.state === 'running');
    jobs.hidden = !list.length;
    if (!list.length) return;
    const p = live.length ? live.reduce((n, j) => n + (j.progress || 0), 0) / live.length : 1;
    fill(jobs, h('span', { class: 'ring', style: { '--p': p * 100 + '%' } }), live.length ? live.length > 1 ? `${live.length} jobs` : live[0].title || live[0].kind || 'Working' : 'Finished');
    const openList = document.querySelector('.joblist');
    if (openList) openList.replaceWith(jobList());
  });
  const jobList = () => h('div', { class: 'joblist' }, [...S.jobs.values()].reverse().map((j) => h('div', { class: 'job ' + j.state }, h('span', null, j.title || j.kind, h('small', null, j.state === 'running' ? j.message || 'Working' : j.state === 'done' ? 'Finished' : j.message || 'Failed')), j.state === 'running' && h('progress', { max: 1, value: j.progress || 0, 'aria-label': 'Progress' }), j.state === 'running' && iconButton('close', 'Cancel', () => cancelJob(j.id).catch(fail), { size: 14 }))));
  const history = () => h('div', { class: 'joblist' }, S.activity.length ? S.activity.map((a) => h('button', { type: 'button', class: 'past', onclick: () => select(a.ids) }, h('b', null, who(a.by)), h('span', null, a.label), h('time', null, new Date(a.at).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })))) : h('p', { class: 'fine' }, 'When an assistant edits this project, each change is listed here.'));

  return h('header', { class: 'top' }, mark, name, saved, h('div', { class: 'grp' }, u, r), news, h('div', { class: 'gap' }), jobs, past,
    h('button', { type: 'button', class: 'b plain find', onclick: palette, 'data-tip': 'Commands, clips, files' }, icon('search', 16), h('span', null, 'Find'), h('kbd', null, 'Ctrl+K')),
    iconButton('keyboard', 'Keyboard shortcuts', cheatSheet, { keys: '?' }),
    iconButton('inspect', 'Inspector and assistant', () => document.body.classList.toggle('right-open'), { class: 'only-narrow' }),
    h('button', { type: 'button', class: 'b primary', onclick: exportDialog, 'data-tip': 'Export the video', 'data-keys': keysOf('export') }, 'Export'));
}

/* ---- Resizable layout -------------------------------------------------------------------------- */
const LIMITS = { leftW: [232, 460], rightW: [264, 480], tlH: [150, 640] };
function sizeAll() {
  const root = document.documentElement.style;
  for (const k in LIMITS) root.setProperty('--' + k, clamp(prefs[k], LIMITS[k][0], Math.min(LIMITS[k][1], k === 'tlH' ? innerHeight - (prefs[k] === 364 ? 418 : 300) : innerWidth * 0.34)) + 'px');
}
function splitter(key, name) {
  const v = key === 'tlH', sign = key === 'leftW' ? 1 : -1;
  const set = (n) => { prefs[key] = Math.round(clamp(n, ...LIMITS[key])); sizeAll(); };
  return h('div', {
    class: 'splitter ' + key, role: 'separator', tabindex: 0, 'aria-label': name, 'aria-orientation': v ? 'horizontal' : 'vertical',
    onpointerdown: (e) => {
      const from = parseFloat(document.documentElement.style.getPropertyValue('--' + key)), p = v ? e.clientY : e.clientX;
      e.currentTarget.classList.add('on'); const el = e.currentTarget;
      const end = () => { el.classList.remove('on'); setPref(key, prefs[key]); };
      track(e, { move: (ev) => set(from + sign * ((v ? ev.clientY : ev.clientX) - p)), up: end });
    },
    onkeydown: (e) => { const d = { ArrowLeft: -16, ArrowRight: 16, ArrowUp: -16, ArrowDown: 16 }[e.key]; if (!d || (v !== /Up|Down/.test(e.key))) return; e.preventDefault(); e.stopPropagation(); set(prefs[key] + d * sign); setPref(key, prefs[key]); },
    ondblclick: () => { set({ leftW: 304, rightW: 304, tlH: 364 }[key]); setPref(key, prefs[key]); },
  });
}
addEventListener('resize', sizeAll);

/* ---- Files dropped from the desktop ---------------------------------------------------------------- */
function dropFiles() {
  const veil = h('div', { class: 'veil', hidden: true }, h('div', { class: 'glass' }, h('i', { class: 'stroke' }), h('p', null, 'Drop to add'), h('small', null, 'On the timeline, files land where you drop them')));
  document.body.append(veil);
  let depth = 0;
  const files = (e) => e.dataTransfer?.types.includes('Files');
  addEventListener('dragenter', (e) => { if (files(e)) { depth++; veil.hidden = false; } });
  addEventListener('dragleave', (e) => { if (files(e) && --depth <= 0) { depth = 0; veil.hidden = true; } });
  addEventListener('dragover', (e) => { if (files(e)) { e.preventDefault(); e.dataTransfer.dropEffect = 'copy'; } });
  addEventListener('drop', (e) => { if (!files(e)) return; e.preventDefault(); depth = 0; veil.hidden = true; importFiles([...e.dataTransfer.files], dropPoint(e)); });
  addEventListener('paste', (e) => { if (e.clipboardData?.files.length) importFiles([...e.clipboardData.files], { t: S.time }); });
}

/* ---- Schema ---------------------------------------------------------------------------------------------- */
const TYPES = { num: 'number', len: 'length', str: 'string', text: 'string', boolean: 'bool', color: 'paint', one: 'option', enum: 'option', choice: 'option' };
function readSchema(s) {
  s.fields = (s.fields || []).map((f) => ({ ...f, type: TYPES[f.type] || f.type, on: f.on || [] }));
  for (const k of ['kinds', 'eases', 'moves', 'transitions', 'captionStyles', 'fonts', 'effects', 'filters']) s[k] ||= [];
  return s;
}

/* ---- Start ------------------------------------------------------------------------------------------------- */
async function start() {
  look(); sizeAll();
  const banner = h('div', { class: 'banner', role: 'alert', hidden: true }, icon('warn', 16), h('span', null, 'ArcX has stopped answering. Your last saved change is safe. Trying to connect again.'));
  const app = h('div', { class: 'app' }, topbar(), banner, rail, panelBox, splitter('leftW', 'Resize library'), createPreview(), splitter('rightW', 'Resize inspector'), side(), splitter('tlH', 'Resize timeline'), createTimeline());
  document.body.append(app);
  dropFiles(); listen();
  setSwatches(() => {
    const out = new Set();
    for (const t of S.project?.tracks || []) for (const c of t.clips) for (const k of ['fill', 'highlight', 'background', 'stroke']) if (c[k] && !c[k].startsWith('linear')) out.add(toHex(rgba(c[k])));
    return out;
  });
  on('error', fail);
  on('online', () => { banner.hidden = S.online; document.body.classList.toggle('offline', !S.online); });
  on('panel', (id) => openPanel(id.split('-')[0]));
  on('import', chooseFiles);
  on('transcribe', (src) => { captionFile(src); openPanel('captions'); });
  on('goto', (text) => { const t = parseTime(text, fps()); if (t != null) { seek(t); emit('time', 'show'); } });
  on('reveal', () => emit('time', 'show'));
  document.body.addEventListener('pointerdown', (e) => {
    if (document.body.classList.contains('right-open') && !e.target.closest('.side, .top, .glass, dialog')) document.body.classList.remove('right-open');
    if (document.body.classList.contains('left-open') && !e.target.closest('.panel, .rail, .glass, dialog')) closeLeft();
  });
  if (compact.matches) document.body.classList.add('no-left');

  for (;;) {
    try {
      S.schema = readSchema(await api.get('/api/schema'));
      await reload();
      break;
    } catch (e) {
      S.online = false; emit('online');
      if (e.status === 401 || e.status === 403) { fill(banner, icon('warn', 16), 'This page has expired. Open ArcX again from its own window or link.'); return; }
      await new Promise((r) => setTimeout(r, 1500));
    }
  }
  S.online = true; emit('online');
  if (!compact.matches) openPanel(PANELS.some((p) => p[0] === shown) ? shown : 'media');
  loadMedia().catch(fail);
  connect();
}
start();
