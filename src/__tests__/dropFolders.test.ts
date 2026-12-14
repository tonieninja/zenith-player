// @vitest-environment jsdom
import { describe, expect, it, vi } from 'vitest';

const invokeMock = vi.fn(async (_cmd: string, _args?: unknown) => undefined);
vi.mock('@tauri-apps/api/core', () => ({
  invoke: (cmd: string, args?: unknown) => invokeMock(cmd, args),
}));
vi.mock('@tauri-apps/api/event', () => ({ listen: async () => () => undefined }));

const { addLocalFolders } = await import('../components/LocalFilesSetting');

describe('dropped folders', () => {
  it('adds only new folders and scans the whole list once', () => {
    localStorage.setItem('zenith_local_folders', JSON.stringify(['D:\\Music']));
    expect(addLocalFolders(['D:\\Music'])).toBe(false);
    expect(invokeMock).not.toHaveBeenCalled();
    expect(addLocalFolders(['D:\\Music', 'E:\\Rips'])).toBe(true);
    expect(JSON.parse(localStorage.getItem('zenith_local_folders') ?? '')).toEqual([
      'D:\\Music',
      'E:\\Rips',
    ]);
    expect(invokeMock).toHaveBeenCalledWith('local_scan', { folders: ['D:\\Music', 'E:\\Rips'] });
    localStorage.removeItem('zenith_local_folders');
  });
});
