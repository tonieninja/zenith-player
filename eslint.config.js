import js from '@eslint/js';
import { defineConfig } from 'eslint/config';
import reactHooks from 'eslint-plugin-react-hooks';
import globals from 'globals';
import tseslint from 'typescript-eslint';

export default defineConfig(
  { ignores: ['dist/**', 'src-tauri/**', 'e2e/harness/dist/**', 'node_modules/**'] },
  js.configs.recommended,
  tseslint.configs.recommended,
  {
    languageOptions: { globals: { ...globals.browser, ...globals.node } },
    plugins: { 'react-hooks': reactHooks },
    rules: {
      'react-hooks/rules-of-hooks': 'error',
      'react-hooks/exhaustive-deps': 'error',
      'no-empty': 'error',
      'no-console': ['error', { allow: ['error'] }],
      '@typescript-eslint/no-unused-vars': ['error', { argsIgnorePattern: '^_' }],
    },
  },
  {
    files: ['src/**/*.{ts,tsx}', 'e2e/**/*.{ts,tsx}', 'scripts/**/*.ts', '*.ts'],
    // test woła haki wtyczek bez czekania, bo sprawdza to, co dzieje się od razu
    ignores: ['src/__tests__/**'],
    languageOptions: { parserOptions: { project: ['tsconfig.json', 'tsconfig.node.json'] } },
    rules: {
      '@typescript-eslint/no-floating-promises': 'error',
      // odrzucona obietnica z kliknięcia i tak trafia do logu przez unhandledrejection
      '@typescript-eslint/no-misused-promises': [
        'error',
        { checksVoidReturn: { attributes: false } },
      ],
    },
  },
  {
    // rozszerzenie to zwykłe skrypty bez kroku budowania, które dzielą zakres globalny
    files: ['extension/**/*.js'],
    languageOptions: {
      sourceType: 'script',
      globals: { ...globals.browser, chrome: 'readonly' },
    },
  },
  {
    // odpowiedzi YouTube, Musixmatch i serwisów z tekstami nie mają publicznego schematu
    files: ['src/api/**', 'src/lyrics/sources.ts', 'src/__tests__/**'],
    rules: { '@typescript-eslint/no-explicit-any': 'off' },
  }
);
