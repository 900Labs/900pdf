import { expect, test } from '@playwright/test'

// Keep the generated HTML, preload order and startup guard intact.
for (const [pattern, kind] of [
  ['**/_app/immutable/assets/*.css', 'stylesheet'],
  ['**/_app/immutable/entry/start.*.js', 'script'],
] as const) {
  test(`explains a missing production ${kind} without exposing its URL`, async ({ page }) => {
    let blocked = 0
    await page.route(pattern, route => {
      blocked++
      return route.abort()
    })
    await page.goto('/')
    expect(blocked).toBeGreaterThan(0)
    await expect(page.locator('pre')).toHaveText(`A startup ${kind} could not be loaded.`)
    await expect(page.locator('.welcome-screen')).toHaveCount(0)
  })
}
