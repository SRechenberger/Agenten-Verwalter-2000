import { fileURLToPath } from 'node:url';
import process from 'node:process';
import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import tailwindcss from '@tailwindcss/vite';
import postcssNested from 'postcss-nested';

const host = process.env['TAURI_DEV_HOST'];

// https://vite.dev/config/
export default defineConfig(() => ({
  plugins: [react(), tailwindcss()],

  // Natives CSS-Nesting hängt nichts an den Elternnamen an: `&__name` wird dort nicht zu `.block__name`.
  // postcss-nested löst die BEM-Verschachtelung auf, bevor Vite bündelt.
  css: {
    postcss: {
      plugins: [postcssNested()],
    },
  },

  resolve: {
    alias: {
      '@': fileURLToPath(new URL('./src', import.meta.url)),
    },
  },

  // Vite options tailored for Tauri development and only applied in `tauri dev` or `tauri build`
  //
  // 1. prevent Vite from obscuring rust errors
  clearScreen: false,
  // 2. tauri expects a fixed port, fail if that port is not available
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
      // 3. tell Vite to ignore watching `src-tauri` and the worktrees under `.worktrees`
      ignored: ['**/src-tauri/**', '**/.worktrees/**'],
    },
  },
}));
