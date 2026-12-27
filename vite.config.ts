import { sveltekit } from '@sveltejs/kit/vite'
import adapter from '@sveltejs/adapter-static'
import { vitePreprocess } from '@sveltejs/vite-plugin-svelte'
import { defineConfig } from 'vite'
import { resolve } from 'node:path'
import { catalogBundle } from './scripts/quality/catalog-bundle.ts'

export default defineConfig({
  plugins: [
    catalogBundle(),
    sveltekit({
      preprocess: vitePreprocess(),
      adapter: adapter({ pages: 'build', assets: 'build', precompress: false, strict: true }),
      paths: { relative: true },
      version: { pollInterval: 0 },
    }),
  ],

  test: {
    setupFiles: ['./src/test-setup.ts'],
    include: ['src/**/*.{test,spec}.{js,ts}'],
    exclude: [
      '**/node_modules/**',
      '**/node_modules.pre-node20-broken/**',
      '**/build/**',
      '**/.svelte-kit/**',
      '**/src-tauri/**',
    ],
  },

  environments: {
    client: {},
    ssr: {},
  },

  resolve: {
    conditions: ['browser'],
    alias: [
      { find: /^\$lib(?=\/|$)/, replacement: resolve(import.meta.dirname, 'src/lib') },
      {
        find: /^svelte$/,
        replacement: resolve(import.meta.dirname, 'node_modules/svelte/src/index-client.js'),
      },
    ],
  },

  // Prevent vite from obscuring Rust errors
  clearScreen: false,

  // Tauri expects a fixed port; fail if that port is not available
  server: {
    port: 5173,
    strictPort: true,
    watch: {
      // Tell vite to ignore watching `src-tauri`
      ignored: ['**/src-tauri/**'],
    },
  },

  // Keep frontend output compatible with older runtime engines.
  build: {
    target: 'es2020',
    rolldownOptions: {
      output: {
        codeSplitting: {
          groups: [
            {
              name: 'document-exports',
              test: /[/\\]toolbar[/\\](WordExport|SearchablePdf|TextExport|OcrLanguagePicker)\.svelte$/,
            },
          ],
        },
      },
    },
  },

  // Env variables with the TAURI_ prefix can be accessed in frontend
  envPrefix: ['VITE_', 'TAURI_'],
})
