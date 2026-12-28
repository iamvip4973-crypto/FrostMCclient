import { defineConfig } from 'vite';

export default defineConfig({
	base: './', // works in any folder of any host
	server: { fs: { allow: ['..'] } }, // the landscapes and the measurements are in the repository
	build: { rolldownOptions: { input: ['index.html', 'benchmarks.html'] } },
});
