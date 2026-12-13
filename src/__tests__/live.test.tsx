import { act, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { expect, it, vi } from 'vitest';
import { live, Watch } from '../utils/live';

it('renders only the part that reads the value, together with state set in the same event', async () => {
  const playing = live<boolean>(false);
  const parent = vi.fn();
  const seen: string[] = [];
  let setTrack: (id: string) => void = () => undefined;
  function App() {
    const [track, set] = useState('a');
    setTrack = set;
    parent();
    return (
      <Watch live={playing}>
        {(on) => {
          seen.push(`${track} ${on}`);
          return <button>{on ? 'pause' : 'play'}</button>;
        }}
      </Watch>
    );
  }
  const host = document.createElement('div');
  const root = createRoot(host);
  await act(async () => root.render(<App />));
  expect(seen).toEqual(['a false']);

  await act(async () => playing.set(true));
  expect(host.textContent).toBe('pause');
  expect(parent).toHaveBeenCalledTimes(1);

  // nowy utwór i pauza z jednego zdarzenia nie mogą się pokazać osobno
  await act(async () => {
    playing.set(false);
    setTrack('b');
  });
  expect(seen).toEqual(['a false', 'a true', 'b false']);
  expect(playing.get()).toBe(false);
  await act(async () => root.unmount());
});

it('picks up a value set before the reader subscribed', async () => {
  const duration = live<number>(0);
  function Early() {
    if (duration.get() === 0) queueMicrotask(() => duration.set(90));
    return <b>{duration.useValue()}</b>;
  }
  const host = document.createElement('div');
  const root = createRoot(host);
  await act(async () => root.render(<Early />));
  expect(host.textContent).toBe('90');
  await act(async () => root.unmount());
});
