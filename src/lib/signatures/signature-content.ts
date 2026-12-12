import type {
  LocalSignatureKind,
  LocalSignatureMode,
  LocalSignaturePreset,
} from './local-library.js'

export const SIGNATURE_ANNOTATION_PREFIX = '900pdf-signature-v1:'

export type SignaturePlacementKind = LocalSignatureKind | 'stamp' | 'watermark'

export interface SignatureAnnotationPayload {
  kind: SignaturePlacementKind
  mode: LocalSignatureMode
  label: string
  value: string
  opacity: number | null
}

export function encodeSignatureAnnotationContent(payload: SignatureAnnotationPayload): string {
  return `${SIGNATURE_ANNOTATION_PREFIX}${JSON.stringify(payload)}`
}

function isSignatureAnnotationPayload(value: unknown): value is SignatureAnnotationPayload {
  if (typeof value !== 'object' || value === null) return false
  const record = value as Record<string, unknown>
  return (
    (record.kind === 'signature' ||
      record.kind === 'initials' ||
      record.kind === 'stamp' ||
      record.kind === 'watermark') &&
    (record.mode === 'text' || record.mode === 'image') &&
    typeof record.label === 'string' &&
    typeof record.value === 'string' &&
    (record.opacity === null || typeof record.opacity === 'number')
  )
}

export function decodeSignatureAnnotationContent(
  content: string | null | undefined
): SignatureAnnotationPayload | null {
  if (!content?.startsWith(SIGNATURE_ANNOTATION_PREFIX)) return null
  try {
    const parsed: unknown = JSON.parse(content.slice(SIGNATURE_ANNOTATION_PREFIX.length))
    return isSignatureAnnotationPayload(parsed) ? parsed : null
  } catch {
    return null
  }
}

export function presetToSignaturePayload(preset: LocalSignaturePreset): SignatureAnnotationPayload {
  return {
    kind: preset.kind,
    mode: preset.mode,
    label: preset.label,
    value: preset.value,
    opacity: null,
  }
}

export function textToSignaturePayload(options: {
  kind: SignaturePlacementKind
  label: string
  value: string
  opacity?: number | null
}): SignatureAnnotationPayload {
  return {
    kind: options.kind,
    mode: 'text',
    label: options.label,
    value: options.value,
    opacity: options.opacity ?? null,
  }
}

export function signatureAnnotationDisplayText(content: string | null | undefined): string {
  const payload = decodeSignatureAnnotationContent(content)
  if (!payload) return content ?? ''
  if (payload.mode === 'image') return payload.label
  return payload.value
}
