import { defineConfig, devices } from '@playwright/test'

// Isolate test runs from the desktop dev server and other Vite projects.
const port = Number(process.env.PLAYWRIGHT_PORT ?? 41753)

export function browserConfig(production: boolean) {
  const server = production ? 'preview' : 'dev'
  return defineConfig({
    testIgnore: production ? [] : ['**/production-assets.spec.ts'],
    testDir: './tests/e2e',
    fullyParallel: true,
    forbidOnly: Boolean(process.env.CI),
    retries: process.env.CI ? 2 : 0,
    reporter: process.env.CI ? 'github' : 'list',
    use: {
      baseURL: `http://127.0.0.1:${port}`,
      trace: 'on-first-retry',
    },
    webServer: {
      command: `npm run ${server} -- --host 127.0.0.1 --port ${port} --strictPort`,
      url: `http://127.0.0.1:${port}`,
      reuseExistingServer: false,
      timeout: 120_000,
    },
    projects: [
      {
        name: production ? 'production-chromium' : 'chromium',
        use: { ...devices['Desktop Chrome'] },
      },
    ],
  })
}

export default browserConfig(false)
