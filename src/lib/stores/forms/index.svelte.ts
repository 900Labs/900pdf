import {
  getFormFields,
  saveFilledForm as apiSaveFilledForm,
  type PdfFormField,
  type PdfFormValueUpdate,
} from '$lib/api/pdf/index.js'
import { SvelteMap } from 'svelte/reactivity'
import {
  createStoreOperationException,
  requireOperationValue,
} from '../core/operation-exceptions.js'
import { runOperationWithUIResult } from '../core/operation-ui.js'
import type { DocumentTabChange } from '../document/index.svelte.js'
import {
  bindFormStoreToDocumentStore,
  type DocumentSessionSource,
  type SyncErrorReporter,
} from './document-sync.js'
import { createSingletonLifecycle } from '../core/singleton.js'

export type FormValidationError = {
  fieldName: string
  message: string
}

type ExportedFormValue = { fieldType: PdfFormField['fieldType']; value: string }

type FormSession = {
  identity: symbol
  fields: PdfFormField[] | null
  drafts: Record<string, string>
  exportedValues: ReadonlyMap<string, ExportedFormValue>
}

type FormSaveOutcome = 'saved' | 'cancelled' | 'stale'

const FILLABLE_FIELD_TYPES = new Set(['text', 'checkbox', 'radio', 'choice'])

// HTML maxlength and String.length count UTF-16 code units. Keep the whole
// draft in both editors and validate Unicode scalars like Rust chars().count().
function exceedsCharacterLimit(value: string, limit: number): boolean {
  if (value.length <= limit) return false
  let count = 0
  for (const _character of value) {
    if (++count > limit) return true
  }
  return false
}

export class FormStore {
  private loadRequestId = 0
  private readonly sessions = new SvelteMap<string, FormSession>()
  private savingDocId = $state<string | null>(null)

  currentDocId = $state<string | null>(null)

  private activeSession = $derived(this.currentDocId ? this.sessions.get(this.currentDocId) : null)

  fields = $derived<PdfFormField[]>(this.activeSession?.fields ?? [])

  draftValues = $derived<Record<string, string>>(this.activeSession?.drafts ?? {})

  isLoading = $state<boolean>(false)

  isSaving = $derived(this.savingDocId !== null)

  lastError = $state<string | null>(null)

  validationErrors = $derived(this.validate(this.fields, this.draftValues))

  dirty = $derived(this.currentDocId !== null && this.isDirtyForDocument(this.currentDocId))

  fillableFields = $derived.by<PdfFormField[]>(() =>
    this.fields.filter(field => this.isFillable(field))
  )

  // The screen and print layers replace exactly these appearances. Keep
  // signatures and unsupported widgets in the original PDFium image.
  fieldsByPage = $derived.by<Map<number, PdfFormField[]>>(() => {
    const map = new SvelteMap<number, PdfFormField[]>()
    for (const field of this.fillableFields) {
      for (const widget of field.widgets) {
        const list = map.get(widget.pageIndex) ?? []
        if (!list.includes(field)) list.push(field)
        map.set(widget.pageIndex, list)
      }
    }
    return map
  })

  async loadForms(docId: string): Promise<void> {
    this.clear()
    if (this.sessions.get(docId)?.fields) {
      this.currentDocId = docId
      return
    }

    const requestId = this.loadRequestId
    const result = await runOperationWithUIResult(
      () => getFormFields(docId),
      {
        errorLabel: '[formStore] Failed to load forms:',
        setLastError: next => {
          if (requestId === this.loadRequestId) this.lastError = next
        },
        setLoading: next => {
          if (requestId === this.loadRequestId) this.isLoading = next
        },
      },
      { loading: true }
    )
    if (requestId !== this.loadRequestId) return

    const fields = requireOperationValue(result)
    const session = this.sessions.get(docId) ?? {
      identity: Symbol(),
      fields: null,
      drafts: {},
      exportedValues: new SvelteMap<string, ExportedFormValue>(),
    }
    this.sessions.set(docId, this.withLoadedFields(session, fields))
    this.currentDocId = docId
  }

  handleDocumentTabChange(change: DocumentTabChange): void {
    if (change.kind === 'closed') {
      this.sessions.delete(change.docId)
      return
    }

    const previous = this.sessions.get(change.previousId)
    this.sessions.delete(change.previousId)
    if (previous) this.sessions.set(change.docId, { ...previous, fields: null })
  }

  clear(): void {
    this.loadRequestId += 1
    this.currentDocId = null
    this.lastError = null
    this.isLoading = false
  }

  valueFor(fieldName: string): string {
    const field = this.fields.find(candidate => candidate.name === fieldName)
    return field ? this.valueForField(field, this.draftValues) : ''
  }

  setValue(fieldName: string, value: string): void {
    const field = this.fields.find(candidate => candidate.name === fieldName)
    const session = this.activeSession
    if (!this.currentDocId || !session || !field || field.readOnly || !this.isFillable(field))
      return
    this.sessions.set(this.currentDocId, {
      ...session,
      drafts: { ...session.drafts, [fieldName]: value },
    })
  }

  resetDrafts(): void {
    if (this.currentDocId && this.activeSession && this.dirty) {
      this.sessions.set(this.currentDocId, { ...this.activeSession, drafts: {} })
    }
  }

  isDirtyForDocument(docId: string): boolean {
    return Object.keys(this.sessions.get(docId)?.drafts ?? {}).length > 0
  }

  isSavingForDocument(docId: string): boolean {
    return this.savingDocId === docId
  }

