import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import {
  closeDocument,
  getFormFields,
  getRecentFiles,
  openFile,
  reorderPages,
  saveFile,
  saveFilledForm,
  type DocumentInfo,
  type PdfFormField,
} from '$lib/api/pdf/index.js'
import { clearStubbedGlobals } from '$lib/test/module-harness.js'
import { createDocumentStore } from '../document/index.js'
import { createFormStore, createSynchronizedFormStore } from './index.js'

function stubSvelteGlobals(): void {
  const derived = (<T>(value: T) => value) as (<T>(value: T) => T) & {
    by: <T>(compute: () => T) => T
  }
  derived.by = <T>(compute: () => T) => compute()
  vi.stubGlobal('$state', <T>(value: T) => value)
  vi.stubGlobal('$derived', derived)
}

vi.hoisted(() => {
  const derived = (<T>(value: T) => value) as (<T>(value: T) => T) & {
    by: <T>(compute: () => T) => T
  }
  derived.by = <T>(compute: () => T) => compute()
  vi.stubGlobal('$state', <T>(value: T) => value)
  vi.stubGlobal('$derived', derived)
})

vi.mock('$lib/api/pdf/index.js', () => ({
  closeDocument: vi.fn(),
  getFormFields: vi.fn(),
  getRecentFiles: vi.fn(),
  openFile: vi.fn(),
  reorderPages: vi.fn(),
  saveFile: vi.fn(),
  saveFilledForm: vi.fn(),
}))

const mockedGetFormFields = vi.mocked(getFormFields)
const mockedSaveFilledForm = vi.mocked(saveFilledForm)

function buildField(overrides: Partial<PdfFormField> = {}): PdfFormField {
  return {
    name: 'applicant.name',
    label: 'Applicant name',
    fieldType: 'text',
    value: 'Sam',
    readOnly: false,
    required: false,
    multiline: false,
    maxLength: null,
    options: [],
    widgets: [
      {
        pageIndex: 0,
        rect: { left: 72, bottom: 650, right: 260, top: 674 },
        exportValue: null,
      },
    ],
    ...overrides,
  }
}

function buildDocument(docId: string): DocumentInfo {
  return {
    docId,
    title: docId,
    fileName: 'form.pdf',
    fileSize: 500,
    pageCount: 2,
    author: '',
    hasForms: true,
    hasDigitalSignatures: false,
    isEncrypted: false,
    pdfVersion: '1.7',
  }
}

function deferred<T>(): { promise: Promise<T>; resolve: (value: T) => void } {
  let resolve!: (value: T) => void
  const promise = new Promise<T>(done => {
    resolve = done
  })
  return { promise, resolve }
}

beforeEach(() => {
  stubSvelteGlobals()
  vi.resetAllMocks()
})

afterEach(() => {
  clearStubbedGlobals()
})

