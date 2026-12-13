import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeAll, beforeEach, expect, it, vi } from 'vitest';

const calls: { cmd: string; args?: unknown }[] = [];
vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(async (cmd: string, args?: unknown) => {
    calls.push({ cmd, args });
    return cmd === 'content_regions' ? ['DE', 'PL', 'US'] : null;
  }),
}));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => {}), emit: vi.fn() }));

const { Onboarding } = await import('../components/Onboarding');
const { systemLang, translations } = await import('../i18n');
const { isLegalAcked, resetOnboarding, shouldShowOnboarding } = await import('../utils/onboarding');
const t = translations.en;

let host: HTMLDivElement;
let root: Root;
const onClose = vi.fn();
const onSignIn = vi.fn();
const onMove = vi.fn();
beforeAll(() => {
  Element.prototype.scrollIntoView = () => {};
});
beforeEach(() => {
  vi.useFakeTimers();
  localStorage.clear();
  calls.length = 0;
  onClose.mockClear();
  onSignIn.mockClear();
  onMove.mockClear();
  host = document.createElement('div');
  document.body.appendChild(host);
  root = createRoot(host);
});
afterEach(async () => {
  await act(async () => root.unmount());
  host.remove();
  vi.useRealTimers();
});

const show = (libAuthed: boolean) =>
  act(async () =>
    root.render(
      <Onboarding
        lang="en"
        open
        onClose={onClose}
        onSignIn={onSignIn}
        onImportSession={async () => true}
        onLanguage={() => {}}
        onRegion={() => {}}
        onMoveMusic={onMove}
        pluginStates={{}}
        togglePlugin={() => {}}
        libAuthed={libAuthed}
      />
    )
  );
const press = (label: string) =>
  act(async () => {
    const btn = [...document.querySelectorAll('button')].find((b) => b.textContent === label);
    if (!btn) throw new Error(`no button: ${label}`);
    btn.click();
  });
const escape = () =>
  act(async () => {
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', cancelable: true }));
    vi.advanceTimersByTime(300);
  });
const title = () => document.querySelector('.onboarding-title')?.textContent;

it('one click accepts the terms and lets the music start', async () => {
  await show(false);
  expect(document.querySelector('input[type="checkbox"]')).toBeNull();
  await escape();
  expect(onClose).not.toHaveBeenCalled();
  await press(t.onbExploreCta);
  await act(async () => vi.advanceTimersByTime(300));
  expect(onClose).toHaveBeenCalled();
  expect(shouldShowOnboarding()).toBe(false);
});

it('the setup offers signing in, and the import only to someone signed in', async () => {
  await show(false);
  await press(t.onbSetupCta);
  expect(isLegalAcked()).toBe(true);
  expect(title()).toBe(t.onbLibraryTitle);
  await press(t.onbSignInCta);
  expect(onSignIn).toHaveBeenCalled();
  await press(t.onbNoAccount);
  expect(title()).toBe(t.moveTitle);
  await press(t.onbBack);
  await show(true);
  await press(t.onbNext);
  expect(title()).toBe(t.tasteTitle);
  await press(t.onbNext);
  expect(title()).toBe(t.moveTitle);
  await press(t.moveChoose);
  expect(onMove).toHaveBeenCalledOnce();
  await press(t.onbNext);
  expect(title()).toBe(t.onbChoicesTitle);
});

it('a replay skips the terms and can be closed with Escape', async () => {
  await show(false);
  await press(t.onbExploreCta);
  await act(async () => root.render(null));
  resetOnboarding();
  await show(false);
  expect(title()).toBe(t.onbLibraryTitle);
  onClose.mockClear();
  await escape();
  expect(onClose).toHaveBeenCalled();
});

it('the country is saved and sent to the backend, and automatic clears it', async () => {
  await show(false);
  await press(t.onbSetupCta);
  await press(t.onbNoAccount);
  await press(t.onbNext);
  const trigger = document.querySelector<HTMLButtonElement>(
    '.onboarding-choices .zen-select-trigger'
  )!;
  expect(trigger.textContent).toBe('Automatic');
  const pick = async (label: string) => {
    await act(async () => trigger.click());
    const li = [...document.querySelectorAll<HTMLElement>('[role="option"]')];
    await act(async () => li.find((o) => o.textContent === label)!.click());
  };
  await pick('Germany');
  expect(localStorage.getItem('zenith_region')).toBe('DE');
  expect(calls.at(-1)).toEqual({ cmd: 'set_content_region', args: { code: 'DE' } });
  await pick('Automatic');
  expect(localStorage.getItem('zenith_region')).toBeNull();
  expect(calls.at(-1)).toEqual({ cmd: 'set_content_region', args: { code: '' } });
});

it('takes the first system language it knows', () => {
  expect(systemLang(['pl-PL', 'en-US'])).toBe('pl');
  expect(systemLang(['pt-PT'])).toBe('pt-BR');
  expect(systemLang(['ja-JP', 'de-AT', 'en'])).toBe('de');
  expect(systemLang(['ja-JP'])).toBe('en');
});