  errorFor(fieldName: string): string | null {
    return this.validationErrors.find(error => error.fieldName === fieldName)?.message ?? null
  }

  updates(): PdfFormValueUpdate[] {
    return this.updatesFor(this.fields, this.draftValues)
  }

  async saveFilledCopyWithDialog(
    docId: string,
    selectOutputPath: () => Promise<string | null>,
    { requireActive = false }: { requireActive?: boolean } = {}
  ): Promise<FormSaveOutcome> {
    const session = this.sessions.get(docId)
    if (!session || (requireActive && this.currentDocId !== docId)) return 'stale'
    if (this.isSaving) throw createStoreOperationException('A filled form is already being saved')

    // The session object changes when its values change or the document is replaced.
    // The load generation also detects a switch away and back to the same tab.
    const loadRequestId = this.loadRequestId
    const isCurrent = () =>
      this.sessions.get(docId) === session &&
      (!requireActive || this.loadRequestId === loadRequestId)

    this.savingDocId = docId
    try {
      const fields =
        session.fields ?? this.withLoadedFields(session, await getFormFields(docId)).fields
      if (!isCurrent()) return 'stale'
      const validationErrors = this.validate(fields, session.drafts)
      if (validationErrors.length > 0) {
        throw createStoreOperationException(validationErrors[0].message)
      }

      const updates = this.updatesFor(fields, session.drafts)
      const outputPath = await selectOutputPath()
      if (!outputPath) return 'cancelled'
      if (!isCurrent()) return 'stale'

      await this.runSaveOperation(() => apiSaveFilledForm(docId, updates, outputPath))
      this.recordSavedValues(docId, session, fields, updates)
      return 'saved'
    } finally {
      this.savingDocId = null
    }
  }

  private recordSavedValues(
    docId: string,
    exportingSession: FormSession,
    savedFields: PdfFormField[],
    updates: PdfFormValueUpdate[]
  ): void {
    const session = this.sessions.get(docId)
    if (!session || session.identity !== exportingSession.identity) return
    const savedValues = new SvelteMap(updates.map(update => [update.fieldName, update.value]))
    const exportedValues = new SvelteMap(session.exportedValues)
    for (const field of savedFields) {
      const value = savedValues.get(field.name)
      // Untouched field values travel with the copy but remain owned by the source PDF.
      if (
        value !== undefined &&
        value !== field.value &&
        Object.prototype.hasOwnProperty.call(exportingSession.drafts, field.name)
      ) {
        exportedValues.set(field.name, { fieldType: field.fieldType, value })
      }
    }
    const remainingDrafts = Object.fromEntries(
      Object.entries(session.drafts).filter(
        ([fieldName, value]) => value !== savedValues.get(fieldName)
      )
    )
    this.sessions.set(
      docId,
      this.withLoadedFields(
        { ...session, drafts: remainingDrafts, exportedValues },
        session.fields ?? savedFields
      )
    )
  }

  private withLoadedFields(
    session: FormSession,
    fields: PdfFormField[]
  ): FormSession & { fields: PdfFormField[] } {
    if (session.exportedValues.size === 0) return { ...session, fields }
    const exportedValues = new SvelteMap<string, ExportedFormValue>()
    const fieldsWithExports = fields.map(field => {
      const exported = session.exportedValues.get(field.name)
      if (field.readOnly || exported?.fieldType !== field.fieldType) return field
      exportedValues.set(field.name, exported)
      return { ...field, value: exported.value }
    })
    return { ...session, fields: fieldsWithExports, exportedValues }
  }

  private valueForField(field: PdfFormField, drafts: Record<string, string>): string {
    return Object.prototype.hasOwnProperty.call(drafts, field.name)
      ? drafts[field.name]
      : field.value
  }

  private validate(fields: PdfFormField[], drafts: Record<string, string>): FormValidationError[] {
    const errors: FormValidationError[] = []
    for (const field of fields) {
      if (!this.isFillable(field) || field.readOnly) continue
      const value = this.valueForField(field, drafts)
      if (field.required && value.trim() === '') {
        errors.push({ fieldName: field.name, message: 'Required field' })
      }
      if (field.maxLength !== null && exceedsCharacterLimit(value, field.maxLength)) {
        errors.push({
          fieldName: field.name,
          message: `Maximum ${field.maxLength} characters`,
        })
      }
    }
    return errors
  }

  private updatesFor(fields: PdfFormField[], drafts: Record<string, string>): PdfFormValueUpdate[] {
    return fields
      .filter(field => this.isFillable(field) && !field.readOnly)
      .map(field => ({ fieldName: field.name, value: this.valueForField(field, drafts) }))
  }

  private isFillable(field: PdfFormField): boolean {
    return FILLABLE_FIELD_TYPES.has(field.fieldType)
  }

  private async runSaveOperation<T>(operation: () => Promise<T>): Promise<T> {
    return requireOperationValue(
      await runOperationWithUIResult(operation, {
        errorLabel: '[formStore] Failed to save filled form:',
        setLastError: next => {
          this.lastError = next
        },
      })
    )
  }
}

export function createFormStore(): FormStore {
  return new FormStore()
}

export function createSynchronizedFormStore(
  documentStore: DocumentSessionSource,
  reportError?: SyncErrorReporter
): FormStore {
  const store = createFormStore()
  bindFormStoreToDocumentStore(store, documentStore, reportError)
  return store
}

const formStoreLifecycle = createSingletonLifecycle(createFormStore)

export const ensureDefaultFormStore = formStoreLifecycle.ensureDefault
export const formStore = formStoreLifecycle.singleton
