import * as F from './fields.js';
import { dialog, toast } from './float.js';
import { seek } from './player.js';
import { S, cancelJob, emit, fps, run } from './store.js';
import { button, bytes, clock, copyText, fill, h, icon, plural, timecode } from './util.js';

const FORMATS = [
  ['mp4', 'MP4', 'Plays everywhere: YouTube, Instagram, phones'],
  ['webm', 'WebM', 'Smaller files for websites'],
  ['mov', 'MOV with transparency', 'For placing over other video. Very large'],
  ['gif', 'GIF', 'Short loops without sound'],
];
const PRESETS = [['draft', 'Draft', 'Quick look'], ['standard', 'Standard', 'Good for sharing'], ['high', 'High', 'Best picture']];
/** Bits per pixel per frame, from typical encodes of mixed footage. */
const BPP = { mp4: { draft: 0.03, standard: 0.07, high: 0.13 }, webm: { draft: 0.02, standard: 0.045, high: 0.09 }, mov: { draft: 2.2, standard: 3.3, high: 4.4 }, gif: { draft: 0.8, standard: 1.4, high: 2 } };

const last = { format: 'mp4', preset: 'standard', scale: 1 };
let running = null;

export function exportDialog() {
  if (!S.length) return toast('Add something to the timeline before exporting.');
  const body = h('div', { class: 'dlg-body export' });
  const foot = h('footer', { class: 'dlg-foot' });
  const d = dialog({ title: 'Export', class: 'dlg-export', body: h('div', null, body, foot) });
  if (running) return progress();
  setup();

  function setup() {
    const p = S.project;
    const name = F.text({ label: 'File name', value: (p.name || 'video').replace(/[\\/:*?"<>|]+/g, '-') });
    const est = h('p', { class: 'estimate' });
    const update = () => {
      const w = p.width * last.scale, hh = p.height * last.scale, rate = last.format === 'gif' ? Math.min(15, p.fps) : p.fps;
      const size = (BPP[last.format][last.preset] * w * hh * rate * S.length) / 8 + (last.format === 'gif' ? 0 : S.length * 24000);
      fill(est, h('b', null, 'About ' + bytes(size)), `, ${clock(S.length)} long, ${Math.round(w)} × ${Math.round(hh)} at ${rate} frames per second`);
    };
    const formats = h('div', { class: 'opts', role: 'radiogroup', 'aria-label': 'Format' }, FORMATS.map(([id, label, note]) => h('button', { type: 'button', class: 'opt', role: 'radio', 'aria-checked': String(id === last.format), onclick: () => { last.format = id; [...formats.children].forEach((b, i) => b.setAttribute('aria-checked', String(FORMATS[i][0] === id))); update(); } }, h('b', null, label), h('small', null, note))));
    const row = (l, c) => h('div', { class: 'row' }, h('span', { class: 'lab' }, l), c);
    const even = (n) => Math.round(n / 2) * 2;
    fill(body, formats, h('div', { class: 'form' },
      row('Quality', F.segments({ label: 'Quality', value: last.preset, options: PRESETS.map(([value, label, tip]) => ({ value, label, tip })), onchange: (v) => { last.preset = v; update(); } })),
      row('Resolution', F.select({ label: 'Resolution', value: last.scale, options: [1, 2 / 3, 0.5, 1 / 3].map((s) => ({ value: s, label: `${even(p.width * s)} × ${even(p.height * s)}`, note: s === 1 ? 'Project size' : null })), onchange: (v) => { last.scale = v; update(); } })),
      row('Name', h('div', { class: 'named' }, name))), est);
    fill(foot, button('Cancel', () => d.close()), h('button', { type: 'button', class: 'b primary', 'data-focus': true, onclick: () => start(name.value.trim() || 'video') }, 'Export'));
    update();
    foot.lastChild.focus();
  }

  function start(name) {
    running = { p: 0, message: 'Starting', began: Date.now(), id: null, name };
    const job = running;
    run('/api/export', { ...last, name }, { label: `Export ${name}`, started: (id) => { job.id = id; job.draw?.(); }, progress: (j) => { job.p = j.progress || 0; job.message = j.message || 'Drawing frames'; job.draw?.(); } })
      .then((r) => { running = null; job.stopped = true; d.open ? finished(r, job) : toast(`${name} is exported.`, { action: 'See result', run: () => showResult(r, job) }); },
        (e) => { running = null; job.stopped = true; if (d.open) failed(e); else if (!job.cancelled) toast(`Export failed. ${e.message}`, { kind: 'bad' }); });
    progress();
  }

  function progress() {
    const job = running, bar = h('progress', { max: 1, class: 'big', 'aria-label': 'Export progress' }), pct = h('b', { class: 'pct' }), msg = h('span', { class: 'fine' });
    fill(body, h('div', { class: 'exporting' }, h('div', { class: 'ex-top' }, pct, msg), bar, h('p', { class: 'fine' }, 'You can close this and keep editing. The export uses the project as it was when you started.')));
    job.draw = () => {
      if (!d.open) return;
      bar.value = job.p; pct.textContent = Math.floor(job.p * 100) + '%';
      const left = job.p > 0.05 ? ((Date.now() - job.began) / job.p) * (1 - job.p) / 1000 : 0;
      msg.textContent = job.message + (left > 2 ? `, about ${left > 90 ? plural(Math.round(left / 60), 'minute') : plural(Math.round(left), 'second')} left` : '');
    };
    job.draw();
    fill(foot, button('Stop export', () => { job.cancelled = true; if (job.id != null) cancelJob(job.id).catch(() => {}); running = null; d.close(); toast('Export stopped.'); }), button('Keep editing', () => d.close(), { class: 'primary' }));
  }
  function failed(e) {
    fill(body, h('div', { class: 'callout bad' }, icon('warn', 18), h('div', null, h('b', null, 'The export did not finish'), h('p', null, e.message))));
    fill(foot, button('Close', () => d.close()), button('Try again', setup, { class: 'primary' }));
  }
  function finished(r, job) { fill(d.querySelector('h2'), 'Exported'); result(d, body, foot, r, job); }
}

function showResult(r, job) {
  const body = h('div', { class: 'dlg-body export' }), foot = h('footer', { class: 'dlg-foot' });
  const d = dialog({ title: 'Exported', class: 'dlg-export', body: h('div', null, body, foot) });
  result(d, body, foot, r, job);
}

const LEVEL = { error: 'bad', warning: 'warn' };
function result(d, body, foot, r, job) {
  const found = (r.findings || []);
  const line = (f) => {
    const t = f.start;
    return h('li', { class: LEVEL[f.severity] || 'note' }, icon(LEVEL[f.severity] ? 'warn' : 'info', 16), h('span', null, f.text, f.fix && h('small', null, f.fix)),
      t != null && button(timecode(t, fps()), () => { d.close(); seek(t); emit('reveal'); }, { class: 'small time', tip: 'Go there' }));
  };
  fill(body, h('div', { class: 'done' }, h('b', { class: 'file' }, r.file), h('p', { class: 'fine' }, [bytes(r.bytes), r.frames && `${clock(r.frames / S.project.fps)} long`, job && `took ${plural(Math.max(1, Math.round((Date.now() - job.began) / 1000)), 'second')}`].filter(Boolean).join(', '))),
    h('section', { class: 'checks' }, h('h3', null, 'Quality check'), found.length ? h('ul', null, found.map(line)) : h('p', { class: 'allgood' }, icon('check', 16), 'Size, length, picture and loudness are all as they should be.')));
  fill(foot, button('Copy file path', async () => { if (await copyText(r.file)) toast('Path copied.'); }, { icon: 'copy' }), button('Done', () => d.close(), { class: 'primary' }));
}
