import { defineConfig } from '@playwright/test';

export default defineConfig({
  testDir: '.',
  outputDir: '../../test-results/qa',
  // jedna aplikacja na cały przebieg, a druga kopia i tak oddałaby argumenty pierwszej
  workers: 1,
  timeout: 90_000,
  expect: { timeout: 15_000 },
  retries: process.env.CI ? 2 : 0,
});
