import { expect, test, type Page } from '@playwright/test'

const FIRST_ID = 'cb95dea2-1997-4250-b8ac-5e842d490969'
const SECOND_ID = '32fcae42-633a-4a2d-b7a1-846e385aaa42'

interface Call {
  command: string
  args: Record<string, unknown>
}

type FixtureWindow = Window & {
  formCloseFixture: {
    calls: Call[]
    choosePath: (path: string | null) => void
    nativeEvent: (event: string, payload?: unknown) => void
    finishSave: () => void
  }
}

async function installPdfFixture(
  page: Page,
  closeGuardFailure?: 'listen' | 'ready',
  field: { label?: string; value?: string; maxLength?: number; multiline?: boolean } = {}
): Promise<void> {
  await page.addInitScript(
    ({ firstId, secondId, preview, closeGuardFailure, field }) => {
      const callbacks = new Map<number, (event: unknown) => void>()
      const listeners = new Map<string, number>()
      let nextCallback = 1
      let chosenPath: string | null = null
      let finishSave: () => void = () => undefined
      const calls: Call[] = []

      Object.assign(window, {
        isTauri: true,
        formCloseFixture: {
          calls,
          choosePath(path: string | null) {
            chosenPath = path
          },
          nativeEvent(event: string, payload?: unknown) {
            const id = listeners.get(event)
            if (id === undefined) throw new Error(`Missing listener for ${event}`)
            callbacks.get(id)?.({ event, id, payload })
          },
          finishSave() {
            finishSave()
          },
        },
        __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
        __TAURI_INTERNALS__: {
          transformCallback(callback: (event: unknown) => void) {
            const id = nextCallback++
            callbacks.set(id, callback)
            return id
          },
          unregisterCallback(id: number) {
            callbacks.delete(id)
          },
          metadata: { currentWindow: { label: 'main' }, currentWebview: { label: 'main' } },
          async invoke(command: string, args: Record<string, unknown> = {}) {
            switch (command) {
              case 'plugin:event|listen':
                if (
                  closeGuardFailure === 'listen' &&
                  args.event === 'desktop-close-tab-requested'
                ) {
                  throw new Error('Desktop tab-close listener could not start')
                }
                listeners.set(String(args.event), Number(args.handler))
                return args.handler
              case 'plugin:event|emit':
                if (closeGuardFailure === 'ready' && args.event === 'desktop-close-guard-ready') {
                  throw new Error('Desktop close guard did not acknowledge readiness')
                }
                calls.push({ command, args })
                return null
              case 'close_document':
                calls.push({ command, args })
                return null
              case 'plugin:dialog|open':
                return '/tmp/First.pdf'
              case 'plugin:dialog|save':
                calls.push({ command, args })
                return chosenPath
              case 'save_file':
                calls.push({ command, args })
                return args.docId
              case 'save_filled_form':
                calls.push({ command, args })
                if (args.outputPath === '/tmp/unwritable.pdf') {
                  throw { kind: 'FileSystem', message: 'Destination is unwritable' }
                }
                return await new Promise(resolve => {
                  finishSave = () => resolve({ outputPath: args.outputPath, fieldCount: 1 })
                })
              case 'open_file': {
                const fileName = String(args.path).split('/').at(-1)
                return {
                  docId: fileName === 'First.pdf' ? firstId : secondId,
                  fileName,
                  title: fileName,
                  author: '',
                  pageCount: 1,
                  fileSize: 1234,
                  hasForms: true,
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
                return { width: 612, height: 792 }
              case 'render_thumbnail':
                return preview
              case 'extract_page_text_layer':
                return { pageIndex: args.pageIndex, rotation: 0, spans: [] }
              case 'search_document':
                return args.query === 'sample'
                  ? [
                      {
                        pageIndex: 0,
                        text: 'sample',
                        bounds: [
                          { x: 60, y: 680, width: 40, height: 12 },
                          { x: 60, y: 620, width: 40, height: 12 },
                        ],
                      },
                    ]
                  : []
              case 'get_form_fields':
                return [
                  {
                    name: 'Customer',
                    fieldType: 'text',
                    label: 'Customer name',
                    value: 'Original value',
                    defaultValue: null,
                    required: false,
                    readOnly: false,
                    multiline: false,
                    maxLength: null,
                    ...field,
                    options: [],
                    widgets: [
                      {
                        pageIndex: 0,
                        rotation: 0,
                        rect: { left: 72, right: 216, top: 720, bottom: 690 },
                        exportValue: null,
                      },
                    ],
                  },
                ]
              case 'get_all_settings':
                return {}
              default:
                return []
            }
          },
        },
      })
    },
    {
      firstId: FIRST_ID,
      field,
      secondId: SECOND_ID,
      closeGuardFailure,
      preview:
        'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGNQi1/1HwAEDQIvCWrZ6AAAAABJRU5ErkJggg==',
    }
  )
}

function nativeEvent(page: Page, event: string, payload?: unknown): Promise<void> {
  return page.evaluate(
    ({ event, payload }) => {
      ;(window as FixtureWindow).formCloseFixture.nativeEvent(event, payload)
    },
    { event, payload }
  )
}

function callsFor(page: Page, command: string): Promise<Call[]> {
  return page.evaluate(command => {
    return (window as FixtureWindow).formCloseFixture.calls.filter(call => call.command === command)
  }, command)
}

function didEmit(page: Page, event: string): Promise<boolean> {
  return callsFor(page, 'plugin:event|emit').then(calls =>
    calls.some(call => call.args.event === event)
  )
}

function formField(page: Page) {
  return page.locator('.screen-page-frame').getByRole('textbox', { name: 'Customer name' })
}

async function openFirstWithDraft(page: Page): Promise<void> {
  await installPdfFixture(page)
  await page.goto('/')
  await page.locator('.welcome-open-btn').click()
  await expect(formField(page)).toHaveValue('Original value')
  await formField(page).fill('First draft')
  await expect(page).toHaveTitle('• First.pdf — 900PDF')
}

async function openSecond(page: Page): Promise<void> {
  await nativeEvent(page, 'desktop-open-paths', ['/tmp/Second.pdf'])
  await expect(page.getByRole('tab', { name: 'Second.pdf' })).toHaveAttribute(
    'aria-selected',
    'true'
  )
}

test('cancelling an inactive form close keeps its draft and selection', async ({ page }) => {
  await openFirstWithDraft(page)
  await openSecond(page)
  const closeFirst = page.getByRole('button', { name: 'Close First.pdf' })
  await closeFirst.click()
  const prompt = page.getByRole('dialog', { name: 'Unsaved Changes' })
  await expect(prompt).toContainText('First.pdf has unsaved form entries')
  await expect(prompt.getByRole('button', { name: 'Cancel' })).toBeFocused()
  await page.keyboard.press('Shift+Tab')
  await expect(prompt.getByRole('button', { name: 'Save Filled Copy' })).toBeFocused()
  await page.keyboard.press('Escape')
  await expect(prompt).toHaveCount(0)
  await expect(closeFirst).toBeFocused()
  await expect(page.getByRole('tab', { name: 'Second.pdf' })).toHaveAttribute(
    'aria-selected',
    'true'
  )
  expect(await callsFor(page, 'close_document')).toEqual([])

  await page.getByRole('tab', { name: 'First.pdf' }).click()
  await expect(formField(page)).toHaveValue('First draft')
})

test('keyboard close from a form field can discard and close the active tab', async ({ page }) => {
  await openFirstWithDraft(page)
  await formField(page).press('Control+w')
  const prompt = page.getByRole('dialog', { name: 'Unsaved Changes' })
  await expect(prompt).toContainText('First.pdf has unsaved form entries')
  await prompt.getByRole('button', { name: 'Discard' }).click()
  await expect(page.locator('.welcome-open-btn')).toBeVisible()
  expect(await callsFor(page, 'close_document')).toEqual([
    { command: 'close_document', args: { docId: FIRST_ID } },
  ])

  await page.locator('.welcome-open-btn').click()
  await expect(formField(page)).toHaveValue('Original value')
})

test('a cancelled picker or failed save keeps the inactive form open until a successful write', async ({
  page,
}) => {
  await openFirstWithDraft(page)
  await openSecond(page)
  await page.getByRole('button', { name: 'Close First.pdf' }).click()
  const prompt = page.getByRole('dialog', { name: 'Unsaved Changes' })
  const save = prompt.getByRole('button', { name: 'Save Filled Copy' })

  await save.click()
  await expect.poll(async () => (await callsFor(page, 'plugin:dialog|save')).length).toBe(1)
  await expect(save).toBeEnabled()
  expect(await callsFor(page, 'save_filled_form')).toEqual([])
  expect(await callsFor(page, 'close_document')).toEqual([])

  await page.evaluate(() =>
    (window as FixtureWindow).formCloseFixture.choosePath('/tmp/unwritable.pdf')
  )
  await save.click()
  await expect(prompt.getByRole('alert')).toContainText('Destination is unwritable')
  expect(await callsFor(page, 'close_document')).toEqual([])

  await page.evaluate(() =>
    (window as FixtureWindow).formCloseFixture.choosePath('/tmp/filled.pdf')
  )
  await save.click()
  await expect.poll(async () => (await callsFor(page, 'save_filled_form')).length).toBe(2)
  await nativeEvent(page, 'desktop-close-requested')
  await expect(prompt.getByRole('button', { name: 'Cancel' })).toBeDisabled()
  expect(await callsFor(page, 'close_document')).toEqual([])
  expect(await didEmit(page, 'desktop-close-confirmed')).toBe(false)
  await expect.poll(() => didEmit(page, 'desktop-close-cancelled')).toBe(true)

  await page.evaluate(() => (window as FixtureWindow).formCloseFixture.finishSave())
  await expect(prompt).toHaveCount(0)
  await expect(formField(page)).toHaveValue('Original value')
  expect(await callsFor(page, 'close_document')).toEqual([
    { command: 'close_document', args: { docId: FIRST_ID } },
  ])
  expect((await callsFor(page, 'save_filled_form')).at(-1)?.args).toEqual({
    docId: FIRST_ID,
    outputPath: '/tmp/filled.pdf',
    values: [{ fieldName: 'Customer', value: 'First draft' }],
  })
})

test('native close asks about every dirty form and a late cancel preserves earlier drafts', async ({
  page,
}) => {
  await openFirstWithDraft(page)
  await openSecond(page)
  await formField(page).fill('Second draft')
  await nativeEvent(page, 'desktop-close-requested')

  const prompt = page.getByRole('dialog', { name: 'Unsaved Changes' })
  await expect(prompt).toContainText('First.pdf has unsaved form entries')
  await prompt.getByRole('button', { name: 'Discard' }).click()
  await expect(prompt).toContainText('Second.pdf has unsaved form entries')
  await expect(prompt.getByRole('button', { name: 'Cancel' })).toBeFocused()
  await prompt.getByRole('button', { name: 'Cancel' }).click()
  await expect(prompt).toHaveCount(0)
  expect(await didEmit(page, 'desktop-close-confirmed')).toBe(false)
  await expect.poll(() => didEmit(page, 'desktop-close-cancelled')).toBe(true)
  expect(await callsFor(page, 'close_document')).toEqual([])
  await expect(formField(page)).toHaveValue('Second draft')
  await page.getByRole('tab', { name: 'First.pdf' }).click()
  await expect(formField(page)).toHaveValue('First draft')

  await nativeEvent(page, 'desktop-close-requested')
  await expect(prompt).toContainText('First.pdf has unsaved form entries')
  await prompt.getByRole('button', { name: 'Discard' }).click()
  await expect(prompt).toContainText('Second.pdf has unsaved form entries')
  await prompt.getByRole('button', { name: 'Discard' }).click()
  await expect.poll(() => didEmit(page, 'desktop-close-confirmed')).toBe(true)
})

test('Save As leaves both form drafts pending and a filled copy clears only its own tab', async ({
  page,
}) => {
  await openFirstWithDraft(page)
  await openSecond(page)
  await formField(page).fill('Second draft')
  await page.evaluate(() => (window as FixtureWindow).formCloseFixture.choosePath('review.pdf'))
  await page.getByRole('button', { name: 'File', exact: true }).hover()
  await page.getByRole('button', { name: 'Save As', exact: true }).click()
  await expect
    .poll(() => callsFor(page, 'save_file'))
    .toEqual([{ command: 'save_file', args: { docId: SECOND_ID, outputPath: 'review.pdf' } }])
  await expect(page.getByText('File saved successfully.', { exact: true })).toBeVisible()
  expect(await callsFor(page, 'save_filled_form')).toEqual([])
  await expect(page).toHaveTitle('• Second.pdf — 900PDF')
  await nativeEvent(page, 'desktop-close-requested')
  const prompt = page.getByRole('dialog', { name: 'Unsaved Changes' })
  await expect(prompt).toContainText('First.pdf has unsaved form entries')
  await page.evaluate(() =>
    (window as FixtureWindow).formCloseFixture.choosePath('first-filled.pdf')
  )
  await prompt.getByRole('button', { name: 'Save Filled Copy' }).click()
  await expect
    .poll(() => callsFor(page, 'save_filled_form'))
    .toEqual([
      {
        command: 'save_filled_form',
        args: {
          docId: FIRST_ID,
          outputPath: 'first-filled.pdf',
          values: [{ fieldName: 'Customer', value: 'First draft' }],
        },
      },
    ])
  await page.evaluate(() => (window as FixtureWindow).formCloseFixture.finishSave())
  await expect(prompt).toContainText('Second.pdf has unsaved form entries')
  await prompt.getByRole('button', { name: 'Cancel' }).click()
  await expect.poll(() => didEmit(page, 'desktop-close-cancelled')).toBe(true)
  expect(await didEmit(page, 'desktop-close-confirmed')).toBe(false)
  expect(await callsFor(page, 'close_document')).toEqual([])
  await expect(formField(page)).toHaveValue('Second draft')
  await expect(page).toHaveTitle('• Second.pdf — 900PDF')
  await page.getByRole('tab', { name: 'First.pdf' }).click()
  await expect(formField(page)).toHaveValue('First draft')
  await expect(page).toHaveTitle('First.pdf — 900PDF')
  await nativeEvent(page, 'desktop-close-requested')
  await expect(prompt).toContainText('Second.pdf has unsaved form entries')
  await prompt.getByRole('button', { name: 'Cancel' }).click()
  await expect(prompt).toHaveCount(0)
})

test('an edit during a filled copy stays unsaved after switching tabs and cancelling quit', async ({
  page,
}) => {
  await openFirstWithDraft(page)
  await page.getByRole('tab', { name: 'Forms' }).click()
  await page.evaluate(() => (window as FixtureWindow).formCloseFixture.choosePath('initial.pdf'))
  const save = page.getByRole('button', { name: 'Save Filled Copy' })
  await save.click()
  await expect
    .poll(() => callsFor(page, 'save_filled_form'))
    .toEqual([
      {
        command: 'save_filled_form',
        args: {
          docId: FIRST_ID,
          outputPath: 'initial.pdf',
          values: [{ fieldName: 'Customer', value: 'First draft' }],
        },
      },
    ])
  await formField(page).fill('Updated draft')
  await openSecond(page)
  await expect(formField(page)).toHaveValue('Original value')
  await nativeEvent(page, 'desktop-close-requested')
  await expect.poll(() => didEmit(page, 'desktop-close-cancelled')).toBe(true)
  await expect(save).toBeDisabled()
  await page.evaluate(() => (window as FixtureWindow).formCloseFixture.finishSave())
  await expect(save).toBeEnabled()
  await expect(page).toHaveTitle('Second.pdf — 900PDF')
  await nativeEvent(page, 'desktop-close-requested')
  const prompt = page.getByRole('dialog', { name: 'Unsaved Changes' })
  await expect(prompt).toContainText('First.pdf has unsaved form entries')
  await prompt.getByRole('button', { name: 'Cancel' }).click()
  await page.getByRole('tab', { name: 'First.pdf' }).click()
  await expect(formField(page)).toHaveValue('Updated draft')
  await expect(page).toHaveTitle('• First.pdf — 900PDF')
  expect(await didEmit(page, 'desktop-close-confirmed')).toBe(false)
  expect(await callsFor(page, 'close_document')).toEqual([])
  expect(await callsFor(page, 'save_filled_form')).toHaveLength(1)
})

for (const [value, type] of [
  ['31/12/2026', 'text'],
  ['2026-02-29', 'text'],
  ['2024-02-29', 'date'],
] as const) {
  test(`keeps the original date ${value} visible in both form editors`, async ({ page }) => {
    await installPdfFixture(page, undefined, { label: 'Start date', value })
    await page.goto('/')
    await page.locator('.welcome-open-btn').click()
    await page.getByRole('tab', { name: 'Forms' }).click()
    const viewer = page.locator('.screen-page-frame .form-control-text')
    const sidebar = page.locator('.form-sidebar-input')
    for (const editor of [viewer, sidebar]) {
      await expect(editor).toHaveAttribute('type', type)
      await expect(editor).toHaveValue(value)
    }
    const updated = type === 'date' ? '2026-03-01' : '01/03/2026'
    await sidebar.fill(updated)
    await expect(viewer).toHaveValue(updated)
    await page.getByRole('button', { name: 'Reset', exact: true }).click()
    await expect(viewer).toHaveValue(value)
    await expect(sidebar).toHaveValue(value)
  })
}

for (const saved of ['2026-03-01', '']) {
  test(`keeps a newer non-ISO draft visible when a saved ${saved ? 'ISO' : 'empty'} date returns`, async ({
    page,
  }) => {
    await installPdfFixture(page, undefined, { label: 'Start date', value: '31/12/2026' })
    await page.goto('/')
    await page.locator('.welcome-open-btn').click()
    await page.getByRole('tab', { name: 'Forms' }).click()
    const viewer = page.locator('.screen-page-frame .form-control-text')
    const sidebar = page.locator('.form-sidebar-input')
    const save = page.getByRole('button', { name: 'Save Filled Copy' })
    await viewer.fill(saved)
    await page.evaluate(() => (window as FixtureWindow).formCloseFixture.choosePath('date.pdf'))
    await save.click()
    await expect
      .poll(() => callsFor(page, 'save_filled_form'))
      .toEqual([
        {
          command: 'save_filled_form',
          args: {
            docId: FIRST_ID,
            outputPath: 'date.pdf',
            values: [{ fieldName: 'Customer', value: saved }],
          },
        },
      ])
    await sidebar.fill('02/03/2026')
    await page.evaluate(() => (window as FixtureWindow).formCloseFixture.finishSave())
    await expect(save).toBeEnabled()
    await expect(page).toHaveTitle('• First.pdf — 900PDF')
    for (const editor of [viewer, sidebar]) {
      await expect(editor).toHaveAttribute('type', 'text')
      await expect(editor).toHaveValue('02/03/2026')
    }
    await page.getByRole('button', { name: 'Reset', exact: true }).click()
    for (const editor of [viewer, sidebar]) {
      await expect(editor).toHaveAttribute('type', 'date')
      await expect(editor).toHaveValue(saved)
    }
  })
}

for (const multiline of [false, true]) {
  test(`retains all form characters until corrected in a ${multiline ? 'multiline' : 'single-line'} field`, async ({
    page,
  }) => {
    await installPdfFixture(page, undefined, { value: '𠮷A', maxLength: 2, multiline })
    await page.goto('/')
    await page.locator('.welcome-open-btn').click()
    await page.getByRole('tab', { name: 'Forms' }).click()
    const viewer = formField(page)
    const sidebar = page.locator('.form-sidebar-input')
    const save = page.getByRole('button', { name: 'Save Filled Copy' })
    await expect(viewer).toHaveValue('𠮷A')
    await expect(sidebar).toHaveValue('𠮷A')
    await expect(save).toBeEnabled()

    await viewer.fill('')
    await page.keyboard.insertText('𠮷AB')
    for (const editor of [viewer, sidebar]) {
      await expect(editor).toHaveValue('𠮷AB')
      await expect(editor).toHaveAttribute('aria-invalid', 'true')
    }
    await expect(save).toBeDisabled()
    expect(await callsFor(page, 'save_filled_form')).toEqual([])

    await sidebar.fill('')
    const session = await page.context().newCDPSession(page)
    try {
      await session.send('Input.imeSetComposition', {
        text: '𠮷B',
        selectionStart: 3,
        selectionEnd: 3,
      })
      await session.send('Input.insertText', { text: '𠮷B' })
    } finally {
      await session.detach()
    }
    await expect(viewer).toHaveValue('𠮷B')
    await expect(sidebar).toHaveValue('𠮷B')
    await expect(save).toBeEnabled()
    await page.evaluate(() => (window as FixtureWindow).formCloseFixture.choosePath('filled.pdf'))
    await save.click()
    await expect
      .poll(() => callsFor(page, 'save_filled_form'))
      .toEqual([
        {
          command: 'save_filled_form',
          args: {
            docId: FIRST_ID,
            outputPath: 'filled.pdf',
            values: [{ fieldName: 'Customer', value: '𠮷B' }],
          },
        },
      ])
    await page.evaluate(() => (window as FixtureWindow).formCloseFixture.finishSave())
    await expect(page).toHaveTitle('First.pdf — 900PDF')
    await expect(viewer).toHaveValue('𠮷B')
  })
}

test('the native Close Tab shortcut closes an empty window', async ({ page }) => {
  await installPdfFixture(page)
  await page.goto('/')
  await expect.poll(() => didEmit(page, 'desktop-close-guard-ready')).toBe(true)
  await nativeEvent(page, 'desktop-close-tab-requested')
  await expect.poll(() => didEmit(page, 'desktop-close-confirmed')).toBe(true)
  await expect(page.getByRole('dialog')).toHaveCount(0)
})

for (const failure of ['listen', 'ready'] as const) {
  test(`keeps forms read-only if native close guard startup fails at ${failure}`, async ({
    page,
  }) => {
    await installPdfFixture(page, failure)
    await page.goto('/')
    const warning = page.getByRole('alert')
    await expect(warning).toContainText('Form and page object editing are unavailable')
    await page.locator('.welcome-open-btn').click()

    await expect(page.locator('.screen-page-frame .page-image')).toBeVisible()
    await expect(formField(page)).toHaveValue('Original value')
    await expect(formField(page)).toBeDisabled()
    await expect(page.getByRole('tab', { name: 'Forms' })).toHaveCount(0)
    await expect(page.getByRole('tab', { name: 'Thumbnails' })).toBeVisible()
    await expect(warning).toContainText('You can still read PDFs.')
    await page.getByRole('button', { name: 'Insert', exact: true }).hover()
    for (const name of ['Inspect objects', 'Replace text', 'Text box']) {
      await expect(page.getByRole('button', { name, exact: true })).toBeDisabled()
    }
    await page.mouse.move(1, 1)
    await expect(page).toHaveTitle('First.pdf — 900PDF')

    await page.keyboard.press('Control+f')
    const search = page.getByRole('search', { name: 'Document search' })
    const query = search.getByRole('searchbox')
    await expect(query).toBeFocused()
    await query.fill('sample')
    await expect(search.getByRole('status')).toHaveText('Page 1 of 2')
    await search.getByRole('button', { name: /Next match/ }).click()
    await expect(search.getByRole('status')).toHaveText('Page 2 of 2')
    await search.getByRole('button', { name: /Close search/ }).click()
    await expect(search).toHaveCount(0)
    await expect(formField(page)).toBeDisabled()

    await page.keyboard.press('Control+w')
    await expect(page.locator('.welcome-open-btn')).toBeVisible()
    await expect(page.getByRole('dialog')).toHaveCount(0)
    expect(await callsFor(page, 'close_document')).toEqual([
      { command: 'close_document', args: { docId: FIRST_ID } },
    ])
  })
}
