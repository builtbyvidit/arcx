import * as api from './api.js';
import { apply, end, find, length } from './ops.js';
import { uid } from './util.js';

const PREFS = {
  theme: 'dark', effects: 'auto', snap: true, ripple: false, rows: 'normal', quality: 'auto', follow: true,
  leftW: 304, rightW: 304, tlH: 364, side: 'inspect', stacked: false, keyLane: true, volume: 1, safe: false,
};

export const prefs = (() => {
  try { return { ...PREFS, ...JSON.parse(localStorage.getItem('arcx.prefs')) }; } catch { return { ...PREFS }; }
})();

export function setPref(k, v) {
  prefs[k] = v;
  try { localStorage.setItem('arcx.prefs', JSON.stringify(prefs)); } catch {}
  emit('prefs', k);
}

export const S = {
  project: null, rev: 0, path: '', length: 0, canUndo: false, canRedo: false,
  selection: new Set(), key: null, time: 0, playing: false, online: true,
  media: [], mediaBySrc: new Map(), schema: { kinds: [], fields: [], eases: [], moves: [], transitions: [], captionStyles: [], fonts: [] },
  jobs: new Map(), activity: [], marks: new Map(),
};

/* ---- Events ------------------------------------------------------------ */
const ears = {};
export function on(name, fn) { for (const n of name.split(' ')) (ears[n] ||= []).push(fn); return fn; }
export function emit(name, data) { for (const fn of ears[name] || []) fn(data); }

/* ---- Project edits ------------------------------------------------------ */
let base = null;      // the project as the server last sent it
let queue = [];       // edits shown here that the server has not answered yet
let busy = false;
let live = null;      // the gesture in progress, laid over everything else
let missed = false;   // someone else changed the project while we were busy

function show() {
  let p = base;
  for (const job of queue) p = apply(p, job.ops);
  if (live?.ops) p = apply(p, live.ops);
  S.project = p;
  S.length = length(p);
  let dropped = false;
  for (const id of S.selection) if (!find(p, id)) { S.selection.delete(id); dropped = true; }
  emit('project');
  if (dropped) emit('selection');
}

function accept(r) {
  base = r.project;
  S.rev = r.rev; S.path = r.path ?? S.path;
  S.canUndo = !!r.canUndo; S.canRedo = !!r.canRedo;
  show();
  emit('rev');
}

export const applySummary = accept;
export async function reload() { accept(await api.get('/api/project')); }

/** One undoable step. `merge` lets consecutive calls with the same key share a step. */
export function edit(ops, label, merge) {
  if (!ops.length) return;
  const last = queue[queue.length - 1];
  if (merge && queue.length > 1 && last.merge === merge) { last.ops = ops; }
  else queue.push({ ops, label, merge });
  show();
  pump();
}

async function pump() {
  if (busy) return;
  busy = true;
  emit('saving');
  while (queue.length) {
    const job = queue[0];
    try {
      const r = job.path ? await api.post(job.path) : await api.post('/api/ops', { ops: job.ops, label: job.label, by: 'you', merge: job.merge });
      queue.shift();
      accept(r);
    } catch (e) {
      queue = [];
      live = null;
      emit('error', e);
      try { await reload(); } catch { show(); }
    }
  }
  busy = false;
  emit('saving');
  if (missed) { missed = false; pullChanges(missedInfo); }
}

export const isBusy = () => busy;

function step(path) {
  queue.push({ ops: [], path });
  pump();
}
export const undo = () => { if (S.canUndo || queue.length) step('/api/undo'); };
export const redo = () => { if (S.canRedo) step('/api/redo'); };

/**
 * A drag or scrub. `update` shows the change at once; `commit` makes it one undo
 * step. With `send`, the server follows along so the preview does too: that needs
 * the server to merge steps (`merge` in the schema), otherwise it waits for commit.
 */
export function gesture(label, send = false) {
  const g = { ops: null, key: uid() };
  const push = send && S.schema.merge;
  let sent = false;
  live = g;
  return {
    update(ops) {
      if (live !== g) return;
      g.ops = ops;
      if (push) { sent = true; edit(ops, label, g.key); } else show();
    },
    commit() {
      if (live !== g) return;
      live = null;
      if (!g.ops) return;
      if (!push) edit(g.ops, label);
    },
    cancel() {
      if (live !== g) return;
      live = null;
      if (sent) { step('/api/undo'); } else show();
    },
  };
}

/* ---- Changes made by someone else --------------------------------------- */
let missedInfo = null;

async function pullChanges(info) {
  const before = base;
  try { await reload(); } catch { return; }
  const changed = diff(before, base);
  const until = performance.now() + 6000;
  for (const id of changed) S.marks.set(id, until);
  setTimeout(() => { const now = performance.now(); for (const [id, t] of S.marks) if (t <= now) S.marks.delete(id); emit('marks'); }, 6100);
  if (info?.by === 'you') return emit('marks');
  const entry = { by: info?.by || 'Someone', label: info?.label || 'Changed the project', rev: S.rev, at: Date.now(), ids: changed };
  S.activity.unshift(entry);
  S.activity.length = Math.min(S.activity.length, 50);
  emit('marks');
  emit('activity', entry);
}

