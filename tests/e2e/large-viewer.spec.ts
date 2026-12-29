import { expect, test, type Page } from '@playwright/test'
import { execFileSync, spawnSync } from 'node:child_process'
import { mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import type {
  Annotation,
  AnnotationInput,
} from '../../src/lib/api/contracts/commands/annotations.js'
import type { PdfFormField } from '../../src/lib/api/pdf/index.js'

const popplerOptions = { env: { ...process.env, LC_ALL: 'C' }, timeout: 60_000 }

const LAST_PAGE = 1000
const PAGE_PREVIEW =
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGNQi1/1HwAEDQIvCWrZ6AAAAABJRU5ErkJggg=='

interface PrintCapture {
  width: number
  height: number
  imageWidth: number
  frameOffset: number
  imageVisible: boolean
  screenImageVisible: boolean
  formLeft: number
  formTop: number
  annotationLeft: number
  annotationTop: number
}

type FixtureWindow = Window & {
  fixtureDimensionRequests: number[]
  fixtureFlattenRequests: Array<Record<string, unknown>>
  fixturePrints: PrintCapture[]
  fixtureAnnotationDeletes: Array<{ docId: string; annotationId: string }>
  fixtureAnnotationReads: string[]
  fixtureSharedCopy?: boolean
  fixtureHoldDelete: boolean
  fixtureFailDelete: boolean
  fixtureReleaseDelete?: () => void
}

test.use({ viewport: { width: 1200, height: 800 } })

async function installPdfFixture(
  page: Page,
  pageCount: number,
  withOverlays = false,
  rotation = 0,
  numberedPages = false,
  visibleSize?: { width: number; height: number }
) {
  await page.addInitScript(
    ({ pageCount, preview, withOverlays, rotation, numberedPages, visibleSize }) => {
      const dimensionRequests: number[] = []
      const fixturePrints: PrintCapture[] = []
      const docId = 'cb95dea2-1997-4250-b8ac-5e842d490969'
      const secondDocId = '13be6144-4cfa-49e1-93f5-cc9983fba606'
      const annotations = new Map<string, Annotation>()
      const fixture = window as FixtureWindow
      let opens = 0
      Object.assign(fixture, {
        fixtureDimensionRequests: dimensionRequests,
        fixtureFlattenRequests: [],
        fixturePrints,
        fixtureAnnotationDeletes: [],
        fixtureAnnotationReads: [],
        fixtureHoldDelete: false,
        fixtureFailDelete: false,
        print() {
          document.documentElement.dataset.printRequested = 'true'
          if (!withOverlays) return
          const frame = document.querySelector('.print-page-frame')!
          const image = frame.querySelector('.page-print-image')!
          const screenImage = document.querySelector('.screen-page-frame .page-image')
          const form = frame.querySelector('.form-widget-print')!
          const annotation = frame.querySelector('.annotation-shape rect')!
          const frameBounds = frame.getBoundingClientRect()
          const formBounds = form.getBoundingClientRect()
          const annotationBounds = annotation.getBoundingClientRect()
          fixturePrints.push({
            width: frameBounds.width,
            height: frameBounds.height,
            imageWidth: image.getBoundingClientRect().width,
            frameOffset: frameBounds.left - frame.parentElement!.getBoundingClientRect().left,
            imageVisible: image.getClientRects().length > 0,
            screenImageVisible: Boolean(screenImage?.getClientRects().length),
            formLeft: formBounds.left - frameBounds.left,
            formTop: formBounds.top - frameBounds.top,
            annotationLeft: annotationBounds.left - frameBounds.left,
            annotationTop: annotationBounds.top - frameBounds.top,
          })
        },
        __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
        __TAURI_INTERNALS__: {
          transformCallback: () => 1,
          unregisterCallback() {},
          metadata: { currentWindow: { label: 'main' }, currentWebview: { label: 'main' } },
          async invoke(
            command: string,
            args: {
              path?: string
              docId?: string
              pageIndex?: number
              annotationId?: string
              annotation?: AnnotationInput
              omitFormData?: boolean
            } = {}
          ) {
            switch (command) {
              case 'plugin:dialog|save':
                return 'flattened.pdf'
              case 'flatten_pdf':
                fixture.fixtureFlattenRequests.push(args as Record<string, unknown>)
                return {
                  outputPath: 'flattened.pdf',
                  placementCount: 5,
                  annotationCount: 1,
                  pageCount,
                }
              case 'plugin:dialog|open':
                return opens++ === 0 ? '/tmp/Synthetic.pdf' : '/tmp/Second.pdf'
              case 'open_file': {
                const second = args.path === '/tmp/Second.pdf'
                return {
                  docId: second ? secondDocId : docId,
                  fileName: second ? 'Second.pdf' : 'Synthetic.pdf',
                  title: second ? 'Second' : 'Synthetic',
                  author: '',
                  pageCount,
                  fileSize: 123456,
                  hasForms: withOverlays,
                  hasDigitalSignatures: false,
                  isEncrypted: false,
                  pdfVersion: '1.7',
                }
              }
              case 'get_api_contract_manifest':
                return {
                  commandContractVersion: 21,
                  pdfContractVersion: 22,
                  runtimeProtocolVersion: 1,
                }
              case 'get_page_dimensions':
                if (args.pageIndex !== undefined) dimensionRequests.push(args.pageIndex)
                if (visibleSize) return visibleSize
                return rotation % 180 === 90
                  ? { width: 792, height: 612 }
                  : { width: 612, height: 792 }
              case 'render_thumbnail': {
                if (numberedPages) {
                  const canvas = document.createElement('canvas')
                  canvas.width = 120
                  canvas.height = 160
                  const ctx = canvas.getContext('2d', { alpha: false })!
                  const number = (args.pageIndex ?? 0) + 1
                  ctx.fillStyle = `rgb(${number % 256}, ${100 + Math.floor(number / 256)}, 200)`
                  ctx.fillRect(0, 0, 120, 160)
                  ctx.fillStyle = 'black'
                  ctx.font = 'bold 22px sans-serif'
                  ctx.fillText(`Page ${number}`, 10, 80)
                  return canvas.toDataURL('image/png').split(',')[1]
                }
                if (rotation !== 0) {
                  // A dark saved appearance must be removed from the image itself.
                  const canvas = document.createElement('canvas')
                  canvas.width = rotation === 180 ? 306 : 396
                  canvas.height = rotation === 180 ? 396 : 306
                  const ctx = canvas.getContext('2d')!
                  ctx.fillStyle = args.omitFormData ? 'white' : 'black'
                  ctx.fillRect(0, 0, canvas.width, canvas.height)
                  // A preprinted line crosses the customer entry.
                  ctx.fillStyle = 'red'
                  ctx.fillRect(0, 44, canvas.width, 1)
                  return canvas.toDataURL().split(',')[1]
                }
                return preview
              }
              case 'extract_page_text_layer':
                return {
                  pageIndex: args.pageIndex,
                  rotation,
                  spans:
                    rotation !== 0
                      ? [{ text: 'T', bounds: { x: 370, y: 575, width: 18, height: 14 } }]
                      : [],
                }
              case 'get_form_fields': {
                if (!withOverlays) return []
                const extraFields: Pick<PdfFormField, 'name' | 'fieldType' | 'value'>[] = [
                  { name: 'Paid date', fieldType: 'text', value: '01.02.2026' },
                  { name: 'Signed date', fieldType: 'text', value: '' },
                  { name: 'Listed option', fieldType: 'choice', value: 'standard' },
                  { name: 'Custom option', fieldType: 'choice', value: 'Edited option' },
                  { name: 'Approved', fieldType: 'checkbox', value: 'true' },
                  { name: 'Payment method', fieldType: 'radio', value: 'cash' },
                  { name: 'Digital signature', fieldType: 'signature', value: 'Signed PDF' },
                  {
                    name: 'Long field',
                    fieldType: 'text',
                    value: 'A very long value for a narrow field in the printed copy',
                  },
                ]
                return [
                  {
                    name: 'Customer',
                    fieldType: 'text',
                    label: 'Customer name',
                    value: 'Example value',
                    defaultValue: null,
                    required: false,
                    readOnly: false,
                    multiline: false,
                    maxLength: null,
                    options: [],
                    widgets: [
                      {
                        pageIndex: 0,
                        rotation,
                        rect:
                          rotation % 180 === 90
                            ? { left: 650, right: 674, top: 540, bottom: 352 }
                            : { left: 72, right: 216, top: 720, bottom: 690 },
                        exportValue: null,
                      },
                    ],
                  },
                  ...(rotation === 0
                    ? []
                    : extraFields.map((field, index): PdfFormField => {
                        const sideways = rotation !== 180
                        const top = 677 - index * 28
                        const left = 80 + index * 39
                        const rect = sideways
                          ? { left, right: left + 24, top: 470, bottom: 330 }
                          : { left: 80, right: 220, top, bottom: top - 24 }
                        const secondRadio = sideways
                          ? { ...rect, top: 300, bottom: 160 }
                          : { ...rect, left: 250, right: 390 }
                        const widget = { pageIndex: 0, rotation: rotation as 90 | 180 | 270, rect }
                        return {
                          ...field,
                          label: field.name,
                          defaultValue: null,
                          required: false,
                          readOnly: true,
                          multiline: false,
                          maxLength: null,
                          options:
                            field.fieldType === 'choice'
                              ? [
                                  {
                                    label: 'Standard option',
                                    value: 'standard',
                                    selected: field.value === 'standard',
                                  },
                                ]
                              : [],
                          widgets:
                            field.fieldType === 'radio'
                              ? [
                                  { ...widget, exportValue: 'cash' },
                                  { ...widget, rect: secondRadio, exportValue: 'card' },
                                ]
                              : [{ ...widget, exportValue: null }],
                        }
                      })),
                ]
              }
              case 'create_annotation': {
                const created: Annotation = {
                  ...args.annotation!,
                  id: crypto.randomUUID(),
                  docId: args.docId!,
                  status: 'open',
                  content: args.annotation?.content ?? null,
                  replies: [],
                  createdAt: '2026-12-10T00:00:00Z',
                  updatedAt: '2026-12-10T00:00:00Z',
                }
                annotations.set(created.id, created)
                return created
              }
              case 'delete_annotation':
                fixture.fixtureAnnotationDeletes.push({
                  docId: args.docId!,
                  annotationId: args.annotationId!,
                })
                if (fixture.fixtureHoldDelete) {
                  await new Promise<void>(resolve => {
                    fixture.fixtureReleaseDelete = resolve
                  })
                }
                if (fixture.fixtureFailDelete) {
                  throw new Error('Simulated private path /tmp/private-history-details.pdf')
                }
                annotations.delete(args.annotationId!)
                return null
              case 'get_annotations':
                fixture.fixtureAnnotationReads.push(args.docId!)
                // A byte-identical copy has its own tab ID but shares the same SQLite rows.
                if (fixture.fixtureSharedCopy) {
                  return [...annotations.values()].map(item => ({ ...item, docId: args.docId! }))
                }
                return withOverlays
                  ? [
                      {
                        id: '32fcae42-633a-4a2d-b7a1-846e385aaa42',
                        docId,
                        pageIndex: 0,
                        annotationType: 'Rectangle',
                        color: '#0000FF',
                        content: null,
                        bounds: { x: 72, y: 720, width: 36, height: 18 },
                        status: 'open',
                        replies: [],
                        createdAt: '2026-12-10T00:00:00Z',
                        updatedAt: '2026-12-10T00:00:00Z',
                      },
                    ]
                  : [...annotations.values()].filter(annotation => annotation.docId === args.docId)
              case 'get_all_settings':
                return {}
              case 'plugin:event|listen':
                return 1
              default:
                return []
            }
          },
        },
      })
    },
    { pageCount, preview: PAGE_PREVIEW, withOverlays, rotation, numberedPages, visibleSize }
  )
}

test('opens a large PDF and jumps to a distant page through the toolbar', async ({ page }) => {
  const pageErrors: string[] = []
  page.on('pageerror', error => pageErrors.push(error.message))
  await installPdfFixture(page, LAST_PAGE)

  await page.goto('/')
  const pageInput = page.getByRole('textbox', { name: 'Page', exact: true })
  await expect(pageInput).toBeDisabled()
  await page.locator('.welcome-screen .welcome-open-btn').click()

  const firstImage = page.locator('.page-wrapper[data-page-index="0"] .page-image')
  const lastImage = page.locator(`.page-wrapper[data-page-index="${LAST_PAGE - 1}"] .page-image`)

  await expect(firstImage).toBeVisible()
  await expect(firstImage).toHaveJSProperty('naturalWidth', 1)
  await expect(pageInput).toBeEnabled()
  await expect(pageInput).toHaveValue('1')
  await expect(page.getByText(`/ ${LAST_PAGE}`, { exact: true })).toBeVisible()
  await pageInput.fill(String(LAST_PAGE))
  await expect(pageInput).toHaveValue(String(LAST_PAGE))
  await pageInput.press('Enter')

  await expect(lastImage).toBeVisible()
  await expect(lastImage).toHaveJSProperty('naturalWidth', 1)

  // Wait for the pages immediately above the viewport to finish sizing. Their
  // estimates differ from the actual letter-page height and shift its origin.
  const pagePosition = await page.waitForFunction(lastPage => {
    const viewer = document.querySelector('.viewer-scroll')
    const last = viewer?.querySelector(`[data-page-index="${lastPage - 1}"]`)
    const before = viewer?.querySelector(`[data-page-index="${lastPage - 2}"]`)
    const previous = viewer?.querySelector(`[data-page-index="${lastPage - 3}"]`)
    if (!viewer || !last || !before || !previous) return false

    const target = last.getBoundingClientRect()
    if (
      Math.abs(before.getBoundingClientRect().height - target.height) > 1 ||
      Math.abs(previous.getBoundingClientRect().height - target.height) > 1
    )
      return false

    return { top: target.top - viewer.getBoundingClientRect().top }
  }, LAST_PAGE)
  const position = await pagePosition.jsonValue()
  const top = position && position.top
  expect(top).toBeGreaterThanOrEqual(-1)
  expect(top).toBeLessThanOrEqual(32)
  await expect(pageInput).toHaveValue(String(LAST_PAGE))
  await expect(firstImage).toHaveCount(0)

  const dimensionRequests = await page.evaluate(
    () => (window as FixtureWindow).fixtureDimensionRequests
  )
  const lastPageRequestIndex = dimensionRequests.indexOf(LAST_PAGE - 1)
  expect(lastPageRequestIndex).toBeGreaterThanOrEqual(0)
  expect(dimensionRequests.slice(0, lastPageRequestIndex)).not.toContain(LAST_PAGE / 2 - 1)

  await pageInput.fill('1')
  await pageInput.press('Enter')
  await expect(firstImage).toBeVisible()
  await expect(lastImage).toHaveCount(0)
  expect(pageErrors).toEqual([])
})

test('keeps the right pixels and a bounded render window across distant jumps', async ({
  page,
}) => {
  await installPdfFixture(page, LAST_PAGE, false, 0, true)
  await page.goto('/')
  await page.locator('.welcome-screen .welcome-open-btn').click()
  const input = page.getByRole('textbox', { name: 'Page', exact: true })
  const viewer = page.locator('.viewer-scroll')
  const frame = (number: number) => viewer.locator(`.page-wrapper[data-page-index="${number - 1}"]`)
  let previous = 0

  // The first four targets share the same red channel. Only the complete
  // marker distinguishes these pages after jumps and revisits.
  for (const number of [1, 257, 513, 769, LAST_PAGE, 488, 257, 1]) {
    if (previous) {
      await input.fill(String(number))
      await input.press('Enter')
      await expect(frame(previous)).toHaveCount(0)
    }
    const target = frame(number).locator('.screen-page-frame.page-active img.page-image')
    await expect(target).toBeInViewport()
    const marker = await target.evaluate(async element => {
      const image = element as HTMLImageElement
      await image.decode()
      const canvas = document.createElement('canvas')
      canvas.width = canvas.height = 1
      const context = canvas.getContext('2d')!
      context.drawImage(image, 0, 0)
      const [red, green, blue, alpha] = context.getImageData(0, 0, 1, 1).data
      return { number: red + (green - 100) * 256, blue, alpha }
    })
    expect(marker).toEqual({ number, blue: 200, alpha: 255 })
    await expect(input).toHaveValue(String(number))
    // At this viewport and zoom only nearby previews and their buffers belong in the DOM.
    expect(await viewer.locator('img.page-image').count()).toBeLessThanOrEqual(6)
    expect(await viewer.locator('.page-wrapper').count()).toBeLessThanOrEqual(12)
    previous = number
  }
})

for (const action of ['zoom', 'resize'] as const) {
  test(`keeps a distant page in view through ${action} while measuring the document`, async ({
    page,
  }) => {
    await installPdfFixture(page, LAST_PAGE, false, 0, true)
    await page.goto('/')
    await page.locator('.welcome-screen .welcome-open-btn').click()
    const input = page.getByRole('textbox', { name: 'Page', exact: true })
    const viewer = page.locator('.viewer-scroll')
    const active = (number: number) =>
      viewer.locator(`[data-page-index="${number - 1}"] .page-active img.page-image`)
    const top = (number: number) =>
      active(number).evaluate(element =>
        Math.round(
          element.getBoundingClientRect().top -
            element.closest('.viewer-scroll')!.getBoundingClientRect().top
        )
      )
    const zoom = async (percent: number) => {
      const field = page.getByRole('textbox', { name: 'Zoom level' })
      await field.fill(String(percent))
      await field.press('Enter')
    }
    const checkPage = async (number: number, offset: number) => {
      await expect(input).toHaveValue(String(number))
      await expect(active(number)).toBeInViewport()
      await expect.poll(() => top(number)).toBe(offset)
    }

    await expect(active(1)).toBeInViewport()
    await input.fill('750')
    await input.press('Enter')
    await checkPage(750, 0)
    const requests = () =>
      page.evaluate(() => (window as FixtureWindow).fixtureDimensionRequests.length)
    expect(await requests()).toBeLessThan(LAST_PAGE / 2)

    if (action === 'resize') {
      for (const [width, height] of [
        [980, 700],
        [1440, 940],
        [1200, 800],
      ]) {
        await page.setViewportSize({ width, height })
        // A later measurement must still compensate for the changed spacer sizes.
        const before = await requests()
        await expect.poll(requests).toBeGreaterThan(before + 2)
        await checkPage(750, 0)
      }
    } else {
      await zoom(200)
      await checkPage(750, 0)
      await viewer.evaluate(node => (node.scrollTop += 528))
      await checkPage(750, -528)
      // Stay one quarter of the way down this Letter page across zoom levels.
      await zoom(150)
      await checkPage(750, -396)
      await viewer.evaluate(node => (node.scrollTop += 1584 + 24))
      await checkPage(751, -396)
      await zoom(50)
      await checkPage(751, -132)
      // Apply a scroll and a zoom in the same frame, before the throttled
      // scroll handler has had a chance to update the toolbar.
      await viewer.evaluate(node => {
        node.scrollTop += 528 + 24
        const field = document.querySelector<HTMLInputElement>('.zoom-input')!
        field.focus()
        field.value = '150'
        field.dispatchEvent(new Event('input', { bubbles: true }))
        field.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }))
      })
      await checkPage(752, -396)
    }
  })
}