describe('formStore', () => {
  it('keeps form drafts with each tab through saves, switches, and reordered widgets', async () => {
    const field = buildField()
    vi.mocked(getRecentFiles).mockResolvedValue([])
    vi.mocked(openFile)
      .mockResolvedValueOnce(buildDocument('first'))
      .mockResolvedValueOnce(buildDocument('second'))
      .mockResolvedValueOnce(buildDocument('reordered-first'))
    vi.mocked(saveFile).mockResolvedValueOnce('saved-first')
    vi.mocked(reorderPages).mockResolvedValueOnce(buildDocument('reordered-first'))
    vi.mocked(closeDocument).mockResolvedValueOnce(undefined)
    mockedGetFormFields.mockImplementation(async id => {
      if (id === 'second') return [buildField({ value: 'Other document' })]
      if (id === 'reordered-first') {
        return [buildField({ widgets: field.widgets.map(widget => ({ ...widget, pageIndex: 1 })) })]
      }
      return [field]
    })
    const documents = createDocumentStore()
    const store = createSynchronizedFormStore(documents)
    const waitForDocument = (id: string) => vi.waitFor(() => expect(store.currentDocId).toBe(id))

    await documents.openDocumentByPath('/first.pdf')
    await waitForDocument('first')
    store.setValue(field.name, 'First draft')
    await documents.saveDocument('first', '/first.pdf')
    await waitForDocument('saved-first')
    expect(store.valueFor(field.name)).toBe('First draft')
    expect(store.dirty).toBe(true)

    await documents.openDocumentByPath('/second.pdf')
    await waitForDocument('second')
    expect(store.valueFor(field.name)).toBe('Other document')
    store.setValue(field.name, 'Second draft')
    await documents.reorderDocument('saved-first', [1, 0], '/first.pdf')
    expect(store.currentDocId).toBe('second')
    expect(store.valueFor(field.name)).toBe('Second draft')

    documents.setActiveDocument('reordered-first')
    await waitForDocument('reordered-first')
    expect(store.valueFor(field.name)).toBe('First draft')
    expect(store.fieldsByPage.get(0)).toBeUndefined()
    expect(store.fieldsByPage.get(1)?.[0].name).toBe(field.name)

    await documents.closeDocument('reordered-first')
    await waitForDocument('second')
    expect(store.valueFor(field.name)).toBe('Second draft')
    await documents.openDocumentByPath('/first.pdf')
    await waitForDocument('reordered-first')
    expect(store.valueFor(field.name)).toBe('Sam')
  })

  it('loads fields and tracks draft updates by page', async () => {
    mockedGetFormFields.mockResolvedValueOnce([buildField()])
    const store = createFormStore()

    await store.loadForms('doc-1')

    expect(store.currentDocId).toBe('doc-1')
    expect(store.fields).toHaveLength(1)
    expect(store.fieldsByPage.get(0)?.[0]?.name).toBe('applicant.name')
    expect(store.valueFor('applicant.name')).toBe('Sam')

    store.setValue('applicant.name', 'Morgan')

    expect(store.dirty).toBe(true)
    expect(store.valueFor('applicant.name')).toBe('Morgan')
    expect(store.updates()).toEqual([{ fieldName: 'applicant.name', value: 'Morgan' }])
  })

  it('only replaces widget appearances that have corresponding controls', async () => {
    const text = buildField({ readOnly: true })
    mockedGetFormFields.mockResolvedValueOnce([
      text,
      buildField({ fieldType: 'signature', name: 'signed' }),
      buildField({ fieldType: 'unsupported', name: 'custom' }),
    ])
    const store = createFormStore()
    await store.loadForms('doc-1')
    expect(store.fields).toHaveLength(3)
    expect(store.fieldsByPage.get(0)).toEqual([text])
  })

  it('validates required and max-length fields before saving filled copies', async () => {
    mockedGetFormFields.mockResolvedValueOnce([
      buildField({ value: '', required: true, maxLength: 5 }),
    ])
    mockedSaveFilledForm.mockResolvedValueOnce({ outputPath: '/tmp/filled.pdf', fieldCount: 1 })
    const store = createFormStore()
    const selectPath = vi.fn().mockResolvedValue('/tmp/filled.pdf')

    await store.loadForms('doc-1')

    expect(store.errorFor('applicant.name')).toBe('Required field')
    await expect(store.saveFilledCopyWithDialog('doc-1', selectPath)).rejects.toThrow(
      'Required field'
    )
    expect(selectPath).not.toHaveBeenCalled()
    expect(mockedSaveFilledForm).not.toHaveBeenCalled()

    store.setValue('applicant.name', 'Morgan')
    expect(store.errorFor('applicant.name')).toBe('Maximum 5 characters')
    await expect(store.saveFilledCopyWithDialog('doc-1', selectPath)).rejects.toThrow(
      'Maximum 5 characters'
    )
    expect(selectPath).not.toHaveBeenCalled()
    expect(mockedSaveFilledForm).not.toHaveBeenCalled()

    store.setValue('applicant.name', 'Mira')
    await expect(store.saveFilledCopyWithDialog('doc-1', selectPath)).resolves.toBe('saved')

    expect(mockedSaveFilledForm).toHaveBeenCalledWith(
      'doc-1',
      [{ fieldName: 'applicant.name', value: 'Mira' }],
      '/tmp/filled.pdf'
    )
    expect(store.draftValues).toEqual({})
    expect(store.valueFor('applicant.name')).toBe('Mira')
  })

  it('counts Unicode scalars and retains over-limit drafts until corrected', async () => {
    const field = buildField({ value: '𠮷A', maxLength: 2 })
    mockedGetFormFields.mockResolvedValueOnce([field])
    mockedSaveFilledForm.mockResolvedValueOnce({ outputPath: 'filled.pdf', fieldCount: 1 })
    const store = createFormStore()
    const selectPath = vi.fn().mockResolvedValue('filled.pdf')
    await store.loadForms('doc-1')
    expect(store.validationErrors).toEqual([])

    for (const tooLong of ['𠮷AB', '𠮷e\u0301']) {
      store.setValue(field.name, tooLong)
      expect(store.valueFor(field.name)).toBe(tooLong)
      expect(store.errorFor(field.name)).toBe('Maximum 2 characters')
      await expect(store.saveFilledCopyWithDialog('doc-1', selectPath)).rejects.toThrow(
        'Maximum 2 characters'
      )
    }
    expect(selectPath).not.toHaveBeenCalled()
    expect(mockedSaveFilledForm).not.toHaveBeenCalled()

    store.setValue(field.name, '𠮷𠮷')
    await expect(store.saveFilledCopyWithDialog('doc-1', selectPath)).resolves.toBe('saved')
    expect(mockedSaveFilledForm).toHaveBeenCalledWith(
      'doc-1',
      [{ fieldName: field.name, value: '𠮷𠮷' }],
      'filled.pdf'
    )
    expect(store.dirty).toBe(false)
  })

  it('keeps form edits made while a filled copy is being written', async () => {
    const field = buildField()
    mockedGetFormFields.mockResolvedValueOnce([field])
    const written = deferred<{ outputPath: string; fieldCount: number }>()
    mockedSaveFilledForm.mockReturnValueOnce(written.promise)
    const store = createFormStore()
    await store.loadForms('doc-1')

    store.setValue(field.name, 'Sent to file')
    const saving = store.saveFilledCopyWithDialog('doc-1', async () => '/tmp/filled.pdf')
    await vi.waitFor(() => expect(mockedSaveFilledForm).toHaveBeenCalledOnce())
    store.setValue(field.name, 'Newer draft')
    written.resolve({ outputPath: '/tmp/filled.pdf', fieldCount: 1 })
    await expect(saving).resolves.toBe('saved')

    expect(store.fields[0].value).toBe('Sent to file')
    expect(store.valueFor(field.name)).toBe('Newer draft')
    expect(store.dirty).toBe(true)
  })

  it('carries exported values and newer drafts through an in-place reorder', async () => {
    const name = buildField()
    const city = buildField({ name: 'city', value: 'Lugano' })
    const reorderedName = buildField({
      label: 'Customer name',
      widgets: [{ ...name.widgets[0], pageIndex: 1, rotation: 90 }],
    })
    vi.mocked(getRecentFiles).mockResolvedValue([])
    vi.mocked(openFile)
      .mockResolvedValueOnce(buildDocument('first'))
      .mockResolvedValueOnce(buildDocument('second'))
    vi.mocked(reorderPages).mockResolvedValueOnce(buildDocument('reordered-first'))
    mockedGetFormFields
      .mockResolvedValueOnce([name, city])
      .mockResolvedValueOnce([buildField({ value: 'Other document' })])
      .mockResolvedValueOnce([reorderedName, { ...city, value: 'Oslo' }])
    mockedSaveFilledForm
      .mockResolvedValueOnce({ outputPath: '/tmp/first-filled.pdf', fieldCount: 2 })
      .mockResolvedValueOnce({ outputPath: '/tmp/reordered-filled.pdf', fieldCount: 2 })

    const documents = createDocumentStore()
    const store = createSynchronizedFormStore(documents)
    await documents.openDocumentByPath('/first.pdf')
    await vi.waitFor(() => expect(store.currentDocId).toBe('first'))
    store.setValue(name.name, 'Exported name')
    await store.saveFilledCopyWithDialog('first', async () => '/tmp/first-filled.pdf')
    expect(store.dirty).toBe(false)
    store.setValue(name.name, 'Newer name draft')

    await documents.openDocumentByPath('/second.pdf')
    await vi.waitFor(() => expect(store.currentDocId).toBe('second'))
    await documents.reorderDocument('first', [1, 0], '/first.pdf')
    expect(store.valueFor(name.name)).toBe('Other document')
    expect(store.isDirtyForDocument('first')).toBe(false)
    expect(store.isDirtyForDocument('reordered-first')).toBe(true)

    documents.setActiveDocument('reordered-first')
    await vi.waitFor(() => expect(store.currentDocId).toBe('reordered-first'))
    expect(store.valueFor(name.name)).toBe('Newer name draft')
    expect(store.fieldsByPage.get(1)).toEqual([{ ...reorderedName, value: 'Exported name' }])
    expect(store.valueFor(city.name)).toBe('Oslo')
    store.resetDrafts()
    expect(store.valueFor(name.name)).toBe('Exported name')
    expect(store.dirty).toBe(false)

    store.setValue(city.name, 'Stockholm')
    await store.saveFilledCopyWithDialog('reordered-first', async () => '/tmp/reordered-filled.pdf')
    expect(mockedSaveFilledForm).toHaveBeenLastCalledWith(
      'reordered-first',
      [
        { fieldName: name.name, value: 'Exported name' },
        { fieldName: city.name, value: 'Stockholm' },
      ],
      '/tmp/reordered-filled.pdf'
    )
  })

  it('uses exported values in an inactive rekey save and drops incompatible or deleted fields', async () => {
    const name = buildField()
    const city = buildField({ name: 'city', value: 'Lugano' })
    const removed = buildField({ name: 'removed' })
    const changedCity = buildField({ name: 'city', fieldType: 'choice', value: 'Oslo' })
    mockedGetFormFields
      .mockResolvedValueOnce([name, city, removed])
      .mockResolvedValueOnce([buildField({ value: 'Other document' })])
      .mockResolvedValueOnce([name, changedCity])
      .mockResolvedValueOnce([name, city, removed])
    mockedSaveFilledForm
      .mockResolvedValueOnce({ outputPath: '/tmp/filled.pdf', fieldCount: 3 })
      .mockResolvedValueOnce({ outputPath: '/tmp/rekeyed.pdf', fieldCount: 2 })
    const store = createFormStore()
    await store.loadForms('first')
    store.setValue(name.name, 'Exported name')
    store.setValue(city.name, 'Exported city')
    store.setValue(removed.name, 'Exported removed value')
    await store.saveFilledCopyWithDialog('first', async () => '/tmp/filled.pdf')
    await store.loadForms('second')

    store.handleDocumentTabChange({ kind: 'rekeyed', previousId: 'first', docId: 'rekeyed' })
    await store.saveFilledCopyWithDialog('rekeyed', async () => '/tmp/rekeyed.pdf')
    expect(mockedSaveFilledForm).toHaveBeenLastCalledWith(
      'rekeyed',
      [
        { fieldName: name.name, value: 'Exported name' },
        { fieldName: city.name, value: 'Oslo' },
      ],
      '/tmp/rekeyed.pdf'
    )
    expect(store.valueFor(name.name)).toBe('Other document')

    store.handleDocumentTabChange({ kind: 'rekeyed', previousId: 'rekeyed', docId: 'again' })
    await store.loadForms('again')
    expect(store.valueFor(name.name)).toBe('Exported name')
    expect(store.valueFor(city.name)).toBe('Lugano')
    expect(store.valueFor(removed.name)).toBe('Sam')
  })

  it('does not apply a late save to a reopened tab even when its ID is reused', async () => {
    const field = buildField()
    mockedGetFormFields.mockResolvedValueOnce([field]).mockResolvedValueOnce([field])
    const written = deferred<{ outputPath: string; fieldCount: number }>()
    mockedSaveFilledForm.mockReturnValueOnce(written.promise)
    const store = createFormStore()
    await store.loadForms('doc-1')
    store.setValue(field.name, 'Closed tab value')
    const saving = store.saveFilledCopyWithDialog('doc-1', async () => '/tmp/filled.pdf')
    await vi.waitFor(() => expect(mockedSaveFilledForm).toHaveBeenCalledOnce())

    store.handleDocumentTabChange({ kind: 'closed', docId: 'doc-1' })
    await store.loadForms('doc-1')
    written.resolve({ outputPath: '/tmp/filled.pdf', fieldCount: 1 })
    await expect(saving).resolves.toBe('saved')
    expect(store.valueFor(field.name)).toBe('Sam')
    expect(store.dirty).toBe(false)
  })

  it.each([false, true])(
    'rejects a Sidebar save after switching tabs (switch back=%s)',
    async switchBack => {
      const field = buildField()
      mockedGetFormFields.mockResolvedValueOnce([field]).mockResolvedValueOnce([field])
      const store = createFormStore()
      await store.loadForms('doc-1')
      store.setValue(field.name, 'First draft')

      const selected = deferred<string | null>()
      const saving = store.saveFilledCopyWithDialog('doc-1', () => selected.promise, {
        requireActive: true,
      })
      expect(store.isSavingForDocument('doc-1')).toBe(true)

      await store.loadForms('doc-2')
      store.setValue(field.name, 'Second draft')
      if (switchBack) await store.loadForms('doc-1')
      selected.resolve('/tmp/first-filled.pdf')

      await expect(saving).resolves.toBe('stale')
      expect(mockedSaveFilledForm).not.toHaveBeenCalled()
      expect(store.isSaving).toBe(false)
      expect(store.isDirtyForDocument('doc-1')).toBe(true)
      expect(store.isDirtyForDocument('doc-2')).toBe(true)
    }
  )

  it('rejects a save if the draft changes while the destination is being selected', async () => {
    const field = buildField()
    mockedGetFormFields.mockResolvedValueOnce([field])
    const store = createFormStore()
    await store.loadForms('doc-1')
    store.setValue(field.name, 'First draft')

    const selected = deferred<string | null>()
    const saving = store.saveFilledCopyWithDialog('doc-1', () => selected.promise)
    store.setValue(field.name, 'Newer draft')
    selected.resolve('/tmp/filled.pdf')

    await expect(saving).resolves.toBe('stale')
    expect(mockedSaveFilledForm).not.toHaveBeenCalled()
    expect(store.valueFor(field.name)).toBe('Newer draft')
    expect(store.dirty).toBe(true)
  })

  it.each([
    { kind: 'closed', docId: 'doc-1' },
    { kind: 'rekeyed', previousId: 'doc-1', docId: 'doc-rekeyed' },
  ] as const)('rejects a save when its tab is $kind while the picker is open', async change => {
    const field = buildField()
    mockedGetFormFields.mockResolvedValueOnce([field])
    const store = createFormStore()
    await store.loadForms('doc-1')
    store.setValue(field.name, 'First draft')

    const selected = deferred<string | null>()
    const saving = store.saveFilledCopyWithDialog('doc-1', () => selected.promise)
    store.handleDocumentTabChange(change)
    selected.resolve('/tmp/filled.pdf')

    await expect(saving).resolves.toBe('stale')
    expect(mockedSaveFilledForm).not.toHaveBeenCalled()
    expect(store.isDirtyForDocument('doc-1')).toBe(false)
    if (change.kind === 'rekeyed') expect(store.isDirtyForDocument(change.docId)).toBe(true)
  })

  it('cancels without saving, clears the busy state and retains the draft', async () => {
    const field = buildField()
    mockedGetFormFields.mockResolvedValueOnce([field])
    const store = createFormStore()
    await store.loadForms('doc-1')
    store.setValue(field.name, 'First draft')

    const selected = deferred<string | null>()
    const saving = store.saveFilledCopyWithDialog('doc-1', () => selected.promise)
    const anotherPicker = vi.fn().mockResolvedValue('/tmp/another.pdf')
    await expect(store.saveFilledCopyWithDialog('doc-1', anotherPicker)).rejects.toThrow(
      'A filled form is already being saved'
    )
    expect(anotherPicker).not.toHaveBeenCalled()
    selected.resolve(null)

    await expect(saving).resolves.toBe('cancelled')
    expect(mockedSaveFilledForm).not.toHaveBeenCalled()
    expect(store.isSaving).toBe(false)
    expect(store.dirty).toBe(true)
  })

  it.each([false, true])(
    'keeps the inactive save target and its draft isolated (rekeyed=%s)',
    async rekeyed => {
      const field = buildField()
      const outputPath = '/tmp/first-filled.pdf'
      const targetId = rekeyed ? 'doc-rekeyed' : 'doc-1'
      mockedGetFormFields.mockResolvedValueOnce([field]).mockResolvedValueOnce([field])
      mockedSaveFilledForm.mockResolvedValueOnce({ outputPath, fieldCount: 1 })
      const store = createFormStore()
      await store.loadForms('doc-1')
      store.setValue(field.name, 'First draft')
      await store.loadForms('doc-2')
      store.setValue(field.name, 'Second draft')
      if (rekeyed) {
        store.handleDocumentTabChange({ kind: 'rekeyed', previousId: 'doc-1', docId: targetId })
        mockedGetFormFields.mockResolvedValueOnce([field])
      }

      await expect(store.saveFilledCopyWithDialog(targetId, async () => outputPath)).resolves.toBe(
        'saved'
      )
      expect(mockedSaveFilledForm).toHaveBeenCalledExactlyOnceWith(
        targetId,
        [{ fieldName: field.name, value: 'First draft' }],
        outputPath
      )
      expect(store.currentDocId).toBe('doc-2')
      expect(store.valueFor(field.name)).toBe('Second draft')
      expect(store.isDirtyForDocument('doc-2')).toBe(true)
      expect(store.isDirtyForDocument(targetId)).toBe(false)
      await store.loadForms(targetId)
      expect(store.valueFor(field.name)).toBe('First draft')
    }
  )

  it('retains the draft when the native save rejects the selected destination', async () => {
    const field = buildField()
    mockedGetFormFields.mockResolvedValueOnce([field])
    mockedSaveFilledForm.mockRejectedValueOnce(new Error('Cannot overwrite another open document'))
    const store = createFormStore()
    await store.loadForms('doc-1')
    store.setValue(field.name, 'Draft to keep')

    await expect(
      store.saveFilledCopyWithDialog('doc-1', async () => '/tmp/open.pdf')
    ).rejects.toThrow('Cannot overwrite another open document')
    expect(store.isSaving).toBe(false)
    expect(store.isDirtyForDocument('doc-1')).toBe(true)
    expect(store.valueFor(field.name)).toBe('Draft to keep')
  })

  it('ignores read-only and unsupported field draft updates', async () => {
    mockedGetFormFields.mockResolvedValueOnce([
      buildField({ name: 'locked', readOnly: true, value: 'Original' }),
      buildField({ name: 'sig', fieldType: 'signature', value: '' }),
    ])
    const store = createFormStore()

    await store.loadForms('doc-1')
    store.setValue('locked', 'Changed')
    store.setValue('sig', 'Changed')

    expect(store.valueFor('locked')).toBe('Original')
    expect(store.valueFor('sig')).toBe('')
    expect(store.updates()).toEqual([])
  })
})
