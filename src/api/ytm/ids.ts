export const MOOD_BROWSE_ID = 'FEmusic_moods_and_genres_category';
export const BROWSE_PARAMS_SEP = '::';
export const moodBrowse = (params: string) => `${MOOD_BROWSE_ID}${BROWSE_PARAMS_SEP}${params}`;

export const moreBrowseId = (m: { browseId: string; params?: string }) =>
  m.params ? `${m.browseId}${BROWSE_PARAMS_SEP}${m.params}` : m.browseId;

export function splitBrowseId(id: string): { browseId: string; params?: string } {
  const at = id.indexOf(BROWSE_PARAMS_SEP);
  if (at < 0) return { browseId: id };
  return { browseId: id.slice(0, at), params: id.slice(at + BROWSE_PARAMS_SEP.length) };
}

export function isGeneratedMixId(id: string): boolean {
  return toPlainPlaylistId(id).startsWith('RD');
}

export function toPlaylistBrowseId(id: string): string {
  const raw = (id || '').trim();
  if (!raw) return raw;
  if (
    raw.startsWith('VL') ||
    raw.startsWith('FE') ||
    raw.startsWith('UC') ||
    raw.startsWith('MPRE') ||
    raw.startsWith('MPSP')
  ) {
    return raw;
  }
  if (/^(PL|OL|LM|UU|RD)/.test(raw)) return `VL${raw}`;
  return raw;
}

export function playlistBrowseCandidates(browseId: string): string[] {
  const raw = (browseId || '').trim();
  if (!raw) return [];
  if (isGeneratedMixId(raw)) return [toPlaylistBrowseId(toPlainPlaylistId(raw))];
  return Array.from(new Set([toPlaylistBrowseId(raw), raw].filter(Boolean)));
}

export function toPlainPlaylistId(id: string): string {
  return id.startsWith('VL') ? id.slice(2) : id;
}

/** Album z katalogu albo z plików wgranych na konto. */
export const isAlbumId = (id: string) =>
  /^(MPREb|OLAK5uy|FEmusic_library_privately_owned_release)/.test(toPlainPlaylistId(id));

/** Lista układana przez Zenitha: miks z historii albo radio z kilku wykonawców. */
export const isOwnMix = (id: string) => id.startsWith('mix:');

export function isEditablePlaylist(id: string): boolean {
  if (isOwnMix(id)) return false;
  const plain = toPlainPlaylistId(id);
  return Boolean(plain) && !['LM', 'WL', 'SE', 'LL'].includes(plain) && !plain.startsWith('RD');
}
