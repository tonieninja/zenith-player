export type Palette = { name: string; primary: string; accent: string; tint: string };

// nazwy własne, więc bez tłumaczeń; jasność napisów i paneli pilnują theme.css i surfacesFor
export const PALETTES = {
  miku: { name: 'Hatsune Miku', primary: '#39c5bb', accent: '#e12885', tint: '#1fa39a' },
  teto: { name: 'Kasane Teto', primary: '#e8455f', accent: '#ff9aa8', tint: '#a32a44' },
  rinlen: { name: 'Kagamine Rin & Len', primary: '#ffcc11', accent: '#ff8a3d', tint: '#b8860b' },
  luka: { name: 'Megurine Luka', primary: '#ffa9c6', accent: '#e8b04b', tint: '#b04a78' },
  kaito: { name: 'KAITO', primary: '#4d8dff', accent: '#39d0e6', tint: '#1c4fb8' },
  meiko: { name: 'MEIKO', primary: '#f0524a', accent: '#e0a06a', tint: '#8c2a20' },
  gumi: { name: 'GUMI', primary: '#9bd24a', accent: '#ff9a3c', tint: '#4f8f22' },
  aurora: { name: 'Aurora', primary: '#5ef2b0', accent: '#8f8bff', tint: '#0f7a6a' },
  nocturne: { name: 'Nocturne', primary: '#9aa5ff', accent: '#c98bff', tint: '#3236a0' },
  sakura: { name: 'Sakura', primary: '#ffb3d1', accent: '#ff6f9f', tint: '#c2608f' },
  neon: { name: 'Neon', primary: '#ff4fd8', accent: '#3df0ff', tint: '#6a1fb8' },
  laguna: { name: 'Laguna', primary: '#5cc8ff', accent: '#2dd4bf', tint: '#0b6390' },
  magma: { name: 'Magma', primary: '#ff8a4c', accent: '#ff4d4d', tint: '#9c3010' },
  matcha: { name: 'Matcha', primary: '#b9d48f', accent: '#7fb069', tint: '#5f7f3a' },
  espresso: { name: 'Espresso', primary: '#e2b98a', accent: '#c98b5a', tint: '#7d4d28' },
  lavanda: { name: 'Lavanda', primary: '#cdbcff', accent: '#a78bfa', tint: '#6d5bb0' },
  cola: { name: 'Cola', primary: '#ff5d73', accent: '#d9896a', tint: '#641826' },
  terminal: { name: 'Terminal', primary: '#5dff7a', accent: '#b6ff5d', tint: '#127a2e' },
  mango: { name: 'Mango', primary: '#ffc04d', accent: '#ff7a59', tint: '#a0660f' },
  kobalt: { name: 'Kobalt', primary: '#7fa6ff', accent: '#4df0d0', tint: '#1f3fb0' },
  candy: { name: 'Candy', primary: '#9be7ff', accent: '#ffa6e6', tint: '#a85fd0' },
  titan: { name: 'Titan', primary: '#c7d2df', accent: '#86a8cc', tint: '#5d6f86' },
} satisfies Record<string, Palette>;

export type PaletteId = keyof typeof PALETTES;
export const paletteOf = (source: string): Palette | undefined =>
  Object.hasOwn(PALETTES, source) ? PALETTES[source as PaletteId] : undefined;