for (const { menuName, actionName, dialogName } of [
  { menuName: 'File', actionName: 'Print', dialogName: 'Print options' },
  { menuName: 'Insert', actionName: 'Sign / initials', dialogName: 'Signatures and flattening' },
]) {
  test(`dismisses ${dialogName} with Escape immediately after opening`, async ({ page }) => {
    await installPdfFixture(page, 1)
    await page.goto('/')
    await page.locator('.welcome-screen .welcome-open-btn').click()
    await expect(page.locator('.screen-page-frame .page-image')).toBeVisible()

    const menu = page.getByRole('button', { name: menuName, exact: true })
    await menu.hover()
    await page.getByRole('button', { name: actionName, exact: true }).click()
    const dialog = page.getByRole('dialog', { name: dialogName, exact: true })
    await expect(dialog).toBeVisible()
    await page.keyboard.press('Escape')

    await expect(dialog).toHaveCount(0)
    await expect(menu).toBeFocused()
  })
}

for (const rotation of [90, 180, 270]) {
  test(`positions selectable text on screen and form controls on screen and in print at ${rotation}°`, async ({
    page,
  }) => {
    const sideways = rotation !== 180
    const [pageWidth, pageHeight] = sideways ? [792, 612] : [612, 792]
    const [fieldLeft, fieldWidth, fieldHeight] = sideways ? [650, 24, 188] : [72, 144, 30]
    await installPdfFixture(page, 1, true, rotation)
    await page.goto('/')
    await page.locator('.welcome-screen .welcome-open-btn').click()
    const frame = page.locator('.screen-page-frame')
    const field = frame.getByRole('textbox', { name: 'Customer name' })
    const text = frame.locator('.text-span')
    await expect(field).toBeVisible()
    await expect(text).toBeVisible()
    await field.fill('Åsa')
    await expect(field).toHaveValue('Åsa')
    await expect(frame.getByRole('textbox', { name: 'Paid date' })).toHaveValue('01.02.2026')
    await expect(frame.getByRole('combobox', { name: 'Custom option' })).toHaveValue(
      'Edited option'
    )
    await expect(field.locator('..')).toHaveCSS('background-color', 'rgb(255, 255, 255)')
    await expect(
      frame.locator('.form-widget').filter({ hasText: 'Digital signature' })
    ).toHaveCount(0)
    const transform = await text.evaluate(el => getComputedStyle(el).transform)
    expect(transform).toBe(
      rotation === 90
        ? 'matrix(0, 1, -1, 0, 0, 0)'
        : rotation === 180
          ? 'matrix(-1, 0, 0, -1, 0, 0)'
          : 'matrix(0, -1, 1, 0, 0, 0)'
    )
    const rect = await frame.boundingBox()
    if (!rect) throw new Error('Expected the rotated page to be visible')
    for (const [locator, left, top, width, height] of [
      [field, fieldLeft, 72, fieldWidth, fieldHeight],
      [text, 370, pageHeight - 589, 18, 14],
    ] as const) {
      const bounds = await locator.boundingBox()
      if (!bounds) throw new Error('Missing overlay')
      expect(((bounds.x - rect.x) / rect.width) * pageWidth).toBeCloseTo(left, 0)
      expect(((bounds.y - rect.y) / rect.height) * pageHeight).toBeCloseTo(top, 0)
      expect((bounds.width / rect.width) * pageWidth).toBeCloseTo(width, 0)
      expect((bounds.height / rect.height) * pageHeight).toBeCloseTo(height, 0)
    }
    await page.getByRole('button', { name: 'File', exact: true }).hover()
    await page.getByRole('button', { name: 'Print', exact: true }).click()
    await page.locator('#print-fit').selectOption('actual-size')
    await page.emulateMedia({ media: 'print' })
    await page
      .locator('.print-options-modal .modal-footer .primary')
      .evaluate(button => (button as HTMLButtonElement).click())
    const capture = await (
      await page.waitForFunction(() => (window as FixtureWindow).fixturePrints[0])
    ).jsonValue()
    expect(capture.formLeft).toBeCloseTo((fieldLeft * 4) / 3, 1)
    expect(capture.formTop).toBeCloseTo(96, 1)
    const pixels = await page.locator('.page-print-image').evaluate(
      async (element, { fieldLeft, sideways }) => {
        const image = element as HTMLImageElement
        await image.decode()
        const canvas = document.createElement('canvas')
        canvas.width = image.naturalWidth
        canvas.height = image.naturalHeight
        const ctx = canvas.getContext('2d')!
        ctx.drawImage(image, 0, 0)
        const pixel = (x: number, y: number) =>
          Array.from(ctx.getImageData(x / 2, y / 2, 1, 1).data)
        return {
          replaced: pixel(fieldLeft + 10, 82),
          preserved: pixel(fieldLeft + 10, 88),
          beside: pixel(fieldLeft - 4, 82),
          signature: sideways ? pixel(324, 160) : pixel(100, 294),
        }
      },
      { fieldLeft, sideways }
    )
    expect(pixels.replaced).toEqual([255, 255, 255, 255])
    expect(pixels.preserved).toEqual([255, 0, 0, 255])
    expect(pixels.beside).toEqual([0, 0, 0, 255])
    expect(pixels.signature).toEqual([0, 0, 0, 255])
    const printLayer = page.locator('.print-page-frame .form-layer')
    const printedWidget = (name: string) =>
      printLayer.locator(`.form-widget-print[aria-label="${name}"]`)
    const customer = printedWidget('Customer name')
    await expect(customer).toHaveText('Åsa')
    await expect(customer).toHaveCSS('background-color', 'rgba(0, 0, 0, 0)')
    await expect(customer).toHaveCSS('print-color-adjust', 'exact')
    await expect(customer.locator('.form-print-value')).toHaveCSS('color', 'rgb(0, 0, 0)')
    await expect(printedWidget('Paid date')).toHaveText('01.02.2026')
    await expect(printedWidget('Signed date').locator('.form-print-value')).toHaveText('')
    await expect(printedWidget('Listed option')).toHaveText('Standard option')
    await expect(printedWidget('Custom option')).toHaveText('Edited option')
    const longField = printedWidget('Long field')
    await expect(longField).toContainText('narrow field in the printed copy')
    expect(await longField.evaluate(el => el.scrollWidth <= el.clientWidth + 1)).toBe(true)
    await expect(printedWidget('Approved').locator('.form-print-mark.checked')).toBeVisible()
    await expect(printedWidget('Payment method').locator('.form-print-mark.radio')).toHaveCount(2)
    await expect(
      printedWidget('Payment method').locator('.form-print-mark.radio.checked')
    ).toHaveCount(1)
    await expect(printedWidget('Digital signature')).toHaveCount(0)
    await expect(printLayer.locator('input, select, textarea')).toHaveCount(0)
    const pdf = await page.pdf({ printBackground: rotation !== 180 })
    expect(pdf.toString('latin1').match(/\/Type\s*\/Page\b/g)).toHaveLength(1)
    if (!spawnSync('pdftotext', ['-v'], popplerOptions).error) {
      const directory = mkdtempSync(join(tmpdir(), '900pdf-rotated-form-'))
      try {
        const file = join(directory, 'output.pdf')
        writeFileSync(file, pdf)
        const text = execFileSync('pdftotext', ['-layout', file, '-'], {
          ...popplerOptions,
          encoding: 'utf8',
        })
        // Poppler may report glyphs in visual order for rotated text.
        expect(text.includes('Åsa') || text.includes('asÅ')).toBe(true)
      } finally {
        rmSync(directory, { recursive: true, force: true })
      }
    }
    await page.evaluate(() => window.dispatchEvent(new Event('afterprint')))
  })
}

