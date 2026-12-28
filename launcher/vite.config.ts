import react from '@vitejs/plugin-react';
import { defineConfig } from 'vite';

export default defineConfig({
	plugins: [react()],
	// Tauri expects this exact address (src-tauri/tauri.conf.json, devUrl).
	server: { port: 1420, strictPort: true, watch: { ignored: ['**/src-tauri/**'] } },
	// The only browser that runs this is WebView2, which updates itself.
	build: { target: 'chrome130' },
});
