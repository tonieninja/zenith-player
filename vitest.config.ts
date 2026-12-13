import { defineConfig } from 'vitest/config';
import { licensePlugin } from './scripts/dependencies.mjs';

export default defineConfig({
  plugins: [licensePlugin(false)],
  test: {
    // samo tworzenie jsdom to większość czasu testów; plik .ts, który go potrzebuje, mówi to w pierwszej linii
    projects: [
      {
        extends: true,
        test: { name: 'node', include: ['src/**/*.test.ts', 'scripts/**/*.test.mjs'] },
      },
      {
        extends: true,
        test: { name: 'dom', environment: 'jsdom', include: ['src/**/*.test.tsx'] },
      },
    ],
    setupFiles: ['src/__tests__/setup.ts'],
    // bez tego import *.css?raw jest pusty, a testy warstw i układu czytają reguły z plików CSS
    css: { include: [/App\.css/, /\.css\?raw$/] },
  },
});