test('paginates selected offscreen pages in the printed PDF', async ({ page }) => {
  const start = new Date('2026-01-01T12:00:00Z')
  await page.clock.install({ time: start })
  await installPdfFixture(page, 12)
  await page.goto('/')
  await page.locator('.welcome-screen .welcome-open-btn').click()
  await expect(page.locator('.screen-page-frame .page-image').first()).toBeVisible()
  await page.getByRole('button', { name: 'File', exact: true }).hover()
  await page.getByRole('button', { name: 'Print', exact: true }).click()
  await page.locator('#print-range').fill('1, 6, 11')
  // A native print dialog blocks cleanup until it closes. Keep the fixture
  // inside the same window while Playwright requests the PDF separately.
  await page.clock.pauseAt(new Date(start.getTime() + 60_000))
  await page
    .locator('.print-options-modal .modal-footer .primary')
    .evaluate(button => (button as HTMLButtonElement).click())
  await page.clock.runFor(250)
  await expect(page.locator('html')).toHaveAttribute('data-print-requested', 'true')
  const pages = await page
    .locator('.page-wrapper.print-ready')
    .evaluateAll(nodes => nodes.map(node => node.getAttribute('data-page-index')))
  expect(pages).toEqual(['0', '5', '10'])
  // A fixed-height ancestor clips the output to one page even when all
  // requested rasters have loaded. Count the page objects Chromium emitted.
  const pdf = await page.pdf({ format: 'Letter', printBackground: true })
  expect(pdf.toString('latin1').match(/\/Type\s*\/Page\b/g)).toHaveLength(3)
})

