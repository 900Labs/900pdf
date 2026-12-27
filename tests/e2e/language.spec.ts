import { expect, test } from '@playwright/test'

const PAGE_PREVIEW =
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGNQi1/1HwAEDQIvCWrZ6AAAAABJRU5ErkJggg=='

test.use({ viewport: { width: 800, height: 700 } })

for (const missingArrayAt of [false, true]) {
  test(`switches the desktop language on the welcome screen and while reading (Array.at ${missingArrayAt ? 'unavailable' : 'available'})`, async ({
    page,
  }) => {
    const pageErrors: string[] = []
    page.on('pageerror', error => pageErrors.push(error.message))
    if (missingArrayAt) {
      await page.addInitScript(() => {
        Reflect.deleteProperty(Array.prototype, 'at')
      })
    }
    await page.addInitScript(preview => {
      // Keep the mock desktop setting through reload, like the app's local database.
      Object.assign(window, {
        __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
        __TAURI_INTERNALS__: {
          transformCallback: () => 1,
          unregisterCallback() {},
          metadata: { currentWindow: { label: 'main' }, currentWebview: { label: 'main' } },
          async invoke(
            command: string,
            args: { key?: string; value?: string; pageIndex?: number } = {}
          ) {
            switch (command) {
              case 'get_api_contract_manifest':
                return {
                  commandContractVersion: 19,
                  pdfContractVersion: 20,
                  runtimeProtocolVersion: 1,
                }
              case 'get_all_settings':
                return { language: localStorage.getItem('desktopLanguage') ?? 'en' }
              case 'save_setting':
                if (args.key === 'language' && args.value) {
                  localStorage.setItem('desktopLanguage', args.value)
                }
                // Rust unit results cross the native JSON bridge as null.
                return null
              case 'plugin:dialog|open':
                return '/tmp/Synthetic.pdf'
              case 'plugin:event|listen':
                return 1
              case 'plugin:event|emit':
                return null
              case 'open_file':
                return {
                  docId: 'cb95dea2-1997-4250-b8ac-5e842d490969',
                  fileName: 'Synthetic.pdf',
                  title: 'Synthetic',
                  author: '',
                  pageCount: 1,
                  fileSize: 1234,
                  hasForms: false,
                  hasDigitalSignatures: false,
                  isEncrypted: false,
                  pdfVersion: '1.7',
                }
              case 'get_page_dimensions':
                return { width: 612, height: 792 }
              case 'render_thumbnail':
                return preview
              case 'extract_page_text_layer':
                return { pageIndex: args.pageIndex, spans: [] }
              default:
                return []
            }
          },
        },
      })
    }, PAGE_PREVIEW)

    await page.goto('/')
    const documentRoot = page.locator('html')
    const englishPicker = page.getByRole('combobox', { name: 'Language', exact: true })
    const arabicPicker = page.getByRole('combobox', { name: 'اللغة', exact: true })
    const persistedLanguage = () => page.evaluate(() => localStorage.getItem('desktopLanguage'))
    await expect(page.locator('.welcome-screen')).toBeVisible()
    await expect(englishPicker).toBeEnabled()
    await expect(englishPicker).toBeInViewport()
    await expect(englishPicker).toHaveValue('en')
    await expect(englishPicker.getByRole('option')).toHaveCount(10)

    // The global toolbar height must not clip quick controls or let them cover the viewer.
    if (!missingArrayAt) {
      for (const [width, language] of [
        [800, 'en'],
        [861, 'fr'],
        [1200, 'sw'],
        [800, 'pt-BR'],
        [800, 'bn'],
        [800, 'am'],
        [800, 'sv'],
      ] as const) {
        await page.setViewportSize({ width, height: 700 })
        await page.locator('.language-select').selectOption(language)
        await expect(documentRoot).toHaveAttribute('lang', language)
        const outside = await page.locator('.quick-controls').evaluate(controls => {
          const contentTop = document.querySelector('.app-body')!.getBoundingClientRect().top
          return Array.from(controls.children).some(child => {
            const { left, right, bottom } = child.getBoundingClientRect()
            return left < 0 || right > window.innerWidth || bottom > contentTop
          })
        })
        expect(outside, language).toBe(false)
      }
      await page.setViewportSize({ width: 800, height: 700 })
      await page.locator('.language-select').selectOption('en')
      await expect(documentRoot).toHaveAttribute('lang', 'en')
    }

    if (!missingArrayAt) {
      // Switch out of RTL too, and check the catalog still loads after restart.
      const picker = page.locator('.language-select')
      for (const [locale, native, file] of [
        ['pt-BR', 'Português (Brasil)', 'Arquivo'],
        ['am', 'አማርኛ', 'ፋይል'],
        ['bn', 'বাংলা', 'ফাইল'],
        ['sv', 'Svenska', 'Arkiv'],
      ] as const) {
        await page.setViewportSize({ width: 800, height: locale === 'sv' ? 450 : 700 })
        await picker.selectOption('ar')
        await expect(documentRoot).toHaveAttribute('dir', 'rtl')
        await picker.selectOption({ label: native })
        await expect(documentRoot).toHaveAttribute('lang', locale)
        await expect(documentRoot).toHaveAttribute('dir', 'ltr')
        await expect.poll(persistedLanguage).toBe(locale)
        await page.reload()
        await expect(picker).toHaveValue(locale)
        await expect(page.getByRole('button', { name: file, exact: true })).toBeVisible()
        if (locale === 'sv') {
          const welcome = page.locator('.welcome-screen')
          await expect(welcome).toHaveAccessibleName('Välkommen till 900PDF')
          const open = welcome.getByRole('button', { name: /^Öppna PDF \(.+O\)$/ })
          await expect(open).toBeInViewport()
          await expect(page.getByRole('toolbar', { name: 'Huvudverktygsfält' })).toBeVisible()
          await expect(picker).toBeInViewport()
        }
      }
      await picker.selectOption('en')
      await expect(englishPicker).toHaveValue('en')
    }

    await englishPicker.selectOption({ label: 'العربية' })
    await expect(arabicPicker).toHaveValue('ar')
    await expect(documentRoot).toHaveAttribute('lang', 'ar')
    await expect(documentRoot).toHaveAttribute('dir', 'rtl')
    await expect(page.getByRole('button', { name: 'ملف', exact: true })).toBeVisible()
    await expect.poll(persistedLanguage).toBe('ar')

    await page.reload()
    await expect(arabicPicker).toBeEnabled()
    await expect(arabicPicker).toBeInViewport()
    await expect(arabicPicker).toHaveValue('ar')
    await expect(documentRoot).toHaveAttribute('dir', 'rtl')
    await expect(arabicPicker.getByRole('option', { name: 'English', exact: true })).toHaveCount(1)

    await page.locator('.welcome-screen .welcome-open-btn').click()
    const pageImage = page.locator('.screen-page-frame .page-image')
    await expect(pageImage).toBeVisible()
    await arabicPicker.selectOption({ label: 'English' })
    await expect(englishPicker).toHaveValue('en')
    await expect(documentRoot).toHaveAttribute('lang', 'en')
    await expect(documentRoot).toHaveAttribute('dir', 'ltr')
    await expect(pageImage).toBeVisible()
    await expect.poll(persistedLanguage).toBe('en')

    await page.reload()
    await expect(englishPicker).toBeEnabled()
    await expect(englishPicker).toHaveValue('en')
    expect(pageErrors).toEqual([])
  })
}
