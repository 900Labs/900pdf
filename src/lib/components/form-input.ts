import type { PdfFormField } from '$lib/api/pdf/index.js'

function canDisplayAsDate(value: string): boolean {
  if (value === '') return true
  if (!/^\d{4}-\d{2}-\d{2}$/.test(value) || value.startsWith('0000-')) return false
  const date = new Date(value + 'T00:00:00Z')
  return Number.isFinite(date.getTime()) && date.toISOString().slice(0, 10) === value
}

export function formInputType(field: PdfFormField, value: string): 'date' | 'text' {
  if (!/\b(date|dob|birth)\b/i.test([field.name, field.label].join(' '))) return 'text'
  if (field.maxLength !== null && field.maxLength < 10) return 'text'

  // A completed save may update the stored date while a newer draft is still
  // being edited. Date controls silently blank any value they cannot represent.
  return canDisplayAsDate(field.value) && canDisplayAsDate(value) ? 'date' : 'text'
}
