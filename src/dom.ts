/** 画面の部品を作る補助 */
export const ICONS = {
  all: 'M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h6v6h-6z',
  favorite: 'M12 3l2.7 5.8 6.3.8-4.6 4.3 1.2 6.3L12 17.1l-5.6 3.1 1.2-6.3L3 9.6l6.3-.8z',
  trash: 'M4 7h16M9 7V4h6v3M6 7l1 14h10l1-14',
  search: 'M10.5 4a6.5 6.5 0 100 13 6.5 6.5 0 000-13M15.5 15.5L21 21',
  copy: 'M8 8h12v12H8zM16 8V4H4v12h4',
  edited: 'M4 20l1-5L16 4l4 4L9 19z',
  undo: 'M9 14L4 9l5-5M4 9h10a6 6 0 010 12h-3',
  redo: 'M15 14l5-5-5-5M20 9H10a6 6 0 000 12h3',
  select: 'M5 3l14 8-6 2-3 6z',
  crop: 'M6 2v16h16M2 6h16v16',
  erase: 'M3 14l10-10a2 2 0 0 1 3 0l5 5a2 2 0 0 1 0 3l-9 9H8l-5-5a1.5 1.5 0 0 1 0-2ZM8 9l8 8M11 21h10',
  dropper: 'M13 5l6 6M14.5 6.5l3-3a2.8 2.8 0 1 1 4 4l-3 3M14 7L4 17l-1 4 4-1L17 10',
  trim: 'M8 8a3.5 3.5 0 1 0-5-5 3.5 3.5 0 1 0 5 5ZM8 16a3.5 3.5 0 1 1-5 5 3.5 3.5 0 1 1 5-5ZM8 8l13 13M8 16 21 3',
  text: 'M5 6V4h14v2M12 4v16M9 20h6',
  bubble: 'M6 4h12a3 3 0 013 3v7a3 3 0 01-3 3h-7l-5 4v-4a3 3 0 01-3-3V7a3 3 0 013-3zM8 9h8M8 12h5',
  ruler: 'M3 14L14 3l7 7-11 11zM6 11l3 3m0-6 2 2m1-5 3 3',
  arrow: 'M5 19L19 5M9 5h10v10',
  shape: 'M4 5h16v14H4z',
  picture: 'M3 4h18v16H3zM3 17l6-6 5 5 3-3 4 4M14 9a1.5 1.5 0 1 0 3 0 1.5 1.5 0 1 0-3 0',
  pen: 'M4 20l1-5L16 4l4 4L9 19z',
  marker: 'M9 13l7-9 4 3-6 9-4 1zM9 13l1 4-3 3H4zM13 21h8',
  step: 'M12 3a9 9 0 100 18 9 9 0 000-18M10 9l2-1v8',
  mosaic: 'M4 4h16v16H4zM12 4v16M4 12h16',
  loupe: 'M10.5 4a6.5 6.5 0 100 13 6.5 6.5 0 000-13M15.5 15.5L21 21M10.5 8v5M8 10.500h5',
  spot: 'M12 8a4 4 0 100 8 4 4 0 000-8M12 2v2M12 20v2M2 12h2M20 12h2',
  save: 'M12 4v11M8 11l4 4 4-4M5 20h14',
  open: 'M3 18V6h7l2 3h9v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2ZM3 12h18',
  paste: 'M9 5H5v16h14V5h-4M9 3h6v4H9zM9 12h6M9 16h4',
  keys: 'M2 6h20v13H2zM5 10h.1M8.5 10h.1M12 10h.1M15.5 10h.1M19 10h.1M6 14h.1M9 14h6M18 14h.1',
  settings: 'M3 7h5m6 0h7M3 17h9m6 0h3M8 7a3 3 0 1 0 6 0 3 3 0 1 0-6 0M12 17a3 3 0 1 0 6 0 3 3 0 1 0-6 0',
  down: 'M6 9l6 6 6-6',
  region: 'M3 9V4h5m8 0h5v5m0 6v5h-5m-8 0H3v-5M8 9h8v6H8z',
  window: 'M3 4h18v16H3zM3 9h18M7 6.5h.2',
  activeWindow: 'M3 17V4h16v4M3 9h7M9 12h12v9H9zM6 6.5h.2',
  repeatWindow: 'M10 20H3V4h18v6M3 9h18M14 12v4h4M14 16a4 4 0 114 5',
  compare: 'M3 5h7v14H3zM14 5h7v14h-7z',
  swap: 'M4 8h16l-4-4M20 16H4l4 4',
  wipe: 'M8 5H3v14h5M16 5h5v14h-5M12 2v20M6 12h3m6 0h3',
  diff: 'M3 3h13v13H3zM8 16v5h13V8h-5M8 12l4-4m0 8 4-4',
  screen: 'M3 4h18v13H3zM12 17v4M8 21h8',
  repeat: 'M4 5v5h5M4 10a8 8 0 118 10',
  videos: 'M3 6h12v12H3zM15 10l6-4v12l-6-4',
  microphone: 'M9 6a3 3 0 0 1 6 0v6a3 3 0 0 1-6 0zM5 11v1a7 7 0 0 0 14 0v-1M12 19v3',
  speaker: 'M3 9h4l5-5v16l-5-5H3zM16 8a6 6 0 0 1 0 8M19 5a10 10 0 0 1 0 14',
  play: 'M7 4l12 8-12 8z',
  scroll: 'M5 3h14v18H5zM12 7v10M8 13l4 4 4-4',
  record: 'M12 3a9 9 0 100 18 9 9 0 000-18 M12 8a4 4 0 100 8 4 4 0 000-8',
  stop: 'M5 5h14v14H5z',
  pause: 'M8 5v14M16 5v14',
  pin: 'M14 3l7 7-2 2-2-1-5 5v3l-7-7h3l5-5-1-2zM8.5 15.5L3 21',
  plus: 'M5 12h14M12 5v14',
  minus: 'M5 12h14',
  close: 'M6 6l12 12M6 18L18 6',
  ocr: 'M3 8V4h5m8 0h5v4m0 8v4h-5m-8 0H3v-4M8 9V8h8v1m-4-1v8m-2 0h4',
  qr: 'M3 3h6v6H3zM15 3h6v6h-6zM3 15h6v6H3zM6 6h.1M18 6h.1M6 18h.1M13 13h3v3h-3v5m7-8v3m-3 4h4',
  lock: 'M6 10h12a1 1 0 011 1v9H5v-9a1 1 0 011-1M8 10V7a4 4 0 118 0v3M12 14v2',
  unlock: 'M6 10h12a1 1 0 011 1v9H5v-9a1 1 0 011-1M8 10V7a4 4 0 018-1M12 14v2',
  eye: 'M2 12Q12 -3 22 12Q12 27 2 12ZM9 12a3 3 0 106 0a3 3 0 10-6 0',
  hidden: 'M3 3l18 18M8 6A11 11 0 0122 12l-3 4M5 8l-3 4Q9 23 17 17',
};

