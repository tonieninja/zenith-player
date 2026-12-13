import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
import {
  castErrorText,
  castPosition,
  playbackPosition,
  type CastDevice,
  type CastStatus,
} from '../hooks/useCast';
import { CastButton } from '../components/player/CastButton';
import { translations } from '../i18n';

const t = translations.en as unknown as Record<string, string>;
const tv: CastDevice = { id: 'a', name: 'Living Room TV', host: '192.168.0.2', port: 8009 };
const box: CastDevice = { id: 'b', name: 'Kitchen speaker', host: '192.168.0.3', port: 8009 };
const status = (over: Partial<CastStatus> = {}): CastStatus => ({
  session: 1,
  conn: 'connected',
  device: tv.name,
  player: 'PLAYING',
  idle: '',
  time: 10,
  duration: 200,
  volume: 0.5,
  muted: false,
  error: '',
  at: 1000,
  ...over,
});

beforeAll(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
});
afterEach(() => {
  document.body.innerHTML = '';
});

describe('cast position', () => {
  it('runs on from the last device report only while playing and stops at the end', () => {
    expect(castPosition(status(), 3500)).toBeCloseTo(12.5);
    expect(castPosition(status({ player: 'PAUSED' }), 3500)).toBe(10);
    expect(castPosition(status({ player: 'BUFFERING' }), 3500)).toBe(10);
    expect(castPosition(status({ time: 199 }), 9000)).toBe(200);
  });

  it('takes the position from the device while casting, not from the stopped local engine', () => {
    expect(playbackPosition(true, status(), 0, 0, 3500)).toBeCloseTo(12.5);
    expect(playbackPosition(true, null, 0, 42)).toBe(42);
    expect(playbackPosition(false, status(), 7, 42)).toBe(7);
    expect(playbackPosition(false, null, Number.NaN, 42)).toBe(0);
  });
});

async function mount(props: Partial<Parameters<typeof CastButton>[0]>) {
  const el = document.createElement('div');
  document.body.appendChild(el);
  const all = {
    status: null,
    devices: [],
    scanning: false,
    onScan: vi.fn(),
    onPick: vi.fn(),
    onStop: vi.fn(),
    t,
    ...props,
  };
  await act(async () => createRoot(el).render(<CastButton {...all} />));
  await act(async () => el.querySelector<HTMLElement>('.cast-btn')!.click());
  const menu = () => [...document.querySelectorAll('[role="menu"]')].at(-1)!;
  return { all, el, menu };
}

describe('cast picker', () => {
  it('searches when opened and shows a spinner, then an empty state', async () => {
    const { all, menu } = await mount({ scanning: true });
    expect(all.onScan).toHaveBeenCalledTimes(1);
    expect(menu().querySelector('.spin-icon')).not.toBeNull();
    expect(menu().textContent).toContain(t.castSearching);
    expect(menu().textContent).not.toContain(t.castNoDevices);
    const idle = await mount({ scanning: false });
    expect(idle.menu().textContent).toContain(t.castNoDevices);
    const again = [...idle.menu().querySelectorAll<HTMLElement>('[role="menuitem"]')].find(
      (i) => i.textContent === t.castSearchAgain
    )!;
    await act(async () => again.click());
    expect(idle.all.onScan).toHaveBeenCalledTimes(2);
    expect(idle.menu().isConnected).toBe(true);
  });

  it('casts to a picked device', async () => {
    const { all, menu } = await mount({ devices: [tv, box] });
    const items = [...menu().querySelectorAll<HTMLElement>('[role="menuitem"]')];
    expect(items.map((i) => i.textContent)).toEqual([tv.name, box.name]);
    await act(async () => items[1].click());
    expect(all.onPick).toHaveBeenCalledWith(box);
  });

  it('while casting names the device, lists the others and offers to stop', async () => {
    const { all, el, menu } = await mount({ devices: [tv, box], status: status() });
    const btn = el.querySelector('.cast-btn')!;
    expect(btn.className).toContain('active');
    expect(btn.getAttribute('aria-label')).toBe('Casting to Living Room TV');
    expect(menu().textContent).toContain('Casting to Living Room TV');
    const items = [...menu().querySelectorAll<HTMLElement>('[role="menuitem"]')];
    expect(items.map((i) => i.textContent)).toEqual([box.name, t.castStop]);
    await act(async () => items[1].click());
    expect(all.onStop).toHaveBeenCalled();
  });

  it('ends the list with a way to the phone remote settings', async () => {
    const onPhone = vi.fn();
    const { menu } = await mount({ devices: [tv], onPhone });
    const last = [...menu().querySelectorAll<HTMLElement>('[role="menuitem"]')].at(-1)!;
    expect(last.textContent).toBe(t['pluginName_remote-control']);
    await act(async () => last.click());
    expect(onPhone).toHaveBeenCalledOnce();
  });
});

describe('other receivers', () => {
  it('labels DLNA and AirPlay entries so one tv seen three ways stays tellable apart', async () => {
    const dlna: CastDevice = { ...tv, id: 'd', kind: 'dlna' };
    const air: CastDevice = { ...tv, id: 'e', kind: 'airplay' };
    const { menu } = await mount({ devices: [{ ...tv, kind: 'chromecast' }, dlna, air] });
    const items = [...menu().querySelectorAll<HTMLElement>('[role="menuitem"]')];
    expect(items.map((i) => i.textContent)).toEqual([
      tv.name,
      `${tv.name} · DLNA`,
      `${tv.name} · AirPlay`,
    ]);
  });

  it('explains a refused AirPlay pairing instead of a generic failure', () => {
    const tr = translations.en;
    expect(castErrorText('pairing required', 'Den', tr.castLoadFailed, tr)).toBe(
      tr.castNeedsPairing.replace('{device}', 'Den')
    );
    expect(castErrorText('LOAD_FAILED http 500', 'Den', tr.castLoadFailed, tr)).toBe(
      tr.castLoadFailed.replace('{device}', 'Den')
    );
  });
});
