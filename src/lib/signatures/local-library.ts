export const SIGNATURE_LIBRARY_STORAGE_KEY = '900pdf.localSignatureLibrary.v1'

export type LocalSignatureKind = 'signature' | 'initials'
export type LocalSignatureMode = 'text' | 'image'

export interface LocalSignaturePreset {
  id: string
  kind: LocalSignatureKind
  mode: LocalSignatureMode
  label: string
  value: string
  createdAt: string
  updatedAt: string
}

export interface LocalSignaturePresetDraft {
  kind: LocalSignatureKind
  mode: LocalSignatureMode
  label: string
  value: string
}

type LocalSignatureStorage = Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null
}

function isLocalSignaturePreset(value: unknown): value is LocalSignaturePreset {
  if (!isRecord(value)) return false
  return (
    typeof value.id === 'string' &&
    (value.kind === 'signature' || value.kind === 'initials') &&
    (value.mode === 'text' || value.mode === 'image') &&
    typeof value.label === 'string' &&
    typeof value.value === 'string' &&
    typeof value.createdAt === 'string' &&
    typeof value.updatedAt === 'string'
  )
}

function getDefaultStorage(): LocalSignatureStorage | null {
  if (typeof window === 'undefined') return null
  return window.localStorage
}

function createPresetId(): string {
  if (typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function') {
    return crypto.randomUUID()
  }
  return `sig-${Date.now()}-${Math.random().toString(36).slice(2)}`
}

export function normalizeSignatureLabel(draft: LocalSignaturePresetDraft): string {
  const trimmedLabel = draft.label.trim()
  if (trimmedLabel) return trimmedLabel
  return draft.kind === 'initials' ? 'Initials' : 'Signature'
}

export function readLocalSignatureLibrary(
  storage: LocalSignatureStorage | null = getDefaultStorage()
): LocalSignaturePreset[] {
  if (!storage) return []

  const raw = storage.getItem(SIGNATURE_LIBRARY_STORAGE_KEY)
  if (!raw) return []

  try {
    const parsed: unknown = JSON.parse(raw)
    if (!Array.isArray(parsed)) return []
    return parsed.filter(isLocalSignaturePreset)
  } catch {
    return []
  }
}

export function writeLocalSignatureLibrary(
  presets: readonly LocalSignaturePreset[],
  storage: LocalSignatureStorage | null = getDefaultStorage()
): void {
  if (!storage) return
  storage.setItem(SIGNATURE_LIBRARY_STORAGE_KEY, JSON.stringify(presets))
}

export function addLocalSignaturePreset(
  draft: LocalSignaturePresetDraft,
  storage: LocalSignatureStorage | null = getDefaultStorage(),
  now = new Date()
): LocalSignaturePreset[] {
  const value = draft.value.trim()
  if (!value) {
    throw new Error('Signature value is required')
  }

  const timestamp = now.toISOString()
  const preset: LocalSignaturePreset = {
    id: createPresetId(),
    kind: draft.kind,
    mode: draft.mode,
    label: normalizeSignatureLabel(draft),
    value,
    createdAt: timestamp,
    updatedAt: timestamp,
  }
  const next = [...readLocalSignatureLibrary(storage), preset]
  writeLocalSignatureLibrary(next, storage)
  return next
}

export function deleteLocalSignaturePreset(
  id: string,
  storage: LocalSignatureStorage | null = getDefaultStorage()
): LocalSignaturePreset[] {
  const next = readLocalSignatureLibrary(storage).filter(preset => preset.id !== id)
  if (next.length === 0) {
    storage?.removeItem(SIGNATURE_LIBRARY_STORAGE_KEY)
  } else {
    writeLocalSignatureLibrary(next, storage)
  }
  return next
}