// Inspect Chromium's actual PDF with Poppler, including each synthetic page's
// independently rasterized colour marker. This exercises page visibility and order,
// rather than relying on the DOM or PDF page-object count alone.
for (const selection of ['all', 'selected'] as const) {
  test(`prints 112 numbered pages to PDF (${selection})`, async ({ page }) => {
    test.setTimeout(120_000)
    test.skip(
      spawnSync('pdfinfo', ['-v'], popplerOptions).error !== undefined ||
        spawnSync('pdftoppm', ['-v'], popplerOptions).error !== undefined,
      'Poppler pdfinfo and pdftoppm are required for independent PDF inspection'
    )
    const start = new Date('2026-01-01T12:00:00Z')
    await page.clock.install({ time: start })
    await installPdfFixture(page, 112, false, 0, true)
    await page.goto('/')
    await page.locator('.welcome-screen .welcome-open-btn').click()
    await expect(page.locator('.screen-page-frame .page-image').first()).toBeVisible()
    await page.getByRole('button', { name: 'File', exact: true }).hover()
    await page.getByRole('button', { name: 'Print', exact: true }).click()
    if (selection === 'selected') await page.locator('#print-range').fill('1-2, 6, 100, 112')
    await page.clock.pauseAt(new Date(start.getTime() + 60_000))
    await page
      .locator('.print-options-modal .modal-footer .primary')
      .evaluate(button => (button as HTMLButtonElement).click())
    await page.clock.runFor(250)
    await expect(page.locator('html')).toHaveAttribute('data-print-requested', 'true', {
      timeout: 60_000,
    })
    const pdf = await page.pdf({ format: 'Letter', printBackground: true })
    const directory = mkdtempSync(join(tmpdir(), '900pdf-print-test-'))
    try {
      const file = join(directory, 'output.pdf')
      writeFileSync(file, pdf)
      const info = execFileSync('pdfinfo', [file], { ...popplerOptions, encoding: 'utf8' })
      const expected =
        selection === 'all' ? Array.from({ length: 112 }, (_, i) => i + 1) : [1, 2, 6, 100, 112]
      expect(info).toMatch(new RegExp(`^Pages:\\s+${expected.length}$`, 'm'))
      execFileSync('pdftoppm', ['-r', '36', '-png', file, join(directory, 'image')], popplerOptions)
      const images = readdirSync(directory)
        .filter(name => /^image-\d+\.png$/.test(name))
        .sort()
      expect(images).toHaveLength(expected.length)
      for (const [index, image] of images.entries()) {
        const data = readFileSync(join(directory, image)).toString('base64')
        const fraction = await page.evaluate(
          async ({ base64, number }) => {
            const image = new Image()
            image.src = `data:image/png;base64,${base64}`
            await image.decode()
            const canvas = document.createElement('canvas')
            canvas.width = image.naturalWidth
            canvas.height = image.naturalHeight
            const ctx = canvas.getContext('2d')!
            ctx.drawImage(image, 0, 0)
            const pixels = ctx.getImageData(0, 0, canvas.width, canvas.height).data
            let matches = 0
            let samples = 0
            for (let y = 0; y < canvas.height; y += 4) {
              for (let x = 0; x < canvas.width; x += 4) {
                const offset = (y * canvas.width + x) * 4
                if (
                  pixels[offset] === number &&
                  pixels[offset + 1] === 100 &&
                  pixels[offset + 2] === 200
                )
                  matches++
                samples++
              }
            }
            return matches / samples
          },
          { base64: data, number: expected[index] }
        )
        // A tiny, hidden, or severely clipped marker cannot pass.
        expect(fraction, `page ${index + 1} marker coverage`).toBeGreaterThan(0.5)
      }
    } finally {
      rmSync(directory, { recursive: true, force: true })
      await page.evaluate(() => window.dispatchEvent(new Event('afterprint')))
    }
  })
}

