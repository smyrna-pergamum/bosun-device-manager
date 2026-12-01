import { defineConfig } from 'vite';

// Tauri expects a fixed port and no clearing of its console output.
export default defineConfig({
  clearScreen: false,
  // Ignore the Rust side: watching src-tauri/target crashes Vite on Windows (EBUSY on locked DLLs).
  server: { port: 5187, strictPort: true, watch: { ignored: ['**/src-tauri/**'] } },
  envPrefix: ['VITE_', 'TAURI_'],
  build: { target: 'es2021', outDir: 'dist', emptyOutDir: true, sourcemap: false },
});
