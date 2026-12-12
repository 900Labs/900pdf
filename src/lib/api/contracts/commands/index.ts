import { ANNOTATION_COMMANDS, type AnnotationApiCommandMap } from './annotations.js'
import { BOOKMARK_COMMANDS, type BookmarkApiCommandMap } from './bookmarks.js'
import { PDF_COMMANDS, type PdfApiCommandMap } from './pdf.js'
import { POLICY_COMMANDS, type PolicyApiCommandMap } from './policy.js'
import { SETTINGS_COMMANDS, type SettingsApiCommandMap } from './settings.js'
import { API_COMMAND_CONTRACT_VERSION } from '../../../contracts/governance/index.js'

export type ApiDomainName = 'pdf' | 'annotations' | 'bookmarks' | 'settings' | 'policy'

export type ApiCommandMap = PdfApiCommandMap &
  AnnotationApiCommandMap &
  BookmarkApiCommandMap &
  SettingsApiCommandMap &
  PolicyApiCommandMap

export type ApiCommandName = keyof ApiCommandMap
export type ApiCommandArgs<C extends ApiCommandName> = ApiCommandMap[C]['args']
export type ApiCommandResult<C extends ApiCommandName> = ApiCommandMap[C]['result']

export const API_CONTRACT_VERSION = API_COMMAND_CONTRACT_VERSION

export const API_COMMAND_MANIFEST = {
  version: API_CONTRACT_VERSION,
  domains: {
    pdf: PDF_COMMANDS,
    annotations: ANNOTATION_COMMANDS,
    bookmarks: BOOKMARK_COMMANDS,
    settings: SETTINGS_COMMANDS,
    policy: POLICY_COMMANDS,
  },
} as const

export type ApiCommandManifest = typeof API_COMMAND_MANIFEST

export const API_COMMAND_LIST = [
  ...API_COMMAND_MANIFEST.domains.pdf,
  ...API_COMMAND_MANIFEST.domains.annotations,
  ...API_COMMAND_MANIFEST.domains.bookmarks,
  ...API_COMMAND_MANIFEST.domains.settings,
  ...API_COMMAND_MANIFEST.domains.policy,
] as const satisfies readonly ApiCommandName[]

export function isKnownApiCommand(value: string): value is ApiCommandName {
  return (API_COMMAND_LIST as readonly string[]).includes(value)
}