test('prints intrinsic page and overlay sizes independently of screen zoom', async ({ page }) => {
  await installPdfFixture(page, 1, true)
  await page.goto('/')
  await page.locator('.welcome-screen .welcome-open-btn').click()
  const screenImage = page.locator('.screen-page-frame .page-image')
  const zoomInput = page.locator('.zoom-input')
  await expect(screenImage).toBeVisible()
  const scenarios = [
    { zoom: 10, mode: 'actual-size', scale: 1 },
    { zoom: 100, mode: 'actual-size', scale: 1 },
    { zoom: 10, mode: 'fit-width', scale: 720 / 816 },
    { zoom: 10, mode: 'fit-page', scale: 720 / 816 },
    { zoom: 10, mode: 'custom-scale', scale: 0.8 },
  ]

  for (const [index, { zoom, mode, scale }] of scenarios.entries()) {
    await page.emulateMedia({ media: 'screen' })
    await zoomInput.fill(String(zoom))
    await zoomInput.press('Enter')
    await expect
      .poll(async () => (await screenImage.boundingBox())?.width)
      .toBe(Math.round((816 * zoom) / 100))

    await page.getByRole('button', { name: 'File', exact: true }).hover()
    await page.getByRole('button', { name: 'Print', exact: true }).click()
    await page.locator('#print-fit').selectOption(mode)
    if (mode === 'custom-scale') await page.locator('#print-scale').fill(String(scale * 100))

    // Measure the real print CSS synchronously when the toolbar hands off to the OS.
    const printButton = page.locator('.print-options-modal .modal-footer .primary')
    await page.emulateMedia({ media: 'print' })
    await printButton.evaluate(button => (button as HTMLButtonElement).click())
    const captureHandle = await page.waitForFunction(
      index => (window as FixtureWindow).fixturePrints[index],
      index
    )
    const capture = await captureHandle.jsonValue()

    expect(capture.imageVisible).toBe(true)
    expect(capture.screenImageVisible).toBe(false)
    // Chromium rounds zoomed layout to fractions of a CSS pixel.
    expect(capture.width).toBeCloseTo(816 * scale, 1)
    expect(capture.height).toBeCloseTo(1056 * scale, 1)
    expect(capture.imageWidth).toBeCloseTo(816 * scale, 1)
    expect(capture.frameOffset).toBeCloseTo(0, 1)
    expect(capture.formLeft).toBeCloseTo(96 * scale, 1)
    expect(capture.formTop).toBeCloseTo(96 * scale, 1)
    expect(capture.annotationLeft).toBeCloseTo(96 * scale, 1)
    expect(capture.annotationTop).toBeCloseTo(72 * scale, 1)

    await page.evaluate(() => window.dispatchEvent(new Event('afterprint')))
    await page.emulateMedia({ media: 'screen' })
    await expect(page.locator('.page-print-image')).toHaveCount(0)
    await expect(screenImage).toBeVisible()
  }
})

