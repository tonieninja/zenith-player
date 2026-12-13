import { createRoot } from 'react-dom/client';
import { LyricKaraokeText } from '../../src/components/LyricKaraokeText';
import '../../src/theme.css';
import '../../src/components/SyncedLyricsRail.css';

const w = window as unknown as { __pos: number };
w.__pos = 0;
createRoot(document.getElementById('root')!).render(
  <div className="synced-lyrics-rail" style={{ width: 340, ['--font-size' as string]: '28px' }}>
    <div className="lyric-row is-active" style={{ height: 'auto' }}>
      <LyricKaraokeText
        text="Wrapped karaoke line that needs two rows"
        active
        // „karaoke” trwa 8 z 10 sekund, reszta linii mieści się w pozostałych
        words={
          location.search === '?words'
            ? [
                [0, 0],
                [0.5, 7],
                [0.5, 7],
                [8.5, 15],
                [8.5, 15],
                [10, 39],
              ]
            : undefined
        }
        start={0}
        end={10}
        getProgress={() => w.__pos}
      />
    </div>
  </div>
);
