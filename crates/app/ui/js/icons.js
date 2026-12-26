// Hand-drawn on a 20 px grid. One stroke width everywhere: the stylesheet keeps
// it constant while the box scales. Entries are path data, or [shape, ...numbers].
const c = (x, y, r) => `M${x - r} ${y}a${r} ${r} 0 1 0 ${2 * r} 0a${r} ${r} 0 1 0 ${-2 * r} 0z`;
const r = (x, y, w, h, q = 1.5) => `M${x + q} ${y}h${w - 2 * q}a${q} ${q} 0 0 1 ${q} ${q}v${h - 2 * q}a${q} ${q} 0 0 1 ${-q} ${q}h${2 * q - w}a${q} ${q} 0 0 1 ${-q} ${-q}v${2 * q - h}a${q} ${q} 0 0 1 ${q} ${-q}z`;

const PATHS = {
  media: 'M3 6.1c0-.9.7-1.6 1.6-1.6h2.9l1.8 2h6.1c.9 0 1.6.7 1.6 1.6v5.8c0 .9-.7 1.6-1.6 1.6H4.6c-.9 0-1.6-.7-1.6-1.6z',
  stock: 'M16.5 7.5V5.6c0-.9-.7-1.6-1.6-1.6H5.1c-.9 0-1.6.7-1.6 1.6v7.8c0 .9.7 1.6 1.6 1.6h2.7M3.5 11.8l3.1-3 1.6 1.5' + c(12.6, 12, 2.9) + 'M14.8 14.2l2.2 2.3',
  text: 'M4.5 6.3V4.5h11v1.8M10 4.5v11M7.9 15.5h4.2',
  captions: r(3, 4.5, 14, 11, 2) + 'M6 9.2h4M12.5 9.2H14M6 12.2h1.5M10 12.2h4',
  audio: 'M8 14.3V5.2l8-1.7v9.3' + c(6, 14.3, 2) + c(14, 12.8, 2),
  elements: c(7.2, 7.2, 3.7) + 'M12.6 9.3h2.9c.6 0 1 .4 1 1v5.2c0 .6-.4 1-1 1h-5.2c-.6 0-1-.4-1-1v-2.9',
  skills: 'M3.5 5h9M3.5 9.5h5M3.5 14h4M11.5 9.3l5.2 3.1-5.2 3.1z',
  settings: 'M3.5 6.2h5.3M13.2 6.2h3.3M3.5 13.8h2.3M10.2 13.8h6.3' + c(11, 6.2, 2.1) + c(8, 13.8, 2.1),
  play: 'M6.5 4.2l9 5.8-9 5.8z',
  pause: 'M7 4.5v11M13 4.5v11',
  stop: r(5.5, 5.5, 9, 9, 1),
  start: 'M5 5v10M15 5.2L8 10l7 4.8z',
  end: 'M15 5v10M5 5.2l7 4.8-7 4.8z',
  stepBack: 'M12 5.5L7.5 10l4.5 4.5',
  stepForward: 'M8 5.5l4.5 4.5L8 14.5',
  loop: 'M4 9.5V8.8c0-1.5 1.2-2.6 2.7-2.6H15M12.8 3.8L15.2 6.2l-2.4 2.4M16 10.5v.7c0 1.5-1.2 2.6-2.7 2.6H5M7.2 16.2L4.8 13.8l2.4-2.4',
  undo: 'M4 8.2h8.2a3.7 3.7 0 0 1 0 7.4H8M7 5L3.8 8.2 7 11.4',
  redo: 'M16 8.2H7.8a3.7 3.7 0 0 0 0 7.4H12M13 5l3.2 3.2L13 11.4',
  split: 'M10 3.5v13M7 6.5H4.5v7H7M13 6.5h2.5v7H13',
  trimStart: 'M8 4v12M8 4H6M8 16H6M11 7h5.5v6H11M3.5 8.5v0M3.5 11.5v0',
  trimEnd: 'M12 4v12M12 4h2M12 16h2M9 7H3.5v6H9M16.5 8.5v0M16.5 11.5v0',
  trash: 'M4 5.8h12M8 5.6V4.4c0-.5.4-.9.9-.9h2.2c.5 0 .9.4.9.9v1.2M5.5 5.8l.6 9c.1.9.8 1.7 1.7 1.7h4.4c.9 0 1.6-.8 1.7-1.7l.6-9M8.5 9v4.2M11.5 9v4.2',
  duplicate: r(7, 7, 9.5, 9.5) + 'M13 4.6c-.3-.7-.9-1.1-1.6-1.1H5.1c-.9 0-1.6.7-1.6 1.6v6.3c0 .7.4 1.3 1.1 1.6',
  copy: r(7, 7, 9.5, 9.5) + 'M13 4.6c-.3-.7-.9-1.1-1.6-1.1H5.1c-.9 0-1.6.7-1.6 1.6v6.3c0 .7.4 1.3 1.1 1.6',
  snap: 'M4 4.5h3.2v5.7a2.8 2.8 0 0 0 5.6 0V4.5H16v5.7a6 6 0 0 1-12 0zM4 7.7h3.2M12.8 7.7H16',
  ripple: 'M3.5 6v8M7 7h5v6H7zM14 10h3M15.3 8.2L17 10l-1.7 1.8',
  key: 'M10 4.6l5.4 5.4-5.4 5.4L4.6 10z',
  zoomIn: c(9, 9, 5) + 'M12.8 12.8l3.7 3.7M9 7v4M7 9h4',
  zoomOut: c(9, 9, 5) + 'M12.8 12.8l3.7 3.7M7 9h4',
  fit: 'M3.5 5.5v9M16.5 5.5v9M6 10h8M8 7.8L5.8 10 8 12.2M12 7.8l2.2 2.2-2.2 2.2',
  eye: 'M2.8 10S5.4 5.3 10 5.3 17.2 10 17.2 10 14.6 14.7 10 14.7 2.8 10 2.8 10z' + c(10, 10, 2),
  eyeOff: 'M4.7 7.4C3.4 8.6 2.8 10 2.8 10S5.4 14.7 10 14.7c1 0 2-.2 2.8-.6M8 5.5c.6-.1 1.3-.2 2-.2 4.6 0 7.2 4.7 7.2 4.7s-.6 1.1-1.7 2.2M4 4l12 12',
  sound: 'M3.5 8v4h2.7L10 15.2V4.8L6.2 8zM12.7 7.8a3.2 3.2 0 0 1 0 4.4M14.8 5.7a6 6 0 0 1 0 8.6',
  mute: 'M3.5 8v4h2.7L10 15.2V4.8L6.2 8zM13 8l4 4M17 8l-4 4',
  lock: r(4.5, 9, 11, 7.5) + 'M7 9V6.7a3 3 0 0 1 6 0V9',
  unlock: r(4.5, 9, 11, 7.5) + 'M7 9V6.7a3 3 0 0 1 5.8-1.1',
  plus: 'M10 4.5v11M4.5 10h11',
  minus: 'M4.5 10h11',
  close: 'M5.5 5.5l9 9M14.5 5.5l-9 9',
  check: 'M4.5 10.5l3.7 3.7 7.3-8',
  down: 'M6 8l4 4 4-4',
  right: 'M8 6l4 4-4 4',
  search: c(9, 9, 5) + 'M12.8 12.8l3.7 3.7',
  download: 'M10 3.8v8.4M6.5 9l3.5 3.5L13.5 9M4 16.2h12',
  upload: 'M10 12.5V4M6.5 7.3L10 3.8l3.5 3.5M4 16.2h12',
  more: 'M5 10v0M10 10v0M15 10v0',
  video: r(3, 4.5, 14, 11) + 'M6.5 4.5v11M13.5 4.5v11M3 10h3.5M13.5 10H17',
  image: r(3, 4, 14, 12) + 'M3.3 13.5l3.9-3.7 3 2.8 2.3-2.1 4.2 3.8' + c(12.7, 7.7, 1.1),
  shape: 'M4 9V5.5C4 4.7 4.7 4 5.5 4H9M11 4h3.5c.8 0 1.5.7 1.5 1.5V9M16 11v3.5c0 .8-.7 1.5-1.5 1.5H11M9 16H5.5c-.8 0-1.5-.7-1.5-1.5V11',
  chart: 'M3.5 16.5h13M6 13.5V9M10 13.5V4.5M14 13.5V7.5',
  number: 'M8 4L6.5 16M13.5 4L12 16M4.5 7.8h12M3.5 12.2h12',
  chat: 'M4.8 4.5h10.4c.9 0 1.6.7 1.6 1.6v6c0 .9-.7 1.6-1.6 1.6H9.5l-3.8 2.8v-2.8h-.9c-.9 0-1.6-.7-1.6-1.6v-6c0-.9.7-1.6 1.6-1.6zM7 8h6M7 10.7h3.5',
  inspect: 'M4 5h12M4 10h12M4 15h12M13 3.5v3M7 8.5v3M11 13.5v3',
  warn: 'M10 3.8l7 12.4H3zM10 8.3v3.7M10 14.1v0',
  info: c(10, 10, 6.5) + 'M10 9.5v4M10 6.7v0',
  send: 'M10 16V4.5M5.5 9L10 4.5 14.5 9',
  rotate: 'M15.8 8A6.2 6.2 0 1 0 16.2 11M16.2 4.2V8h-3.8',
  alignLeft: 'M4 5h12M4 10h7M4 15h10',
  alignCenter: 'M4 5h12M6.5 10h7M5 15h10',
  alignRight: 'M4 5h12M9 10h7M6 15h10',
  mic: 'M10 3.5c1.3 0 2.3 1 2.3 2.3v3.7a2.3 2.3 0 0 1-4.6 0V5.8c0-1.3 1-2.3 2.3-2.3zM5 9.5a5 5 0 0 0 10 0M10 14.5v2.5',
  full: 'M4 7.5V4h3.5M12.5 4H16v3.5M16 12.5V16h-3.5M7.5 16H4v-3.5',
  keyboard: r(2.8, 5.5, 14.4, 9) + 'M5.8 8.5v0M8.6 8.5v0M11.4 8.5v0M14.2 8.5v0M7 11.5h6',
  external: 'M8.5 4.5H5.6c-.9 0-1.6.7-1.6 1.6v8.3c0 .9.7 1.6 1.6 1.6h8.3c.9 0 1.6-.7 1.6-1.6v-2.9M11.5 4H16v4.5M16 4l-7 7',
  shuffle: 'M3.5 6h2.3c1 0 1.9.5 2.4 1.3l3.6 5.4c.5.8 1.4 1.3 2.4 1.3h2.3M3.5 14h2.3c1 0 1.9-.5 2.4-1.3M11.8 7.3c.5-.8 1.4-1.3 2.4-1.3h2.3M14.7 4.2L16.5 6l-1.8 1.8M14.7 12.2l1.8 1.8-1.8 1.8',
  dropper: 'M11 6l3 3M12.2 4.8a1.8 1.8 0 0 1 2.6 0l.4.4a1.8 1.8 0 0 1 0 2.6L13 10l-3-3zM10.5 7.5L4.5 13.5V15.5h2l6-6',
  reset: 'M4.2 12A6.2 6.2 0 1 0 3.8 9M3.8 5.2V9h3.8',
  dock: r(3, 4, 14, 12) + 'M3 10h14',
  tabs: r(3, 4, 14, 12) + 'M3 8h14M10 4v4',
  camera: r(3, 6.5, 14, 9, 1.8) + 'M7 6.5l1.2-2h3.6l1.2 2' + c(10, 11, 2.3),
  adjust: c(10, 10, 6.5) + 'M10 3.5v13M12.5 6v8M15 8v4',
  effects: 'M4 6.5h8.5v8.5H4zM7.5 6.5v-2.3H16v8.3h-3.5M4 11.5l3.5-2.5 5 4',
  templates: r(3, 4, 14, 5.5) + r(3, 12, 6, 4.5) + 'M12 12h5M12 14.2h5M12 16.4h3',
  none: c(10, 10, 6) + 'M5.8 14.2l8.4-8.4',
  grip: 'M8 6v0M12 6v0M8 10v0M12 10v0M8 14v0M12 14v0',
  history: c(10, 10, 6.5) + 'M10 6.5V10l2.5 1.7',
};

const NS = 'http://www.w3.org/2000/svg';

export function icon(name, size = 18) {
  const svg = document.createElementNS(NS, 'svg');
  svg.setAttribute('viewBox', '0 0 20 20');
  svg.setAttribute('width', size);
  svg.setAttribute('height', size);
  svg.setAttribute('class', 'i');
  svg.setAttribute('aria-hidden', 'true');
  const p = document.createElementNS(NS, 'path');
  p.setAttribute('d', PATHS[name] || PATHS.shape);
  svg.append(p);
  return svg;
}

export function svg(tag, attrs, ...kids) {
  const el = document.createElementNS(NS, tag);
  for (const k in attrs) el.setAttribute(k, attrs[k]);
  el.append(...kids);
  return el;
}

export const KIND_ICON = {
  text: 'text', shape: 'shape', image: 'image', video: 'video',
  audio: 'audio', captions: 'captions', chart: 'chart', number: 'number', camera: 'camera', adjust: 'adjust',
};
