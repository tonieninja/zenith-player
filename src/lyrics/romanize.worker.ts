import { furiganaLines, romanizeLines } from './romanize';

self.onmessage = async (e: MessageEvent<{ id: number; lines: string[]; furigana?: boolean }>) => {
  const { id, lines, furigana } = e.data;
  try {
    postMessage({ id, out: await (furigana ? furiganaLines : romanizeLines)(lines) });
  } catch (err) {
    postMessage({ id, err: String(err) });
  }
};
