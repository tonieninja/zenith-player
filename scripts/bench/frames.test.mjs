import { describe, expect, it } from 'vitest';
import { broken, loose, measure, slow, table, worse } from './frames.mjs';

// 1000 tyknięć na ms, ekran 200 Hz, więc odświeżenie co 5000; procesor 1000 MHz liczy 1000 cykli na mikrosekundę
const frame = (ms, workMs, more = 1) => {
  frame.cycles += workMs * 1_000_000;
  return `frame,${ms * 1000},${frame.cycles},${more}`;
};
const log = () => {
  frame.cycles = 0;
  return [
    'info,1000000,0,5000,200000,1280x800',
    'mark,scroll,0,0,0,31457280',
    frame(3, 1),
    frame(6, 1),
    // dwie klatki w jednym odświeżeniu, potem dwa odświeżenia bez klatki
    frame(9, 1),
    // wejście po bezczynności: praca klatki liczy się od niego
    `act,20000,${(frame.cycles += 3_000_000)}`,
    frame(21, 6, 0),
    // koniec animacji: przerwa do następnej nie jest zgubioną klatką ani jej pracą
    frame(61, 9, 0),
    'mark,,100000,10000000,20000000,41943040',
    'mark,home-idle,200000,10000000,20000000,41943040',
    'mark,,300000,10000000,20500000,41943040',
  ].join('\n');
};

describe('frames.mjs', () => {
  it('counts lost and doubled frames against the screen refresh', () => {
    const { info, rows, late } = measure(log(), 1000);
    expect(late).toHaveLength(1);
    expect(info.hz).toBe(200);
    const [scroll, idle] = rows;
    expect(scroll).toMatchObject({
      shown: 4,
      twice: 1,
      lost: 2,
      first: 3,
      p50: 1,
      max: 6,
      start: 1,
      mb: 40,
    });
    expect(scroll.cpu).toBeCloseTo(20);
    expect(idle).toMatchObject({ shown: 0, lost: 0 });
    expect(idle.cpu).toBeCloseTo(0.5);
    expect(table({ info, rows })).toContain('200 Hz');
  });

  it('says where a late frame spent its time', () => {
    const frames = ['frame,3000,0,1,0,1000,2500', 'frame,17000,0,0,15000,9000,12000'];
    const text = ['info,1000000,0,5000,200000,1x1', 'mark,a,0,0,0,0', ...frames].join('\n');
    expect(measure(text, 1000).late).toEqual(['a, 17.0 ms: 2 lost, 14.0 = 6.0 + 3.0 + 5.0']);
  });

  it('follows the refresh as the screen drifts away from its nominal rate', () => {
    // odświeżenia co 5,01 ms, klatka zawsze 0,02 ms przed następnym: na sztywnej siatce co 5 ms połowa wpada w cudze
    const frames = Array.from(
      { length: 200 },
      (_, i) => `frame,${i * 5010 + 4990},${i},1,${i * 5010}`
    );
    const steps = ['mark,scroll,0,0,0,0', ...frames, 'mark,,2000000,0,0,0'];
    const own = measure(['info,1000000,0,5000,200000,1x1', ...steps].join('\n'), 1000).rows[0];
    expect(own).toMatchObject({ shown: 200, lost: 0, twice: 0 });
    // zegar DWM innego ekranu nic nie mówi o tym, na którym jest okno
    const other = ['info,1000000,0,5000,60000,1x1', 'screen,1000', 'mark,a,0,0,0,0'];
    const even = Array.from(
      { length: 60 },
      (_, i) => `frame,${i * 16_667 + 9000},${i},1,${i * 15_000}`
    );
    const { rows } = measure([...other, ...even, 'mark,,2000000,0,0,0'].join('\n'), 1000);
    expect(rows[0]).toMatchObject({ shown: 60, lost: 0, twice: 0 });
  });

  it('counts a second window apart from the first one', () => {
    const at = (ms, window) => `frame,${ms * 1000},0,1,0,0,0,${window}`;
    // główne okno co odświeżenie, mini co drugie
    const frames = [at(1, 0), at(2, 1), at(6, 0), at(11, 0), at(12, 1), at(16, 0)];
    const text = [
      'info,1000000,0,5000,200000,1x1',
      'mark,mini,0,0,0,0',
      ...frames,
      'mark,,20000,0,0,0',
    ];
    const [main, mini] = measure(text.join('\n'), 1000).rows;
    expect(main).toMatchObject({ name: 'mini', shown: 4, lost: 0 });
    expect(mini).toMatchObject({ name: 'mini (window 2)', shown: 2, lost: 1, first: 2, cpu: 0 });
  });

  it('reports only what is over its limit', () => {
    const { rows } = measure(log(), 1000);
    expect(broken(rows)).toEqual([]);
    expect(broken(rows, { idleCpu: 0.1, playCpu: 3, mb: 30, trayMb: 40 })).toHaveLength(3);
    // zapas maszyny w chmurze dotyczy samego CPU
    const row = { ...rows[1], cpu: 2, mb: 61 };
    expect(broken([row], loose(3))).toEqual(['home-idle: memory 61.0 MB, limit 60 MB']);
    const tray = { ...row, name: 'tray', mb: 40 };
    expect(broken([{ ...tray, cpu: 1.3 }])).toEqual([]);
    expect(broken([{ ...tray, cpu: 2.5 }])).toEqual(['tray: CPU 2.5%, limit 2%']);
  });

  it('compares a run with an older one, with room for noise', () => {
    const { rows } = measure(log(), 1000);
    const moving = { ...rows[0], shown: 40, lostPct: 5, p50: 4, p99: 7 };
    expect(slow([moving, rows[0]])).toHaveLength(1);
    expect(worse([moving], [{ ...moving, p50: 3.5 }])).toEqual([]);
    expect(worse([moving], [{ ...moving, p50: 2 }])).toEqual([
      'scroll: work per frame in ms (p50) 4.0, was 2.0',
    ]);
    expect(worse([{ ...moving, start: 40, mb: 50 }], [moving])).toHaveLength(2);
    expect(worse([moving], [])).toEqual([]);
  });
});
