import path from 'path';
import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import { licensePlugin } from './scripts/dependencies.mjs';

const host = process.env.TAURI_DEV_HOST;

export default defineConfig(async ({ command }) => ({
  plugins: [react(), licensePlugin(command === 'build')],
  worker: { format: 'es' as const },
  build: {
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