async function drawFreehandStroke(page: Page) {
  const frame = page.locator('.screen-page-frame').first()
  await expect(frame.locator('img.page-image')).toBeVisible()
  await page.getByRole('button', { name: 'Annotate', exact: true }).hover()
  await page.getByRole('button', { name: 'Freehand', exact: true }).click()
  const layer = frame.locator('.annotation-layer')
  const box = await layer.boundingBox()
  if (!box) throw new Error('The active page must have a drawing surface')
  const x = Math.round(box.x + 120)
  const y = Math.round(box.y + 170)
  await page.mouse.move(x, y)
  await page.mouse.down()
  await page.mouse.move(x + 65, y + 40)
  await page.mouse.move(x + 10, y + 70)
  await page.mouse.up()
  const savedStroke = layer.locator('.annotation-shape polyline')
  await expect(savedStroke).toBeVisible()
  return { savedStroke, x, y }
}

for (const rotation of [0, 90, 180, 270]) {
  test(`previews and flattens visible overlays on a cropped page at ${rotation} degrees`, async ({
    page,
  }) => {
    // These dimensions represent an asymmetric crop in displayed points.
    const dimensions =
      rotation % 180 === 0 ? { width: 440, height: 620 } : { width: 620, height: 440 }
    await installPdfFixture(page, 1, false, rotation, false, dimensions)
    await page.goto('/')
    await page.locator('.welcome-screen .welcome-open-btn').click()
    const frame = page.locator('.screen-page-frame').first()
    await expect(frame.locator('img.page-image')).toBeVisible()
    await page.getByRole('button', { name: 'Insert', exact: true }).hover()
    await page.getByRole('button', { name: 'Sign / initials', exact: true }).click()
    const dialog = page.getByRole('dialog', { name: 'Signatures and flattening' })
    await expect(dialog).toBeVisible()
    await dialog.locator('#signature-text').fill('Aster')
    await dialog.getByRole('button', { name: 'Place', exact: true }).first().click()
    await dialog.locator('#signature-kind').selectOption('initials')
    await dialog.locator('#signature-text').fill('AS')
    await dialog.getByRole('button', { name: 'Place', exact: true }).first().click()
    await dialog.locator('#signature-mode').selectOption('image')
    await dialog.locator('#signature-kind').selectOption('signature')
    await dialog.locator('#signature-label').fill('Image mark')
    await dialog.locator('#signature-image').setInputFiles({
      name: 'mark.png',
      mimeType: 'image/png',
      buffer: Buffer.from(PAGE_PREVIEW, 'base64'),
    })
    await expect(dialog.getByText('mark.png', { exact: true })).toBeVisible()
    await dialog.getByRole('button', { name: 'Place', exact: true }).first().click()
    await dialog.locator('#stamp-text').fill('CHECKED')
    await dialog.getByRole('button', { name: 'Place stamp', exact: true }).click()
    await dialog.locator('#watermark-text').fill('DRAFT')
    await dialog.getByRole('button', { name: 'Place on all pages', exact: true }).click()
    await dialog.getByRole('button', { name: 'Close', exact: true }).click()
    const layer = frame.locator('.annotation-layer')
    for (const value of ['Aster', 'AS', 'CHECKED', 'DRAFT']) {
      await expect(
        layer.locator('text').filter({ hasText: new RegExp(`^${value}$`) })
      ).toBeVisible()
    }
    await page.getByRole('button', { name: 'Annotate', exact: true }).focus()
    await drawFreehandStroke(page)
    await page.getByRole('button', { name: 'Insert', exact: true }).focus()
    await page.getByRole('button', { name: 'Insert', exact: true }).hover()
    await page.getByRole('button', { name: 'Sign / initials', exact: true }).click()
    const flattenDialog = page.getByRole('dialog', { name: 'Signatures and flattening' })
    await flattenDialog.getByRole('button', { name: 'Save flattened copy', exact: true }).click()
    await expect
      .poll(() => page.evaluate(() => (window as FixtureWindow).fixtureFlattenRequests.length))
      .toBe(1)
    const request = await page.evaluate(() => (window as FixtureWindow).fixtureFlattenRequests[0])
    expect(request.docId).toBe('cb95dea2-1997-4250-b8ac-5e842d490969')
    expect(request.outputPath).toBe('flattened.pdf')
    const placements = request.placements as Array<{
      kind: string
      text: string | null
      imageData: string | null
      pageIndex: number
      bounds: { x: number; y: number; width: number; height: number }
    }>
    expect(placements.map(item => item.kind)).toEqual([
      'signatureText',
      'initialsText',
      'signatureImage',
      'stamp',
      'watermark',
    ])
    const verifyPreview = async () => {
      const viewBox = (await layer.getAttribute('viewBox'))!.split(/\s+/).map(Number)
      for (const placement of placements) {
        expect(placement.pageIndex).toBe(0)
        const { x, y, width, height } = placement.bounds
        expect(x).toBeGreaterThanOrEqual(0)
        expect(y).toBeGreaterThanOrEqual(0)
        expect(x + width).toBeLessThanOrEqual(dimensions.width)
        expect(y + height).toBeLessThanOrEqual(dimensions.height)
        if (placement.kind === 'signatureImage') {
          const image = layer.locator('image').first()
          expect(await image.getAttribute('href')).toBe(placement.imageData)
          expect(
            (Number(await image.getAttribute('x')) / viewBox[2]) * dimensions.width
          ).toBeCloseTo(x, 4)
          expect(
            (Number(await image.getAttribute('y')) / viewBox[3]) * dimensions.height
          ).toBeCloseTo(dimensions.height - y - height, 4)
          expect(
            (Number(await image.getAttribute('width')) / viewBox[2]) * dimensions.width
          ).toBeCloseTo(width, 4)
          expect(
            (Number(await image.getAttribute('height')) / viewBox[3]) * dimensions.height
          ).toBeCloseTo(height, 4)
          expect(await image.getAttribute('preserveAspectRatio')).toBe('xMidYMid meet')
          continue
        }
        const fontSize =
          placement.kind === 'watermark'
            ? Math.max(18, Math.min(height * 0.42, 72))
            : placement.kind === 'stamp'
              ? Math.max(10, Math.min(height * 0.38, 34))
              : Math.max(10, Math.min(height * 0.46, 36))
        const text = layer.locator('text').filter({ hasText: new RegExp(`^${placement.text}$`) })
        const previewX = (Number(await text.getAttribute('x')) / viewBox[2]) * dimensions.width
        const previewY = (Number(await text.getAttribute('y')) / viewBox[3]) * dimensions.height
        const previewFont =
          (Number(await text.getAttribute('font-size')) / viewBox[2]) * dimensions.width
        expect(previewX).toBeCloseTo(x + width / 2, 4)
        expect(previewY).toBeCloseTo(dimensions.height - y - height / 2 + fontSize * 0.3, 2)
        expect(previewFont).toBeCloseTo(fontSize, 1)
        expect(await text.getAttribute('dominant-baseline')).toBe('alphabetic')
        if (placement.kind === 'stamp') {
          const border = text.locator('..').locator('rect')
          expect(
            (Number(await border.getAttribute('stroke-width')) / viewBox[2]) * dimensions.width
          ).toBeCloseTo(2, 1)
        }
      }
      const inkWidth = Number(
        await layer.locator('.annotation-shape polyline').getAttribute('stroke-width')
      )
      expect((inkWidth / viewBox[2]) * dimensions.width).toBeCloseTo(1.5, 1)
      return viewBox
    }
    const firstViewBox = await verifyPreview()
    const zoomInput = page.locator('.zoom-input')
    await zoomInput.fill('150')
    await zoomInput.press('Enter')
    await expect
      .poll(async () => (await layer.getAttribute('viewBox'))!.split(/\s+/).map(Number)[2])
      .not.toBe(firstViewBox[2])
    const viewBox = await verifyPreview()
    const ink = (
      request.annotations as Array<{
        annotationType: string
        pageIndex: number
        stroke?: Array<{ x: number; y: number }>
      }>
    ).find(item => item.annotationType === 'FreehandDraw')
    expect(ink?.pageIndex).toBe(0)
    expect(ink?.stroke?.length).toBeGreaterThan(1)
    const previewStroke = await layer
      .locator('.annotation-shape polyline')
      .evaluate(node =>
        Array.from((node as SVGPolylineElement).points, point => ({ x: point.x, y: point.y }))
      )
    expect(previewStroke).toHaveLength(ink!.stroke!.length)
    for (const [index, point] of ink!.stroke!.entries()) {
      expect((previewStroke[index].x / viewBox[2]) * dimensions.width).toBeCloseTo(point.x, 3)
      expect((previewStroke[index].y / viewBox[3]) * dimensions.height).toBeCloseTo(
        dimensions.height - point.y,
        3
      )
    }
    await expect(page.getByText('Flattened signed PDF copy saved.', { exact: true })).toBeVisible()
  })
}

