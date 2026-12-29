import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';

// In development Vite forwards everything the server answers to it.
const target = process.env.JO_SERVER || 'http://localhost:8080';

export default defineConfig({
  plugins: [svelte()],
  server: { proxy: { '/api': target, '/auth': target } },
});