export function diff(a, b) {
  const old = new Map();
  for (const t of a?.tracks || []) for (const c of t.clips) old.set(c.id, JSON.stringify(c) + t.id);
  const out = [];
  for (const t of b.tracks) for (const c of t.clips) if (old.get(c.id) !== JSON.stringify(c) + t.id) out.push(c.id);
  return out;
}

export function connect() {
  const es = new EventSource(api.url('/api/events'));
  es.addEventListener('open', () => {
    const back = !S.online;
    S.online = true;
    emit('online');
    if (back) { reload().catch(() => {}); loadMedia(); }
  });
  es.addEventListener('error', () => { if (S.online) { S.online = false; emit('online'); } });
  es.addEventListener('project', (e) => {
    const m = JSON.parse(e.data);
    if (m.rev <= S.rev) return;
    if (busy) { if (m.by !== 'you') { missed = true; missedInfo = m; } return; }
    pullChanges(m);
  });
  es.addEventListener('problem', (e) => { const p = JSON.parse(e.data); emit('error', Object.assign(new Error('The project file was changed, but it cannot be read. ArcX kept the last good version.'), { issues: p.issues?.length ? p.issues : [{ problem: p.error }] })); });
  es.addEventListener('job', (e) => onJob(JSON.parse(e.data)));
  es.addEventListener('chat', (e) => emit('chat', JSON.parse(e.data)));
}

/* ---- Jobs ---------------------------------------------------------------- */
const waiting = new Map();

function onJob(j) {
  const job = { ...S.jobs.get(j.id), ...j };
  S.jobs.set(j.id, job);
  const w = waiting.get(j.id);
  w?.progress?.(job);
  if (job.state !== 'running') {
    waiting.delete(j.id);
    if (w) job.state === 'done' ? w.ok(job.result) : w.fail(new Error(job.message || 'It did not finish.'));
    setTimeout(() => { S.jobs.delete(j.id); emit('jobs'); }, 8000);
  }
  emit('jobs');
}

/** Starts a job and resolves with its result. `o.label` names it in the job list. */
export async function run(path, body, o = {}) {
  const r = await api.post(path, body);
  const id = r.id ?? r.job;
  if (id == null) return r;
  o.started?.(id);
  return new Promise((ok, fail) => {
    const known = S.jobs.get(id);
    S.jobs.set(id, { id, state: 'running', progress: 0, kind: o.label, ...known, title: o.label });
    waiting.set(id, { ok, fail, progress: o.progress });
    if (known && known.state !== 'running') onJob(known);
    emit('jobs');
  });
}
export const cancelJob = (id) => api.post(`/api/jobs/${encodeURIComponent(id)}/cancel`);

/* ---- Media ---------------------------------------------------------------- */
export async function loadMedia() {
  setMedia(await api.get('/api/media'));
}
function setMedia(list) {
  S.media = list;
  S.mediaBySrc = new Map(list.map((m) => [m.src, m]));
  emit('media');
}
export function addMedia(m) {
  if (m?.src) setMedia([m, ...S.media.filter((x) => x.src !== m.src)]);
}
export const mediaOf = (clip) => S.mediaBySrc.get(clip.src);

/* ---- Selection and time ----------------------------------------------------- */
export function select(ids, o = {}) {
  const list = [].concat(ids || []);
  if (o.toggle) for (const id of list) S.selection.has(id) ? S.selection.delete(id) : S.selection.add(id);
  else if (o.add) for (const id of list) S.selection.add(id);
  else {
    if (list.length === S.selection.size && list.every((id) => S.selection.has(id))) return;
    S.selection = new Set(list);
  }
  S.key = null;
  emit('selection');
}

export function selected() {
  const out = [];
  for (const id of S.selection) { const f = S.project && find(S.project, id); if (f) out.push(f); }
  return out;
}
export const only = () => (S.selection.size === 1 ? selected()[0] : null);

export const fps = () => S.project?.fps || 30;
export const snapFrame = (t) => Math.max(0, Math.round(t * fps()) / fps());

export function setTime(t, how) {
  t = Math.min(Math.max(0, t), Math.max(0, S.length));
  if (how !== 'play') t = snapFrame(t);
  if (t === S.time) return;
  S.time = t;
  emit('time', how);
}

export function clipsAt(t, everyTrack = false) {
  const out = [];
  S.project.tracks.forEach((track, ti) => {
    if (track.locked && !everyTrack) return;
    for (const clip of track.clips) if (t > clip.start + 1e-4 && t < end(clip) - 1e-4) out.push({ track, clip, ti });
  });
  return out;
}
