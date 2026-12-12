import { expect, test, type Page } from '@playwright/test'

// Exercise the real document guard while holding the application bootstrap back.
async function loadStartupProbe(page: Page, markup: string) {
  await page.route('**/', async route => {
    const response = await route.fetch()
    const body = (await response.text()).replace(
      /(<body\b[^>]*>)[\s\S]*<\/body>/i,
      `$1${markup}</body>`
    )
    await route.fulfill({ response, body })
  })
  await page.goto('/')
  await expect(
    page.getByText('900PDF failed during frontend startup.', { exact: false })
  ).toBeVisible()
}

test('renders the app shell welcome workflow', async ({ page }) => {
  await page.goto('/')

  await expect(page.locator('.welcome-screen')).toBeVisible()
  await expect(page.getByRole('heading', { name: '900PDF' })).toBeVisible()
  await expect(page.locator('.welcome-open-btn')).toBeVisible()
  await expect(page.locator('.app-sidebar-region')).toBeVisible()
})

test('preserves the first explicit error when the frontend fails before mounting', async ({
  page,
}) => {
  await loadStartupProbe(
    page,
    `<script>
    window.dispatchEvent(new ErrorEvent('error', { message: 'startup probe' }))
    window.dispatchEvent(new ErrorEvent('error', { message: 'follow-on error' }))
  </script>`
  )

  await expect(page.locator('pre')).toHaveText('startup probe')
})

test('explains a failed startup stylesheet without exposing its URL', async ({ page }) => {
  const stylesheet = '/startup-private-probe.css?token=private-probe'
  await page.route(
    url => url.pathname === '/startup-private-probe.css',
    route => route.abort()
  )
  const requestFailed = page.waitForEvent('requestfailed', {
    predicate: request => request.url().endsWith(stylesheet),
  })

  await loadStartupProbe(page, `<link rel="stylesheet" href="${stylesheet}">`)
  await requestFailed
  await expect(page.locator('pre')).toHaveText('A startup stylesheet could not be loaded.')
})

test('keeps the mounted app visible after a later error', async ({ page }) => {
  await page.goto('/')
  await expect(page.locator('.welcome-screen')).toBeVisible()
  await page.waitForFunction(() => window.__NINEHUNDREDPDF_FRONTEND_READY__)

  await page.evaluate(() => {
    window.dispatchEvent(new ErrorEvent('error', { message: 'runtime probe' }))
  })

  await expect(page.locator('.welcome-screen')).toBeVisible()
  await expect(
    page.getByText('900PDF failed during frontend startup.', { exact: false })
  ).toHaveCount(0)
})
