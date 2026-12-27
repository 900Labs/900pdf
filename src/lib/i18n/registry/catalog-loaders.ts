import type { RegisteredLocaleCode } from '../contracts/locales.js'

type LocaleModule = { default: unknown }
type LocaleCatalogImporter = () => Promise<LocaleModule>

const LOCALE_CATALOG_IMPORTERS: { readonly [Code in RegisteredLocaleCode]: LocaleCatalogImporter } =
  Object.freeze({
    en: () => import('../en.json') as Promise<LocaleModule>,
    fr: () => import('../fr.json') as Promise<LocaleModule>,
    es: () => import('../es.json') as Promise<LocaleModule>,
    ar: () => import('../ar.json') as Promise<LocaleModule>,
    sw: () => import('../sw.json') as Promise<LocaleModule>,
    hi: () => import('../hi.json') as Promise<LocaleModule>,
    'pt-BR': () => import('../pt-BR.json') as Promise<LocaleModule>,
    am: () => import('../am.json') as Promise<LocaleModule>,
    bn: () => import('../bn.json') as Promise<LocaleModule>,
    sv: () => import('../sv.json') as Promise<LocaleModule>,
  })

export function getLocaleCatalogImporter(code: RegisteredLocaleCode): LocaleCatalogImporter {
  return LOCALE_CATALOG_IMPORTERS[code]
}
