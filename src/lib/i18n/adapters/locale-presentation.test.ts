import { describe, expect, it } from 'vitest'
import { getLocalizedLocaleInfo } from './locale-presentation.js'

describe('locale presentation adapter', () => {
  it('resolves externalized locale display labels through translation refs', () => {
    const resolved = getLocalizedLocaleInfo('fr', key => `translated:${key}`)

    expect(resolved).toEqual({
      code: 'fr',
      nameKey: 'settings.languageOption.fr',
      nativeNameKey: 'settings.languageNative.fr',
      name: 'translated:settings.languageOption.fr',
      nativeName: 'translated:settings.languageNative.fr',
      direction: 'ltr',
    })
  })

  it('returns undefined for unknown locale code', () => {
    expect(getLocalizedLocaleInfo('xx', key => key)).toBeUndefined()
  })
})
