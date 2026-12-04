import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';

const status = {
  server: 'https://ntfy.sh',
  name: 'DESK',
  remoteOn: false,
  remoteUrl: null as string | null,
  remoteQr: null as string | null,
  groupOn: true,
  peers: [{ id: '0123456789abcdef', name: 'Laptop' }],
};
const invoke = vi.fn(async (cmd: string, args?: Record<string, unknown>): Promise<unknown> => {
  switch (cmd) {
    case 'relay_status':
      return status;
    case 'relay_remote_set':
      return args?.on
        ? { ...status, remoteOn: true, remoteUrl: 'https://x/#r', remoteQr: '<svg></svg>' }
        : status;
    case 'relay_group_code':
      return 'ZH1-abc';
    case 'relay_group_join':
      if (args?.code !== 'ZH1-good') throw new Error('bad code');
      return status;
    default:
      return undefined;
  }
});
vi.mock('@tauri-apps/api/core', () => ({
  invoke: (...a: unknown[]) => invoke(...(a as [string, Record<string, unknown>])),
}));
vi.mock('@tauri-apps/api/event', () => ({ listen: async () => () => undefined }));
const toast = vi.fn();
vi.mock('../components/Toast', () => ({ pushToast: (...a: unknown[]) => toast(...a) }));

const { CastButton } = await import('../components/player/CastButton');
const { HandoffSetting, RelayRemoteSetting } = await import('../components/RelaySettings');
const { translations } = await import('../i18n');
const t = translations.en;

beforeAll(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
});
afterEach(() => {
  invoke.mockClear();
  toast.mockClear();
  document.body.innerHTML = '';
});

async function render(node: React.ReactNode) {
  const el = document.createElement('div');
  document.body.appendChild(el);
  await act(async () => createRoot(el).render(node));
  return el;
}

const button = (root: ParentNode, text: string) =>
  [...root.querySelectorAll<HTMLElement>('button, [role="menuitem"]')].find(
    (b) => b.textContent === text
  )!;

describe('play anywhere in the cast menu', () => {
  it('lists linked computers once opened and sends or pulls the song', async () => {
    const el = await render(
      <CastButton
        status={null}
        devices={[]}
        scanning={false}
        onScan={() => undefined}
        onPick={() => undefined}
        onStop={() => undefined}
        t={t as unknown as Record<string, string>}
      />
    );
    expect(invoke).not.toHaveBeenCalled();
    await act(async () => el.querySelector<HTMLElement>('.cast-btn')!.click());
    const menu = [...document.querySelectorAll('[role="menu"]')].at(-1)!;
    await act(async () => button(menu, 'Continue on Laptop').click());
    expect(invoke).toHaveBeenCalledWith('relay_handoff_send', { to: '0123456789abcdef' });
    await act(async () => el.querySelector<HTMLElement>('.cast-btn')!.click());
    const again = [...document.querySelectorAll('[role="menu"]')].at(-1)!;
    await act(async () => button(again, 'Take over from Laptop').click());
    expect(invoke).toHaveBeenCalledWith('relay_handoff_pull', { from: '0123456789abcdef' });
  });
});

describe('play anywhere settings', () => {
  it('copies this computer code, links with another one and lists linked computers', async () => {
    const writeText = vi.fn(async () => undefined);
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
    const el = await render(<HandoffSetting lang="en" />);
    expect(el.textContent).toContain('Laptop');
    await act(async () => button(el, t.handoffCopy).click());
    expect(writeText).toHaveBeenCalledWith('ZH1-abc');
    const input = el.querySelector<HTMLInputElement>(`input[aria-label="${t.handoffJoin}"]`)!;
    const type = async (v: string) =>
      act(async () => {
        const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!;
        set.call(input, v);
        input.dispatchEvent(new Event('input', { bubbles: true }));
      });
    await type('ZH1-nope');
    await act(async () => button(el, t.handoffJoinBtn).click());
    expect(toast).toHaveBeenCalledWith(t.handoffBadCode, 'error');
    await type('ZH1-good');
    await act(async () => button(el, t.handoffJoinBtn).click());
    expect(invoke).toHaveBeenCalledWith('relay_group_join', { code: 'ZH1-good' });
    expect(input.value).toBe('');
  });

  it('shows the remote QR only after switching the internet remote on', async () => {
    const el = await render(<RelayRemoteSetting lang="en" />);
    expect(el.querySelector('[data-testid="relay-qr"]')).toBeNull();
    await act(async () => el.querySelector<HTMLElement>('[role="switch"]')!.click());
    expect(invoke).toHaveBeenCalledWith('relay_remote_set', { on: true });
    expect(el.querySelector('[data-testid="relay-qr"]')).not.toBeNull();
    expect(el.textContent).toContain(t.relayRemoteReset);
  });
});