test('fits a long watermark within a narrow rotated visible page', async ({ page }) => {
  const dimensions = { width: 140, height: 75 }
  await installPdfFixture(page, 1, false, 90, false, dimensions)
  await page.goto('/')
  await page.locator('.welcome-screen .welcome-open-btn').click()
  const layer = page.locator('.screen-page-frame .annotation-layer').first()
  await page.getByRole('button', { name: 'Insert', exact: true }).hover()
  await page.getByRole('button', { name: 'Sign / initials', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: 'Signatures and flattening' })
  await dialog.locator('#watermark-text').fill('A VERY LONG WATERMARK TEXT')
  await dialog.getByRole('button', { name: 'Place on all pages', exact: true }).click()
  await dialog.getByRole('button', { name: 'Save flattened copy', exact: true }).click()
  await expect
    .poll(() => page.evaluate(() => (window as FixtureWindow).fixtureFlattenRequests.length))
    .toBe(1)
  const request = await page.evaluate(() => (window as FixtureWindow).fixtureFlattenRequests[0])
  const placement = (
    request.placements as Array<{
      kind: string
      bounds: { x: number; y: number; width: number; height: number }
    }>
  )[0]
  expect(placement.kind).toBe('watermark')
  expect(placement.bounds).toEqual({ x: 14, y: 28.5, width: 112, height: 18 })
  const viewBox = (await layer.getAttribute('viewBox'))!.split(/\s+/).map(Number)
  const text = layer.locator('text').filter({ hasText: /^A VERY LONG WATERMARK TEXT$/ })
  const fontSize = (Number(await text.getAttribute('font-size')) / viewBox[2]) * dimensions.width
  expect(fontSize).toBeGreaterThan(0)
  expect(fontSize).toBeLessThan(18)
  expect((Number(await text.getAttribute('x')) / viewBox[2]) * dimensions.width).toBeCloseTo(70, 3)
  expect((Number(await text.getAttribute('y')) / viewBox[3]) * dimensions.height).toBeCloseTo(
    37.5 + fontSize * 0.3,
    1
  )
  expect(
    await text.evaluate(node => (node as SVGTextContentElement).getComputedTextLength())
  ).toBeLessThanOrEqual(viewBox[2] * 0.8 + 1)
})

test('freehand retains the bend of a mouse stroke after the pointer is released', async ({
  page,
}) => {
  await installPdfFixture(page, 1)
  await page.goto('/')
  await page.locator('.welcome-screen .welcome-open-btn').click()
  const { savedStroke, x, y } = await drawFreehandStroke(page)
  const points = await savedStroke.evaluate(node => {
    const line = node as SVGPolylineElement
    const toScreen = line.getScreenCTM()!
    return Array.from(line.points, point => {
      const { x, y } = point.matrixTransform(toScreen)
      return [Math.round(x), Math.round(y)]
    })
  })
  expect(points).toContainEqual([x, y])
  expect(points).toContainEqual([x + 65, y + 40])
  expect(points).toContainEqual([x + 10, y + 70])
})

test('undoes and redoes freehand annotations using the toolbar and keyboard', async ({ page }) => {
  await installPdfFixture(page, 1)
  await page.goto('/')
  const undo = page.getByRole('button', { name: 'Undo annotation' })
  const redo = page.getByRole('button', { name: 'Redo annotation' })
  await expect(undo).toBeDisabled()
  await expect(redo).toBeDisabled()
  await page.locator('.welcome-screen .welcome-open-btn').click()
  const { savedStroke } = await drawFreehandStroke(page)
  const points = await savedStroke.getAttribute('points')

  await expect(undo).toBeEnabled()
  await expect(redo).toBeDisabled()
  await page.keyboard.press('Control+z')
  await expect(savedStroke).toHaveCount(0)
  await expect(undo).toBeDisabled()
  await expect(redo).toBeEnabled()
  await page.keyboard.press('Control+y')
  await expect(savedStroke).toHaveAttribute('points', points!)
  await page.keyboard.press('Meta+z')
  await expect(savedStroke).toHaveCount(0)
  await page.keyboard.press('Meta+Shift+z')
  await expect(savedStroke).toHaveAttribute('points', points!)
  await page.keyboard.press('Control+z')
  await expect(savedStroke).toHaveCount(0)
  await page.keyboard.press('Control+Shift+z')
  await expect(savedStroke).toHaveAttribute('points', points!)

  await undo.click()
  await expect(savedStroke).toHaveCount(0)
  await redo.click()
  await expect(savedStroke).toHaveAttribute('points', points!)
})

