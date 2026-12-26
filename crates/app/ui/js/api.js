export const token = document.querySelector('meta[name="arcx-token"]')?.content || '';

/** For `<img>`, `<audio>` and event streams, which cannot send headers. */
export function url(path, params = {}) {
  const q = new URLSearchParams();
  for (const k in params) if (params[k] != null && params[k] !== '') q.set(k, params[k]);
  q.set('token', token);
  return path + '?' + q;
}

export const mediaUrl = (src) => url('/media/' + src.split('/').map(encodeURIComponent).join('/'));

export class ApiError extends Error {
  constructor(message, status, issues) { super(message); this.status = status; this.issues = issues || []; }
}

async function call(path, init = {}) {
  let r;
  try {
    r = await fetch(path, { ...init, headers: { 'x-arcx-token': token, ...init.headers } });
  } catch (e) {
    if (e.name === 'AbortError') throw e;
    throw new ApiError('ArcX is not answering. Check that it is still running.', 0);
  }
  if (r.ok) return r;
  let body = {};
  try { body = await r.json(); } catch {}
  throw new ApiError(body.error || `The request failed (${r.status}).`, r.status, body.issues);
}

export async function get(path, params, init) {
  const q = new URLSearchParams();
  for (const k in params) if (params[k] != null && params[k] !== '') q.set(k, params[k]);
  const s = q.toString();
  return (await call(path + (s ? '?' + s : ''), init)).json();
}

export async function post(path, body = {}) {
  const r = await call(path, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) });
  const text = await r.text();
  return text ? JSON.parse(text) : {};
}

export const sendText = async (path, params, text) => (await call(path + '?' + new URLSearchParams(params), { method: 'POST', body: text })).json();
export const download = async (path, params) => (await call(path + '?' + new URLSearchParams(params))).blob();

/** RGBA pixels plus their size and the project revision they show. */
export async function frame(t, w) {
  const r = await call(`/api/frame?t=${t.toFixed(4)}&w=${w}`);
  const n = (k) => +r.headers.get(k);
  return { width: n('x-width'), height: n('x-height'), rev: n('x-rev'), warnings: decodeURIComponent(r.headers.get('x-warnings') || '').split('\n').filter(Boolean), data: new Uint8ClampedArray(await r.arrayBuffer()) };
}

/** Uploads through XHR because fetch cannot report upload progress. */
export function upload(file, onprogress) {
  return new Promise((ok, fail) => {
    const x = new XMLHttpRequest();
    x.open('POST', '/api/media?name=' + encodeURIComponent(file.name));
    x.setRequestHeader('x-arcx-token', token);
    x.responseType = 'json';
    x.upload.onprogress = (e) => e.lengthComputable && onprogress?.(e.loaded / e.total);
    x.onload = () => (x.status < 300 ? ok(x.response) : fail(new ApiError(x.response?.error || `${file.name} could not be added.`, x.status)));
    x.onerror = () => fail(new ApiError(`${file.name} could not be sent. Check that ArcX is still running.`, 0));
    x.send(file);
  });
}
