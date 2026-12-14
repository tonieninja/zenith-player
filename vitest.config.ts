import { defineConfig } from 'vitest/config';
import { licensePlugin } from './scripts/dependencies.mjs';

export default defineConfig({
  plugins: [licensePlugin(false)],
  test: {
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
    css: { include: [/App\.css/, /\.css\?raw$/] },
  },
});
