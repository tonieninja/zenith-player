import { defineConfig } from 'vitest/config';

export default defineConfig({
  test: {
    environment: 'jsdom',
    include: ['src/**/*.test.ts', 'src/**/*.test.tsx', 'scripts/**/*.test.mjs'],
    setupFiles: ['src/__tests__/setup.ts'],
    // bez tego import *.css?raw jest pusty, a testy warstw i układu czytają reguły z plików CSS
    css: { include: [/App\.css/, /\.css\?raw$/] },
  },
});
