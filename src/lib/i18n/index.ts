export { initI18n, setLocale } from './bootstrap/locale-boundary.js'

export {
  createI18nRuntimeServices,
  getDefaultI18nRuntime,
  getDefaultI18nRuntimeServices,
  t,
  type I18nRuntimeServices,
} from './bootstrap/runtime-singleton.js'

export type {
  IngressTranslationKey,
  LegacyTranslationKey,
  RuntimeTranslationKey,
  TranslationKey,
} from './contracts/keys.js'

export type {
  CompleteTranslationCatalog,
  InterpolationParams,
  LocaleInfo,
  PartialTranslationCatalog,
} from './contracts/types.js'
