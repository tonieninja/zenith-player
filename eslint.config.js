import js from '@eslint/js';
import { defineConfig } from 'eslint/config';
import globals from 'globals';
import tseslint from 'typescript-eslint';

export default defineConfig(
  { ignores: ['**/target/**', '**/vendor/**', 'src-tauri/**', 'node_modules/**'] },
  js.configs.recommended,
  tseslint.configs.recommended,
  {
    languageOptions: { globals: { ...globals.browser, ...globals.node } },
    rules: {
      'no-empty': 'error',
      'no-console': ['error', { allow: ['error'] }],
      '@typescript-eslint/no-unused-vars': ['error', { argsIgnorePattern: '^_' }],
    },
  },
  {
    files: ['*.ts', 'e2e/**/*.ts', 'scripts/**/*.ts'],
    languageOptions: { parserOptions: { project: ['tsconfig.json'] } },
    rules: { '@typescript-eslint/no-floating-promises': 'error' },
  },
  { files: ['store/**/*.js'], languageOptions: { globals: { zenith: 'readonly' } } },
  {
    // rozszerzenie to zwykłe skrypty bez kroku budowania, które dzielą zakres globalny
    files: ['extension/**/*.js'],
    languageOptions: {
      sourceType: 'script',
      globals: { ...globals.browser, chrome: 'readonly' },
    },
  }
);
