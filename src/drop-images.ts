import { listen } from '@tauri-apps/api/event';
import { el, icon } from './dom';

interface Drop {
  ticket: number;
  count: number;
  clientX: number;
  clientY: number;
  progress: (current: number) => void;
}

const limitMessage = (limit: number) => limit === 1
  ? '編集画面には画像を 1 枚ずつドロップしてください'
  : `一度に追加できる画像は ${limit} 枚までです`;

/** 位置は OS の物理座標で届く。画像本体は WebView に転送せず、受取番号だけを使う。 */
export function dropImages(say: (s: string) => void, receive: (drop: Drop) => Promise<unknown>) {
  const label = el('span');
  const hint = el('div', { className: 'drop-images', hidden: true }, icon('picture'), label);
  hint.setAttribute('role', 'status');
  document.body.append(hint);
  let busy = false;
  const blocked = () => document.querySelector('dialog[open]') !== null;
  void listen<[number, number]>('images-hover', ({ payload: [count, limit] }) => {
    if (busy) return;
    hint.hidden = !count || blocked();
    document.body.classList.toggle('drop-target', !hint.hidden && count <= limit);
    if (!hint.hidden) label.textContent = count > limit ? limitMessage(limit)
      : limit === 1 ? 'ここに画像を重ねる' : `履歴に ${count} 枚追加する`;
  });
  void listen<[number, number, number, number, number]>('images-dropped', async ({ payload }) => {
    document.body.classList.remove('drop-target');
    if (busy) return say('画像を読み込んでいます');
    hint.hidden = true;
    if (blocked()) return;
    const [ticket, count, limit, x, y] = payload;
    if (count > limit) return say(limitMessage(limit));
    if (count < 1) return say('PNG または JPEG を選んでください');
    busy = true;
    const progress = (n: number) => {
      label.textContent = '画像を読み込み中' + (count > 1 ? `　${n} / ${count}` : '');
      hint.hidden = false;
    };
    progress(1);
    try {
      await receive({ ticket, count, clientX: x / devicePixelRatio, clientY: y / devicePixelRatio, progress });
    } catch (e) {
      say(e instanceof Error ? e.message : String(e));
    } finally {
      hint.hidden = true;
      busy = false;
    }
  });
}
