import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';

const NONE = { noPin: null as string | null, noHotkeys: false, noPad: false, noKeyring: false };
let limits = NONE;
const invoke = vi.fn(async (_cmd: string) => limits);
vi.mock('@tauri-apps/api/core', () => ({ invoke: (cmd: string) => invoke(cmd) }));
vi.mock('@tauri-apps/plugin-opener', () => ({ openUrl: vi.fn() }));

const { LinuxNote } = await import('../components/plugins/LinuxNotes');
const { translations } = await import('../i18n');
const t = translations.en;

const LINUX_UA = 'Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko)';

beforeAll(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
});
afterEach(() => {
  invoke.mockClear();
  vi.restoreAllMocks();
});

async function text(about: keyof typeof NONE, set: Partial<typeof limits>) {
  limits = { ...NONE, ...set };
  const el = document.createElement('div');
  await act(async () => createRoot(el).render(<LinuxNote t={t} about={about} />));
  return el.textContent;
}

describe('notes about what a Linux desktop does not allow', () => {
  it('gives the rules of the running compositor, or the way through its menus', async () => {
    vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue(LINUX_UA);
    expect(await text('noPin', { noPin: 'sway' })).toContain('for_window [title=');
    expect(await text('noPin', { noPin: 'hyprland' })).toContain('hl.window_rule(');
    expect(await text('noPin', { noPin: 'ubuntu:gnome' })).toContain(t.waylandPinGnome);
    expect(await text('noPin', { noPin: '' })).toContain(t.waylandPinOther);
    expect(await text('noPin', {})).toBe('');
  });

  it('speaks up only about the limit that applies', async () => {
    vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue(LINUX_UA);
    expect(await text('noHotkeys', { noHotkeys: true })).toBe(t.hkNoPortal);
    expect(await text('noHotkeys', { noPad: true })).toBe('');
    expect(await text('noPad', { noPad: true })).toContain(t.dualSenseNoAccess);
    expect(await text('noKeyring', { noKeyring: true })).toBe(t.keyringNone);
    expect(await text('noKeyring', { noPad: true })).toBe('');
  });

  it('asks nothing outside Linux', async () => {
    expect(await text('noPin', { noPin: 'sway' })).toBe('');
    expect(invoke).not.toHaveBeenCalled();
  });
});
