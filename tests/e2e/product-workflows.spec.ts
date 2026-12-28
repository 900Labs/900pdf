import { expect, test, type Locator, type Page } from '@playwright/test'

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
      const listeners = new Map<string, number>()
      let progress: ((event: unknown) => void) | undefined
      let finishOcr: ((value: unknown) => void) | undefined
      let cancelDocx: ((reason: unknown) => void) | undefined
      let pendingDocxJob: unknown
      let pendingTableJob: unknown
      let cancelTable: ((reason: unknown) => void) | undefined
      let finishSave: ((path: string | null) => void) | undefined
      let finishPdfaCheck: ((result: unknown) => void) | undefined
      let finishSignatureCheck: ((result: unknown) => void) | undefined
      let finishOcrAvailability: ((result: unknown) => void) | undefined
      const saveOutcomes = Array.isArray(results.workflowSaveOutcomes)
        ? [...results.workflowSaveOutcomes]
        : null
      const savePaths = Array.isArray(results.workflowSavePaths)
        ? [...results.workflowSavePaths]
        : null
      const fontPaths = Array.isArray(results.workflowFontPaths)
        ? [...results.workflowFontPaths]
        : null
      const editOutcomes = Array.isArray(results.workflowEditOutcomes)
        ? [...results.workflowEditOutcomes]
        : null
      const docxOutcomes = Array.isArray(results.workflowDocxOutcomes)
        ? [...results.workflowDocxOutcomes]
        : null
      const textOutcomes = Array.isArray(results.workflowTextOutcomes)
        ? [...results.workflowTextOutcomes]
        : null
      const signatureOutcomes = Array.isArray(results.workflowSignatureOutcomes)
        ? [...results.workflowSignatureOutcomes]
        : null
      const ocrAvailabilityOutcomes = Array.isArray(results.workflowOcrAvailabilityOutcomes)
        ? [...results.workflowOcrAvailabilityOutcomes]
        : null
      const pdfaOutcomes = Array.isArray(results.workflowPdfaOutcomes)
        ? [...results.workflowPdfaOutcomes]
        : null
      Object.assign(window, {
        isTauri: true,
        workflowCalls: calls,
        workflowEmitOcrProgress(payload: unknown) {
          progress?.({ payload })
        },
        workflowFinishSave(path: string | null) {
          if (!finishSave) throw new Error('No save dialog is pending')
          finishSave(path)
          finishSave = undefined
        },
        workflowFinishPdfaCheck(result: unknown) {
          if (!finishPdfaCheck) throw new Error('No PDF/A check is pending')
          finishPdfaCheck(result)
          finishPdfaCheck = undefined
        },
        workflowFinishSignatureCheck(result: unknown) {
          if (!finishSignatureCheck) throw new Error('No signature check is pending')
          finishSignatureCheck(result)
          finishSignatureCheck = undefined
        },
        workflowFinishOcrAvailability(result: unknown) {
          if (!finishOcrAvailability) throw new Error('No OCR availability check is pending')
          finishOcrAvailability(result)
          finishOcrAvailability = undefined
        },
        workflowNativeEvent(event: string, payload?: unknown) {
          const handler = listeners.get(event)
          if (handler === undefined) throw new Error(`Missing listener: ${event}`)
          callbacks[handler - 1]?.({ event, id: handler, payload })
        },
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
              if (args.jobId === pendingTableJob) {
                cancelTable?.({ kind: 'InvalidInput', message: 'Table review canceled.' })
                cancelTable = undefined
              }
              if (args.jobId === pendingDocxJob) {
                cancelDocx?.({ kind: 'InvalidInput', message: 'Word export canceled.' })
                cancelDocx = undefined
              }
              finishOcr?.({
                supported: true,
                canceled: true,
                outputPath: null,
                reason: 'Canceled.',
              })
              return true
            }
            if (command === 'inspect_direct_page_objects' && results.workflowPageObjects) {
              return (results.workflowPageObjects as Record<string, unknown>)[
                String(args.pageIndex)
              ]
            }
            if (command === 'apply_direct_object_edits' && editOutcomes) {
              const outcome = editOutcomes.shift()
              if (outcome === 'reject') throw new Error('Synthetic save failure')
              return outcome
            }
            if (command === 'export_pdf_to_docx' && docxOutcomes) {
              const outcome = docxOutcomes.shift()
              if (outcome === 'reject') throw new Error('Synthetic export failure')
              if (outcome === 'unavailable')
                throw { kind: 'InvalidInput', message: 'Word OCR language unavailable.' }
              if (outcome === 'pending') {
                pendingDocxJob = args.jobId
                return new Promise((_resolve, reject) => {
                  cancelDocx = reject
                })
              }
              return outcome
            }
            if (command === 'save_reviewed_tables' && results.workflowRejectReviewedSave) {
              throw { kind: 'InvalidInput', message: 'Destination already exists.' }
            }
            if (command === 'preview_pdf_tables' && results.workflowPendingTablePreview) {
              pendingTableJob = args.jobId
              return new Promise((_resolve, reject) => {
                cancelTable = reject
              })
            }
            if (command === 'run_batch_job' && typeof results.workflowBatchMessage === 'string') {
              const job = args.job as {
                id: string
                label: string
                operation: { kind: string; outputPath: string }
              }
              return {
                id: job.id,
                label: job.label,
                kind: job.operation.kind,
                status: 'succeeded',
                outputPaths: [job.operation.outputPath],
                message: results.workflowBatchMessage,
                warnings: [],
                startedAt: null,
                completedAt: null,
                durationMs: 0,
              }
            }
            if (command === 'run_batch_job' && results.workflowBatchFailure) {
              throw new Error('Synthetic batch failure')
            }
            if (command === 'export_text' && textOutcomes) {
              const outcome = textOutcomes.shift()
              if (outcome === 'empty')
                throw {
                  kind: 'InvalidInput',
                  message:
                    'No selectable text was found with invisible layers excluded. To include an existing layer, select Include existing invisible text layers and try again.',
                }
              return outcome
            }
            if (command === 'inspect_pdf_signatures' && results.workflowPendingSignatureCheck) {
              return new Promise(resolve => {
                finishSignatureCheck = resolve
              })
            }
            if (command === 'inspect_pdf_signatures' && signatureOutcomes) {
              const outcome = signatureOutcomes.shift()
              if (outcome === 'reject') throw new Error('Synthetic inspection failure')
              return outcome
            }
            if (command === 'inspect_ocr_availability' && results.workflowPendingOcrAvailability) {
              return new Promise(resolve => {
                finishOcrAvailability = resolve
              })
            }
            if (command === 'inspect_ocr_availability' && ocrAvailabilityOutcomes) {
              const outcome = ocrAvailabilityOutcomes.shift()
              if (outcome === 'reject') throw new Error('Synthetic OCR inspection failure')
              return outcome
            }
            if (command === 'check_pdfa' && results.workflowPendingPdfaCheck) {
              return new Promise(resolve => {
                finishPdfaCheck = resolve
              })
            }
            if (command === 'export_pdfa' && pdfaOutcomes) {
              const outcome = pdfaOutcomes.shift()
              if (outcome === 'reject') throw new Error('Synthetic export failure')
              return outcome
            }
            if (command === 'save_file' && saveOutcomes) {
              const outcome = saveOutcomes.shift()
              if (outcome === 'reject') throw new Error('Synthetic save failure')
              return outcome
            }
            if (command === 'plugin:dialog|save' && results.workflowPendingSave) {
              return new Promise(resolve => {
                finishSave = resolve
              })
            }
            if (command === 'plugin:dialog|save' && savePaths) return savePaths.shift() ?? null
            if (Object.hasOwn(results, command)) return results[command]
            switch (command) {
              case 'get_api_contract_manifest':
                return {
                  commandContractVersion: 21,
                  pdfContractVersion: 22,
                  runtimeProtocolVersion: 1,
                }
              case 'get_all_settings':
                return { language: 'en' }
              case 'plugin:event|listen':
                listeners.set(String(args.event), Number(args.handler))
                return args.handler
              case 'plugin:event|emit':
              case 'save_setting':
                return null
              case 'plugin:dialog|open':
                if ((args.options as { directory?: boolean })?.directory) return 'pages'
                if (JSON.stringify(args.options).includes('png')) return 'fixture.png'
                if (fontPaths && JSON.stringify(args.options).includes('ttf')) {
                  return fontPaths.shift() ?? null
                }
                return JSON.stringify(args.options).includes('ttf')
                  ? 'Selected.ttf'
                  : 'Synthetic.pdf'
              case 'plugin:dialog|save':
                return savePath
              case 'open_file':
                return {
                  docId: args.path === 'Second.pdf' ? '32fcae42-633a-4a2d-b7a1-846e385aaa42' : id,
                  fileName: args.path === 'Second.pdf' ? 'Second.pdf' : 'Synthetic.pdf',
                  title: 'Synthetic',
                  author: '',
                  pageCount:
                    typeof results.workflowPageCount === 'number' ? results.workflowPageCount : 1,
                  fileSize: 1234,
                  hasForms: false,
                  hasDigitalSignatures: !!results.workflowSigned && args.path !== 'Second.pdf',
                  isEncrypted: encrypted,
                  pdfVersion: '1.7',
                }
              case 'get_page_dimensions':
                if (results.workflowPageDimensions) {
                  return (results.workflowPageDimensions as Record<string, unknown>)[
                    String(args.pageIndex)
                  ]
                }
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

async function openSaveAs(page: Page) {
  await page.getByRole('button', { name: 'File', exact: true }).hover()
  await page.getByRole('button', { name: 'Save As', exact: true }).click()
}

test('requires confirmation and a separate file for a signed Save As', async ({ page }) => {
  await openSample(page, null, {
    workflowSigned: true,
    workflowSavePaths: ['Synthetic.pdf', 'signed-copy.pdf'],
    save_file: id,
  })
  await expect(
    page.getByRole('status').filter({ hasText: 'Possible digital signature' })
  ).toContainText('Keep the original')
  await openSaveAs(page)
  const confirm = page.getByRole('dialog', { name: 'Protect original PDF' })
  await expect(confirm).toContainText('signatures may be invalidated')
  await confirm.getByRole('button', { name: 'Cancel', exact: true }).click()
  expect(await calls(page, 'plugin:dialog|save')).toHaveLength(0)
  await openSaveAs(page)
  await confirm.getByRole('button', { name: 'Continue', exact: true }).click()
  await expect(page.getByText('Choose a separate file to protect the original.')).toBeVisible()
  expect(await calls(page, 'save_file')).toHaveLength(0)
  await openSaveAs(page)
  await confirm.getByRole('button', { name: 'Continue', exact: true }).click()
  await expect
    .poll(() => calls(page, 'save_file'))
    .toEqual([{ docId: id, outputPath: 'signed-copy.pdf', acknowledgeSignatureInvalidation: true }])
  await expect(
    page.getByRole('status').filter({ hasText: 'Possible digital signature' })
  ).toBeVisible()
})

test('keeps an unsigned Save As free of signature acknowledgement', async ({ page }) => {
  await openSample(page, 'ordinary-copy.pdf', { save_file: id })
  await expect(page.getByText('Possible digital signature')).toHaveCount(0)
  await openSaveAs(page)
  await expect(page.getByRole('dialog', { name: 'Protect original PDF' })).toHaveCount(0)
  await expect
    .poll(() => calls(page, 'save_file'))
    .toEqual([{ docId: id, outputPath: 'ordinary-copy.pdf' }])
})

test('reports signed copy failure without disclosing raw errors and allows retry', async ({
  page,
}) => {
  await openSample(page, 'signed-copy.pdf', {
    workflowSigned: true,
    workflowSaveOutcomes: ['reject', id],
  })
  await openSaveAs(page)
  await page
    .getByRole('dialog', { name: 'Protect original PDF' })
    .getByRole('button', { name: 'Continue' })
    .click()
  await expect(
    page.getByText('Could not save the copy. Check the source and choose a different file.')
  ).toBeVisible()
  await expect(page.getByText('Synthetic save failure')).toHaveCount(0)
  await openSaveAs(page)
  await page
    .getByRole('dialog', { name: 'Protect original PDF' })
    .getByRole('button', { name: 'Continue' })
    .click()
  await expect.poll(() => calls(page, 'save_file')).toHaveLength(2)
  expect(await calls(page, 'save_file')).toEqual([
    { docId: id, outputPath: 'signed-copy.pdf', acknowledgeSignatureInvalidation: true },
    { docId: id, outputPath: 'signed-copy.pdf', acknowledgeSignatureInvalidation: true },
  ])
})

test('rejects stale signed-save confirmation after a native open', async ({ page }) => {
  await openSample(page, 'signed-copy.pdf', { workflowSigned: true, save_file: id })
  await openSaveAs(page)
  const confirm = page.getByRole('dialog', { name: 'Protect original PDF' })
  await page.evaluate(() => {
    ;(
      window as Window & { workflowNativeEvent: (event: string, payload: string[]) => void }
    ).workflowNativeEvent('desktop-open-paths', ['Second.pdf'])
  })
  await expect
    .poll(() => calls(page, 'open_file'))
    .toContainEqual({ path: 'Second.pdf', password: null })
  await expect(page.getByRole('tab', { name: 'Second.pdf' })).toHaveAttribute(
    'aria-selected',
    'true'
  )
  await confirm.getByRole('button', { name: 'Continue', exact: true }).click()
  await expect(page.getByText('The document changed. Start again.')).toBeVisible()
  expect(await calls(page, 'plugin:dialog|save')).toHaveLength(0)
  expect(await calls(page, 'save_file')).toHaveLength(0)
  await expect(page.getByText('Possible digital signature')).toHaveCount(0)
})

test('requires confirmation before saving a reordered signed copy', async ({ page }) => {
  await openSample(page, 'reordered.pdf', {
    workflowSigned: true,
    workflowPageCount: 2,
    reorder_pages: null,
  })
  await page.getByRole('button', { name: 'Pages', exact: true }).hover()
  await page.getByRole('button', { name: 'Reorder', exact: true }).click()
  const reorder = page.getByRole('dialog', { name: 'Reorder Pages' })
  await expect(reorder).toBeVisible()
  await reorder
    .getByRole('option', { name: 'Page 1', exact: true })
    .dragTo(reorder.getByRole('option', { name: 'Page 2', exact: true }))
  await reorder.getByRole('button', { name: 'Apply — Save reordered document to file' }).click()
  const confirm = page.getByRole('dialog', { name: 'Protect original PDF' })
  await expect(confirm).toBeVisible()
  await confirm.getByRole('button', { name: 'Cancel', exact: true }).click()
  expect(await calls(page, 'plugin:dialog|save')).toHaveLength(0)
  await reorder.getByRole('button', { name: 'Apply — Save reordered document to file' }).click()
  await confirm.getByRole('button', { name: 'Continue', exact: true }).click()
  await expect
    .poll(() => calls(page, 'reorder_pages'))
    .toEqual([
      {
        docId: id,
        newOrder: [1, 0],
        outputPath: 'reordered.pdf',
        acknowledgeSignatureInvalidation: true,
      },
    ])
})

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

test('compact batch queue keeps invisible-text consent per job and retry', async ({ page }) => {
  await page.setViewportSize({ width: 800, height: 450 })
  await openSample(page, null, {
    workflowSavePaths: ['first.txt', 'second.csv'],
    workflowBatchFailure: true,
  })
  await page.getByRole('button', { name: 'Pages', exact: true }).hover()
  await page.getByRole('button', { name: 'Batch Queue', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: 'Batch queue' })
  await dialog.getByRole('button', { name: 'Text', exact: true }).click()
  const first = dialog.getByRole('checkbox', {
    name: /Include existing invisible text layers.*first\.txt/,
  })
  await expect(first).not.toBeChecked()
  await first.check()
  await dialog.getByRole('button', { name: 'Tables', exact: true }).click()
  const second = dialog.getByRole('checkbox', {
    name: /Include existing invisible text layers.*second\.csv/,
  })
  await expect(second).not.toBeChecked()
  await expect(first).toBeChecked()
  await dialog.getByRole('button', { name: 'Run Queue' }).click()
  await expect.poll(() => calls(page, 'run_batch_job')).toHaveLength(2)
  const initial = await calls(page, 'run_batch_job')
  expect(initial?.[0]).toMatchObject({
    job: { operation: { kind: 'exportText', includeHiddenText: true } },
  })
  expect((initial?.[1].job as { operation: object }).operation).not.toHaveProperty(
    'includeHiddenText'
  )
  await expect(first).not.toBeChecked()
  await expect(second).not.toBeChecked()
  await dialog.getByRole('button', { name: 'Run Queue' }).click()
  await expect.poll(() => calls(page, 'run_batch_job')).toHaveLength(4)
  const retry = await calls(page, 'run_batch_job')
  expect((retry?.[2].job as { operation: object }).operation).not.toHaveProperty(
    'includeHiddenText'
  )
  expect((retry?.[3].job as { operation: object }).operation).not.toHaveProperty(
    'includeHiddenText'
  )
})

const sourceRevision = '00000000-0000-8000-8000-000000000001'
const tablePreview = {
  sourceRevision,
  pageCount: 3,
  rows: [
    {
      page: 1,
      table: 1,
      row: 1,
      cells: ['Invoice', '00042', '1 234,50'],
      uncertain: [false, false, true],
    },
    {
      page: 3,
      table: 1,
      row: 1,
      cells: ['Total', '007', '56,20'],
      uncertain: [false, true, false],
    },
  ],
  pagesWithoutTables: [2],
}

async function openTableReview(page: Page) {
  await page.getByRole('button', { name: 'Export', exact: true }).hover()
  await page.getByRole('button', { name: 'Review tables (CSV or Excel)', exact: true }).click()
  return page.getByRole('dialog', { name: 'Review tables (CSV or Excel)' })
}

test('compact table review preserves page references and OCR consent through save', async ({
  page,
}) => {
  await page.setViewportSize({ width: 800, height: 450 })
  await openSample(page, 'reviewed.csv', {
    workflowPageCount: 3,
    inspect_ocr_availability: { ...engine, languages: ['eng', 'swe'] },
    preview_pdf_tables: tablePreview,
    save_reviewed_tables: null,
  })
  const dialog = await openTableReview(page)
  const hidden = dialog.getByRole('checkbox', {
    name: 'Include existing invisible text layers (such as OCR)',
  })
  const ocr = dialog.getByRole('checkbox', { name: 'Recognize scan pages with OCR' })
  const mixed = dialog.getByRole('checkbox', { name: 'Recognize scans on pages with text' })
  const find = dialog.getByRole('button', { name: 'Find tables' })
  const save = dialog.getByRole('button', { name: 'Save reviewed CSV' })
  await expect(save).toBeDisabled()
  await expect(hidden).not.toBeChecked()
  await expect(ocr).not.toBeChecked()
  await ocr.check()
  await expect(mixed).not.toBeChecked()
  await expect(find).toBeDisabled()
  await mixed.check()
  await dialog.getByRole('checkbox', { name: 'swe', exact: true }).check()
  await dialog.getByRole('checkbox', { name: 'eng', exact: true }).check()
  await find.click()
  await expect.poll(() => calls(page, 'preview_pdf_tables')).toHaveLength(1)
  const previewRequest = (await calls(page, 'preview_pdf_tables'))![0]
  expect(previewRequest).toMatchObject({
    docId: id,
    ocrLanguage: 'swe+eng',
    recognizeMixedPages: true,
  })
  expect(previewRequest).not.toHaveProperty('includeHiddenText')
  expect(previewRequest.jobId).toMatch(/^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/i)
  await expect(dialog.getByRole('img', { name: 'Source page' })).toBeVisible()
  await expect(dialog.getByRole('cell', { name: '00042' })).toBeVisible()
  await expect(dialog.getByRole('cell', { name: /1 234,50.*Check this cell/ })).toBeVisible()
  await expect(dialog.getByText('Pages without detected tables (1):')).toContainText('2')
  const pageNumber = dialog.locator('#review-page')
  await pageNumber.fill('3')
  await pageNumber.press('Tab')
  await expect(dialog.getByRole('cell', { name: /007.*Check this cell/ })).toBeVisible()
  await dialog.getByRole('button', { name: 'Previous Page' }).click()
  await expect(dialog.getByText('No tables found on this page.')).toBeVisible()
  await dialog.getByRole('button', { name: 'Next Page' }).click()
  await expect(dialog.getByRole('cell', { name: /007.*Check this cell/ })).toBeVisible()
  await save.click()
  await expect.poll(() => calls(page, 'save_reviewed_tables')).toHaveLength(1)
  const saved = (await calls(page, 'save_reviewed_tables'))![0]
  expect(saved).toMatchObject({
    docId: id,
    ocrLanguage: 'swe+eng',
    recognizeMixedPages: true,
    expected: tablePreview,
    outputPath: 'reviewed.csv',
  })
  expect(saved).not.toHaveProperty('includeHiddenText')
  expect(saved).not.toHaveProperty('format')
  expect(saved.jobId).toMatch(/^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/i)
  expect(saved.jobId).not.toBe(previewRequest.jobId)
  await expect(dialog.getByRole('status')).toContainText('Reviewed CSV saved.')
})

test('compact table review saves the reviewed rows as an Excel workbook', async ({ page }) => {
  await page.setViewportSize({ width: 800, height: 450 })
  await openSample(page, null, {
    workflowPageCount: 3,
    inspect_ocr_availability: engine,
    workflowSavePaths: [null, 'not-excel.csv', 'reviewed.xlsx'],
    preview_pdf_tables: tablePreview,
    save_reviewed_tables: null,
  })
  const dialog = await openTableReview(page)
  const find = dialog.getByRole('button', { name: 'Find tables' })
  const excel = dialog.getByRole('button', { name: 'Save Excel workbook' })
  const csv = dialog.getByRole('button', { name: 'Save reviewed CSV' })
  await expect(excel).toBeDisabled()
  await expect(csv).toBeDisabled()
  await find.click()
  const image = dialog.getByRole('img', { name: 'Source page' })
  await expect(image).toBeVisible()
  await dialog.getByRole('button', { name: 'Zoom In' }).click()
  await expect(dialog.getByRole('button', { name: 'Zoom Out' })).toBeVisible()
  await expect(image).toHaveClass(/zoomed/)
  await dialog.getByRole('button', { name: 'Zoom Out' }).click()
  await expect(image).not.toHaveClass(/zoomed/)
  await excel.click()
  await expect.poll(() => calls(page, 'plugin:dialog|save')).toHaveLength(1)
  await expect(excel).toBeDisabled()
  expect(await calls(page, 'save_reviewed_tables')).toHaveLength(0)
  await find.click()
  await expect(excel).toBeEnabled()
  await excel.click()
  await expect(dialog.getByRole('alert')).toContainText('Choose a new Excel workbook.')
  await expect(excel).toBeDisabled()
  expect(await calls(page, 'save_reviewed_tables')).toHaveLength(0)
  await dialog
    .getByRole('checkbox', { name: 'Include existing invisible text layers (such as OCR)' })
    .check()
  await dialog.getByRole('checkbox', { name: 'Recognize scan pages with OCR' }).check()
  await dialog.getByRole('checkbox', { name: 'Recognize scans on pages with text' }).check()
  await dialog.getByRole('checkbox', { name: 'eng', exact: true }).check()
  await find.click()
  await expect(excel).toBeEnabled()
  await excel.click()
  await expect.poll(() => calls(page, 'save_reviewed_tables')).toHaveLength(1)
  const sent = (await calls(page, 'save_reviewed_tables'))![0]
  expect(sent).toMatchObject({
    docId: id,
    outputPath: 'reviewed.xlsx',
    format: 'xlsx',
    expected: tablePreview,
    includeHiddenText: true,
    ocrLanguage: 'eng',
    recognizeMixedPages: true,
  })
  expect(sent.jobId).toMatch(/^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/i)
  await expect(dialog.getByRole('status')).toContainText('Excel workbook saved.')
  const dialogs = await calls(page, 'plugin:dialog|save')
  expect(dialogs).toHaveLength(3)
  for (const call of dialogs!)
    expect(call).toMatchObject({ options: { filters: [{ extensions: ['xlsx'] }] } })
})

test('Excel table review reports a refused save without claiming a workbook', async ({ page }) => {
  await openSample(page, 'existing.xlsx', {
    workflowPageCount: 3,
    preview_pdf_tables: tablePreview,
    workflowRejectReviewedSave: true,
  })
  const dialog = await openTableReview(page)
  await dialog.getByRole('button', { name: 'Find tables' }).click()
  await dialog.getByRole('button', { name: 'Save Excel workbook' }).click()
  await expect.poll(() => calls(page, 'save_reviewed_tables')).toHaveLength(1)
  expect((await calls(page, 'save_reviewed_tables'))![0]).toMatchObject({
    docId: id,
    outputPath: 'existing.xlsx',
    expected: tablePreview,
    format: 'xlsx',
  })
  await expect(dialog.getByRole('alert')).toContainText(
    'Could not save the workbook. Check the source and preview, then try again.'
  )
  await expect(dialog.getByText('Excel workbook saved.')).toHaveCount(0)
  await expect(dialog.getByRole('button', { name: 'Save Excel workbook' })).toBeDisabled()
})

test('empty table review cannot save a CSV', async ({ page }) => {
  await openSample(page, 'empty.csv', {
    preview_pdf_tables: { sourceRevision, pageCount: 1, rows: [], pagesWithoutTables: [1] },
  })
  const dialog = await openTableReview(page)
  await dialog.getByRole('button', { name: 'Find tables' }).click()
  await expect(dialog.getByText('No tables found on this page.')).toBeVisible()
  await expect(dialog.getByText('No tables found. No file was saved.')).toBeVisible()
  await expect(dialog.getByRole('button', { name: 'Save reviewed CSV' })).toBeDisabled()
  await expect(dialog.getByRole('button', { name: 'Save Excel workbook' })).toBeDisabled()
  expect(await calls(page, 'plugin:dialog|save')).toHaveLength(0)
  expect(await calls(page, 'save_reviewed_tables')).toHaveLength(0)
})

test('cancelled table preview resets permissions without publishing', async ({ page }) => {
  await openSample(page, null, {
    inspect_ocr_availability: engine,
    workflowPendingTablePreview: true,
  })
  const dialog = await openTableReview(page)
  const hidden = dialog.getByRole('checkbox', {
    name: 'Include existing invisible text layers (such as OCR)',
  })
  const ocr = dialog.getByRole('checkbox', { name: 'Recognize scan pages with OCR' })
  await hidden.check()
  await ocr.check()
  const mixed = dialog.getByRole('checkbox', { name: 'Recognize scans on pages with text' })
  await mixed.check()
  await dialog.getByRole('checkbox', { name: 'eng', exact: true }).check()
  await dialog.getByRole('button', { name: 'Find tables' }).click()
  await expect.poll(() => calls(page, 'preview_pdf_tables')).toHaveLength(1)
  const jobId = (await calls(page, 'preview_pdf_tables'))![0].jobId
  await dialog.getByRole('button', { name: 'Cancel', exact: true }).click()
  await expect.poll(() => calls(page, 'cancel_ocr_searchable_pdf')).toEqual([{ jobId }])
  await expect(hidden).not.toBeChecked()
  await expect(mixed).not.toBeChecked()
  await expect(dialog.getByRole('button', { name: 'Save reviewed CSV' })).toBeDisabled()
  expect(await calls(page, 'save_reviewed_tables')).toHaveLength(0)
})

test('table review refuses its source destination and canceled picker without saving', async ({
  page,
}) => {
  await openSample(page, null, {
    workflowPageCount: 3,
    workflowSavePaths: ['Synthetic.pdf', null],
    preview_pdf_tables: tablePreview,
  })
  const dialog = await openTableReview(page)
  const find = dialog.getByRole('button', { name: 'Find tables' })
  const save = dialog.getByRole('button', { name: 'Save reviewed CSV' })
  await find.click()
  await expect(save).toBeEnabled()
  await save.click()
  await expect(dialog.getByRole('alert')).toBeVisible()
  await expect(save).toBeDisabled()
  expect(await calls(page, 'save_reviewed_tables')).toHaveLength(0)
  await find.click()
  await expect(save).toBeEnabled()
  await save.click()
  await expect.poll(() => calls(page, 'plugin:dialog|save')).toHaveLength(2)
  await expect(save).toBeDisabled()
  expect(await calls(page, 'save_reviewed_tables')).toHaveLength(0)
})

test('table review does not claim success when an existing output is refused', async ({ page }) => {
  await openSample(page, 'existing.csv', {
    workflowPageCount: 3,
    preview_pdf_tables: tablePreview,
    workflowRejectReviewedSave: true,
  })
  const dialog = await openTableReview(page)
  await dialog.getByRole('button', { name: 'Find tables' }).click()
  await dialog.getByRole('button', { name: 'Save reviewed CSV' }).click()
  await expect.poll(() => calls(page, 'save_reviewed_tables')).toHaveLength(1)
  await expect(dialog.getByRole('alert')).toContainText(
    'Could not save the CSV. Check the source and preview, then try again.'
  )
  await expect(dialog.getByText('Reviewed CSV saved.')).toHaveCount(0)
  await expect(dialog.getByRole('button', { name: 'Save reviewed CSV' })).toBeDisabled()
})

test('table review never saves a stale document after switching during the picker', async ({
  page,
}) => {
  await openSample(page, null, {
    workflowPageCount: 3,
    workflowPendingSave: true,
    preview_pdf_tables: tablePreview,
  })
  const dialog = await openTableReview(page)
  await dialog.getByRole('button', { name: 'Find tables' }).click()
  const save = dialog.getByRole('button', { name: 'Save reviewed CSV' })
  await expect(save).toBeEnabled()
  await save.click()
  await expect.poll(() => calls(page, 'plugin:dialog|save')).toHaveLength(1)
  await page.evaluate(() => {
    ;(
      window as Window & { workflowNativeEvent: (event: string, payload: string[]) => void }
    ).workflowNativeEvent('desktop-open-paths', ['Second.pdf'])
  })
  await expect(dialog).toHaveCount(0)
  await expect(page.getByText('The document changed. Open table review again.')).toBeVisible()
  await page.evaluate(() => {
    ;(window as Window & { workflowFinishSave: (path: string) => void }).workflowFinishSave(
      'stale.csv'
    )
  })
  expect(await calls(page, 'save_reviewed_tables')).toHaveLength(0)
})

test('table review resets the row slice and scroll when navigating pages', async ({ page }) => {
  await page.setViewportSize({ width: 800, height: 450 })
  const rows = Array.from({ length: 51 }, (_, index) => ({
    page: 1,
    table: 1,
    row: index + 1,
    cells: [`Item ${index + 1}`, String(index + 1)],
    uncertain: [false, false],
  }))
  rows.push({ page: 2, table: 1, row: 1, cells: ['Second page', '52'], uncertain: [false, false] })
  await openSample(page, null, {
    workflowPageCount: 2,
    preview_pdf_tables: { sourceRevision, pageCount: 2, rows, pagesWithoutTables: [] },
  })
  const dialog = await openTableReview(page)
  await dialog.getByRole('button', { name: 'Find tables' }).click()
  const pane = dialog.getByRole('region', { name: 'Extracted table rows' })
  await expect(pane.getByText('Rows 1–50 of 51')).toBeVisible()
  await expect(pane.getByRole('cell', { name: 'Item 1', exact: true })).toBeVisible()
  await expect(pane.getByRole('cell', { name: 'Item 51', exact: true })).toHaveCount(0)
  await pane.evaluate(node => {
    node.scrollTop = node.scrollHeight
  })
  await expect.poll(() => pane.evaluate(node => node.scrollTop)).toBeGreaterThan(0)
  await pane.getByRole('button', { name: 'Next rows' }).click()
  await expect(pane.getByText('Rows 51–51 of 51')).toBeVisible()
  await expect(pane.getByRole('cell', { name: 'Item 51', exact: true })).toBeVisible()
  await expect.poll(() => pane.evaluate(node => node.scrollTop)).toBe(0)
  await dialog.getByRole('button', { name: 'Next Page' }).click()
  await expect(pane.getByRole('cell', { name: 'Second page' })).toBeVisible()
  await dialog.getByRole('button', { name: 'Previous Page' }).click()
  await expect(pane.getByText('Rows 1–50 of 51')).toBeVisible()
  await expect(pane.getByRole('cell', { name: 'Item 1', exact: true })).toBeVisible()
  await expect(pane.getByRole('cell', { name: 'Item 51', exact: true })).toHaveCount(0)
  await expect.poll(() => pane.evaluate(node => node.scrollTop)).toBe(0)
})

test('compact CSV batch reports table gaps without truncation', async ({ page }) => {
  await page.setViewportSize({ width: 800, height: 450 })
  const message =
    'Exported 4 best-effort table row(s) from 5 page(s). No tables found on pages 2, 4, 5.'
  await openSample(page, 'tables.csv', { workflowBatchMessage: message })
  await page.getByRole('button', { name: 'Pages', exact: true }).hover()
  await page.getByRole('button', { name: 'Batch Queue', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: 'Batch queue' })
  await dialog.getByRole('button', { name: 'Tables', exact: true }).click()
  await dialog.getByRole('button', { name: 'Run Queue' }).click()
  const feedback = dialog.locator('.job-list li small').filter({ hasText: message })
  await expect(feedback).toHaveText(message)
  await feedback.scrollIntoViewIfNeeded()
  await expect(feedback).toBeInViewport()
  const layout = await feedback.evaluate(element => {
    const style = getComputedStyle(element)
    return {
      clippedX: element.scrollWidth > element.clientWidth,
      clippedY: element.scrollHeight > element.clientHeight,
      whiteSpace: style.whiteSpace,
      lineClamp: style.getPropertyValue('-webkit-line-clamp'),
    }
  })
  expect(layout).toEqual({
    clippedX: false,
    clippedY: false,
    whiteSpace: 'normal',
    lineClamp: 'none',
  })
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
  expect((await calls(page, 'export_ocr_searchable_pdf'))?.[0]).not.toHaveProperty('mixedPages')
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
  await dialog.getByRole('checkbox', { name: 'Recognize scans on pages with text' }).check()
  await expect(page.getByText('No new text was found.')).toHaveCount(0)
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

// Visible dimensions of an asymmetric cropped page at 0, 90, 180 and 270 degrees.
// This fixture verifies the UI contract; native tests verify the actual transforms.
const insertionPages = [
  { width: 160, height: 95 },
  { width: 95, height: 160 },
  { width: 160, height: 95 },
  { width: 95, height: 160 },
]

for (const [pageIndex, geometry] of insertionPages.entries()) {
  test(`inserts a text box in visible coordinates on rotated page ${pageIndex + 1}`, async ({
    page,
  }) => {
    const outputPath = 'text-copy.pdf'
    await page.setViewportSize({ width: 800, height: 500 })
    await openSample(page, outputPath, {
      workflowPageCount: insertionPages.length,
      workflowPageDimensions: Object.fromEntries(
        insertionPages.map((size, index) => [index, size])
      ),
      apply_direct_content_edits: {
        outputPath,
        addedContentObjectCount: 1,
        addedLinkAnnotationCount: 0,
        deletedLinkAnnotationCount: 0,
        unsupportedDeletionCount: 0,
        warnings: [],
      },
    })
    const pageInput = page.getByRole('textbox', { name: 'Page', exact: true })
    await pageInput.fill(String(pageIndex + 1))
    await pageInput.press('Enter')
    await expect(
      page.locator(`.page-wrapper[data-page-index="${pageIndex}"] .page-image`)
    ).toBeVisible()
    const dialog = await openEditor(page, 'Text box')
    await expect(dialog).toContainText(
      `Page ${pageIndex + 1} · ${geometry.width} × ${geometry.height} pt`
    )
    await dialog.getByLabel('Text', { exact: true }).fill('Note')
    const x = dialog.getByLabel('X', { exact: true })
    const y = dialog.getByLabel('Y', { exact: true })
    const width = dialog.getByLabel('Width', { exact: true })
    const height = dialog.getByLabel('Height', { exact: true })
    const save = dialog.getByRole('button', { name: 'Save copy' })
    await width.fill('60')
    await height.fill('25')
    await x.fill(String(geometry.width - 5))
    await expect(save).toBeDisabled()
    await expect(dialog.getByRole('alert')).toContainText(
      'Keep the whole box inside the visible page'
    )
    await x.fill('31.5')
    await y.fill(String(geometry.height - 5))
    await expect(save).toBeDisabled()
    await y.fill('47')
    await expect(save).toBeEnabled()
    await save.click()
    await expect
      .poll(() => calls(page, 'apply_direct_content_edits'))
      .toEqual([
        {
          docId: id,
          outputPath,
          linkDeletions: [],
          additions: [
            {
              kind: 'textBox',
              pageIndex,
              bounds: { x: 31.5, y: 47, width: 60, height: 25 },
              text: 'Note',
              style: { fontSize: 14, color: '#111111' },
            },
          ],
        },
      ])
    await expect(page.getByText('Edited PDF copy saved.', { exact: true })).toBeVisible()
  })
}

test('saves an insertion to its original document before a queued native open', async ({
  page,
}) => {
  const outputPath = 'text-copy.pdf'
  await openSample(page, outputPath, {
    workflowPageCount: insertionPages.length,
    workflowPageDimensions: Object.fromEntries(insertionPages.map((size, index) => [index, size])),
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
  await dialog.getByLabel('Text', { exact: true }).fill('Original document')
  await page.evaluate(() => {
    ;(
      window as Window & { workflowNativeEvent: (event: string, payload: string[]) => void }
    ).workflowNativeEvent('desktop-open-paths', ['Second.pdf'])
  })
  expect((await calls(page, 'open_file'))?.some(call => call.path === 'Second.pdf')).toBe(false)
  await dialog.getByRole('button', { name: 'Save copy' }).click()
  await expect
    .poll(() => calls(page, 'apply_direct_content_edits'))
    .toMatchObject([
      { docId: id, outputPath, additions: [{ pageIndex: 0, text: 'Original document' }] },
    ])
  await expect
    .poll(() => calls(page, 'open_file'))
    .toContainEqual({ path: 'Second.pdf', password: null })
  await expect(page.getByRole('tab', { name: 'Second.pdf' })).toHaveAttribute(
    'aria-selected',
    'true'
  )
})

const largeInsertionPages = [
  { width: 480, height: 720 },
  { width: 720, height: 480 },
  { width: 480, height: 720 },
  { width: 720, height: 480 },
]

const immediateInsertions = [
  {
    label: 'Rectangle',
    pageIndex: 0,
    addition: {
      kind: 'shape',
      bounds: { x: 72, y: 144, width: 180, height: 96 },
      shape: 'rectangle',
      strokeColor: '#1d4ed8',
      fillColor: '#dbeafe',
      lineWidth: 2,
    },
  },
  {
    label: 'Oval',
    pageIndex: 1,
    addition: {
      kind: 'shape',
      bounds: { x: 72, y: 144, width: 180, height: 96 },
      shape: 'ellipse',
      strokeColor: '#1d4ed8',
      fillColor: '#dbeafe',
      lineWidth: 2,
    },
  },
  {
    label: 'Line',
    pageIndex: 2,
    addition: {
      kind: 'shape',
      bounds: { x: 72, y: 144, width: 180, height: 72 },
      shape: 'line',
      strokeColor: '#1d4ed8',
      fillColor: null,
      lineWidth: 2,
    },
  },
  {
    label: 'Link',
    pageIndex: 3,
    addition: {
      kind: 'link',
      bounds: { x: 72, y: 72, width: 240, height: 36 },
      url: 'https://example.test/guide',
    },
  },
  {
    label: 'Image',
    pageIndex: 1,
    addition: {
      kind: 'image',
      bounds: { x: 72, y: 72, width: 180, height: 120 },
      imageData: null,
      imagePath: 'fixture.png',
      altText: 'fixture',
    },
  },
]

for (const { label, pageIndex, addition } of immediateInsertions) {
  for (const [sizeName, dimensions] of [
    ['large', largeInsertionPages],
    ['small', insertionPages],
  ] as const) {
    test(`positions ${label} on a ${sizeName} visible page ${pageIndex + 1}`, async ({ page }) => {
      const outputPath = 'insert-copy.pdf'
      await page.setViewportSize({ width: 800, height: 500 })
      await openSample(page, outputPath, {
        workflowPageCount: dimensions.length,
        workflowPageDimensions: Object.fromEntries(dimensions.map((size, index) => [index, size])),
        apply_direct_content_edits: {
          outputPath,
          addedContentObjectCount: label === 'Link' ? 0 : 1,
          addedLinkAnnotationCount: label === 'Link' ? 1 : 0,
          deletedLinkAnnotationCount: 0,
          unsupportedDeletionCount: 0,
          warnings: [],
        },
      })
      const pageInput = page.getByRole('textbox', { name: 'Page', exact: true })
      await pageInput.fill(String(pageIndex + 1))
      await pageInput.press('Enter')
      await expect(
        page.locator(`.page-wrapper[data-page-index="${pageIndex}"] .page-image`)
      ).toBeVisible()
      const dialog = await openEditor(page, label)
      const geometry = dimensions[pageIndex]
      await expect(dialog).toContainText(
        `Page ${pageIndex + 1} · ${geometry.width} × ${geometry.height} pt`
      )
      if (label === 'Link') await dialog.getByLabel('Link URL').fill('https://example.test/guide')
      if (label === 'Image') {
        await dialog.getByRole('button', { name: /choose image/i }).click()
        await expect(dialog.getByText('fixture.png')).toBeVisible()
      }
      const x = dialog.getByLabel('X', { exact: true })
      const y = dialog.getByLabel('Y', { exact: true })
      const width = dialog.getByLabel('Width', { exact: true })
      const height = dialog.getByLabel('Height', { exact: true })
      const initial = await Promise.all(
        [x, y, width, height].map(async field => Number(await field.inputValue()))
      )
      expect(initial[0]).toBeGreaterThanOrEqual(0)
      expect(initial[1]).toBeGreaterThanOrEqual(0)
      expect(initial[2]).toBeGreaterThan(0)
      expect(initial[3]).toBeGreaterThan(0)
      expect(initial[0] + initial[2]).toBeLessThanOrEqual(geometry.width)
      expect(initial[1] + initial[3]).toBeLessThanOrEqual(geometry.height)
      if (sizeName === 'large') expect(initial).toEqual(Object.values(addition.bounds))
      await width.fill('40')
      await height.fill('30')
      await x.fill(String(geometry.width - 5))
      const save = dialog.getByRole('button', { name: 'Save copy' })
      await expect(save).toBeDisabled()
      await x.fill('30')
      await y.fill('20')
      await expect(save).toBeEnabled()
      await save.click()
      await expect
        .poll(() => calls(page, 'apply_direct_content_edits'))
        .toEqual([
          {
            docId: id,
            outputPath,
            additions: [
              { ...addition, pageIndex, bounds: { x: 30, y: 20, width: 40, height: 30 } },
            ],
            linkDeletions: [],
          },
        ])
    })
  }
}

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

const secondPageInfo = {
  ...objectInfo,
  pageIndex: 1,
  objects: objectInfo.objects.map(object => ({
    ...object,
    pageIndex: 1,
    ...('objectId' in object ? { objectId: `${object.objectId}-2` } : {}),
  })),
}

function objectFixture(outputPath = 'edited.pdf') {
  return {
    workflowPageCount: 2,
    workflowPageObjects: { 0: objectInfo, 1: secondPageInfo },
    apply_direct_object_edits: { outputPath, supported: true, reason: '' },
  }
}

for (const action of ['transform', 'delete', 'replace']) {
  test(`saves one supported page object with ${action}`, async ({ page }) => {
    const outputPath = 'edited.pdf'
    const replace = action === 'replace'
    await openSample(page, outputPath, objectFixture(outputPath))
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
      .poll(() => calls(page, 'apply_direct_object_edits'))
      .toEqual([
        {
          docId: id,
          outputPath,
          edits: [
            replace
              ? {
                  pageIndex: 0,
                  objectId: 'text-run',
                  action,
                  searchText: 'Old label',
                  replacementText: 'Revised',
                }
              : action === 'delete'
                ? { pageIndex: 0, objectId: 'picture', action }
                : {
                    pageIndex: 0,
                    objectId: 'picture',
                    action,
                    bounds: { ...box, x: 64, width: 92 },
                  },
          ],
        },
      ])
    expect(await calls(page, 'replace_direct_text')).toHaveLength(0)
    expect(await calls(page, 'edit_direct_page_object')).toHaveLength(0)
    await expect(page.getByText('Edited PDF copy saved.', { exact: true })).toBeVisible()
  })
}

test('saves one atomic copy with queued edits on two pages and the current draft', async ({
  page,
}) => {
  const outputPath = 'edited.pdf'
  await page.setViewportSize({ width: 800, height: 500 })
  await openSample(page, outputPath, objectFixture(outputPath))
  const dialog = await openEditor(page, 'Inspect objects')
  const object = dialog.getByLabel('Object', { exact: true })
  const action = dialog.getByLabel('Action', { exact: true })
  const add = dialog.getByRole('button', { name: 'Add change' })
  await object.selectOption('1')
  await action.selectOption('delete')
  await add.click()
  await expect(dialog.getByRole('heading', { name: 'Pending changes: 1' })).toBeVisible()
  await dialog.getByLabel('Page', { exact: true }).fill('2')
  await dialog.getByLabel('Page', { exact: true }).press('Tab')
  await expect
    .poll(() => calls(page, 'inspect_direct_page_objects'))
    .toMatchObject([
      { docId: id, pageIndex: 0 },
      { docId: id, pageIndex: 1 },
    ])
  await object.selectOption('0')
  await action.selectOption('replace')
  await dialog.getByLabel('Replacement text').fill('Revised on page two')
  await add.click()
  await expect(dialog.getByRole('heading', { name: 'Pending changes: 2' })).toBeVisible()
  await dialog.getByRole('button', { name: 'Undo change', exact: true }).click()
  await expect(dialog.getByRole('heading', { name: 'Pending changes: 1' })).toBeVisible()
  await dialog.getByRole('button', { name: 'Redo change', exact: true }).click()
  await expect(dialog.getByRole('heading', { name: 'Pending changes: 2' })).toBeVisible()
  await dialog.getByRole('button', { name: 'Undo change', exact: true }).click()
  await object.selectOption('1')
  await dialog.getByLabel('X', { exact: true }).fill('64')
  await add.click()
  await expect(dialog.getByRole('button', { name: 'Redo change', exact: true })).toBeDisabled()
  await object.selectOption('0')
  await action.selectOption('replace')
  await dialog.getByLabel('Replacement text').fill('Final unqueued draft')
  await dialog.getByRole('button', { name: 'Save copy' }).click()
  await expect
    .poll(() => calls(page, 'apply_direct_object_edits'))
    .toEqual([
      {
        docId: id,
        outputPath,
        edits: [
          { pageIndex: 0, objectId: 'picture', action: 'delete' },
          { pageIndex: 1, objectId: 'picture-2', action: 'transform', bounds: { ...box, x: 64 } },
          {
            pageIndex: 1,
            objectId: 'text-run-2',
            action: 'replace',
            searchText: 'Old label',
            replacementText: 'Final unqueued draft',
          },
        ],
      },
    ])
  await expect(dialog).toHaveCount(0)
})

test('replaces the pending change for the same object and retains it after canceled and failed saves', async ({
  page,
}) => {
  const outputPath = 'edited.pdf'
  await openSample(page, outputPath, {
    ...objectFixture(outputPath),
    workflowSavePaths: [null, 'attempt.pdf', 'failed.pdf', outputPath],
    workflowEditOutcomes: [
      { outputPath: null, supported: false, reason: 'Synthetic rejection' },
      'reject',
      { outputPath, supported: true, reason: '' },
    ],
  })
  const dialog = await openEditor(page, 'Inspect objects')
  await dialog.getByLabel('Object', { exact: true }).selectOption('1')
  await dialog.getByLabel('X', { exact: true }).fill('64')
  await dialog.getByRole('button', { name: 'Add change' }).click()
  await dialog.getByLabel('X', { exact: true }).fill('72')
  await dialog.getByRole('button', { name: 'Update change' }).click()
  await expect(dialog.getByRole('heading', { name: 'Pending changes: 1' })).toBeVisible()

  await dialog.getByRole('button', { name: 'Cancel', exact: true }).click()
  const confirmation = dialog.getByRole('alertdialog')
  await expect(confirmation).toBeVisible()
  await confirmation.getByRole('button', { name: 'Keep editing' }).click()
  await expect(confirmation).toHaveCount(0)
  const save = dialog.getByRole('button', { name: 'Save copy' })
  await save.click()
  await expect(dialog.getByRole('heading', { name: 'Pending changes: 1' })).toBeVisible()
  expect(await calls(page, 'apply_direct_object_edits')).toHaveLength(0)
  await save.click()
  await expect(dialog.getByText('Synthetic rejection')).toBeVisible()
  await expect(dialog.getByRole('heading', { name: 'Pending changes: 1' })).toBeVisible()
  await save.click()
  await expect(dialog.getByRole('alert')).toBeVisible()
  await expect(dialog.getByRole('heading', { name: 'Pending changes: 1' })).toBeVisible()
  await save.click()
  const edit = { pageIndex: 0, objectId: 'picture', action: 'transform', bounds: { ...box, x: 72 } }
  await expect
    .poll(() => calls(page, 'apply_direct_object_edits'))
    .toEqual([
      { docId: id, outputPath: 'attempt.pdf', edits: [edit] },
      { docId: id, outputPath: 'failed.pdf', edits: [edit] },
      { docId: id, outputPath, edits: [edit] },
    ])
  await expect(dialog).toHaveCount(0)
})

test('native close asks before discarding pending object edits', async ({ page }) => {
  await openSample(page, 'edited.pdf', objectFixture())
  const dialog = await openEditor(page, 'Inspect objects')
  await dialog.getByLabel('Object', { exact: true }).selectOption('1')
  await dialog.getByLabel('Action', { exact: true }).selectOption('delete')
  await dialog.getByRole('button', { name: 'Add change' }).click()
  await page.evaluate(() => {
    ;(window as Window & { workflowNativeEvent: (event: string) => void }).workflowNativeEvent(
      'desktop-close-requested'
    )
  })
  await expect(dialog.getByRole('alertdialog')).toBeVisible()
  await expect
    .poll(() => calls(page, 'plugin:event|emit'))
    .toContainEqual(expect.objectContaining({ event: 'desktop-close-cancelled' }))
  expect(await calls(page, 'plugin:event|emit')).not.toContainEqual(
    expect.objectContaining({ event: 'desktop-close-confirmed' })
  )
  expect(await calls(page, 'close_document')).toHaveLength(0)
  await dialog.getByRole('alertdialog').getByRole('button', { name: 'Keep editing' }).click()
  await expect(dialog.getByRole('heading', { name: 'Pending changes: 1' })).toBeVisible()
})

test('native open waits for the editor so its pending changes are not lost', async ({ page }) => {
  await openSample(page, 'edited.pdf', objectFixture())
  const dialog = await openEditor(page, 'Inspect objects')
  await dialog.getByLabel('Object', { exact: true }).selectOption('1')
  await dialog.getByLabel('Action', { exact: true }).selectOption('delete')
  await dialog.getByRole('button', { name: 'Add change' }).click()
  await page.evaluate(() => {
    ;(
      window as Window & { workflowNativeEvent: (event: string, payload: string[]) => void }
    ).workflowNativeEvent('desktop-open-paths', ['Second.pdf'])
  })
  expect((await calls(page, 'open_file'))?.some(call => call.path === 'Second.pdf')).toBe(false)
  await expect(dialog.getByRole('heading', { name: 'Pending changes: 1' })).toBeVisible()
  await dialog.getByRole('button', { name: 'Cancel', exact: true }).click()
  await dialog.getByRole('alertdialog').getByRole('button', { name: 'Discard changes' }).click()
  await expect(dialog).toHaveCount(0)
  await expect
    .poll(() => calls(page, 'open_file'))
    .toContainEqual({ path: 'Second.pdf', password: null })
})

async function openWordExport(page: Page) {
  await page.getByRole('button', { name: 'Export', exact: true }).hover()
  await page.getByRole('button', { name: 'Word document (.docx)', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: 'Word document (.docx)' })
  await expect(dialog).toBeVisible()
  await expect(dialog).toContainText(
    'For simple pages with upright visible left-to-right text, including rotated pages, it tries two-column order (left column first), editable tables and isolated pictures.'
  )
  await expect(dialog).toContainText(
    'Sideways text and uncertain layouts use paragraphs. Some pictures are skipped. Layouts may change.'
  )
  await expect(dialog).toContainText(
    'Invisible text layers are skipped by default. Optional OCR can recognize scan pages. Review the result.'
  )
  return dialog
}

async function expectFocusedWordStatus(region: Locator) {
  await expect(region).toBeFocused()
  await expect
    .poll(() =>
      region.evaluate(node => {
        const rect = node.getBoundingClientRect()
        const body = node.closest('.modal-body')!.getBoundingClientRect()
        return (
          rect.top >= Math.max(0, body.top) && rect.bottom <= Math.min(innerHeight, body.bottom)
        )
      })
    )
    .toBe(true)
}

test('Swedish Word export keeps privacy and OCR languages explicit at compact size', async ({
  page,
}) => {
  await page.setViewportSize({ width: 800, height: 450 })
  await openSample(page, 'svenska.docx', {
    inspect_ocr_availability: { ...engine, languages: ['eng', 'swe'] },
    export_pdf_to_docx: {
      supported: true,
      outputPath: 'svenska.docx',
      reason: '',
      pageCount: 1,
      pagesWithoutText: 0,
      pictureCount: 0,
      ocrPageCount: 1,
    },
  })
  await page.locator('.language-select').selectOption({ label: 'Svenska' })
  await expect(page.locator('html')).toHaveAttribute('lang', 'sv')
  await page.getByRole('button', { name: 'Exportera', exact: true }).hover()
  await page.getByRole('button', { name: 'Word-dokument (.docx)', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: 'Word-dokument (.docx)' })
  const hidden = dialog.getByRole('checkbox', {
    name: 'Inkludera befintliga osynliga textlager (till exempel OCR-text)',
  })
  await expect(hidden).not.toBeChecked()
  await expect(hidden).toHaveAccessibleDescription(
    'Osynliga textlager kan avslöja känsligt innehåll som inte syns på sidan. Granska Word-kopian innan du delar den. Annat dolt innehåll kan ändå följa med i exporten.'
  )
  const ocr = dialog.getByRole('checkbox', { name: 'Läs text på skannade sidor med OCR' })
  await expect(ocr).not.toBeChecked()
  await ocr.check()
  const save = dialog.getByRole('button', { name: 'Spara Word-kopia' })
  await expect(save).toBeDisabled()
  await expect(dialog.getByText('Välj huvudspråket först.')).toBeVisible()
  await dialog.getByRole('checkbox', { name: 'eng', exact: true }).check()
  await dialog.getByRole('checkbox', { name: 'swe', exact: true }).check()
  await expect(dialog.getByText('eng + swe', { exact: true })).toBeVisible()
  await save.click()
  await expect.poll(() => calls(page, 'export_pdf_to_docx')).toHaveLength(1)
  const sent = (await calls(page, 'export_pdf_to_docx'))![0]
  expect(sent).toMatchObject({ docId: id, outputPath: 'svenska.docx', ocrLanguage: 'eng+swe' })
  expect(sent).not.toHaveProperty('includeHiddenText')
  expect(sent.jobId).toMatch(/^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/i)
  const result = dialog.getByRole('status')
  await expect(result).toContainText('Word-kopian har sparats.')
  await expectFocusedWordStatus(result)
  await expect(result).toContainText('Sidor där OCR hittade ny text: 1.')
})

test('exports a selectable-text PDF to a Word copy', async ({ page }) => {
  const outputPath = 'editable.docx'
  await openSample(page, outputPath, {
    workflowPageCount: 2,
    export_pdf_to_docx: {
      supported: true,
      outputPath,
      reason: '',
      pageCount: 2,
      pagesWithoutText: 0,
      pictureCount: 2,
      ocrPageCount: 0,
    },
  })
  const dialog = await openWordExport(page)
  await expect(
    dialog.getByRole('checkbox', { name: 'Include existing invisible text layers (such as OCR)' })
  ).not.toBeChecked()
  await dialog.getByRole('button', { name: 'Save Word copy' }).click()
  await expect.poll(() => calls(page, 'export_pdf_to_docx')).toEqual([{ docId: id, outputPath }])
  await expect(dialog.getByRole('status')).toContainText('Word copy saved.')
  await expect(dialog).toContainText('Pictures included: 2.')
  await dialog.getByRole('button', { name: 'Close', exact: true }).click()
  await expect(dialog).toHaveCount(0)
  await expect
    .poll(() => calls(page, 'plugin:dialog|save'))
    .toMatchObject([{ options: { filters: [{ extensions: ['docx'] }] } }])
})

test('compact scan-to-Word preserves language priority and resets consent after cancel', async ({
  page,
}) => {
  await page.setViewportSize({ width: 800, height: 450 })
  await openSample(page, null, {
    workflowPageCount: 2,
    workflowSavePaths: ['canceled.docx', 'recognized.docx'],
    inspect_ocr_availability: { ...engine, languages: ['eng', 'swe'] },
    workflowDocxOutcomes: [
      'pending',
      {
        supported: true,
        outputPath: 'recognized.docx',
        reason: '',
        pageCount: 2,
        pagesWithoutText: 0,
        pictureCount: 0,
        ocrPageCount: 2,
      },
    ],
  })
  const dialog = await openWordExport(page)
  const hidden = dialog.getByRole('checkbox', {
    name: 'Include existing invisible text layers (such as OCR)',
  })
  const ocr = dialog.getByRole('checkbox', { name: 'Recognize scan pages with OCR' })
  await expect(ocr).not.toBeChecked()
  const mixed = dialog.getByRole('checkbox', { name: 'Recognize scans on pages with text' })
  await expect(mixed).toHaveCount(0)
  await hidden.check()
  await ocr.check()
  await expect(mixed).not.toBeChecked()
  await expect(mixed).toHaveAccessibleDescription(
    'Existing text is masked only during recognition. Nearby words may be missed. Review the result.'
  )
  await mixed.check()
  await dialog.getByRole('checkbox', { name: 'swe', exact: true }).check()
  await dialog.getByRole('checkbox', { name: 'eng', exact: true }).check()
  await expect(dialog.getByText('swe + eng', { exact: true })).toBeVisible()
  await dialog.getByRole('button', { name: 'Save Word copy' }).click()
  await expect.poll(() => calls(page, 'export_pdf_to_docx')).toHaveLength(1)
  const first = (await calls(page, 'export_pdf_to_docx'))![0]
  expect(first).toMatchObject({
    docId: id,
    outputPath: 'canceled.docx',
    includeHiddenText: true,
    recognizeMixedPages: true,
    ocrLanguage: 'swe+eng',
  })
  expect(first.jobId).toMatch(/^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/i)
  await page.evaluate(jobId => {
    const emit = (window as Window & { workflowEmitOcrProgress: (payload: unknown) => void })
      .workflowEmitOcrProgress
    emit({ jobId, completedPages: 1, totalPages: 2 })
    emit({ jobId: 'stale', completedPages: 2, totalPages: 2 })
  }, first.jobId)
  const progressRegion = dialog.getByRole('status').filter({ hasText: 'Processing pages.' })
  await expect(progressRegion).toContainText('1 / 2')
  await expectFocusedWordStatus(progressRegion)
  await expect(dialog.getByText('2 / 2', { exact: true })).toHaveCount(0)
  await dialog.getByRole('button', { name: 'Cancel', exact: true }).click()
  await expect
    .poll(() => calls(page, 'cancel_ocr_searchable_pdf'))
    .toEqual([{ jobId: first.jobId }])
  await expect(dialog.getByRole('alert')).toContainText('Word export canceled. No copy was saved.')
  await expect(hidden).not.toBeChecked()
  await expect(mixed).not.toBeChecked()
  await expect(dialog.getByText('swe + eng', { exact: true })).toBeVisible()
  await dialog.getByRole('button', { name: 'Save Word copy' }).click()
  await expect.poll(() => calls(page, 'export_pdf_to_docx')).toHaveLength(2)
  const retry = (await calls(page, 'export_pdf_to_docx'))![1]
  expect(retry).toMatchObject({ docId: id, outputPath: 'recognized.docx', ocrLanguage: 'swe+eng' })
  expect(retry).not.toHaveProperty('includeHiddenText')
  expect(retry).not.toHaveProperty('recognizeMixedPages')
  expect(retry.jobId).not.toBe(first.jobId)
  const completion = dialog.getByRole('status').filter({ hasText: 'Word copy saved.' })
  await expect(completion).toContainText('Pages with newly recognized text: 2.')
  await expectFocusedWordStatus(completion)
  await dialog.getByRole('button', { name: 'Close', exact: true }).click()
  const reopened = await openWordExport(page)
  await expect(
    reopened.getByRole('checkbox', { name: 'Recognize scan pages with OCR' })
  ).not.toBeChecked()
  await expect(
    reopened.getByRole('checkbox', { name: 'Include existing invisible text layers (such as OCR)' })
  ).not.toBeChecked()
})

test('mixed-page Word OCR is independent and requires fresh selection after cancellation', async ({
  page,
}) => {
  await page.setViewportSize({ width: 800, height: 450 })
  await openSample(page, null, {
    workflowSavePaths: [null, 'mixed.docx'],
    inspect_ocr_availability: engine,
    export_pdf_to_docx: {
      supported: true,
      outputPath: 'mixed.docx',
      reason: '',
      pageCount: 1,
      pagesWithoutText: 0,
      pictureCount: 0,
      ocrPageCount: 1,
    },
  })
  const dialog = await openWordExport(page)
  const ocr = dialog.getByRole('checkbox', { name: 'Recognize scan pages with OCR' })
  const mixed = dialog.getByRole('checkbox', { name: 'Recognize scans on pages with text' })
  const hidden = dialog.getByRole('checkbox', {
    name: 'Include existing invisible text layers (such as OCR)',
  })
  await ocr.check()
  await mixed.check()
  await ocr.uncheck()
  await expect(mixed).toHaveCount(0)
  await ocr.check()
  await expect(mixed).not.toBeChecked()
  await dialog.getByRole('checkbox', { name: 'eng', exact: true }).check()
  await mixed.check()
  await expect(hidden).not.toBeChecked()
  await dialog.getByRole('button', { name: 'Save Word copy' }).click()
  await expect.poll(() => calls(page, 'plugin:dialog|save')).toHaveLength(1)
  await expect(mixed).not.toBeChecked()
  expect(await calls(page, 'export_pdf_to_docx')).toHaveLength(0)
  await mixed.check()
  await dialog.getByRole('button', { name: 'Save Word copy' }).click()
  await expect.poll(() => calls(page, 'export_pdf_to_docx')).toHaveLength(1)
  const sent = (await calls(page, 'export_pdf_to_docx'))![0]
  expect(sent).toMatchObject({
    docId: id,
    outputPath: 'mixed.docx',
    ocrLanguage: 'eng',
    recognizeMixedPages: true,
  })
  expect(sent).not.toHaveProperty('includeHiddenText')
  await expect(dialog.getByRole('status').filter({ hasText: 'Word copy saved.' })).toContainText(
    'Pages with newly recognized text: 1.'
  )
  await dialog.getByRole('button', { name: 'Close', exact: true }).click()
  const reopened = await openWordExport(page)
  await expect(
    reopened.getByRole('checkbox', { name: 'Recognize scan pages with OCR' })
  ).not.toBeChecked()
  await expect(
    reopened.getByRole('checkbox', { name: 'Recognize scans on pages with text' })
  ).toHaveCount(0)
})

test('Word OCR requires a fresh installed language after an unavailable error', async ({
  page,
}) => {
  await openSample(page, 'unavailable.docx', {
    inspect_ocr_availability: { ...engine, languages: ['eng', 'swe'] },
    workflowDocxOutcomes: ['unavailable'],
  })
  const dialog = await openWordExport(page)
  const save = dialog.getByRole('button', { name: 'Save Word copy' })
  await dialog.getByRole('checkbox', { name: 'Recognize scan pages with OCR' }).check()
  await expect(save).toBeDisabled()
  await dialog.getByRole('checkbox', { name: 'swe', exact: true }).check()
  await save.click()
  await expect(
    dialog.getByRole('alert').filter({ hasText: 'The selected OCR languages are unavailable.' })
  ).toContainText('Check installed languages and try again.')
  await expect(save).toBeDisabled()
  await expect(dialog.getByRole('checkbox', { name: 'swe', exact: true })).not.toBeChecked()
  expect(await calls(page, 'export_pdf_to_docx')).toHaveLength(1)
  await expect(dialog.getByText('Word copy saved.')).toHaveCount(0)
})

test('Word OCR reports when no eligible scan text is recognized', async ({ page }) => {
  await openSample(page, 'empty.docx', {
    workflowPageCount: 2,
    inspect_ocr_availability: engine,
    export_pdf_to_docx: {
      supported: false,
      outputPath: null,
      reason: 'No selectable text.',
      pageCount: 2,
      pagesWithoutText: 2,
      pictureCount: 0,
      ocrPageCount: 0,
    },
  })
  const dialog = await openWordExport(page)
  await dialog.getByRole('checkbox', { name: 'Recognize scan pages with OCR' }).check()
  await dialog.getByRole('checkbox', { name: 'eng', exact: true }).check()
  await dialog.getByRole('button', { name: 'Save Word copy' }).click()
  await expect(dialog.getByRole('alert')).toContainText(
    'No exportable text was found. OCR found no new text in the areas it checked.'
  )
  await expect(dialog.getByText('Word copy saved.')).toHaveCount(0)
})

test('warns when a Word copy omits textless pages', async ({ page }) => {
  const outputPath = 'mixed.docx'
  await openSample(page, outputPath, {
    workflowPageCount: 3,
    export_pdf_to_docx: {
      supported: true,
      outputPath,
      reason: '',
      pageCount: 3,
      pagesWithoutText: 1,
      pictureCount: 0,
      ocrPageCount: 0,
    },
  })
  const dialog = await openWordExport(page)
  await dialog.getByRole('button', { name: 'Save Word copy' }).click()
  await expect(dialog.getByRole('status')).toContainText('Word copy saved.')
  await expect(dialog).toContainText('Pictures included: 0.')
  await expect(dialog.getByRole('alert')).toContainText('Pages without exported text: 1.')
  await expect(dialog.getByRole('alert')).toContainText('Some pages may need OCR')
  await expect(dialog.getByRole('button', { name: 'Save Word copy' })).toHaveCount(0)
  await dialog.getByRole('button', { name: 'Close', exact: true }).click()
  await expect(dialog).toHaveCount(0)
})

test('only includes existing hidden text after explicit opt-in and resets on reopen', async ({
  page,
}) => {
  const outputPath = 'with-hidden.docx'
  await openSample(page, outputPath, {
    export_pdf_to_docx: {
      supported: true,
      outputPath,
      reason: '',
      pageCount: 1,
      pagesWithoutText: 0,
      pictureCount: 0,
      ocrPageCount: 0,
    },
  })
  const dialog = await openWordExport(page)
  const option = dialog.getByRole('checkbox', {
    name: 'Include existing invisible text layers (such as OCR)',
  })
  await expect(option).not.toBeChecked()
  await expect(option).toHaveAccessibleDescription(
    'Invisible text layers may reveal private content not visible on the page. Review the Word copy before sharing. Other hidden content may still be exported.'
  )
  await option.check()
  await dialog.getByRole('button', { name: 'Save Word copy' }).click()
  await expect
    .poll(() => calls(page, 'export_pdf_to_docx'))
    .toEqual([{ docId: id, outputPath, includeHiddenText: true }])
  await expect(dialog.getByRole('status')).toContainText('Word copy saved.')
  await dialog.getByRole('button', { name: 'Close', exact: true }).click()
  const reopened = await openWordExport(page)
  await expect(
    reopened.getByRole('checkbox', { name: 'Include existing invisible text layers (such as OCR)' })
  ).not.toBeChecked()
})

test('resets the hidden-text opt-in after cancel and a failed Word export', async ({ page }) => {
  await openSample(page, null, {
    workflowSavePaths: [null, 'attempt.docx', 'success.docx'],
    workflowDocxOutcomes: [
      'reject',
      {
        supported: true,
        outputPath: 'success.docx',
        reason: '',
        pageCount: 1,
        pagesWithoutText: 0,
        pictureCount: 0,
        ocrPageCount: 0,
      },
    ],
  })
  const dialog = await openWordExport(page)
  const option = dialog.getByRole('checkbox', {
    name: 'Include existing invisible text layers (such as OCR)',
  })
  const save = dialog.getByRole('button', { name: 'Save Word copy' })
  await option.check()
  await save.click()
  await expect(option).not.toBeChecked()
  expect(await calls(page, 'export_pdf_to_docx')).toHaveLength(0)
  await option.check()
  await save.click()
  await expect(dialog.getByRole('alert')).toContainText('Could not save the Word copy.')
  await expect(option).not.toBeChecked()
  await option.check()
  await save.click()
  await expect
    .poll(() => calls(page, 'export_pdf_to_docx'))
    .toEqual([
      { docId: id, outputPath: 'attempt.docx', includeHiddenText: true },
      { docId: id, outputPath: 'success.docx', includeHiddenText: true },
    ])
  await expect(dialog.getByRole('status')).toContainText('Word copy saved.')
})

test('explains no visible text and offers an explicit hidden-layer retry', async ({ page }) => {
  const noText = {
    supported: false,
    outputPath: null,
    reason: 'No selectable text.',
    pageCount: 2,
    pagesWithoutText: 2,
    pictureCount: 0,
    ocrPageCount: 0,
  }
  await openSample(page, null, {
    workflowPageCount: 2,
    workflowSavePaths: ['visible.docx', 'hidden.docx'],
    workflowDocxOutcomes: [noText, noText],
  })
  const dialog = await openWordExport(page)
  const save = dialog.getByRole('button', { name: 'Save Word copy' })
  const option = dialog.getByRole('checkbox', {
    name: 'Include existing invisible text layers (such as OCR)',
  })
  await save.click()
  await expect(dialog.getByRole('alert')).toContainText(
    'No exportable text was found. Include an existing invisible text layer or select OCR for scan pages and try again.'
  )
  await option.check()
  await expect(dialog.getByRole('alert')).toHaveCount(0)
  await save.click()
  await expect(dialog.getByRole('alert')).toContainText(
    'No exportable text was found. Select OCR for scan pages and try again.'
  )
  await expect(option).not.toBeChecked()
  expect(await calls(page, 'export_pdf_to_docx')).toEqual([
    { docId: id, outputPath: 'visible.docx' },
    { docId: id, outputPath: 'hidden.docx', includeHiddenText: true },
  ])
  await expect(page.getByText('Word copy saved.', { exact: true })).toHaveCount(0)
})

test('reports a scanned PDF as unsupported without claiming a saved copy', async ({ page }) => {
  await openSample(page, 'scan.docx', {
    workflowPageCount: 2,
    export_pdf_to_docx: {
      supported: false,
      outputPath: null,
      reason: 'No selectable text.',
      pageCount: 2,
      pagesWithoutText: 2,
      pictureCount: 0,
      ocrPageCount: 0,
    },
  })
  const dialog = await openWordExport(page)
  await dialog.getByRole('button', { name: 'Save Word copy' }).click()
  await expect(dialog.getByRole('alert')).toContainText(/OCR|text/i)
  await expect(page.getByText('Word copy saved.', { exact: true })).toHaveCount(0)
})

test('a canceled, invalid or failed Word save does not claim success and can be retried', async ({
  page,
}) => {
  await page.setViewportSize({ width: 800, height: 400 })
  const outputPath = 'saved.docx'
  await openSample(page, outputPath, {
    workflowSavePaths: [null, 'not-a-word-file.txt', 'failed.docx', 'invalid.docx', outputPath],
    workflowDocxOutcomes: [
      'reject',
      {
        supported: true,
        outputPath: 'invalid.docx',
        reason: '',
        pageCount: 1,
        pagesWithoutText: 0,
        pictureCount: -1,
        ocrPageCount: 0,
      },
      {
        supported: true,
        outputPath,
        reason: '',
        pageCount: 1,
        pagesWithoutText: 0,
        pictureCount: 0,
        ocrPageCount: 0,
      },
    ],
  })
  const dialog = await openWordExport(page)
  const save = dialog.getByRole('button', { name: 'Save Word copy' })
  await save.click()
  await expect(dialog).toBeVisible()
  expect(await calls(page, 'export_pdf_to_docx')).toHaveLength(0)
  await save.click()
  await expect(dialog.getByRole('alert')).toContainText('Choose a new .docx file.')
  expect(await calls(page, 'export_pdf_to_docx')).toHaveLength(0)
  await save.click()
  await expect(dialog.getByRole('alert')).toContainText('Could not save the Word copy.')
  await expect(dialog.getByRole('alert')).toBeFocused()
  await expect
    .poll(() =>
      dialog.getByRole('alert').evaluate(node => {
        const alert = node.getBoundingClientRect()
        const body = node.closest('.modal-body')!.getBoundingClientRect()
        return alert.top >= body.top && alert.bottom <= body.bottom
      })
    )
    .toBe(true)
  await expect(page.getByText('Word copy saved.', { exact: true })).toHaveCount(0)
  await save.click()
  await expect(dialog.getByRole('alert')).toContainText(
    'Could not confirm whether a copy was saved. Check the destination before trying again.'
  )
  await expect(dialog.getByRole('alert')).toBeFocused()
  await expect(dialog.getByRole('status')).toHaveCount(0)
  await save.click()
  await expect
    .poll(() => calls(page, 'export_pdf_to_docx'))
    .toEqual([
      { docId: id, outputPath: 'failed.docx' },
      { docId: id, outputPath: 'invalid.docx' },
      { docId: id, outputPath },
    ])
  await expect(page.getByText('Word copy saved.', { exact: true })).toBeVisible()
})

test('does not export a stale document after switching tabs while the Word picker is open', async ({
  page,
}) => {
  await openSample(page, null, { workflowPendingSave: true })
  const dialog = await openWordExport(page)
  const option = dialog.getByRole('checkbox', {
    name: 'Include existing invisible text layers (such as OCR)',
  })
  await option.check()
  await dialog.getByRole('button', { name: 'Save Word copy' }).click()
  await expect.poll(() => calls(page, 'plugin:dialog|save')).toHaveLength(1)
  await expect(option).toBeDisabled()
  await page.evaluate(() => {
    ;(
      window as Window & { workflowNativeEvent: (event: string, payload: string[]) => void }
    ).workflowNativeEvent('desktop-open-paths', ['Second.pdf'])
  })
  await expect(dialog).toHaveCount(0)
  await expect(page.getByText('The document changed. Open Word export again.')).toBeVisible()
  await page.evaluate(() => {
    ;(window as Window & { workflowFinishSave: (path: string) => void }).workflowFinishSave(
      'stale.docx'
    )
  })
  await expect(page.getByRole('tab', { name: 'Second.pdf' })).toHaveAttribute(
    'aria-selected',
    'true'
  )
  expect(await calls(page, 'export_pdf_to_docx')).toHaveLength(0)
})

async function openSignatureCheck(page: Page) {
  await page.getByRole('button', { name: 'Protect', exact: true }).hover()
  await page.getByRole('button', { name: 'Check digital PDF signatures', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: 'Check digital PDF signatures' })
  await expect(dialog).toBeVisible()
  return dialog
}

test('reports signature integrity, later changes, certificate dates and trust independently', async ({
  page,
}) => {
  await page.setViewportSize({ width: 800, height: 500 })
  await openSample(page, null, {
    inspect_pdf_signatures: {
      status: 'checked',
      signatures: [
        {
          integrity: 'valid',
          coverage: 'earlierRevision',
          certificate: 'expired',
          trust: 'untrusted',
        },
        {
          integrity: 'invalid',
          coverage: 'entireFile',
          certificate: 'notYetValid',
          trust: 'notChecked',
        },
        {
          integrity: 'unsupported',
          coverage: 'unknown',
          certificate: 'unknown',
          trust: 'notChecked',
        },
        { integrity: 'valid', coverage: 'entireFile', certificate: 'current', trust: 'pinned' },
      ],
    },
  })
  const dialog = await openSignatureCheck(page)
  await expect.poll(() => calls(page, 'inspect_pdf_signatures')).toEqual([{ docId: id }])
  await expect(dialog).toContainText('It does not verify identity, revocation or timestamps.')
  const cards = dialog.locator('ol.results > li')
  await expect(cards).toHaveCount(4)
  await expect(cards.nth(0)).toContainText('Signature 1')
  await expect(cards.nth(0)).toContainText('Valid for the signed revision')
  await expect(cards.nth(0).getByRole('alert')).toHaveText('The PDF changed after this signature.')
  await expect(cards.nth(0)).toContainText('Earlier revision')
  await expect(cards.nth(0)).toContainText('Expired')
  await expect(cards.nth(0)).toContainText('Does not match the local certificate pin')
  await expect(cards.nth(1)).toContainText('Invalid')
  await expect(cards.nth(1)).toContainText('Entire saved file')
  await expect(cards.nth(1)).toContainText('Not yet valid')
  await expect(cards.nth(1)).toContainText('Not checked')
  await expect(cards.nth(2)).toContainText('Unsupported')
  await expect(cards.nth(2)).toContainText('Not checked')
  await expect(cards.nth(3)).toContainText('Matches a local certificate pin')
  await expect(cards.nth(2)).toContainText('Unknown')
})

for (const [status, message] of [
  ['unsigned', 'No signed fields found in the saved PDF.'],
  ['unsupported', 'Cannot check this PDF or signature format.'],
  ['unavailable', 'Signature checker unavailable.'],
  ['failed', 'Could not check the digital signatures.'],
] as const) {
  test(`reports ${status} signature inspection without a validity claim`, async ({ page }) => {
    await openSample(page, null, { inspect_pdf_signatures: { status, signatures: [] } })
    const dialog = await openSignatureCheck(page)
    await expect(dialog).toContainText(message)
    await expect(dialog.getByText('Valid for the signed revision')).toHaveCount(0)
    await expect.poll(() => calls(page, 'inspect_pdf_signatures')).toEqual([{ docId: id }])
  })
}

test('treats malformed signature results as a generic failure', async ({ page }) => {
  await openSample(page, null, {
    inspect_pdf_signatures: {
      status: 'checked',
      signatures: [
        {
          integrity: 'valid',
          coverage: 'entireFile',
          certificate: 'current',
          trust: 'pinned',
          extra: 'private-marker',
        },
      ],
    },
  })
  const dialog = await openSignatureCheck(page)
  await expect(dialog.getByRole('alert')).toHaveText('Could not check the digital signatures.')
  await expect(dialog).not.toContainText('private-marker')
  await expect(dialog.getByText('Valid for the signed revision')).toHaveCount(0)
})

test('rejects a signature result that falsely associates unsupported integrity with a pin', async ({
  page,
}) => {
  await openSample(page, null, {
    inspect_pdf_signatures: {
      status: 'checked',
      signatures: [
        {
          integrity: 'unsupported',
          coverage: 'entireFile',
          certificate: 'unknown',
          trust: 'pinned',
        },
      ],
    },
  })
  const dialog = await openSignatureCheck(page)
  await expect(dialog.getByRole('alert')).toHaveText('Could not check the digital signatures.')
  await expect(dialog.getByText('Matches a local certificate pin')).toHaveCount(0)
})

test('discards a signature inspection if the source tab changes', async ({ page }) => {
  await openSample(page, null, { workflowPendingSignatureCheck: true })
  const dialog = await openSignatureCheck(page)
  await expect(dialog.getByRole('status')).toContainText('Checking signatures')
  await expect.poll(() => calls(page, 'inspect_pdf_signatures')).toEqual([{ docId: id }])
  await page.evaluate(() => {
    ;(
      window as Window & { workflowNativeEvent: (event: string, payload: string[]) => void }
    ).workflowNativeEvent('desktop-open-paths', ['Second.pdf'])
  })
  await expect(dialog).toHaveCount(0)
  await expect(
    page.getByText('The document changed. Open the signature check again.')
  ).toBeVisible()
  await page.evaluate(() => {
    ;(
      window as Window & { workflowFinishSignatureCheck: (result: unknown) => void }
    ).workflowFinishSignatureCheck({
      status: 'checked',
      signatures: [
        { integrity: 'valid', coverage: 'entireFile', certificate: 'current', trust: 'pinned' },
      ],
    })
  })
  await expect(page.getByRole('tab', { name: 'Second.pdf' })).toHaveAttribute(
    'aria-selected',
    'true'
  )
  await expect(page.getByText('Valid for the signed revision')).toHaveCount(0)
})

async function openPdfa(page: Page) {
  await page.getByRole('button', { name: 'Export', exact: true }).hover()
  await page.getByRole('button', { name: 'Check PDF/A-2b', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: 'Check PDF/A-2b' })
  await expect(dialog).toBeVisible()
  await expect(dialog).toContainText('Unsaved changes are not included.')
  return dialog
}

const pdfaCompliant = { status: 'compliant', findings: [], outputPath: null, pageCount: 2 }
const pdfaNonCompliant = {
  status: 'nonCompliant',
  findings: ['6.1.3-1', '6.2.4-2'],
  outputPath: null,
  pageCount: 2,
}

test('reports a compliant saved PDF without offering an image-only export', async ({ page }) => {
  await openSample(page, null, { workflowPageCount: 2, check_pdfa: pdfaCompliant })
  const dialog = await openPdfa(page)
  await expect(dialog.getByRole('status')).toContainText('PDF/A-2b compliant.')
  await expect.poll(() => calls(page, 'check_pdfa')).toEqual([{ docId: id }])
  await expect(dialog.getByRole('button', { name: 'Create image-only copy' })).toHaveCount(0)
  expect(await calls(page, 'export_pdfa')).toHaveLength(0)
})

test('reports validator unavailability without claiming compliance or writing a copy', async ({
  page,
}) => {
  await openSample(page, null, {
    check_pdfa: { status: 'unavailable', findings: [], outputPath: null, pageCount: 0 },
  })
  const dialog = await openPdfa(page)
  await expect(dialog.getByRole('status')).toContainText('Validator unavailable.')
  await expect(dialog.getByRole('button', { name: 'Create image-only copy' })).toHaveCount(0)
  expect(await calls(page, 'export_pdfa')).toHaveLength(0)
})

test('requires explicit image-only consent and saves only a validated PDF/A copy', async ({
  page,
}) => {
  const outputPath = 'archive.pdf'
  await openSample(page, outputPath, {
    workflowPageCount: 2,
    check_pdfa: pdfaNonCompliant,
    export_pdfa: { ...pdfaCompliant, outputPath },
  })
  const dialog = await openPdfa(page)
  await expect(dialog.getByRole('status')).toContainText('Not compliant')
  await expect(dialog.getByText('6.1.3-1', { exact: true })).toBeVisible()
  await expect(dialog.getByText('6.2.4-2', { exact: true })).toBeVisible()
  await expect(dialog).toContainText(
    'Searchable text, links, forms and accessibility will be lost.'
  )
  const create = dialog.getByRole('button', { name: 'Create image-only copy' })
  await expect(create).toBeDisabled()
  expect(await calls(page, 'export_pdfa')).toHaveLength(0)
  await dialog.getByLabel('I understand this copy will contain only images.').check()
  await create.click()
  await expect.poll(() => calls(page, 'export_pdfa')).toEqual([{ docId: id, outputPath }])
  await expect(dialog.getByRole('status').last()).toContainText(
    'PDF/A-2b copy saved after independent validation.'
  )
})

test('canceled and failed PDF/A exports never report a saved copy and can be retried', async ({
  page,
}) => {
  await openSample(page, null, {
    workflowPageCount: 2,
    check_pdfa: pdfaNonCompliant,
    workflowSavePaths: [null, 'attempt.pdf', 'next.pdf'],
    workflowPdfaOutcomes: [
      { status: 'nonCompliant', findings: ['6.1.3-1'], outputPath: null, pageCount: 2 },
      { status: 'failed', findings: [], outputPath: null, pageCount: 0 },
    ],
  })
  const dialog = await openPdfa(page)
  await dialog.getByLabel('I understand this copy will contain only images.').check()
  const create = dialog.getByRole('button', { name: 'Create image-only copy' })
  await create.click()
  expect(await calls(page, 'export_pdfa')).toHaveLength(0)
  await create.click()
  await expect(dialog.getByRole('alert')).toContainText('No copy was saved.')
  await expect(dialog.getByRole('alert')).toContainText('6.1.3-1')
  await create.click()
  await expect(dialog.getByRole('alert')).toContainText('No copy was saved.')
  await expect(dialog.getByText('PDF/A-2b copy saved after independent validation.')).toHaveCount(0)
  await expect
    .poll(() => calls(page, 'export_pdfa'))
    .toEqual([
      { docId: id, outputPath: 'attempt.pdf' },
      { docId: id, outputPath: 'next.pdf' },
    ])
})

test('rejects malformed PDF/A results instead of showing compliance', async ({ page }) => {
  await openSample(page, null, {
    workflowPageCount: 2,
    check_pdfa: { ...pdfaCompliant, findings: ['6.1.3-1'] },
  })
  const dialog = await openPdfa(page)
  await expect(dialog.getByRole('status')).toContainText(
    'PDF/A-2b validation or conversion failed.'
  )
  await expect(dialog.getByText('PDF/A-2b compliant.')).toHaveCount(0)
  expect(await calls(page, 'export_pdfa')).toHaveLength(0)
})

test('ignores a stale PDF/A check when the source document changes', async ({ page }) => {
  await openSample(page, null, { workflowPageCount: 2, workflowPendingPdfaCheck: true })
  const dialog = await openPdfa(page)
  await expect.poll(() => calls(page, 'check_pdfa')).toEqual([{ docId: id }])
  await page.evaluate(() => {
    ;(
      window as Window & { workflowNativeEvent: (event: string, payload: string[]) => void }
    ).workflowNativeEvent('desktop-open-paths', ['Second.pdf'])
  })
  await expect(dialog).toHaveCount(0)
  await expect(page.getByText('The document changed. Open the PDF/A-2b check again.')).toBeVisible()
  await page.evaluate(result => {
    ;(
      window as Window & { workflowFinishPdfaCheck: (result: unknown) => void }
    ).workflowFinishPdfaCheck(result)
  }, pdfaCompliant)
  await expect(page.getByRole('tab', { name: 'Second.pdf' })).toHaveAttribute(
    'aria-selected',
    'true'
  )
  expect(await calls(page, 'export_pdfa')).toHaveLength(0)
})

test('does not export PDF/A after the source changes while the save picker is open', async ({
  page,
}) => {
  await openSample(page, null, {
    workflowPageCount: 2,
    check_pdfa: pdfaNonCompliant,
    inspect_ocr_availability: engine,
    workflowPendingSave: true,
  })
  const dialog = await openPdfa(page)
  await dialog.getByRole('radio', { name: 'Make searchable with OCR' }).check()
  await dialog.getByRole('checkbox', { name: 'eng', exact: true }).check()
  await dialog
    .getByRole('checkbox', {
      name: 'I understand the pages will be images and OCR text may be inaccurate.',
    })
    .check()
  await dialog.getByRole('button', { name: 'Create searchable PDF/A copy' }).click()
  await expect.poll(() => calls(page, 'plugin:dialog|save')).toHaveLength(1)
  await page.evaluate(() => {
    ;(
      window as Window & { workflowNativeEvent: (event: string, payload: string[]) => void }
    ).workflowNativeEvent('desktop-open-paths', ['Second.pdf'])
  })
  await expect(dialog).toHaveCount(0)
  await page.evaluate(() => {
    ;(window as Window & { workflowFinishSave: (path: string) => void }).workflowFinishSave(
      'stale.pdf'
    )
  })
  await expect(page.getByRole('tab', { name: 'Second.pdf' })).toHaveAttribute(
    'aria-selected',
    'true'
  )
  expect(await calls(page, 'export_pdfa')).toHaveLength(0)
  await expect(page.getByText('PDF/A-2b copy saved after independent validation.')).toHaveCount(0)
})

test('opt-in processes mixed-content pages only when explicitly selected', async ({ page }) => {
  const outputPath = 'searchable.pdf'
  await page.setViewportSize({ width: 800, height: 500 })
  await openSample(page, outputPath, {
    inspect_ocr_availability: engine,
    export_ocr_searchable_pdf: { outputPath, supported: true, reason: 'Text added.' },
  })
  const dialog = await openOcrDialog(page)
  const mixed = dialog.getByRole('checkbox', { name: 'Recognize scans on pages with text' })
  await expect(mixed).toHaveAccessibleDescription(
    'Existing text is masked only during recognition. Nearby words may be missed. Review the result.'
  )
  await expect(mixed).not.toBeChecked()
  await mixed.focus()
  await mixed.press('Space')
  await expect(mixed).toBeChecked()
  await dialog.getByRole('textbox', { name: /pages/i }).fill('1')
  await dialog.getByRole('button', { name: 'Save copy' }).click()
  await expect
    .poll(() => calls(page, 'export_ocr_searchable_pdf'))
    .toMatchObject([{ docId: id, outputPath, pageIndices: [0], mixedPages: true }])
  await expect(page.getByText('Searchable PDF saved.', { exact: true })).toBeVisible()
  const reopened = await openOcrDialog(page)
  await expect(
    reopened.getByRole('checkbox', { name: 'Recognize scans on pages with text' })
  ).not.toBeChecked()
})

test('canceling mixed-page OCR preserves no output and resets the opt-in on reopen', async ({
  page,
}) => {
  await openSample(page, 'searchable.pdf', {
    inspect_ocr_availability: engine,
    export_ocr_searchable_pdf: 'pending',
  })
  const dialog = await openOcrDialog(page)
  await dialog.getByRole('checkbox', { name: 'Recognize scans on pages with text' }).check()
  await dialog.getByRole('button', { name: 'Save copy' }).click()
  await expect(dialog.getByText('4 / 12', { exact: true })).toBeVisible()
  await expect(
    dialog.getByRole('checkbox', { name: 'Recognize scans on pages with text' })
  ).toBeDisabled()
  const request = (await calls(page, 'export_ocr_searchable_pdf'))?.[0]
  expect(request).toMatchObject({ docId: id, mixedPages: true })
  await dialog.getByRole('button', { name: 'Cancel' }).click()
  await expect(dialog).toHaveCount(0)
  expect(await calls(page, 'cancel_ocr_searchable_pdf')).toEqual([{ jobId: request?.jobId }])
  await expect(page.getByText('Searchable PDF saved.', { exact: true })).toHaveCount(0)
  const reopened = await openOcrDialog(page)
  await expect(
    reopened.getByRole('checkbox', { name: 'Recognize scans on pages with text' })
  ).not.toBeChecked()
})

test('canceling the save picker keeps mixed-page OCR idle and reopening resets the option', async ({
  page,
}) => {
  await openSample(page, null, { inspect_ocr_availability: engine })
  const dialog = await openOcrDialog(page)
  await dialog.getByRole('checkbox', { name: 'Recognize scans on pages with text' }).check()
  await dialog.getByRole('button', { name: 'Save copy' }).click()
  await expect.poll(() => calls(page, 'plugin:dialog|save')).toHaveLength(1)
  await expect(
    dialog.getByRole('checkbox', { name: 'Recognize scans on pages with text' })
  ).toBeChecked()
  expect(await calls(page, 'export_ocr_searchable_pdf')).toHaveLength(0)
  await dialog.getByRole('button', { name: 'Cancel' }).click()
  const reopened = await openOcrDialog(page)
  await expect(
    reopened.getByRole('checkbox', { name: 'Recognize scans on pages with text' })
  ).not.toBeChecked()
})

test('requires renewed consent for a searchable PDF/A copy and recovers from OCR failures', async ({
  page,
}) => {
  const outputPath = 'searchable.pdf'
  await page.setViewportSize({ width: 800, height: 500 })
  await openSample(page, null, {
    workflowPageCount: 2,
    check_pdfa: pdfaNonCompliant,
    inspect_ocr_availability: { ...engine, languages: ['eng', 'swe'] },
    workflowSavePaths: [null, 'no-text.pdf', 'no-ocr.pdf', outputPath],
    workflowPdfaOutcomes: [
      { status: 'noText', findings: [], outputPath: null, pageCount: 2 },
      { status: 'ocrUnavailable', findings: [], outputPath: null, pageCount: 2 },
      { ...pdfaCompliant, outputPath },
    ],
  })
  const dialog = await openPdfa(page)
  const searchable = dialog.getByRole('radio', { name: 'Make searchable with OCR' })
  await expect(searchable).not.toBeChecked()
  await expect(searchable).toHaveAccessibleDescription(
    'Uses installed languages. No downloads. OCR reads only visible text in the page images. It can miss or misread words. Review the result.'
  )
  await dialog
    .getByRole('checkbox', { name: 'I understand this copy will contain only images.' })
    .check()
  await searchable.focus()
  await searchable.press('Space')
  await expect(searchable).toBeChecked()
  const consent = dialog.getByRole('checkbox', {
    name: 'I understand the pages will be images and OCR text may be inaccurate.',
  })
  const create = dialog.getByRole('button', { name: 'Create searchable PDF/A copy' })
  await expect(consent).not.toBeChecked()
  await expect(create).toBeDisabled()
  await expect(dialog.getByText('Select the primary language first.')).toBeVisible()
  await dialog.getByRole('checkbox', { name: 'swe', exact: true }).check()
  await consent.check()
  const english = dialog.getByRole('checkbox', { name: 'eng', exact: true })
  const swedish = dialog.getByRole('checkbox', { name: 'swe', exact: true })
  await english.check()
  await expect(consent).not.toBeChecked()
  await expect(dialog.getByText('swe + eng', { exact: true })).toBeVisible()
  await consent.check()
  await swedish.uncheck()
  await expect(consent).not.toBeChecked()
  await expect(dialog.getByRole('status').filter({ hasText: 'Selected languages:' })).toHaveText(
    'Selected languages: eng'
  )
  await swedish.check()
  await expect(dialog.getByText('eng + swe', { exact: true })).toBeVisible()
  await consent.check()
  await english.uncheck()
  await expect(consent).not.toBeChecked()
  await english.check()
  await expect(dialog.getByText('swe + eng', { exact: true })).toBeVisible()
  await consent.check()
  await dialog.getByRole('radio', { name: 'Image-only copy' }).check()
  await expect(
    dialog.getByRole('checkbox', { name: 'I understand this copy will contain only images.' })
  ).not.toBeChecked()
  await searchable.check()
  await expect(dialog.getByRole('checkbox', { name: 'eng', exact: true })).toBeChecked()
  await expect(consent).not.toBeChecked()
  await consent.check()
  await create.click()
  expect(await calls(page, 'export_pdfa')).toHaveLength(0)
  await expect(consent).toBeChecked()
  await create.click()
  await expect(dialog.getByRole('alert')).toContainText('No text was recognized.')
  await expect(dialog.getByRole('alert')).toContainText('No copy was saved.')
  await expect(dialog.getByRole('alert')).toBeInViewport()
  await create.click()
  await expect(dialog.getByRole('alert')).toContainText(
    'The OCR engine or selected languages are unavailable.'
  )
  await expect(dialog.getByRole('alert')).toContainText('No copy was saved.')
  await expect(dialog.getByRole('alert')).toBeInViewport()
  await expect(dialog.getByText('PDF/A-2b copy saved after independent validation.')).toHaveCount(0)
  await expect(dialog.getByRole('checkbox', { name: 'eng', exact: true })).toBeChecked()
  await expect(consent).not.toBeChecked()
  await consent.check()
  await create.click()
  await expect
    .poll(() => calls(page, 'export_pdfa'))
    .toEqual([
      { docId: id, outputPath: 'no-text.pdf', searchable: true, language: 'swe+eng' },
      { docId: id, outputPath: 'no-ocr.pdf', searchable: true, language: 'swe+eng' },
      { docId: id, outputPath, searchable: true, language: 'swe+eng' },
    ])
  await expect(dialog.getByRole('status')).toContainText(
    'PDF/A-2b copy saved after independent validation.'
  )
})

test('adds a searchable validated copy from an already compliant image-only PDF', async ({
  page,
}) => {
  const outputPath = 'searchable.pdf'
  await openSample(page, outputPath, {
    workflowPageCount: 2,
    check_pdfa: pdfaCompliant,
    inspect_ocr_availability: engine,
    export_pdfa: { ...pdfaCompliant, outputPath },
  })
  const dialog = await openPdfa(page)
  await expect(dialog.getByRole('status')).toContainText('PDF/A-2b compliant.')
  const searchable = dialog.getByRole('radio', { name: 'Make searchable with OCR' })
  await expect(searchable).not.toBeChecked()
  await expect(dialog.getByRole('button', { name: 'Create image-only copy' })).toHaveCount(0)
  await expect(
    dialog.getByRole('checkbox', {
      name: 'I understand the pages will be images and OCR text may be inaccurate.',
    })
  ).toHaveCount(0)
  await searchable.check()
  const consent = dialog.getByRole('checkbox', {
    name: 'I understand the pages will be images and OCR text may be inaccurate.',
  })
  const create = dialog.getByRole('button', { name: 'Create searchable PDF/A copy' })
  await expect(consent).not.toBeChecked()
  await expect(create).toBeDisabled()
  await dialog.getByRole('checkbox', { name: 'eng', exact: true }).check()
  await consent.check()
  await create.click()
  await expect
    .poll(() => calls(page, 'export_pdfa'))
    .toEqual([{ docId: id, outputPath, searchable: true, language: 'eng' }])
  await expect(dialog.getByRole('status')).toContainText(
    'PDF/A-2b copy saved after independent validation.'
  )
})

test('does not export searchable PDF/A without an installed OCR language', async ({ page }) => {
  await openSample(page, 'archive.pdf', {
    workflowPageCount: 2,
    check_pdfa: pdfaNonCompliant,
    inspect_ocr_availability: { ...engine, languages: [] },
  })
  const dialog = await openPdfa(page)
  await dialog.getByRole('radio', { name: 'Make searchable with OCR' }).check()
  await expect(
    dialog.getByText('Install a Tesseract language pack to recognize text.')
  ).toBeVisible()
  const create = dialog.getByRole('button', { name: 'Create searchable PDF/A copy' })
  await expect(create).toBeDisabled()
  expect(await calls(page, 'plugin:dialog|save')).toHaveLength(0)
  expect(await calls(page, 'export_pdfa')).toHaveLength(0)
})

test('removing a selected OCR pack clears selection and renewed consent', async ({ page }) => {
  await openSample(page, 'archive.pdf', {
    workflowPageCount: 2,
    check_pdfa: pdfaNonCompliant,
    workflowOcrAvailabilityOutcomes: [
      { ...engine, languages: ['eng', 'swe'] },
      { ...engine, languages: ['eng'] },
    ],
  })
  const dialog = await openPdfa(page)
  await dialog.getByRole('radio', { name: 'Make searchable with OCR' }).check()
  await dialog.getByRole('checkbox', { name: 'swe', exact: true }).check()
  const consent = dialog.getByRole('checkbox', {
    name: 'I understand the pages will be images and OCR text may be inaccurate.',
  })
  await consent.check()
  await dialog.getByRole('button', { name: 'Check installed languages' }).click()
  await expect(
    dialog.getByText('A selected language is no longer installed. Select languages again.')
  ).toBeVisible()
  await expect(dialog.getByRole('checkbox', { name: 'eng', exact: true })).not.toBeChecked()
  await expect(consent).not.toBeChecked()
  await expect(dialog.getByRole('button', { name: 'Create searchable PDF/A copy' })).toBeDisabled()
  expect(await calls(page, 'export_pdfa')).toHaveLength(0)
})

test('reports OCR discovery failure without creating an archival copy', async ({ page }) => {
  await openSample(page, 'archive.pdf', {
    workflowPageCount: 2,
    check_pdfa: pdfaNonCompliant,
    workflowOcrAvailabilityOutcomes: ['reject'],
  })
  const dialog = await openPdfa(page)
  await dialog.getByRole('radio', { name: 'Make searchable with OCR' }).check()
  await expect(dialog.getByRole('alert')).toContainText(
    'The OCR engine or selected languages are unavailable.'
  )
  await expect(dialog.getByRole('button', { name: 'Create searchable PDF/A copy' })).toBeDisabled()
  expect(await calls(page, 'export_pdfa')).toHaveLength(0)
})

test('discards delayed OCR language discovery after the source tab changes', async ({ page }) => {
  await openSample(page, 'archive.pdf', {
    workflowPageCount: 2,
    check_pdfa: pdfaNonCompliant,
    workflowPendingOcrAvailability: true,
  })
  const dialog = await openPdfa(page)
  await dialog.getByRole('radio', { name: 'Make searchable with OCR' }).check()
  await expect.poll(() => calls(page, 'inspect_ocr_availability')).toHaveLength(1)
  await expect(dialog.getByRole('button', { name: 'Create searchable PDF/A copy' })).toBeDisabled()
  await page.evaluate(() => {
    ;(
      window as Window & { workflowNativeEvent: (event: string, payload: string[]) => void }
    ).workflowNativeEvent('desktop-open-paths', ['Second.pdf'])
  })
  await expect(dialog).toHaveCount(0)
  await page.evaluate(result => {
    ;(
      window as Window & { workflowFinishOcrAvailability: (result: unknown) => void }
    ).workflowFinishOcrAvailability(result)
  }, engine)
  await expect(page.getByRole('tab', { name: 'Second.pdf' })).toHaveAttribute(
    'aria-selected',
    'true'
  )
  expect(await calls(page, 'export_pdfa')).toHaveLength(0)
})

test('preserves original text only after explicit selection and consent on a compliant source', async ({
  page,
}) => {
  const outputPath = 'preserved.pdf'
  await openSample(page, outputPath, {
    workflowPageCount: 2,
    check_pdfa: pdfaCompliant,
    export_pdfa: { ...pdfaCompliant, outputPath },
  })
  const dialog = await openPdfa(page)
  const preserve = dialog.getByRole('radio', { name: 'Preserve original selectable text' })
  await expect(preserve).not.toBeChecked()
  await expect(dialog).toContainText('upright visible text, including quarter-turn rotations')
  await expect(dialog).toContainText('Helvetica, Courier or Times-Roman')
  await expect(dialog).toContainText('Helvetica-Bold or Times-Bold')
  await expect(dialog.getByRole('button', { name: 'Create image-only copy' })).toHaveCount(0)
  await preserve.check()
  await expect(
    dialog.getByText('upright visible text, including quarter-turn rotations', { exact: false })
  ).toHaveCount(1)
  await expect(dialog).toContainText('Helvetica-Bold or Times-Bold headings above regular text')
  await expect(dialog).toContainText('Type 1 with explicit WinAnsi encoding')
  await expect(dialog).toContainText('The app checks visible text and ink.')
  await expect(dialog).toContainText('150 dpi page images and a new text layer.')
  await expect(dialog).toContainText('No OCR is used.')
  const consent = dialog.getByRole('checkbox', {
    name: 'I understand this copy uses page images and a new text layer.',
  })
  const create = dialog.getByRole('button', { name: 'Create copy with original text' })
  await expect(create).toBeDisabled()
  await consent.check()
  await create.click()
  await expect
    .poll(() => calls(page, 'export_pdfa'))
    .toEqual([{ docId: id, outputPath, preserveText: true }])
  await expect(dialog.getByRole('status')).toContainText(
    'PDF/A-2b copy saved after independent validation.'
  )
})

test('requires fresh consent when switching a noncompliant source to original text', async ({
  page,
}) => {
  await page.setViewportSize({ width: 800, height: 500 })
  const outputPath = 'preserved.pdf'
  await openSample(page, outputPath, {
    workflowPageCount: 2,
    check_pdfa: pdfaNonCompliant,
    export_pdfa: { ...pdfaCompliant, outputPath },
  })
  const dialog = await openPdfa(page)
  const imageMode = dialog.getByRole('radio', { name: 'Image-only copy' })
  await expect(imageMode).toBeChecked()
  await dialog
    .getByRole('checkbox', { name: 'I understand this copy will contain only images.' })
    .check()
  await dialog.getByRole('radio', { name: 'Preserve original selectable text' }).check()
  const consent = dialog.getByRole('checkbox', {
    name: 'I understand this copy uses page images and a new text layer.',
  })
  const create = dialog.getByRole('button', { name: 'Create copy with original text' })
  await expect(consent).toBeInViewport({ ratio: 1 })
  await expect(consent).not.toBeChecked()
  await expect(create).toBeDisabled()
  await consent.check()
  await create.click()
  await expect
    .poll(() => calls(page, 'export_pdfa'))
    .toEqual([{ docId: id, outputPath, preserveText: true }])
  await expect(dialog.getByRole('status')).toContainText(
    'PDF/A-2b copy saved after independent validation.'
  )
})

test('does not silently fall back after text preservation is unavailable', async ({ page }) => {
  await page.setViewportSize({ width: 800, height: 500 })
  await openSample(page, null, {
    workflowPageCount: 2,
    check_pdfa: pdfaCompliant,
    workflowSavePaths: [null, 'unavailable.pdf', 'fallback.pdf'],
    workflowPdfaOutcomes: [
      { status: 'preserveUnavailable', findings: [], outputPath: null, pageCount: 2 },
      { ...pdfaCompliant, outputPath: 'fallback.pdf' },
    ],
  })
  const dialog = await openPdfa(page)
  await dialog.getByRole('radio', { name: 'Preserve original selectable text' }).check()
  const consent = dialog.getByRole('checkbox', {
    name: 'I understand this copy uses page images and a new text layer.',
  })
  await consent.check()
  const create = dialog.getByRole('button', { name: 'Create copy with original text' })
  await create.click()
  expect(await calls(page, 'export_pdfa')).toHaveLength(0)
  await create.click()
  await expect(dialog.getByRole('alert')).toContainText(
    'Original text cannot be preserved for this PDF.'
  )
  await expect(dialog.getByRole('alert')).toContainText('No copy was saved.')
  await expect(dialog.getByRole('alert')).toBeInViewport()
  expect(await calls(page, 'export_pdfa')).toEqual([
    { docId: id, outputPath: 'unavailable.pdf', preserveText: true },
  ])
  await dialog.getByRole('radio', { name: 'Image-only copy' }).check()
  const imageConsent = dialog.getByRole('checkbox', {
    name: 'I understand this copy will contain only images.',
  })
  await expect(imageConsent).not.toBeChecked()
  await expect(dialog.getByRole('alert')).toHaveCount(0)
  const imageCopy = dialog.getByRole('button', { name: 'Create image-only copy' })
  await expect(imageCopy).toBeDisabled()
  await imageConsent.check()
  await imageCopy.click()
  await expect
    .poll(() => calls(page, 'export_pdfa'))
    .toEqual([
      { docId: id, outputPath: 'unavailable.pdf', preserveText: true },
      { docId: id, outputPath: 'fallback.pdf' },
    ])
  await expect(dialog.getByRole('status')).toContainText(
    'PDF/A-2b copy saved after independent validation.'
  )
})

test('does not preserve text after changing tabs during the save picker', async ({ page }) => {
  await openSample(page, null, {
    workflowPageCount: 2,
    check_pdfa: pdfaNonCompliant,
    workflowPendingSave: true,
  })
  const dialog = await openPdfa(page)
  await dialog.getByRole('radio', { name: 'Preserve original selectable text' }).check()
  await dialog
    .getByRole('checkbox', {
      name: 'I understand this copy uses page images and a new text layer.',
    })
    .check()
  await dialog.getByRole('button', { name: 'Create copy with original text' }).click()
  await expect.poll(() => calls(page, 'plugin:dialog|save')).toHaveLength(1)
  await page.evaluate(() => {
    ;(
      window as Window & { workflowNativeEvent: (event: string, payload: string[]) => void }
    ).workflowNativeEvent('desktop-open-paths', ['Second.pdf'])
  })
  await expect(dialog).toHaveCount(0)
  await page.evaluate(() => {
    ;(window as Window & { workflowFinishSave: (path: string) => void }).workflowFinishSave(
      'stale.pdf'
    )
  })
  await expect(page.getByRole('tab', { name: 'Second.pdf' })).toHaveAttribute(
    'aria-selected',
    'true'
  )
  expect(await calls(page, 'export_pdfa')).toHaveLength(0)
})

test('binds distinct fonts to queued accented replacements and retains them on a failed save', async ({
  page,
}) => {
  const outputPath = 'edited.pdf'
  await page.setViewportSize({ width: 800, height: 500 })
  await openSample(page, outputPath, {
    ...objectFixture(outputPath),
    workflowFontPaths: ['First.ttf', 'Second.ttf'],
    workflowSavePaths: ['Second.ttf', 'failed.pdf', outputPath],
    workflowEditOutcomes: ['reject', { outputPath, supported: true, reason: '' }],
  })
  const dialog = await openEditor(page, 'Replace text')
  const text = dialog.getByLabel('Replacement text')
  const save = dialog.getByRole('button', { name: 'Save copy' })
  await text.fill('Café')
  await expect(save).toBeDisabled()
  await expect(dialog.getByRole('button', { name: 'Add change' })).toBeDisabled()
  await dialog.getByRole('button', { name: /choose font/i }).click()
  await expect(dialog.locator('.font-row').getByText('First.ttf', { exact: true })).toBeVisible()
  await dialog.getByRole('button', { name: 'Add change' }).click()
  await dialog.getByLabel('Page', { exact: true }).fill('2')
  await dialog.getByLabel('Page', { exact: true }).press('Tab')
  await expect
    .poll(() => calls(page, 'inspect_direct_page_objects'))
    .toMatchObject([
      { docId: id, pageIndex: 0 },
      { docId: id, pageIndex: 1 },
    ])
  await text.fill('Ångström')
  await expect(dialog.getByRole('button', { name: 'Add change' })).toBeDisabled()
  await dialog.getByRole('button', { name: /choose font/i }).click()
  await expect(dialog.locator('.font-row').getByText('Second.ttf', { exact: true })).toBeVisible()
  await dialog.getByRole('button', { name: 'Add change' }).click()
  await expect(dialog.getByRole('heading', { name: 'Pending changes: 2' })).toBeVisible()
  await dialog.getByRole('button', { name: 'Undo change' }).click()
  await expect(dialog.getByRole('heading', { name: 'Pending changes: 1' })).toBeVisible()
  await dialog.getByRole('button', { name: 'Redo change' }).click()
  await expect(dialog.getByRole('heading', { name: 'Pending changes: 2' })).toBeVisible()
  await dialog
    .locator('.change-list li')
    .filter({ hasText: 'Page 1' })
    .getByRole('button', { name: 'Edit pending change' })
    .click()
  await expect(dialog.locator('.font-row').getByText('First.ttf', { exact: true })).toBeVisible()
  await expect(text).toHaveValue('Café')
  await text.fill('Crème')
  await dialog.getByRole('button', { name: 'Update change' }).click()
  await save.click()
  await expect(dialog.getByRole('alert')).toContainText('Choose a different file')
  await expect(dialog.getByRole('alert')).toBeInViewport()
  expect(await calls(page, 'apply_direct_object_edits')).toHaveLength(0)
  await save.click()
  await expect(dialog.getByRole('alert')).toContainText('Could not save this edit.')
  await expect(dialog.getByRole('alert')).toBeInViewport()
  await expect(dialog.getByRole('heading', { name: 'Pending changes: 2' })).toBeVisible()
  await expect(dialog.locator('.font-row').getByText('First.ttf', { exact: true })).toBeVisible()
  await save.click()
  const edits = [
    {
      pageIndex: 0,
      objectId: 'text-run',
      action: 'replace',
      searchText: 'Old label',
      replacementText: 'Crème',
      fontPath: 'First.ttf',
    },
    {
      pageIndex: 1,
      objectId: 'text-run-2',
      action: 'replace',
      searchText: 'Old label',
      replacementText: 'Ångström',
      fontPath: 'Second.ttf',
    },
  ]
  await expect
    .poll(() => calls(page, 'apply_direct_object_edits'))
    .toEqual([
      { docId: id, outputPath: 'failed.pdf', edits },
      { docId: id, outputPath, edits },
    ])
  await expect(dialog).toHaveCount(0)
  await expect(page.getByText('Edited PDF copy saved.', { exact: true })).toBeVisible()
})

// A source rectangle on an asymmetric crop [30, 20, 190, 115], expressed
// as the visible display coordinates returned for each intrinsic rotation.
const rotatedPages = [
  { width: 160, height: 95, bounds: { x: 20, y: 25, width: 18, height: 12 } },
  { width: 95, height: 160, bounds: { x: 25, y: 122, width: 12, height: 18 } },
  { width: 160, height: 95, bounds: { x: 122, y: 58, width: 18, height: 12 } },
  { width: 95, height: 160, bounds: { x: 58, y: 20, width: 12, height: 18 } },
]

function rotatedObjectFixture(outputPath = 'rotated-copy.pdf') {
  const workflowPageObjects = Object.fromEntries(
    rotatedPages.map((geometry, pageIndex) => [
      pageIndex,
      {
        pageIndex,
        pageWidth: geometry.width,
        pageHeight: geometry.height,
        warnings: [],
        objects: [
          {
            kind: 'text',
            objectId: `text-${pageIndex}`,
            pageIndex,
            bounds: geometry.bounds,
            label: `Original ${pageIndex}`,
            fontName: 'Helvetica',
            fontSize: 12,
            color: null,
            target: null,
          },
        ],
      },
    ])
  )
  return {
    workflowPageCount: rotatedPages.length,
    workflowPageObjects,
    workflowPageDimensions: Object.fromEntries(
      rotatedPages.map(({ width, height }, pageIndex) => [pageIndex, { width, height }])
    ),
    apply_direct_object_edits: { outputPath, supported: true, reason: '' },
  }
}

test('queues visible-coordinate object edits across cropped pages at all four rotations', async ({
  page,
}) => {
  const outputPath = 'rotated-copy.pdf'
  await page.setViewportSize({ width: 800, height: 500 })
  await openSample(page, outputPath, rotatedObjectFixture(outputPath))
  const dialog = await openEditor(page, 'Inspect objects')
  const pageInput = dialog.getByLabel('Page', { exact: true })
  const action = dialog.getByLabel('Action', { exact: true })
  const add = dialog.getByRole('button', { name: 'Add change' })
  const bounds = ['X', 'Y', 'Width', 'Height'].map(name => dialog.getByLabel(name, { exact: true }))
  const expectGeometry = async (index: number) => {
    const geometry = rotatedPages[index]
    await expect(dialog).toContainText(`${geometry.width} × ${geometry.height} pt`)
    for (const [field, value] of bounds.map(
      (field, i) => [field, Object.values(geometry.bounds)[i]] as const
    )) {
      await expect(field).toHaveValue(String(value))
    }
  }
  const goToPage = async (index: number) => {
    await pageInput.fill(String(index + 1))
    await pageInput.press('Tab')
    await expect
      .poll(() => calls(page, 'inspect_direct_page_objects'))
      .toContainEqual({ docId: id, pageIndex: index })
    await expectGeometry(index)
  }
  await expectGeometry(0)
  await bounds[0].fill('22')
  await bounds[2].fill('20')
  await add.click()
  await goToPage(1)
  await bounds[0].fill('90')
  await expect(add).toBeDisabled()
  await bounds[0].fill('25')
  await action.selectOption('replace')
  await dialog.getByLabel('Replacement text').fill('Revised 90')
  await add.click()
  await goToPage(2)
  await action.selectOption('delete')
  await add.click()
  await goToPage(3)
  await bounds[0].fill('60')
  await bounds[2].fill('14')
  await add.click()
  await expect(dialog.getByRole('heading', { name: 'Pending changes: 4' })).toBeVisible()
  await dialog.getByRole('button', { name: 'Undo change' }).click()
  await expect(dialog.getByRole('heading', { name: 'Pending changes: 3' })).toBeVisible()
  await dialog.getByRole('button', { name: 'Redo change' }).click()
  await expect(dialog.getByRole('heading', { name: 'Pending changes: 4' })).toBeVisible()
  await dialog.getByRole('button', { name: 'Save copy' }).click()
  await expect
    .poll(() => calls(page, 'apply_direct_object_edits'))
    .toEqual([
      {
        docId: id,
        outputPath,
        edits: [
          {
            pageIndex: 0,
            objectId: 'text-0',
            action: 'transform',
            bounds: { x: 22, y: 25, width: 20, height: 12 },
          },
          {
            pageIndex: 1,
            objectId: 'text-1',
            action: 'replace',
            searchText: 'Original 1',
            replacementText: 'Revised 90',
          },
          { pageIndex: 2, objectId: 'text-2', action: 'delete' },
          {
            pageIndex: 3,
            objectId: 'text-3',
            action: 'transform',
            bounds: { x: 60, y: 20, width: 14, height: 18 },
          },
        ],
      },
    ])
  await expect(dialog).toHaveCount(0)
})

for (const { label, mode, command } of [
  { label: 'TXT', mode: 'txt', command: 'export_text' },
  { label: 'RTF', mode: 'rtf', command: 'export_text_as_format' },
  { label: 'HTML text', mode: 'html', command: 'export_text_as_format' },
  { label: 'XML', mode: 'xml', command: 'export_text_as_format' },
  { label: 'CSV tables (best effort)', mode: 'csv', command: 'export_tables_to_csv' },
]) {
  test(`${mode} export requires fresh permission for invisible text`, async ({ page }) => {
    const outputPath = `copy.${mode}`
    const result =
      mode === 'csv'
        ? {
            outputPath,
            pageCount: 1,
            tableCount: 1,
            rowCount: 1,
            pagesWithoutTables: [],
            bestEffort: true,
            heuristic: 'synthetic',
          }
        : outputPath
    await openSample(page, outputPath, { [command]: result })
    const open = async () => {
      await page.getByRole('button', { name: 'Export', exact: true }).hover()
      await page.getByRole('button', { name: label, exact: true }).click()
      return page.getByRole('dialog', { name: label })
    }
    let dialog = await open()
    await expect(dialog).toContainText('Filtering is not redaction.')
    const option = dialog.getByRole('checkbox', {
      name: 'Include existing invisible text layers (such as OCR)',
    })
    await expect(option).not.toBeChecked()
    await dialog.getByRole('button', { name: 'Save copy' }).click()
    if (mode === 'csv') {
      await expect(dialog).toContainText('CSV copy saved.')
      await dialog.getByRole('button', { name: 'Close', exact: true }).click()
    }
    await expect(dialog).toHaveCount(0)
    const base =
      mode === 'csv'
        ? { docId: id, pageIndices: null, outputPath }
        : mode === 'txt'
          ? { docId: id, outputPath }
          : { docId: id, format: mode, outputPath }
    await expect.poll(() => calls(page, command)).toEqual([base])
    dialog = await open()
    await expect(
      dialog.getByRole('checkbox', { name: 'Include existing invisible text layers (such as OCR)' })
    ).not.toBeChecked()
    await dialog
      .getByRole('checkbox', { name: 'Include existing invisible text layers (such as OCR)' })
      .check()
    await dialog.getByRole('button', { name: 'Save copy' }).click()
    await expect
      .poll(() => calls(page, command))
      .toEqual([base, { ...base, includeHiddenText: true }])
  })
}

for (const scenario of [
  {
    name: 'every page',
    pageCount: 2,
    tableCount: 2,
    missing: [],
    message: 'Tables were detected on every page.',
  },
  {
    name: 'some pages',
    pageCount: 5,
    tableCount: 3,
    missing: [2, 4],
    message: 'Pages without detected tables (2):',
  },
  {
    name: 'no pages',
    pageCount: 2,
    tableCount: 0,
    missing: [1, 2],
    message: 'No tables were detected.',
  },
  {
    name: 'many missing pages',
    pageCount: 30,
    tableCount: 5,
    missing: Array.from({ length: 25 }, (_, i) => i + 2),
    message: 'Pages without detected tables (25):',
  },
]) {
  test(`CSV completion reports ${scenario.name}`, async ({ page }) => {
    await openSample(page, 'tables.csv', {
      workflowPageCount: scenario.pageCount,
      export_tables_to_csv: {
        outputPath: 'tables.csv',
        pageCount: scenario.pageCount,
        tableCount: scenario.tableCount,
        rowCount: scenario.tableCount * 2,
        pagesWithoutTables: scenario.missing,
        bestEffort: true,
        heuristic: 'synthetic',
      },
    })
    await page.getByRole('button', { name: 'Export', exact: true }).hover()
    await page.getByRole('button', { name: 'CSV tables (best effort)', exact: true }).click()
    const dialog = page.getByRole('dialog', { name: 'CSV tables (best effort)' })
    await dialog.getByRole('button', { name: 'Save copy' }).click()
    const report = dialog.getByRole('status')
    await expect(report).toContainText('CSV copy saved.')
    await expect(report).toBeFocused()
    await expect(report).toContainText(`Tables found: ${scenario.tableCount}.`)
    await expect(report).toContainText(scenario.message)
    if (scenario.name === 'some pages') await expect(report).toContainText('2, 4')
    if (scenario.name === 'many missing pages') {
      await expect(report).toContainText(scenario.missing.slice(0, 20).join(', '))
      await expect(report).toContainText('and 5 more')
    }
    await expect
      .poll(() => calls(page, 'export_tables_to_csv'))
      .toEqual([{ docId: id, pageIndices: null, outputPath: 'tables.csv' }])
    await dialog.getByRole('button', { name: 'Close', exact: true }).click()
    await expect(dialog).toHaveCount(0)
  })
}

test('CSV export reports an unconfirmed copy when the native result is inconsistent', async ({
  page,
}) => {
  await openSample(page, 'tables.csv', {
    export_tables_to_csv: {
      outputPath: 'tables.csv',
      pageCount: 1,
      tableCount: 0,
      rowCount: 1,
      pagesWithoutTables: [],
      bestEffort: true,
      heuristic: 'synthetic',
    },
  })
  await page.getByRole('button', { name: 'Export', exact: true }).hover()
  await page.getByRole('button', { name: 'CSV tables (best effort)', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: 'CSV tables (best effort)' })
  await dialog.getByRole('button', { name: 'Save copy' }).click()
  await expect
    .poll(() => calls(page, 'export_tables_to_csv'))
    .toEqual([{ docId: id, pageIndices: null, outputPath: 'tables.csv' }])
  const alert = dialog.getByRole('alert')
  await expect(alert).toHaveText(
    'Could not confirm whether a copy was saved. Check the destination before trying again.'
  )
  await expect(alert).toBeFocused()
  await expect(dialog.getByRole('status')).toHaveCount(0)
})

test('canceling text export resets invisible-text permission', async ({ page }) => {
  await openSample(page, null)
  await page.getByRole('button', { name: 'Export', exact: true }).hover()
  await page.getByRole('button', { name: 'TXT', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: 'TXT' })
  const option = dialog.getByRole('checkbox', {
    name: 'Include existing invisible text layers (such as OCR)',
  })
  await option.check()
  await dialog.getByRole('button', { name: 'Save copy' }).click()
  await expect.poll(() => calls(page, 'plugin:dialog|save')).toHaveLength(1)
  await expect(option).not.toBeChecked()
  expect(await calls(page, 'export_text')).toEqual([])
  await dialog.getByRole('button', { name: 'Cancel' }).click()
  await expect(dialog).toHaveCount(0)
})

test('text export does not proceed after a tab switch during the picker', async ({ page }) => {
  await openSample(page, null, { workflowPendingSave: true })
  await page.getByRole('button', { name: 'Export', exact: true }).hover()
  await page.getByRole('button', { name: 'TXT', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: 'TXT' })
  await dialog
    .getByRole('checkbox', { name: 'Include existing invisible text layers (such as OCR)' })
    .check()
  await dialog.getByRole('button', { name: 'Save copy' }).click()
  await expect.poll(() => calls(page, 'plugin:dialog|save')).toHaveLength(1)
  await page.evaluate(() => {
    ;(
      window as Window & { workflowNativeEvent: (event: string, payload: string[]) => void }
    ).workflowNativeEvent('desktop-open-paths', ['Second.pdf'])
  })
  await expect(dialog).toHaveCount(0)
  await page.evaluate(() => {
    ;(window as Window & { workflowFinishSave: (path: string) => void }).workflowFinishSave(
      'stale.txt'
    )
  })
  expect(await calls(page, 'export_text')).toEqual([])
  await expect(page.getByText('The document changed. Open the export again.')).toBeVisible()
})

test('offers explicit invisible OCR retry after empty text export', async ({ page }) => {
  await openSample(page, 'copy.txt', { workflowTextOutcomes: ['empty', 'copy.txt'] })
  await page.getByRole('button', { name: 'Export', exact: true }).hover()
  await page.getByRole('button', { name: 'TXT', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: 'TXT' })
  const option = dialog.getByRole('checkbox', {
    name: 'Include existing invisible text layers (such as OCR)',
  })
  await dialog.getByRole('button', { name: 'Save copy' }).click()
  await expect(dialog.getByRole('alert')).toContainText(
    'To include an existing invisible OCR layer'
  )
  await expect(option).not.toBeChecked()
  await option.check()
  await dialog.getByRole('button', { name: 'Save copy' }).click()
  await expect
    .poll(() => calls(page, 'export_text'))
    .toEqual([
      { docId: id, outputPath: 'copy.txt' },
      { docId: id, outputPath: 'copy.txt', includeHiddenText: true },
    ])
})
