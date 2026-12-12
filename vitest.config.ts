import { defineConfig } from 'vitest/config';
import { licensePlugin } from './scripts/dependencies.mjs';

export default defineConfig({
  plugins: [licensePlugin(false)],
  test: {
    environment: 'jsdom',
    include: ['src/**/*.test.ts', 'src/**/*.test.tsx', 'scripts/**/*.test.mjs'],
    setupFiles: ['src/__tests__/setup.ts'],
    css: { include: [/App\.css/, /\.css\?raw$/] },
  },
});
