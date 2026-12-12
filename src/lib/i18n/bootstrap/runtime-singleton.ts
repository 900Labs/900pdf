import type { I18nRuntime } from '../core/runtime.js'
import { getDefaultI18nRuntimeServices } from './locale-boundary.js'
export {
  createI18nRuntimeServices,
  getDefaultI18nRuntimeServices,
  type I18nRuntimeServices,
} from './locale-boundary.js'

export function getDefaultI18nRuntime(): I18nRuntime {
  return getDefaultI18nRuntimeServices().runtime
}

export const t: I18nRuntime['t'] = (key, params) => getDefaultI18nRuntime().t(key, params)
