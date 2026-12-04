import { beforeEach, describe, expect, it, vi } from 'vitest';

const invoke = vi.fn();
vi.mock('@tauri-apps/api/core', () => ({ invoke: (...a: unknown[]) => invoke(...a) }));

import { exportDownload, getExportFormat, setExportFormat } from '../plugins/offlineDownloads';

describe('download copies', () => {
  beforeEach(() => {
    localStorage.clear();
    invoke.mockReset();
  });

  it('defaults to mp3 and ignores unknown formats', () => {
    expect(getExportFormat()).toBe('mp3');
    setExportFormat('flac');
    expect(getExportFormat()).toBe('flac');
    localStorage.setItem('zenith_export_format', 'exe');
    expect(getExportFormat()).toBe('mp3');
  });

  it('asks rust for one copy at a time', async () => {
    invoke.mockResolvedValue('D:/Music/A - B.mp3');
    await expect(exportDownload('dQw4w9WgXcQ', 'mp3', 'D:/Music')).resolves.toBe(
      'D:/Music/A - B.mp3'
    );
    expect(invoke).toHaveBeenCalledWith('downloads_export', {
      id: 'dQw4w9WgXcQ',
      format: 'mp3',
      dir: 'D:/Music',
    });
  });
});
