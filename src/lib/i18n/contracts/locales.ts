import type { LocaleInfo } from './types.js'
import { BOUNDARY_CONTRACT_VERSIONS } from '$lib/contracts/governance/index.js'

export const I18N_LOCALES_CONTRACT_VERSION = BOUNDARY_CONTRACT_VERSIONS.i18nLocales

function defineLocaleInfo<const Code extends string>(locale: LocaleInfo<Code>): LocaleInfo<Code> {
  return Object.freeze(locale)
}

function collectLocaleCodes<const Locales extends readonly LocaleInfo<string>[]>(
  locales: Locales
): readonly Locales[number]['code'][] {
  return Object.freeze(locales.map(locale => locale.code))
}

export const LOCALE_INFOS = Object.freeze([
  defineLocaleInfo({
    code: 'en',
    nameKey: 'settings.languageOption.en',
    nativeNameKey: 'settings.languageNative.en',
    direction: 'ltr',
  }),
  defineLocaleInfo({
    code: 'fr',
    nameKey: 'settings.languageOption.fr',
    nativeNameKey: 'settings.languageNative.fr',
    direction: 'ltr',
  }),
  defineLocaleInfo({
    code: 'es',
    nameKey: 'settings.languageOption.es',
    nativeNameKey: 'settings.languageNative.es',
    direction: 'ltr',
  }),
  defineLocaleInfo({
    code: 'ar',
    nameKey: 'settings.languageOption.ar',
    nativeNameKey: 'settings.languageNative.ar',
    direction: 'rtl',
  }),
  defineLocaleInfo({
    code: 'sw',
    nameKey: 'settings.languageOption.sw',
    nativeNameKey: 'settings.languageNative.sw',
    direction: 'ltr',
  }),
  defineLocaleInfo({
    code: 'hi',
    nameKey: 'settings.languageOption.hi',
    nativeNameKey: 'settings.languageNative.hi',
    direction: 'ltr',
  }),
  defineLocaleInfo({
    code: 'pt-BR',
    nameKey: 'settings.languageOption.pt-BR',
    nativeNameKey: 'settings.languageNative.pt-BR',
    direction: 'ltr',
  }),
  defineLocaleInfo({
    code: 'am',
    nameKey: 'settings.languageOption.am',
    nativeNameKey: 'settings.languageNative.am',
    direction: 'ltr',
  }),
  defineLocaleInfo({
    code: 'bn',
    nameKey: 'settings.languageOption.bn',
    nativeNameKey: 'settings.languageNative.bn',
    direction: 'ltr',
  }),
  defineLocaleInfo({
    code: 'sv',
    nameKey: 'settings.languageOption.sv',
    nativeNameKey: 'settings.languageNative.sv',
    direction: 'ltr',
  }),
] as const)

export type RegisteredLocaleCode = (typeof LOCALE_INFOS)[number]['code']
export type RegisteredLocaleInfo = (typeof LOCALE_INFOS)[number]

export const REGISTERED_LOCALE_CODES = collectLocaleCodes(LOCALE_INFOS)

const localeCodeSet: ReadonlySet<string> = new Set(REGISTERED_LOCALE_CODES)
const localeInfoByCode: Readonly<Partial<Record<RegisteredLocaleCode, RegisteredLocaleInfo>>> =
  Object.freeze(
    Object.fromEntries(LOCALE_INFOS.map(locale => [locale.code, locale] as const)) as Partial<
      Record<RegisteredLocaleCode, RegisteredLocaleInfo>
    >
  )

export function isRegisteredLocaleCode(code: string): code is RegisteredLocaleCode {
  return localeCodeSet.has(code)
}

export function getAvailableLocales(): typeof LOCALE_INFOS {
  return LOCALE_INFOS
}

type GetLocaleInfo = {
  <C extends RegisteredLocaleCode>(code: C): Extract<RegisteredLocaleInfo, { code: C }>
  (code: string): RegisteredLocaleInfo | undefined
}

export const getLocaleInfo: GetLocaleInfo = ((code: string) => {
  if (!isRegisteredLocaleCode(code)) {
    return undefined
  }

  return localeInfoByCode[code]
}) as GetLocaleInfo
