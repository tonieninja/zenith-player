import { expect, it } from 'vitest';
import confRaw from '../../src-tauri/tauri.conf.json?raw';
import indexHtml from '../../index.html?raw';

// mini i overlay mają tylko politykę z konfiguracji, a base-uri nie dziedziczy po default-src
it('every window blocks plugins and a foreign <base>', () => {
  const header: string = JSON.parse(confRaw).app.security.csp;
  const meta =
    /http-equiv="Content-Security-Policy"\s+content="([^"]+)"/.exec(indexHtml)?.[1] ?? '';
  for (const csp of [header, meta]) {
    expect(csp).toMatch(/object-src\s+'none'/);
    expect(csp).toMatch(/base-uri\s+'none'/);
  }
});
