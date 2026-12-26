// Playback is clocked by the sound. The mix plays in an <audio> element and the
// picture follows its position, dropping frames when it has to.
import * as api from './api.js';
import { hasSound } from './ops.js';
import { S, emit, on, prefs, setTime } from './store.js';

const audio = new Audio();
audio.preload = 'auto';
audio.preservesPitch = true;

let loaded = '';        // the sound the element holds
let failed = '';        // a mix the server could not make: play without sound
let clockAt = 0, clockFrom = 0;
let raf = 0;
export let rate = 1;
export let looping = false;
export const setLooping = (v) => { looping = v; emit('play'); };

/** Changes only when something audible does, so moving a title does not remix the sound. */
function soundKey() {
  const p = S.project;
  let any = false;
  const parts = p.tracks.filter((t) => !t.muted).map((t) => {
    const list = t.clips.filter((c) => hasSound(c) && !c.hidden);
    any ||= list.length > 0;
    return list.length ? [t.name, ...list.map((c) => [c.src, c.start, c.duration, c.trim, c.speed, c.loop, c.volume, c.fadeIn, c.fadeOut, c.duck, c.keys?.volume])] : '';
  });
  return any ? JSON.stringify([parts, p.duration]) : '';
}
let key = '';
on('project', () => { key = soundKey(); });
// The mix is made by the server, so wait until it holds the edit.
on('rev', () => { if (S.playing && key !== loaded && key !== failed && rate > 0) attach(); });

const wall = () => clockFrom + ((performance.now() - clockAt) / 1000) * rate;
const useWall = (t = S.time) => { clockFrom = t; clockAt = performance.now(); };
const audible = () => !!key && key === loaded && rate > 0 && !audio.paused && audio.readyState > 2 && !audio.ended;

function attach() {
  const want = key;
  loaded = '';
  if (!want) { audio.pause(); return; }
  audio.src = api.url('/api/audio', { rev: S.rev });
  audio.load();
  S.preparing = true;
  emit('play');
  const ready = () => {
    off();
    S.preparing = false;
    loaded = want;
    if (S.playing && rate > 0) join();
    emit('play');
  };
  const bad = () => { off(); S.preparing = false; failed = want; if (S.playing) useWall(); emit('play'); };
  const off = () => { audio.removeEventListener('canplay', ready); audio.removeEventListener('error', bad); };
  audio.addEventListener('canplay', ready);
  audio.addEventListener('error', bad);
}

function join() {
  audio.playbackRate = rate;
  audio.volume = prefs.volume;
  audio.currentTime = S.time;
  useWall();
  audio.play().catch(() => {});
}

let smooth = 0, smoothAt = 0;
function position() {
  if (!audible()) return wall();
  // currentTime moves in coarse steps; glide between them, and never stray far.
  const now = performance.now(), t = audio.currentTime;
  const guess = smooth + ((now - smoothAt) / 1000) * rate;
  smooth = Math.abs(guess - t) > 0.08 ? t : guess + (t - guess) * 0.1;
  smoothAt = now;
  clockFrom = smooth; clockAt = now;
  return smooth;
}

function tick() {
  raf = 0;
  if (!S.playing) return;
  // While the first mix is prepared the picture waits for it, so both start together.
  if (!(S.preparing && !loaded && rate > 0)) {
    let t = position();
    if (rate > 0 && t >= S.length - 1e-3) {
      if (looping && S.length > 0) { seek(0); t = 0; } else { setTime(S.length, 'play'); return pause(); }
    }
    if (rate < 0 && t <= 0) { setTime(0, 'play'); return pause(); }
    setTime(t, 'play');
  } else useWall();
  raf = requestAnimationFrame(tick);
}

export function play(speed = 1) {
  if (!S.project || !S.length) return;
  rate = speed;
  if (speed > 0 && S.time >= S.length - 1e-3) setTime(0);
  S.playing = true;
  smooth = S.time; smoothAt = performance.now();
  useWall();
  if (speed < 0) audio.pause();
  else if (key && key === loaded) join();
  else if (key && key !== failed) attach();
  emit('play');
  raf ||= requestAnimationFrame(tick);
}

export function pause() {
  if (!S.playing) return;
  S.playing = false;
  rate = 1;
  audio.pause();
  setTime(S.time);
  emit('play');
}

export const toggle = () => (S.playing ? pause() : play());

export function seek(t) {
  setTime(t);
  if (!S.playing) return;
  smooth = S.time; smoothAt = performance.now();
  useWall();
  if (key && key === loaded && rate > 0) audio.currentTime = S.time;
}

/** J, K and L: each further press goes faster. */
export function shuttle(dir) {
  if (!dir) return pause();
  const now = S.playing ? rate : 0;
  play(now * dir > 0 ? Math.min(8, Math.abs(now) * 2) * dir : dir);
}

export function setVolume(v) { audio.volume = v; }
on('prefs', (k) => { if (k === 'volume') setVolume(prefs.volume); });

/* One quiet player for listening to library items. */
const sampler = new Audio();
let sampling = '';
sampler.addEventListener('ended', () => { sampling = ''; emit('audition'); });
export function audition(src) {
  if (sampling === src) { sampler.pause(); sampling = ''; }
  else { pause(); sampling = src; sampler.src = src; sampler.play().catch(() => { sampling = ''; emit('audition'); }); }
  emit('audition');
}
export const auditioning = () => sampling;
