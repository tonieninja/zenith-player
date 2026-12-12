import { useEffect, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { SyncedLyricsRail } from '../../src/components/SyncedLyricsRail';
import '../../src/theme.css';

const w = window as unknown as { __pos: number };
w.__pos = 0;
const lines = Array.from({ length: 40 }, (_, i) => ({
  time: i * 2,
  text: `Made up line ${i} keeps rolling over the quiet street tonight`,
}));
const getProgress = () => w.__pos;

function Rail() {
  const [idx, setIdx] = useState(0);
  useEffect(() => {
    const iv = setInterval(() => setIdx(Math.min(lines.length - 1, Math.floor(w.__pos / 2))), 50);
    return () => clearInterval(iv);
  }, []);
  return <SyncedLyricsRail synced={lines} idx={idx} getProgress={getProgress} playing />;
}

createRoot(document.getElementById('root')!).render(<Rail />);
