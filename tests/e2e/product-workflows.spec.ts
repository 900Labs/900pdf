import { expect, test, type Page } from '@playwright/test'

const id = 'cb95dea2-1997-4250-b8ac-5e842d490969'
const preview =
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGNQi1/1HwAEDQIvCWrZ6AAAAABJRU5ErkJggg=='

// Exercise the real menus, dialogs and runtime command schemas. The native
// suite separately validates bytes on disk with independent readers.
async function openSample(
  page: Page,
  savePath: string | null,
  results: Record<string, unknown> = {},
  encrypted = false
) {
  await page.addInitScript(
    ({ id, preview, savePath, results, encrypted }) => {
      const calls: { command: string; args: Record<string, unknown> }[] = []
      const callbacks: ((event: unknown) => void)[] = []
      let progress: ((event: unknown) => void) | undefined
      let finishOcr: ((value: unknown) => void) | undefined
      Object.assign(window, {
        workflowCalls: calls,
        __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
        __TAURI_INTERNALS__: {
          transformCallback: (callback: (event: unknown) => void) => callbacks.push(callback),
          unregisterCallback() {},
          metadata: { currentWindow: { label: 'main' }, currentWebview: { label: 'main' } },
          async invoke(command: string, args: Record<string, unknown> = {}) {
            if (
              ['change_pdf_password', 'remove_pdf_password', 'password_protect_pdf'].includes(
                command
              )
            ) {
              // Keep credentials out of the recorded command history, even in a synthetic test.
              const options = args.options as Record<string, unknown> | undefined
              const current = args.currentOwnerPassword ?? args.ownerPassword
              calls.push({
                command,
                args: {
                  docId: args.docId,
                  outputPath: args.outputPath,
                  authorized: current === 'fixture-current',
                  distinct:
                    options?.ownerPassword === 'fixture-owner' &&
                    options?.userPassword === 'fixture-open',
                  print: options?.allowPrinting,
                  copy: options?.allowCopying,
                  modify: options?.allowModification,
                },
              })
            } else {
              calls.push({ command, args })
            }
            if (command === 'plugin:event|listen' && args.event === 'ocr-searchable-pdf-progress') {
              progress = callbacks[Number(args.handler) - 1]
            }
            if (command === 'export_ocr_searchable_pdf' && results[command] === 'pending') {
              progress?.({ payload: { jobId: args.jobId, completedPages: 4, totalPages: 12 } })
              progress?.({ payload: { jobId: 'stale', completedPages: 11, totalPages: 12 } })
              return new Promise(resolve => {
                finishOcr = resolve
              })
            }
            if (command === 'cancel_ocr_searchable_pdf') {
              finishOcr?.({
                supported: true,
                canceled: true,
                outputPath: null,
                reason: 'Canceled.',
              })
              return true
            }
            if (Object.hasOwn(results, command)) return results[command]
            switch (command) {
              case 'get_api_contract_manifest':
                return {
                  commandContractVersion: 3,
                  pdfContractVersion: 4,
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
                if ((args.options as { directory?: boolean })?.directory) return 'pages'
                return JSON.stringify(args.options).includes('ttf')
                  ? 'Selected.ttf'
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
                  isEncrypted: encrypted,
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
    { id, preview, savePath, results, encrypted }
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

test.afterEach(async ({ page }) => {
  expect(await page.pageErrors()).toEqual([])
})

const engine = {
  engine: 'tesseract',
  supported: true,
  path: null,
  version: '5',
  languages: ['eng', 'fra'],
  reason: null,
}
async function openOcrDialog(page: Page) {
  await page.getByRole('button', { name: 'OCR', exact: true }).hover()
  await page.getByRole('button', { name: /save searchable pdf/i }).click()
  const dialog = page.getByRole('dialog', { name: 'Searchable PDF' })
  await expect(dialog).toBeVisible()
  return dialog
}

test('saves a searchable copy with multiple languages and a page selection', async ({ page }) => {
  const outputPath = 'searchable.pdf'
  await openSample(page, outputPath, {
    inspect_ocr_availability: engine,
    export_ocr_searchable_pdf: { outputPath, supported: true, reason: 'Text added.' },
  })
  const dialog = await openOcrDialog(page)
  await expect(dialog.getByRole('checkbox', { name: 'eng' })).toBeChecked()
  await dialog.getByRole('checkbox', { name: 'fra' }).check()
  const pages = dialog.getByRole('textbox', { name: /pages/i })
  await pages.press('Control+w')
  await expect(dialog).toBeVisible()
  expect(await calls(page, 'close_document')).toHaveLength(0)
  await pages.fill('1')
  await dialog.getByRole('button', { name: 'Save copy' }).click()
  await expect
    .poll(() => calls(page, 'export_ocr_searchable_pdf'))
    .toMatchObject([{ docId: id, outputPath, language: 'eng+fra', pageIndices: [0] }])
  await expect(page.getByText('Searchable PDF saved.', { exact: true })).toBeVisible()
})

test('canceling the searchable PDF save dialog leaves OCR idle', async ({ page }) => {
  await openSample(page, null, { inspect_ocr_availability: engine })
  const dialog = await openOcrDialog(page)
  await dialog.getByRole('button', { name: 'Save copy' }).click()
  await expect.poll(() => calls(page, 'plugin:dialog|save')).toHaveLength(1)
  await expect(dialog.getByRole('button', { name: 'Cancel' })).toBeEnabled()
  await dialog.getByRole('button', { name: 'Cancel' }).click()
  await expect(dialog).toHaveCount(0)
  expect(await calls(page, 'export_ocr_searchable_pdf')).toEqual([])
})

test('cancels the active scan and ignores progress from a different job', async ({ page }) => {
  await openSample(page, 'searchable.pdf', {
    inspect_ocr_availability: engine,
    export_ocr_searchable_pdf: 'pending',
  })
  const dialog = await openOcrDialog(page)
  await dialog.getByRole('button', { name: 'Save copy' }).click()
  await expect(dialog.getByText('4 / 12', { exact: true })).toBeVisible()
  const jobId = (await calls(page, 'export_ocr_searchable_pdf'))?.[0]?.jobId
  expect(jobId).toBeTruthy()
  await dialog.getByRole('button', { name: 'Cancel' }).click()
  await expect(dialog).toHaveCount(0)
  expect(await calls(page, 'cancel_ocr_searchable_pdf')).toEqual([{ jobId }])
  await expect(page.getByText('Searchable PDF saved.')).toHaveCount(0)
  expect(await page.pageErrors()).toEqual([])
})

test('a document that already has text does not get a false save confirmation', async ({
  page,
}) => {
  await openSample(page, 'searchable.pdf', {
    inspect_ocr_availability: engine,
    export_ocr_searchable_pdf: {
      supported: true,
      outputPath: null,
      reason: 'No new text was found.',
    },
  })
  const dialog = await openOcrDialog(page)
  await dialog.getByRole('button', { name: 'Save copy' }).click()
  await expect
    .poll(() => calls(page, 'export_ocr_searchable_pdf'))
    .toMatchObject([{ docId: id, pageIndices: null, language: 'eng' }])
  await expect(page.getByText('No new text was found.')).toBeVisible()
  await expect(page.getByText('Searchable PDF saved.', { exact: true })).toHaveCount(0)
})

for (const [action, command] of [
  ['Password Protect', 'password_protect_pdf'],
  ['Change Password and Permissions', 'change_pdf_password'],
  ['Remove Password', 'remove_pdf_password'],
]) {
  test(`saves a separate copy from Protect using ${action}`, async ({ page }) => {
    const encrypted = command !== 'password_protect_pdf'
    const remove = command === 'remove_pdf_password'
    const outputPath = 'copy.pdf'
    await openSample(page, outputPath, { [command]: { supported: true, outputPath } }, encrypted)
    await page.getByRole('button', { name: 'Protect', exact: true }).hover()
    await page.getByRole('button', { name: action, exact: true }).click()
    const dialog = page.getByRole('dialog', { name: action })
    await expect(dialog).toBeVisible()
    const save = dialog.getByRole('button', { name: 'Save copy' })
    await expect(save).toBeDisabled()
    await dialog.locator('input[type="password"]').first().press('Control+w')
    await expect(dialog).toBeVisible()
    expect(await calls(page, 'close_document')).toHaveLength(0)
    if (encrypted) {
      await dialog.getByLabel('Current owner password').fill('fixture-current')
    }
    if (!remove) {
      await dialog.getByLabel('New open password').fill('fixture-open')
      await dialog.getByLabel('New owner password').fill('fixture-owner')
      await dialog.getByLabel('Allow printing').check()
    }
    await expect(dialog.locator('input[type="password"]')).toHaveCount(
      Number(encrypted) + (remove ? 0 : 2)
    )
    await save.click()
    await expect
      .poll(() => calls(page, command))
      .toMatchObject([
        {
          docId: id,
          outputPath,
          authorized: encrypted,
          distinct: !remove,
          ...(remove ? {} : { print: true, copy: false, modify: false }),
        },
      ])
    await expect(dialog).toHaveCount(0)
    await expect(
      page.getByText(remove ? 'Unprotected PDF saved.' : 'Protected PDF saved.', { exact: true })
    ).toBeVisible()
    await expect(page.locator('input[type="password"]')).toHaveCount(0)
  })
}

async function openEditor(page: Page, action: string) {
  await page.getByRole('button', { name: 'Insert', exact: true }).hover()
  await page.getByRole('button', { name: action, exact: true }).click()
  const dialog = page.getByRole('dialog', { name: action })
  await expect(dialog).toBeVisible()
  return dialog
}

test('requires a font for a Unicode text box and passes the selection to the writer', async ({
  page,
}) => {
  const outputPath = 'text-box.pdf'
  await openSample(page, outputPath, {
    apply_direct_content_edits: {
      outputPath,
      addedContentObjectCount: 1,
      addedLinkAnnotationCount: 0,
      deletedLinkAnnotationCount: 0,
      unsupportedDeletionCount: 0,
      warnings: [],
    },
  })
  const dialog = await openEditor(page, 'Text box')
  await dialog.getByLabel('Text', { exact: true }).fill('Résumé Ω')
  const save = dialog.getByRole('button', { name: 'Save copy' })
  await expect(save).toBeDisabled()
  await dialog.getByRole('button', { name: /choose font/i }).click()
  await expect(dialog.getByText('Selected.ttf')).toBeVisible()
  await save.click()
  await expect
    .poll(() => calls(page, 'apply_direct_content_edits'))
    .toMatchObject([
      {
        docId: id,
        outputPath,
        additions: [
          { pageIndex: 0, kind: 'textBox', text: 'Résumé Ω', style: { fontPath: 'Selected.ttf' } },
        ],
      },
    ])
  await expect(page.getByText('Edited PDF copy saved.', { exact: true })).toBeVisible()
})

const box = { x: 38, y: 56, width: 82, height: 19 }
const objectInfo = {
  pageIndex: 0,
  pageWidth: 612,
  pageHeight: 792,
  warnings: [],
  objects: [
    {
      kind: 'text',
      label: 'Old label',
      fontName: 'Helvetica',
      fontSize: 12,
      objectId: 'text-run',
      pageIndex: 0,
      bounds: box,
      color: null,
      target: null,
    },
    {
      kind: 'image',
      objectId: 'picture',
      pageIndex: 0,
      bounds: box,
      label: null,
      fontName: null,
      fontSize: null,
      color: null,
      target: null,
    },
    {
      kind: 'shape',
      pageIndex: 0,
      bounds: box,
      label: 'Unsupported',
      fontName: null,
      fontSize: null,
      color: null,
      target: null,
    },
  ],
}

for (const action of ['transform', 'delete', 'replace']) {
  test(`edits a supported page object with ${action}`, async ({ page }) => {
    const outputPath = 'edited.pdf'
    const replace = action === 'replace'
    const command = replace ? 'replace_direct_text' : 'edit_direct_page_object'
    await openSample(page, outputPath, {
      inspect_direct_page_objects: objectInfo,
      [command]: { outputPath, supported: true, reason: '' },
    })
    const dialog = await openEditor(page, replace ? 'Replace text' : 'Inspect objects')
    const save = dialog.getByRole('button', { name: 'Save copy' })
    if (replace) {
      await dialog.getByLabel('Replacement text').fill('Revised')
    } else {
      const selector = dialog.getByLabel('Object', { exact: true })
      await selector.selectOption('2')
      await expect(save).toBeDisabled()
      await selector.selectOption('1')
      await dialog.getByLabel('Action', { exact: true }).selectOption(action)
      if (action === 'transform') {
        await dialog.getByLabel('X', { exact: true }).fill('600')
        await expect(save).toBeDisabled()
        await dialog.getByLabel('X', { exact: true }).fill('64')
        await dialog.getByLabel('Width', { exact: true }).fill('92')
      } else {
        await expect(dialog.getByText(/does not securely redact/)).toBeVisible()
      }
    }
    await save.click()
    await expect
      .poll(() => calls(page, command))
      .toMatchObject([
        {
          docId: id,
          outputPath,
          pageIndex: 0,
          ...(replace
            ? { bounds: box, searchText: 'Old label', replacementText: 'Revised' }
            : {
                objectId: 'picture',
                action,
                bounds: action === 'delete' ? null : { ...box, x: 64, width: 92 },
              }),
        },
      ])
    await expect(page.getByText('Edited PDF copy saved.', { exact: true })).toBeVisible()
  })
}
