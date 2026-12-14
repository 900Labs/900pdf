import { expect, test, type Page } from '@playwright/test'

const id = 'cb95dea2-1997-4250-b8ac-5e842d490969'
const preview =
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGNQi1/1HwAEDQIvCWrZ6AAAAABJRU5ErkJggg=='

// Exercise the real menus, dialogs and runtime command schemas. The native
// suite separately validates bytes on disk with independent readers.
async function openSample(
  page: Page,
  savePath: string | null,
  results: Record<string, unknown> = {}
) {
  await page.addInitScript(
    ({ id, preview, savePath, results }) => {
      const calls: { command: string; args: Record<string, unknown> }[] = []
      Object.assign(window, {
        workflowCalls: calls,
        __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
        __TAURI_INTERNALS__: {
          transformCallback: () => 1,
          unregisterCallback() {},
          metadata: { currentWindow: { label: 'main' }, currentWebview: { label: 'main' } },
          async invoke(command: string, args: Record<string, unknown> = {}) {
            calls.push({ command, args })
            if (Object.hasOwn(results, command)) return results[command]
            switch (command) {
              case 'get_api_contract_manifest':
                return {
                  commandContractVersion: 1,
                  pdfContractVersion: 2,
                  runtimeProtocolVersion: 1,
                }
              case 'get_all_settings':
                return { language: 'en' }
              case 'plugin:event|listen':
                return 1
              case 'plugin:event|emit':
              case 'save_setting':
                return null
              case 'plugin:dialog|open':
                return (args.options as { directory?: boolean })?.directory
                  ? 'pages'
                  : 'Synthetic.pdf'
              case 'plugin:dialog|save':
                return savePath
              case 'open_file':
                return {
                  docId: id,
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
              case 'export_page_as_image':
              case 'export_annotation_summary_csv':
                return args.outputPath
              default:
                return []
            }
          },
        },
      })
    },
    { id, preview, savePath, results }
  )
  await page.goto('/')
  await page.locator('.welcome-screen .welcome-open-btn').click()
  await expect(page.locator('.screen-page-frame .page-image').first()).toBeVisible()
}

async function calls(page: Page, command: string) {
  return page.evaluate(name => {
    const w = window as Window & {
      workflowCalls?: { command: string; args: Record<string, unknown> }[]
    }
    return w.workflowCalls?.filter(call => call.command === name).map(call => call.args)
  }, command)
}

test('exports a TIFF page through the image dialog', async ({ page }) => {
  const outputPath = 'printed-page.TIF'
  await openSample(page, outputPath)
  await page.getByRole('button', { name: 'Export', exact: true }).hover()
  await page.getByRole('combobox', { name: 'Image format' }).selectOption('tiff')
  await page.getByRole('button', { name: /Current page.*(?:PNG|image)/i }).click()
  await expect
    .poll(() => calls(page, 'export_page_as_image'))
    .toEqual([{ docId: id, pageIndex: 0, format: 'tiff', dpi: 144, outputPath }])
  await expect
    .poll(() => calls(page, 'plugin:dialog|save'))
    .toMatchObject([{ options: { defaultPath: 'Synthetic_page_1.tiff' } }])
  await expect(page.getByText('Export complete', { exact: true })).toBeVisible()
})

for (const outputPath of ['review.csv', null]) {
  test(
    outputPath
      ? 'exports review CSV separately from JSON'
      : 'cancels the review CSV dialog without exporting',
    async ({ page }) => {
      await openSample(page, outputPath)
      const tab = page.getByRole('tab', { name: 'Annotations' })
      if (!(await tab.isVisible())) await page.getByTitle('Show or hide left pane').click()
      await tab.click()
      const exportButton = page.getByRole('button', { name: 'Export Review CSV' })
      await exportButton.click()
      await expect(exportButton).toBeEnabled()
      await expect
        .poll(() => calls(page, 'plugin:dialog|save'))
        .toMatchObject([{ options: { filters: [{ extensions: ['csv'] }] } }])
      if (outputPath) {
        await expect
          .poll(() => calls(page, 'export_annotation_summary_csv'))
          .toEqual([{ docId: id, outputPath }])
        await expect(page.getByText('Annotations exported.', { exact: true })).toBeVisible()
      } else expect(await calls(page, 'export_annotation_summary_csv')).toEqual([])
      expect(await calls(page, 'export_review_package_to_file')).toEqual([])
      expect(await calls(page, 'export_annotations_to_file')).toEqual([])
    }
  )
}

test('exports all pages as TIFF through the batch menu', async ({ page }) => {
  const outputDir = 'pages'
  await openSample(page, null, {
    export_pages_as_image_batch: {
      outputDir,
      files: [outputDir + '/Synthetic_page_001.tiff'],
      pageCount: 1,
      format: 'tiff',
      dpi: 144,
    },
  })
  await page.getByRole('button', { name: 'Export', exact: true }).hover()
  await page.getByRole('combobox', { name: 'Image format' }).selectOption('tiff')
  await page.getByRole('button', { name: 'Page image batch', exact: true }).click()
  await expect
    .poll(() => calls(page, 'export_pages_as_image_batch'))
    .toEqual([
      {
        docId: id,
        pageIndices: null,
        format: 'tiff',
        dpi: 144,
        outputDir,
        filePrefix: 'Synthetic',
      },
    ])
  await expect(page.getByText('Exported 1 page image.', { exact: true })).toBeVisible()
})
