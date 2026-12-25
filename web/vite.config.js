import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';

// Im Entwicklungsmodus leitet Vite alles, was der Server beantwortet, an ihn weiter.
const target = process.env.JO_SERVER || 'http://localhost:8080';

export default defineConfig({
  plugins: [svelte()],
  server: { proxy: { '/api': target, '/auth': target } },
});
