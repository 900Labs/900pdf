import { expect, test } from '@playwright/test'

test('renders the app shell welcome workflow', async ({ page }) => {
  await page.goto('/')

  await expect(page.locator('.welcome-screen')).toBeVisible()
  await expect(page.getByRole('heading', { name: '900PDF' })).toBeVisible()
  await expect(page.locator('.welcome-open-btn')).toBeVisible()
  await expect(page.locator('.app-sidebar-region')).toBeVisible()
})

test('shows the startup fallback when the frontend fails before mounting', async ({ page }) => {
  await page.route('**/_app/**', route => route.abort())
  await page.route('**/', async route => {
    const response = await route.fetch()
    const body = (await response.text()).replace(
      '</head>',
      '<script>window.dispatchEvent(new ErrorEvent("error", { message: "startup probe" }))</script></head>'
    )
    await route.fulfill({ response, body })
  })
  await page.goto('/')
  await expect(
    page.getByText('900PDF failed during frontend startup.', { exact: false })
  ).toBeVisible()
  await expect(page.locator('pre')).toContainText('startup probe')
})
