import type { TranslationKey } from './keys.js'
import { BOUNDARY_CONTRACT_VERSIONS } from '$lib/contracts/governance/index.js'

export const I18N_TYPES_CONTRACT_VERSION = BOUNDARY_CONTRACT_VERSIONS.i18nTypes

type LocaleOptionKey = Extract<TranslationKey, `settings.languageOption.${string}`>
type LocaleNativeKey = Extract<TranslationKey, `settings.languageNative.${string}`>

type LocaleNameKey<Code extends string> = Extract<
  LocaleOptionKey,
  `settings.languageOption.${Code}`
>
type LocaleNativeNameKey<Code extends string> = Extract<
  LocaleNativeKey,
  `settings.languageNative.${Code}`
>

export interface LocaleInfo<Code extends string = string> {
  readonly code: Code
  readonly nameKey: LocaleNameKey<Code>
  readonly nativeNameKey: LocaleNativeNameKey<Code>
  readonly direction: 'ltr' | 'rtl'
}

export type PartialTranslationCatalog = Readonly<Partial<Record<TranslationKey, string>>>
export type CompleteTranslationCatalog = Readonly<Record<TranslationKey, string>>

export type InterpolationParams = Record<string, string | number>
