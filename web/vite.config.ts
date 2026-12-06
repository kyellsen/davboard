import { svelte } from '@sveltejs/vite-plugin-svelte';
import { defineConfig } from 'vitest/config';

// The build goes to dist/, which the Rust binary embeds (crates/davboard/src/server.rs).
export default defineConfig({
  plugins: [svelte()],
  build: {
    target: 'es2023',
    // Browsers that know `light-dark()`. For older ones the CSS minifier
    // rewrites it into a prefers-color-scheme media query, and the board's
    // own light/dark switch (src/lib/theme.ts) would do nothing.
    cssTarget: ['chrome123', 'firefox120', 'safari17.5'],
    emptyOutDir: true,
    // The licences of what is bundled into the page, written beside it: the
    // binary embeds dist/, so it carries them, and scripts/dist.sh puts them
    // into the release archive's THIRD-PARTY-LICENSES.md.
    license: { fileName: 'third-party-licenses.md' },
  },
  test: { include: ['src/**/*.test.ts'] },
});
