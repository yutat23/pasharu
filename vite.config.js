import { defineConfig } from 'vite';

export default defineConfig({
  clearScreen: false,
  server: { port: 1420, strictPort: true, watch: { ignored: ['**/src-tauri/**'] } },
  build: {
    target: 'es2022',
    rollupOptions: { input: ['index.html', 'settings.html', 'editor.html', 'overlay.html', 'preview.html', 'recorder.html', 'scroll.html', 'pin.html', 'countdown.html'] },
  },
});
