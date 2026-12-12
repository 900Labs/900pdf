import { describe, expect, it } from 'vitest'
import {
  SIGNATURE_LIBRARY_STORAGE_KEY,
  addLocalSignaturePreset,
  deleteLocalSignaturePreset,
  readLocalSignatureLibrary,
} from './local-library.js'

function createMemoryStorage(seed?: string) {
  const values = new Map<string, string>()
  if (seed !== undefined) {
    values.set(SIGNATURE_LIBRARY_STORAGE_KEY, seed)
  }
  return {
    getItem: (key: string) => values.get(key) ?? null,
    setItem: (key: string, value: string) => {
      values.set(key, value)
    },
    removeItem: (key: string) => {
      values.delete(key)
    },
  }
}

describe('local signature library', () => {
  it('filters malformed localStorage records', () => {
    const storage = createMemoryStorage(
      JSON.stringify([{ id: 'bad' }, { id: 'sig-1', kind: 'signature', mode: 'text' }])
    )

    expect(readLocalSignatureLibrary(storage)).toEqual([])
  })

  it('adds and deletes local signature presets', () => {
    const storage = createMemoryStorage()
    const now = new Date('2026-07-02T12:00:00.000Z')

    const saved = addLocalSignaturePreset(
      {
        kind: 'initials',
        mode: 'text',
        label: '',
        value: 'SU',
      },
      storage,
      now
    )

    expect(saved).toEqual([
      expect.objectContaining({
        kind: 'initials',
        mode: 'text',
        label: 'Initials',
        value: 'SU',
        createdAt: '2026-07-02T12:00:00.000Z',
        updatedAt: '2026-07-02T12:00:00.000Z',
      }),
    ])

    expect(deleteLocalSignaturePreset(saved[0].id, storage)).toEqual([])
    expect(storage.getItem(SIGNATURE_LIBRARY_STORAGE_KEY)).toBeNull()
  })
})
