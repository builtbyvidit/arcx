import * as api from './api.js';
import * as act from './actions.js';
import { fail, menu } from './float.js';
import { S, emit, on, prefs, selected } from './store.js';
import { button, fill, h, icon, iconButton, plural, timecode, uid } from './util.js';

const IDEAS = ['Cut the pauses in the voiceover', 'Make a 30-second version', 'Suggest a stronger opening title', 'Match the music to the cuts'];
let input;
export const focusChat = () => input?.focus();

export function createChat() {
  let agents = null, agent = localStorage.getItem('arcx.agent') || '', running = null;
  const msgs = new Map();
  const log = h('div', { class: 'chat-log', role: 'log', 'aria-label': 'Conversation' });
  const intro = h('div', { class: 'chat-intro' });
  input = h('textarea', { class: 'chat-in', rows: 1, placeholder: 'Describe an edit', 'aria-label': 'Message to the assistant' });
  const send = iconButton('send', 'Send', () => (running ? stop() : submit()), { class: 'send', size: 18 });
  const ctx = h('div', { class: 'chat-ctx' });
  const who = h('button', { type: 'button', class: 'b plain who', 'aria-haspopup': 'menu', onclick: () => agents && menu(agents.map((a) => ({ label: a.name, note: a.ready ? null : a.setup, checked: a.id === agent, disabled: !a.ready, run: () => { agent = a.id; localStorage.setItem('arcx.agent', agent); drawWho(); } })), who, { side: 'above' }) });
  const composer = h('div', { class: 'glass composer' }, ctx, input, h('div', { class: 'chat-row' }, who, send));
  const el = h('div', { class: 'chat', role: 'region', 'aria-label': 'Assistant' }, log, composer);
  log.append(intro);

  function drawWho() {
    const a = agents?.find((x) => x.id === agent);
    fill(who, h('span', null, a ? a.name : agents ? 'No agent' : 'Connecting'), icon('down', 14));
    input.disabled = !a;
    drawSend();
    if (msgs.size) return;
    const ready = agents?.some((x) => x.ready);
    fill(intro, !agents ? h('p', null, 'Connecting to the assistant') : ready ? [
      h('p', null, 'Say what you want changed. Edits land in the timeline, marked, and one undo takes them back.'),
      h('div', { class: 'ideas' }, IDEAS.map((t) => h('button', { type: 'button', class: 'idea', onclick: () => { input.value = t; grow(); input.focus(); } }, t)))] : [
      h('p', null, 'No assistant is connected yet.'), agents.map((x) => h('div', { class: 'callout' }, h('b', null, x.name), h('p', { class: 'fine' }, x.setup)))]);
  }
  async function load() {
    try { agents = await api.get('/api/agents'); } catch { agents = []; }
    if (!agents.some((a) => a.id === agent && a.ready)) agent = agents.find((a) => a.ready)?.id || '';
    drawWho();
  }
  let context = true;
  const drawCtx = () => {
    const list = selected();
    const what = !list.length ? `At ${timecode(S.time, S.project?.fps)}` : list.length === 1 ? `${act.clipName(list[0].clip)}, at ${timecode(S.time, S.project?.fps)}` : `${plural(list.length, 'clip')}, at ${timecode(S.time, S.project?.fps)}`;
    fill(ctx, context ? [h('span', { class: 'ctx', 'data-tip': 'Sent with your message so “this” and “here” mean something' }, h('span', null, what), iconButton('close', 'Do not send this', () => { context = false; drawCtx(); }, { size: 12 }))]
      : h('button', { type: 'button', class: 'ctx off', onclick: () => { context = true; drawCtx(); } }, 'Include selection and time'));
  };
  const drawSend = () => { send.replaceChildren(icon(running ? 'stop' : 'send', 18)); send.dataset.tip = running ? 'Stop' : 'Send'; send.setAttribute('aria-label', send.dataset.tip); send.disabled = !running && (!input.value.trim() || !agent); };
  const grow = () => { input.style.height = 'auto'; input.style.height = Math.min(160, input.scrollHeight) + 'px'; drawSend(); };

  function add(id, role) {
    intro.remove();
    const text = h('div', { class: 'msg-text' }), acts = h('ul', { class: 'msg-acts' });
    const node = h('article', { class: 'msg ' + role, 'aria-label': role === 'you' ? 'You' : 'Assistant' }, acts, text);
    log.append(node);
    const m = { node, text, acts, parts: [] };
    msgs.set(id, m);
    return m;
  }
  const near = () => log.scrollHeight - log.scrollTop - log.clientHeight < 90;
  const down = () => { log.scrollTop = log.scrollHeight; };

  async function submit() {
    const text = input.value.trim();
    if (!text || !agent) return;
    add(uid(), 'you').text.textContent = text;
    input.value = ''; grow(); down();
    running = 'waiting'; drawSend();
    waiting(true);
    try { const r = await api.post('/api/chat', { text, agent, selection: context ? [...S.selection] : [], t: context ? S.time : null }); if (r?.id && running === 'waiting') running = r.id; }
    catch (e) { running = null; waiting(false); drawSend(); const m = add(uid(), 'them'); m.node.classList.add('bad'); m.text.textContent = e.message; input.value = text; grow(); }
  }
  const stop = () => api.post('/api/chat/stop').catch(fail);
  let dots;
  function waiting(v) { dots?.remove(); if (v) log.append(dots = h('div', { class: 'thinking', role: 'status' }, h('i'), h('span', null, 'Working'))); down(); }

  on('chat', (c) => {
    const stick = near();
    const m = msgs.get(c.id) || add(c.id, 'them');
    // Replies come in pieces between steps; a longer version of the last piece replaces it.
    if (c.text) { const l = m.parts.at(-1); l && c.text.startsWith(l) ? (m.parts[m.parts.length - 1] = c.text) : m.parts.push(c.text); paragraphs(m.text, m.parts.join('\n\n')); }
    if (c.action) m.acts.append(h('li', null, icon('check', 14), typeof c.action === 'string' ? c.action : c.action.label || c.action.name || ''));
    const over = /^(done|failed|stopped|error)$/.test(c.state);
    running = over ? null : c.id;
    m.node.classList.toggle('bad', c.state === 'failed' || c.state === 'error');
    if (c.state === 'stopped') m.acts.append(h('li', { class: 'off' }, 'Stopped'));
    waiting(!over);
    drawSend();
    if (stick) down();
  });
  input.addEventListener('input', grow);
  input.addEventListener('keydown', (e) => { e.stopPropagation(); if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) { e.preventDefault(); if (!running) submit(); } if (e.key === 'Escape') input.blur(); });
  on('selection project', drawCtx);
  on('time', () => { if (!S.playing) drawCtx(); });
  on('online', () => { if (S.online && !agents?.length) load(); });
  fill(who, 'Connecting'); drawCtx(); drawWho(); load();
  return el;
}

/** Light formatting without HTML: paragraphs, list items, `code` and **bold**. */
function paragraphs(el, text) {
  const inline = (s) => s.split(/(\*\*[^*]+\*\*|`[^`]+`)/).map((p) => (p.startsWith('**') ? h('b', null, p.slice(2, -2)) : p.startsWith('`') && p.length > 1 ? h('code', null, p.slice(1, -1)) : p));
  fill(el, text.split(/\n{2,}/).map((block) => {
    const rows = block.split('\n');
    return rows.every((r) => /^\s*([-*]|\d+\.)\s/.test(r)) ? h('ul', null, rows.map((r) => h('li', null, inline(r.replace(/^\s*([-*]|\d+\.)\s+/, ''))))) : h('p', null, rows.flatMap((r, i) => [i > 0 && h('br'), ...inline(r)]));
  }));
}
