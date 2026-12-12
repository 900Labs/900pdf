import type { LocaleInfo } from '../contracts/types.js'
import { getLocaleInfo, type RegisteredLocaleCode } from '../contracts/locales.js'

export interface LocalizedLocaleInfo<Code extends string = string> extends LocaleInfo<Code> {
  readonly name: string
  readonly nativeName: string
}

export function getLocalizedLocaleInfo(
  code: string,
  translate: (key: string) => string
): LocalizedLocaleInfo<RegisteredLocaleCode> | undefined {
  const info = getLocaleInfo(code)
  if (!info) {
    return undefined
  }

  return {
    ...info,
    name: translate(info.nameKey),
    nativeName: translate(info.nativeNameKey),
  }
}
