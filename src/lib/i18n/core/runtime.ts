import type { RuntimeTranslationKey, TranslationKey } from '../contracts/keys.js'
import { isTranslationKey } from '../contracts/keys.js'
import type { InterpolationParams } from '../contracts/types.js'
import { createDiagnostic } from '../contracts/result.js'
import type { I18nDiagnostic } from '../contracts/result.js'
import type { I18nContext } from './state.js'

function interpolate(template: string, params?: InterpolationParams): string {
  if (!params) {
    return template
  }

  return template.replace(/\{(\w+)\}/g, (match, key) => {
    const value = params[key]
    return value != null ? String(value) : match
  })
}

function reportRuntimeDiagnostic(context: I18nContext, diagnostic: I18nDiagnostic): void {
  queueMicrotask(() => context.reportDiagnostic(diagnostic))
}

function translateWithContext(
  context: I18nContext,
  key: TranslationKey,
  params?: InterpolationParams
): string {
  const primary = context.state.dict[key]
  if (primary !== undefined) {
    return interpolate(primary, params)
  }

  const fallback = context.state.fallback[key]
  reportRuntimeDiagnostic(
    context,
    createDiagnostic(
      'runtime_missing_translation',
      `Key "${key}" missing in locale "${context.state.locale}", using fallback.`,
      {
        details: {
          key,
          locale: context.state.locale,
        },
      }
    )
  )
  return interpolate(fallback, params)
}

export interface I18nRuntime {
  t(key: RuntimeTranslationKey, params?: InterpolationParams): string
}

export function createI18nRuntime(context: I18nContext): I18nRuntime {
  function resolveRuntimeKey(key: string): TranslationKey | null {
    if (isTranslationKey(key)) {
      return key
    }

    return null
  }

  return {
    t(key: RuntimeTranslationKey, params?: InterpolationParams): string {
      const canonicalKey = resolveRuntimeKey(key)
      if (canonicalKey == null) {
        reportRuntimeDiagnostic(
          context,
          createDiagnostic(
            'runtime_unknown_translation_key',
            `Key "${key}" not found in translation contract.`,
            {
              details: {
                key,
              },
            }
          )
        )
        return key
      }
      return translateWithContext(context, canonicalKey, params)
    },
  }
}
