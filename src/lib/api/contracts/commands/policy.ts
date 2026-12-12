export const PLUGIN_CAPABILITIES = [
  'document.read',
  'document.write',
  'annotations.read',
  'annotations.write',
  'ui.toolbar',
  'ui.sidebar',
  'ui.menu',
  'storage.read',
  'storage.write',
  'export',
] as const

export type PluginCapability = (typeof PLUGIN_CAPABILITIES)[number]

export interface AllowedPathsPolicy {
  mode: 'appDataOnly' | 'explicitAllowlist'
  paths: string[]
  locked: boolean
}

export interface OcrAvailabilityPolicy {
  enabled: boolean
  locked: boolean
}

export interface SigningPolicy {
  requireSignedReleases: boolean
  requireSignedPlugins: boolean
  allowUnsignedPlugins: boolean
  locked: boolean
}

export interface UpdatePolicy {
  mode: 'manualOnly' | 'disabled'
  automaticChecks: boolean
  locked: boolean
}

export interface PluginPolicy {
  runtimeEnabled: boolean
  executionAllowed: boolean
  allowedPluginIds: string[]
  allowedCapabilities: PluginCapability[]
  locked: boolean
}

export interface AdminPolicy {
  version: number
  managed: boolean
  networkDisabled: boolean
  allowedPaths: AllowedPathsPolicy
  ocrAvailability: OcrAvailabilityPolicy
  signingPolicy: SigningPolicy
  updatePolicy: UpdatePolicy
  pluginPolicy: PluginPolicy
}

export interface AdminPolicyStatus {
  source: 'builtInLockedDefaults' | 'localPolicyFile'
  path: string
  effectivePolicy: AdminPolicy
}

export interface PluginManifestSummary {
  id: string
  name: string
  version: string
  description: string
  author: string
  license: string
  ninehundredpdfApiVersion: string
  min900pdfVersion: string
  main: string
  capabilities: PluginCapability[]
}

export type PluginRuntimeStatus =
  | 'invalidManifest'
  | 'blockedByRuntime'
  | 'blockedByPolicy'
  | 'validatedManifestBlocked'

export interface PluginRuntimeEntry {
  directoryName: string
  manifestPath: string
  status: PluginRuntimeStatus
  explicitlyAllowed: boolean
  willExecute: boolean
  reason: string
  manifest: PluginManifestSummary | null
}

export interface PluginRuntimeInspection {
  pluginsDir: string
  runtimeEnabled: boolean
  executionAllowed: boolean
  supportedCapabilities: PluginCapability[]
  entries: PluginRuntimeEntry[]
}

export interface PolicyApiCommandMap {
  get_admin_policy_status: {
    args: undefined
    result: AdminPolicyStatus
  }
  inspect_plugin_runtime: {
    args: undefined
    result: PluginRuntimeInspection
  }
}

export const POLICY_COMMANDS = [
  'get_admin_policy_status',
  'inspect_plugin_runtime',
] as const satisfies readonly (keyof PolicyApiCommandMap)[]
