import { createEmptyCompleteCatalog } from '../catalog-processing/complete-catalog.js'
import { createDiagnostic, type I18nDiagnostic } from '../contracts/result.js'
import type { CompleteTranslationCatalog, PartialTranslationCatalog } from '../contracts/types.js'
import type { CatalogNormalizationDiagnostics } from '../catalog-processing/normalize-catalog.js'
import type { RegisteredLocaleCode } from '../contracts/locales.js'
import { createTransitionMachine } from '$lib/state/transition-machine.js'

export type I18nLifecycle = 'idle' | 'loading' | 'ready'

export type I18nState = {
  phase: I18nLifecycle
  locale: RegisteredLocaleCode
  dict: PartialTranslationCatalog
  fallback: CompleteTranslationCatalog
  diagnostics: readonly I18nDiagnostic[]
  latestDiagnostic: I18nDiagnostic | null
  lastDiagnostics: CatalogNormalizationDiagnostics | null
  ready: boolean
}

const lifecycleTransitions: Record<I18nLifecycle, readonly I18nLifecycle[]> = {
  idle: ['loading'],
  loading: ['loading', 'ready', 'idle'],
  ready: ['loading'],
}

const lifecycleMachine = createTransitionMachine<I18nLifecycle>('i18nContext', lifecycleTransitions)

function diagnosticSignature(diagnostic: I18nDiagnostic): string {
  return JSON.stringify({
    code: diagnostic.code,
    message: diagnostic.message,
    details: diagnostic.details ?? null,
  })
}

class I18nStateStore implements I18nState {
  phase = $state<I18nLifecycle>('idle')
  locale = $state<RegisteredLocaleCode>('en')
  dict = $state<PartialTranslationCatalog>({})
  fallback = $state<CompleteTranslationCatalog>(createEmptyCompleteCatalog())
  diagnostics = $state<readonly I18nDiagnostic[]>([])
  latestDiagnostic = $state<I18nDiagnostic | null>(null)
  lastDiagnostics = $state<CatalogNormalizationDiagnostics | null>(null)
  ready = $state<boolean>(false)
}

export class I18nContext {
  readonly state: I18nState = new I18nStateStore()

  transitionPhase(next: I18nLifecycle): boolean {
    if (
      !lifecycleMachine.transition(this.state.phase, next, message =>
        this.reportDiagnostic(createDiagnostic('transition_rejected', message))
      )
    ) {
      return false
    }

    this.state.phase = next
    this.state.ready = next === 'ready'
    return true
  }

  reportDiagnostic(diagnostic: I18nDiagnostic): void {
    const signature = diagnosticSignature(diagnostic)
    const existing = this.state.diagnostics.find(
      candidate => diagnosticSignature(candidate) === signature
    )
    if (existing) {
      this.state.latestDiagnostic = existing
      return
    }

    this.state.diagnostics = Object.freeze([...this.state.diagnostics, diagnostic].slice(-20))
    this.state.latestDiagnostic = this.state.diagnostics[this.state.diagnostics.length - 1] ?? null
  }

  setDiagnostics(diagnostics: readonly I18nDiagnostic[]): void {
    this.state.diagnostics = Object.freeze([...diagnostics].slice(-20))
    this.state.latestDiagnostic = this.state.diagnostics[this.state.diagnostics.length - 1] ?? null
  }

  clearDiagnostics(): void {
    this.state.diagnostics = []
    this.state.latestDiagnostic = null
  }

  setFallback(catalog: CompleteTranslationCatalog): void {
    this.state.fallback = Object.freeze({ ...catalog })
  }

  setLocaleCatalogs(
    locale: RegisteredLocaleCode,
    dict: PartialTranslationCatalog,
    fallback: CompleteTranslationCatalog
  ): void {
    this.state.locale = locale
    this.state.dict = Object.freeze({ ...dict })
    this.state.fallback = Object.freeze({ ...fallback })
  }

  setLastDiagnostics(diagnostics: CatalogNormalizationDiagnostics): void {
    this.state.lastDiagnostics = diagnostics
  }

  applyLocaleLoadFailure(
    diagnostics: CatalogNormalizationDiagnostics,
    notices: readonly I18nDiagnostic[]
  ): void {
    this.setLastDiagnostics(diagnostics)
    this.setDiagnostics(notices)
    this.transitionPhase('idle')
  }

  applyLocaleLoadSuccess(
    locale: RegisteredLocaleCode,
    dict: PartialTranslationCatalog,
    fallback: CompleteTranslationCatalog,
    diagnostics: CatalogNormalizationDiagnostics,
    notices: readonly I18nDiagnostic[]
  ): void {
    this.setDiagnostics(notices)
    this.setLastDiagnostics(diagnostics)
    this.setLocaleCatalogs(locale, dict, fallback)
    this.transitionPhase('ready')
  }
}

export function createI18nContext(): I18nContext {
  return new I18nContext()
}
