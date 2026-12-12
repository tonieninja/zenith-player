import type { ReactNode } from 'react';
import { openUrl } from '@tauri-apps/plugin-opener';

/** Link w przeglądarce systemu; zwykła nawigacja podmieniłaby okno aplikacji. */
export function ExternalLink({ href, children }: { href: string; children: ReactNode }) {
  return (
    <a
      href={href}
      onClick={(e) => {
        e.preventDefault();
        void openUrl(href);
      }}
    >
      {children}
    </a>
  );
}
