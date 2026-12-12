import { expect, test } from '@playwright/test'

const PAGE_PREVIEW =
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGNQi1/1HwAEDQIvCWrZ6AAAAABJRU5ErkJggg=='

test.use({ viewport: { width: 800, height: 700 } })

test('switches the desktop language on the welcome screen and while reading', async ({ page }) => {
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
                commandContractVersion: 1,
                pdfContractVersion: 2,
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
              return undefined
            case 'open_file':
              return {
                docId: 'cb95dea2-1997-4250-b8ac-5e842d490969',
                fileName: 'Synthetic.pdf',
                title: 'Synthetic',
                author: '',
                pageCount: 1,
                fileSize: 1234,
                hasForms: false,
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
  await expect(englishPicker.getByRole('option')).toHaveCount(6)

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
})
