// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { beforeEach, expect, it, vi } from 'vitest';

const invoke = vi.hoisted(() => vi.fn());
vi.mock('@tauri-apps/api/core', () => ({ invoke }));
import { FileTagsDialog } from '../components/library/FileTagsDialog';
import { translations } from '../i18n';
import type { Track } from '../api/youtube';

const track = { id: 'abcdefghijL', type: 'track', title: 'A', artist: 'B', cover: '' } as Track;
const tags = { title: 'A', artist: 'B', album: '', genre: '', year: 1999, track: null };
const type = (input: HTMLInputElement, value: string) =>
  act(async () => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, value);
    input.dispatchEvent(new Event('input', { bubbles: true }));
  });

beforeEach(() => {
  document.body.innerHTML = '<div id="root"></div>';
  invoke.mockReset();
});

async function open(onSaved = vi.fn(), onClose = vi.fn()) {
  const root = createRoot(document.getElementById('root')!);
  await act(async () =>
    root.render(
      <FileTagsDialog track={track} onSaved={onSaved} onClose={onClose} t={translations.en} />
    )
  );
  const fields = [...document.querySelectorAll<HTMLInputElement>('.file-tags input')];
  const save = () => act(async () => document.querySelector('form')!.requestSubmit());
  return { fields, save, onSaved, onClose };
}

it('writes only after Save and hands the new track over', async () => {
  invoke.mockImplementation((cmd: string) =>
    Promise.resolve(
      cmd === 'local_tags' ? tags : { ...track, title: 'C', album: null, duration: 1 }
    )
  );
  const { fields, save, onSaved, onClose } = await open();
  await type(fields[0]!, 'C');
  await type(fields[4]!, '20x24');
  expect(invoke).toHaveBeenCalledTimes(1);
  await save();
  expect(invoke).toHaveBeenLastCalledWith('local_tags_save', {
    id: track.id,
    tags: { ...tags, title: 'C', year: 2024 },
  });
  expect(onSaved).toHaveBeenCalledWith(expect.objectContaining({ id: track.id, title: 'C' }));
  expect(onClose).toHaveBeenCalled();
});

it('stays open with the reason when the file could not be changed', async () => {
  invoke.mockImplementation((cmd: string) =>
    cmd === 'local_tags' ? Promise.resolve(tags) : Promise.reject(new Error('read-only'))
  );
  const { save, onClose } = await open();
  await save();
  expect(document.querySelector('[role=alert]')?.textContent).toContain(
    translations.en.fileTagsFailed
  );
  expect(onClose).not.toHaveBeenCalled();
});

it('cannot save over tags it failed to read', async () => {
  invoke.mockRejectedValue(new Error('gone'));
  const { save } = await open();
  await save();
  expect(invoke).toHaveBeenCalledTimes(1);
});