type Child = Node | string;
export function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  props: Partial<HTMLElementTagNameMap[K]> = {},
  ...children: Child[]
): HTMLElementTagNameMap[K] {
  const node = Object.assign(document.createElement(tag), props);
  node.append(...children);
  return node;
}
export function icon(name: keyof typeof ICONS): SVGElement {
  const ns = 'http://www.w3.org/2000/svg';
  const svg = document.createElementNS(ns, 'svg');
  svg.setAttribute('viewBox', '0 0 24 24');
  svg.setAttribute('aria-hidden', 'true');
  const path = document.createElementNS(ns, 'path');
  path.setAttribute('d', ICONS[name]);
  svg.append(path);
  return svg;
}

/** 画面の下に短いお知らせを出す */
export function toaster() {
  const toast = el('div', { id: 'toast', className: 'chip', hidden: true });
  toast.setAttribute('role', 'status');
  document.body.append(toast);
  let timer = 0;
  const say = (text: string) => {
    toast.textContent = text;
    toast.hidden = false;
    clearTimeout(timer);
    timer = setTimeout(() => (toast.hidden = true), 2500);
  };
  /** 失敗したら理由を知らせる。`done` は成功したときのお知らせ */
  const run = async (action: () => Promise<unknown>, done?: string) => {
    try {
      const result = await action();
      if (done && result !== false) say(done);
    } catch (e) {
      say(e instanceof Error ? e.message : String(e));
    }
  };
  return { say, run };
}
