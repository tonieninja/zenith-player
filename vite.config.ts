import path from 'path';
import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import { licensePlugin } from './scripts/dependencies.mjs';

const host = process.env.TAURI_DEV_HOST;

export default defineConfig(async ({ command }) => ({
  plugins: [react(), licensePlugin(command === 'build')],
  // worker romanizacji dociąga słowniki dynamicznym importem, a format iife nie dzieli kodu
  worker: { format: 'es' as const },
  build: {
    // WKWebView na macOS 11 to Safari 14, a domyślne safari16.4 zostawiłoby składnię, której nie zna
    target: ['chrome111', 'safari14'],
    rollupOptions: {
      input: {
        main: path.resolve(__dirname, 'index.html'),
        overlay: path.resolve(__dirname, 'overlay.html'),
        mini: path.resolve(__dirname, 'mini.html'),
      },
    },
  },

  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host
      ? {
          protocol: 'ws',
          host,
          port: 1421,
        }
      : undefined,
    watch: {
      ignored: ['**/src-tauri/**'],
    },
  },
}));