test('uses the typed shortcut letter on AZERTY and QWERTZ layouts', async ({ page }) => {
  await installPdfFixture(page, 1)
  await page.goto('/')
  await page.locator('.welcome-screen .welcome-open-btn').click()
  const { savedStroke } = await drawFreehandStroke(page)
  const pageImage = page.locator('.screen-page-frame .page-image')

  // AZERTY Z occupies the physical W position. The capture listener for Close Tab runs first.
  await page.locator('body').dispatchEvent('keydown', { key: 'z', code: 'KeyW', ctrlKey: true })
  await expect(page.getByRole('button', { name: 'Redo annotation' })).toBeEnabled()
  await expect(pageImage).toBeVisible()
  await expect(savedStroke).toHaveCount(0)

  // QWERTZ Y occupies the physical Z position.
  await page.locator('body').dispatchEvent('keydown', { key: 'y', code: 'KeyZ', ctrlKey: true })
  await expect(savedStroke).toBeVisible()
  await expect(pageImage).toBeVisible()
})

test('loads the latest annotations when switching to an identical copy during Undo', async ({
  page,
}) => {
  await installPdfFixture(page, 1)
  await page.goto('/')
  await page.locator('.welcome-screen .welcome-open-btn').click()
  const { savedStroke } = await drawFreehandStroke(page)
  const undo = page.getByRole('button', { name: 'Undo annotation' })
  await page.evaluate(() => {
    const fixture = window as FixtureWindow
    fixture.fixtureSharedCopy = true
    fixture.fixtureHoldDelete = true
  })
  await undo.click()
  await expect(undo).toHaveAttribute('aria-busy', 'true')
  await page.getByRole('button', { name: 'File', exact: true }).hover()
  await page.getByRole('button', { name: 'Open PDF', exact: true }).click()
  await expect(page.getByRole('tab', { name: 'Second.pdf' })).toHaveAttribute(
    'aria-selected',
    'true'
  )
  await expect(page.locator('.screen-page-frame .page-image')).toBeVisible()
  await page.evaluate(() => (window as FixtureWindow).fixtureReleaseDelete!())
  await expect(undo).toHaveAttribute('aria-busy', 'false')
  await expect
    .poll(() => page.evaluate(() => (window as FixtureWindow).fixtureAnnotationReads))
    .toEqual(['cb95dea2-1997-4250-b8ac-5e842d490969', '13be6144-4cfa-49e1-93f5-cc9983fba606'])
  await expect(savedStroke).toHaveCount(0)
  await expect(undo).toBeDisabled()
})

test('keeps history shortcuts out of text fields and modal dialogs', async ({ page }) => {
  await installPdfFixture(page, 1)
  await page.goto('/')
  await page.locator('.welcome-screen .welcome-open-btn').click()
  const { savedStroke } = await drawFreehandStroke(page)
  const undo = page.getByRole('button', { name: 'Undo annotation' })
  await expect(undo).toBeEnabled()

  const zoom = page.getByRole('textbox', { name: 'Zoom level' })
  await zoom.focus()
  await page.keyboard.press('Control+z')
  await page.keyboard.press('Meta+z')
  await expect(savedStroke).toBeVisible()

  await page.getByRole('button', { name: 'File', exact: true }).hover()
  await page.getByRole('button', { name: 'Print', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: 'Print options', exact: true })
  await expect(dialog).toBeFocused()
  await expect(undo).toBeDisabled()
  await page.keyboard.press('Control+z')
  await expect(savedStroke).toBeVisible()
  await expect
    .poll(() => page.evaluate(() => (window as FixtureWindow).fixtureAnnotationDeletes.length))
    .toBe(0)
  await page.keyboard.press('Escape')

  await expect(undo).toBeEnabled()
  await page.keyboard.press('Control+z')
  await expect(savedStroke).toHaveCount(0)
})

test('handles a failed undo, then keeps its retry bound to the original tab', async ({ page }) => {
  await installPdfFixture(page, 1)
  await page.goto('/')
  await page.locator('.welcome-screen .welcome-open-btn').click()
  const { savedStroke } = await drawFreehandStroke(page)
  const undo = page.getByRole('button', { name: 'Undo annotation' })
  const redo = page.getByRole('button', { name: 'Redo annotation' })
  await page.evaluate(() => {
    ;(window as FixtureWindow).fixtureFailDelete = true
  })
  await undo.click()
  await expect(page.getByText('Could not undo or redo the annotation. Try again.')).toBeVisible()
  await expect(page.getByText(/private-history-details/)).toHaveCount(0)
  await expect(savedStroke).toBeVisible()
  await expect(undo).toBeEnabled()

  await page.evaluate(() => {
    const fixture = window as FixtureWindow
    fixture.fixtureFailDelete = false
    fixture.fixtureHoldDelete = true
  })
  await undo.click()
  await expect(undo).toHaveAttribute('aria-busy', 'true')
  await expect(undo).toBeDisabled()
  await expect(redo).toBeDisabled()

  await page.getByRole('button', { name: 'File', exact: true }).hover()
  await page.getByRole('button', { name: 'Open PDF', exact: true }).click()
  await expect(page.getByRole('tab', { name: 'Second.pdf' })).toHaveAttribute(
    'aria-selected',
    'true'
  )
  await page.keyboard.press('Control+z')
  await expect(undo).toBeDisabled()
  await expect(redo).toBeDisabled()

  // Returning before desktop IPC settles must never display the stale stroke.
  const originalTab = page.getByRole('tab', { name: 'Synthetic.pdf' })
  await originalTab.click()
  await expect(originalTab).toHaveAttribute('aria-selected', 'true')
  await expect(savedStroke).toHaveCount(0)
  const annotationReads = () =>
    page.evaluate(() => (window as FixtureWindow).fixtureAnnotationReads)
  const originalDocId = 'cb95dea2-1997-4250-b8ac-5e842d490969'
  // The unselected tab must cancel its pending annotation read.
  await expect.poll(annotationReads).toEqual([originalDocId])

  const deletes = await page.evaluate(() => {
    const fixture = window as FixtureWindow
    fixture.fixtureReleaseDelete!()
    return fixture.fixtureAnnotationDeletes
  })
  expect(deletes).toHaveLength(2)
  expect(deletes[1]).toEqual(deletes[0])
  expect(deletes[0].docId).toBe(originalDocId)
  await expect.poll(annotationReads).toEqual([originalDocId, originalDocId])
  await expect(undo).toHaveAttribute('aria-busy', 'false')
  await expect(savedStroke).toHaveCount(0)
  await expect(undo).toBeDisabled()
  await expect(redo).toBeDisabled()
})

test('keeps the open document and annotations visible after a runtime error', async ({ page }) => {
  await installPdfFixture(page, 1, true)
  await page.goto('/')
  await page.locator('.welcome-screen .welcome-open-btn').click()
  await expect(page.locator('.screen-page-frame .page-image')).toBeVisible()
  await expect(page.locator('.annotation-shape').first()).toBeVisible()
  await page.evaluate(() => {
    window.dispatchEvent(new ErrorEvent('error', { message: 'runtime probe' }))
  })
  await expect(page.locator('.screen-page-frame .page-image')).toBeVisible()
  await expect(page.locator('.annotation-shape').first()).toBeVisible()
  await expect(
    page.getByText('900PDF failed during frontend startup.', { exact: false })
  ).toHaveCount(0)
})
