import { fileURLToPath } from 'node:url'
import { defineConfig } from 'vitest/config'
import solid from 'vite-plugin-solid'

// Two builds share this file: the browser bundle (default) and, with --ssr, the renderer of the
// page shells used by scripts/build.ts. Islands are rendered in the browser only (the server's
// HTML inside them is a fallback written by Rust), so the browser bundle needs no hydration code.
// Fonts always stay files: the pages allow no font written inside a stylesheet.
export default defineConfig(({ isSsrBuild }) => ({
  plugins: [solid({ ssr: Boolean(isSsrBuild), solid: { hydratable: false, generate: isSsrBuild ? 'ssr' : 'dom' } })],
  resolve: { alias: { '@': fileURLToPath(new URL('./src', import.meta.url)) } },
  publicDir: isSsrBuild ? false : 'public',
  css: { preprocessorOptions: { scss: { quietDeps: true, silenceDeprecations: ['import', 'global-builtin'] } } },
  test: { environment: 'happy-dom', include: ['src/**/*.test.{ts,tsx}', 'scripts/**/*.test.ts'] },
  build: isSsrBuild
    ? { ssr: 'src/shell.tsx', outDir: '.ssr', emptyOutDir: true, target: 'esnext', rollupOptions: { output: { entryFileNames: 'shell.js' } } }
    : { outDir: 'dist', emptyOutDir: true, target: 'es2022', assetsInlineLimit: (file) => (file.endsWith('.woff2') ? false : undefined), manifest: true, assetsDir: '_assets', rollupOptions: { input: 'src/client.tsx' } },
}))
